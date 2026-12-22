//! The commands that look after the store: dedupe, verify, cleanup, and the
//! older forget.

use crate::agree::Change;
use crate::{Opened, human, named};
use anyhow::{Result, bail};
use dedupd_core::db::BlobRow;
use dedupd_core::maintain;
use serde_json::json;
use std::time::{Duration, Instant};

pub fn cmd_dedupe(o: &Opened, dry_run: bool, json: bool) -> Result<()> {
    // A minute's grace, so a file an app is still writing is left alone.
    let report = maintain::reclaim(
        &o.engine.db,
        &o.engine.store,
        maintain::RECLAIM_MIN_AGE,
        dry_run,
    )?;
    if json {
        let skipped: Vec<_> = report
            .skipped
            .iter()
            .map(|(path, reason)| json!({"path": path, "reason": reason}))
            .collect();
        let answer = json!({
            "dry_run": dry_run,
            "replaced": report.swapped,
            "bytes": report.bytes,
            "skipped": skipped,
        });
        println!("{}", serde_json::to_string_pretty(&answer)?);
        return Ok(());
    }
    println!(
        "{} {} duplicate files with clones, freeing {}.",
        if dry_run { "Would replace" } else { "Replaced" },
        report.swapped,
        human(report.bytes)
    );
    for (path, reason) in &report.skipped {
        println!("  left alone: {path} ({reason})");
    }
    Ok(())
}

fn print_report(report: &maintain::VerifyReport, took: Duration) {
    println!(
        "Checked {} files ({}) in {:.0?}: {} damaged, {} missing.",
        report.checked,
        human(report.bytes),
        took,
        report.damaged.len(),
        report.missing.len()
    );
    for (sha, why) in &report.unreadable {
        println!("  COULD NOT READ {sha}: {why}");
    }
    if report.only_in_archive > 0 {
        println!(
            "{} files are only on the archive disk.",
            report.only_in_archive
        );
    }
    if report.archive_away > 0 {
        println!(
            "{} files are not on this Mac and the archive disk is away, so they were not looked for.",
            report.archive_away
        );
    }
    if report.not_backed_up > 0 {
        println!(
            "{} files are not on the archive disk yet; `dedupd backup` copies them.",
            report.not_backed_up
        );
    }
    for sha in &report.damaged {
        println!("  DAMAGED {sha}");
    }
    for sha in &report.missing {
        println!("  MISSING {sha}");
    }
}

pub fn cmd_verify(o: &Opened, archive: bool, jobs: usize, json: bool) -> Result<()> {
    let started = Instant::now();
    let report = maintain::verify(&o.engine.db, &o.engine.store, archive, jobs)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&report)?);
    } else {
        print_report(&report, started.elapsed());
    }
    if !report.damaged.is_empty() || !report.missing.is_empty() {
        bail!("the store is not intact");
    }
    Ok(())
}

/// One list of a gc plan: what it is, how much, then each file.
fn print_blobs(title: &str, plan: &maintain::GcPlan, blobs: &[BlobRow]) {
    let total: u64 = blobs.iter().map(|b| b.size).sum();
    println!("{title}: {} files, {}", blobs.len(), human(total));
    for b in blobs {
        // What a kept model calls the file, where one lists it.
        match plan.names.get(&b.sha256) {
            Some(name) => println!("  {:>10}  {}  {name}", human(b.size), b.sha256),
            None => println!("  {:>10}  {}", human(b.size), b.sha256),
        }
    }
}

pub fn cmd_cleanup(o: &Opened, offload: bool, change: Change) -> Result<()> {
    let plan = maintain::gc_plan(&o.engine.db, &o.engine.store, offload)?;
    if change.json {
        println!("{}", serde_json::to_string_pretty(&plan.answer(None))?);
        return Ok(());
    }
    print_blobs(
        "Stored files that no model and no app uses",
        &plan,
        &plan.orphans,
    );
    if offload {
        print_blobs(
            "Files in the backup archive and in no app (the local copy can go)",
            &plan,
            &plan.offload,
        );
    }
    if plan.orphans.is_empty() && plan.offload.is_empty() {
        println!("Nothing to remove.");
        return Ok(());
    }
    if !change.agreed("Remove these files?")? {
        return Ok(());
    }
    let freed = match crate::daemon_here(o) {
        // The daemon removes exactly what was listed here, as far as
        // it is still removable.
        Some(daemon) => {
            eprintln!("The dedupd daemon is running; it does the work.");
            let shas = |blobs: &[BlobRow]| blobs.iter().map(|b| b.sha256.clone()).collect();
            dedupd_client::gc_apply(daemon, shas(&plan.orphans), shas(&plan.offload))?
                .freed
                .unwrap_or(0)
        }
        None => maintain::gc_apply(&o.engine.db, &o.engine.store, &plan)?,
    };
    println!("Removed. Freed {} on the local disk.", human(freed));
    Ok(())
}

/// Drop a model's records and nothing else. `delete` does this and removes
/// the files too; this older command stays for scripts until 1.0.
pub fn cmd_forget(o: &Opened, typed: &str, change: Change) -> Result<()> {
    let repo = named::whole(o, typed, "forget")?;
    let repo = repo.as_str();
    eprintln!(
        "dedupd: `forget` drops a model's records only and goes away in 1.0; `dedupd delete` removes the model and its files."
    );
    let e = &o.engine;
    maintain::forget_check(&e.db, repo)?;
    let installed = e.installed();
    let kept = dedupd_core::library::model(&e.db, &e.store, &e.dirs, repo, &installed)?;
    let revisions = kept.as_ref().map_or(0, |m| m.revisions.len());
    let files: usize = kept
        .iter()
        .flat_map(|m| &m.revisions)
        .map(|r| r.files.len())
        .sum();
    if change.json {
        let answer = json!({"repo": repo, "revisions": revisions, "files": files});
        println!("{}", serde_json::to_string_pretty(&answer)?);
        return Ok(());
    }
    println!(
        "Forgetting {repo} drops its records: {revisions} revisions that list {files} files, its branch names, and the Ollama manifests kept for it, which exist nowhere else."
    );
    println!("No file is removed; `dedupd cleanup` then lists the stored files no model uses.");
    if !change.agreed(&format!("Forget {repo}?"))? {
        return Ok(());
    }
    match crate::daemon_here(o) {
        Some(daemon) => {
            eprintln!("The dedupd daemon is running; it does the work.");
            dedupd_client::forget(daemon, repo.to_string())?;
        }
        None => maintain::forget(&e.db, repo)?,
    }
    println!("{repo} is no longer in the library. `dedupd cleanup` shows the files this frees.");
    Ok(())
}
