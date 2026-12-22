//! The commands that take a model out of use: deactivate (out of an app),
//! archive (out of every app and off the internal disk) and restore.

use crate::agree::Change;
use crate::{Opened, human, named};
use anyhow::{Result, bail};
use dedupd_api::app::App;
use dedupd_api::moves::{ModelMove, MoveKind};
use dedupd_core::maintain::{self, UnplacePlan};
use dedupd_core::{archive, delete};
use std::time::Instant;

/// Says how far a move is, one line per file, and nothing twice.
struct Progress {
    verb: &'static str,
    total: u64,
    done: u64,
    last: String,
}

impl Progress {
    fn new(verb: &'static str, total: u64) -> Self {
        Self {
            verb,
            total,
            done: 0,
            last: String::new(),
        }
    }

    fn add(&mut self, size: u64) {
        self.done += size;
        let line = format!(
            "  {} {} of {}",
            self.verb,
            human(self.done),
            human(self.total)
        );
        if line != self.last {
            eprintln!("{line}");
            self.last = line;
        }
    }
}

/// What taking a model out of one app removes and what it leaves.
fn print_unplace(o: &Opened, plan: &UnplacePlan, done: Option<usize>) {
    let app = o.engine.dirs.word(plan.app);
    let files = plan.remove.len();
    match done {
        Some(removed) => println!("{app}: removed {removed} files ({}).", human(plan.bytes)),
        None => println!("{app}: {files} files ({})", human(plan.bytes)),
    }
    if done.is_none() {
        for file in &plan.remove {
            println!("  {:>10}  {}", human(file.size), file.path);
        }
    }
    for kept in &plan.keep {
        println!("  left in place: {} ({})", kept.path, kept.why);
    }
}

pub fn cmd_deactivate(o: &Opened, typed: &str, apps: Vec<App>, change: Change) -> Result<()> {
    let repo = named::whole(o, typed, "deactivate")?;
    let repo = repo.as_str();
    let e = &o.engine;
    maintain::prune_placements(&e.db)?;
    let holding: Vec<App> = {
        let placed = e.db().placements()?;
        App::ALL
            .into_iter()
            .filter(|app| {
                placed
                    .iter()
                    .any(|p| p.repo == repo && p.app == app.as_str())
            })
            .collect()
    };
    let names = |apps: &[App]| -> String {
        let words: Vec<&str> = apps.iter().map(|a| e.dirs.word(*a)).collect();
        words.join(", ")
    };
    let asked = names(&apps);
    let apps: Vec<App> = match apps.is_empty() {
        true => holding,
        false => apps.into_iter().filter(|a| holding.contains(a)).collect(),
    };
    let mut plans = Vec::with_capacity(apps.len());
    for app in &apps {
        plans.push(maintain::unplace_plan(
            &e.db, &e.store, &e.dirs, repo, *app,
        )?);
    }
    if change.json {
        let answers: Vec<_> = plans.into_iter().map(|p| p.answer(None)).collect();
        println!("{}", serde_json::to_string_pretty(&answers)?);
        return Ok(());
    }
    if apps.is_empty() {
        match asked.is_empty() {
            true => println!("{repo} is in no app. Nothing to do."),
            false => println!("{repo} is not in {asked}. Nothing to do."),
        }
        return Ok(());
    }
    for plan in &plans {
        print_unplace(o, plan, None);
    }
    if plans
        .iter()
        .all(|p| p.remove.is_empty() && p.links.is_empty())
    {
        println!("Nothing to remove.");
        return Ok(());
    }
    if !change.agreed(&format!("Remove {repo} from {}?", names(&apps)))? {
        return Ok(());
    }
    // A running daemon removes: it tells the app, and nothing it has in
    // hand for the model is cut under it by a second process.
    let daemon = crate::daemon_here(o);
    if daemon.is_some() {
        eprintln!("The dedupd daemon is running; it does the work.");
    }
    for plan in &plans {
        let removed = match &daemon {
            Some(daemon) => {
                let paths = plan.remove.iter().map(|f| f.path.clone()).collect();
                let did = dedupd_client::unplace(
                    daemon.clone(),
                    repo.to_string(),
                    plan.app,
                    true,
                    Some(paths),
                )?;
                usize::try_from(did.removed.unwrap_or(0)).unwrap_or(usize::MAX)
            }
            None => maintain::deactivate(&e.db, &e.store, &e.dirs, plan)?,
        };
        print_unplace(o, plan, Some(removed));
    }
    println!("The stored copy stays, so the model can be activated again without downloading.");
    Ok(())
}

/// Have the daemon archive or restore `repo`, when one runs on this home:
/// it keeps its download queue away from the model meanwhile, which a
/// command working beside it cannot. Follows the move to its end and
/// returns it; `None` when no daemon answers for this home, and the
/// command then does the work itself.
fn moved_by_daemon(
    o: &Opened,
    repo: &str,
    kind: MoveKind,
    to: Option<&str>,
) -> Result<Option<ModelMove>> {
    let Some(daemon) = crate::daemon_here(o) else {
        return Ok(None);
    };
    eprintln!("The dedupd daemon is running; it does the work.");
    match kind {
        MoveKind::Archive => {
            dedupd_client::archive_model(daemon.clone(), repo.to_string(), to.map(str::to_string))?
        }
        MoveKind::Restore => {
            dedupd_client::restore_model(daemon.clone(), repo.to_string(), to.map(str::to_string))?
        }
        MoveKind::Delete => dedupd_client::delete_model(daemon.clone(), repo.to_string())?,
    }
    let mut said = String::new();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(1));
        let Some(now) =
            dedupd_client::model_move(daemon.clone())?.filter(|m| m.kind == kind && m.repo == repo)
        else {
            bail!("the daemon no longer tells how the move of {repo} goes; see `dedupd status`");
        };
        if !now.running {
            return match now.error {
                Some(why) => bail!("{why}"),
                None => Ok(Some(now)),
            };
        }
        let line = format!("  {} of {}", human(now.bytes_done), human(now.bytes_total));
        if line != said {
            eprintln!("{line}");
            said = line;
        }
    }
}

fn print_archive(o: &Opened, plan: &archive::ArchivePlan) {
    println!(
        "Archiving {} to the archive {} ({}) does this:",
        plan.repo, plan.archive_name, plan.archive
    );
    if plan.deactivate.is_empty() {
        println!("Remove it from no app: it is in none.");
    }
    for step in &plan.deactivate {
        print_unplace(o, step, None);
    }
    if plan.copy_files > 0 {
        println!(
            "Copy {} files ({}) to the archive first, because it does not have them yet.",
            plan.copy_files,
            human(plan.copy_bytes)
        );
    }
    println!(
        "Remove {} stored files ({}) from the internal disk, after reading each copy in the archive in full.",
        plan.remove.len(),
        human(plan.bytes)
    );
    print_kept(&plan.keep);
}

fn print_kept(keep: &[dedupd_api::moves::KeptStored]) {
    for kept in keep {
        println!(
            "  stays: {} {} ({})",
            human(kept.size),
            kept.sha256.get(..12).unwrap_or(&kept.sha256),
            kept.why
        );
    }
}

pub fn cmd_archive(o: &Opened, typed: &str, to: Option<&str>, change: Change) -> Result<()> {
    let repo = named::whole(o, typed, "archive")?;
    let repo = repo.as_str();
    let e = &o.engine;
    let plan = archive::archive_plan(&e.db, &e.sources(), &e.store, &e.dirs, repo, to)?;
    if change.json {
        println!("{}", serde_json::to_string_pretty(&plan.answer())?);
        return Ok(());
    }
    print_archive(o, &plan);
    if !change.agreed(&format!("Archive {repo}?"))? {
        return Ok(());
    }
    let started = Instant::now();
    if let Some(done) = moved_by_daemon(o, repo, MoveKind::Archive, Some(&plan.archive_name))? {
        println!(
            "Archived {repo} in {:.0?}: {} files left the internal disk{}.",
            started.elapsed(),
            done.files,
            match done.kept {
                0 => String::new(),
                n => format!("; {n} stayed, because another model or an app still uses them"),
            }
        );
        println!("`dedupd restore {repo}` copies it back.");
        return Ok(());
    }
    let mut said = Progress::new("checked", plan.bytes);
    let report = archive::archive_apply(
        &e.db,
        &e.sources(),
        &e.store,
        &e.dirs,
        repo,
        Some(&plan.archive_name),
        &mut |size| said.add(size),
    )?;
    for (app, files) in &report.deactivated {
        println!("{}: removed {files} files.", e.dirs.word(*app));
    }
    println!(
        "Archived {repo} in {:.0?}: {} files left the internal disk, freeing {}{}.",
        started.elapsed(),
        report.files,
        human(report.freed),
        match report.copied {
            0 => String::new(),
            n => format!("; {n} were copied to the archive disk first"),
        }
    );
    print_kept(&report.keep);
    println!("`dedupd restore {repo}` copies it back.");
    Ok(())
}

/// Say what deleting a model for good removes, and with the owner's word do it.
pub fn cmd_delete(o: &Opened, typed: &str, change: Change) -> Result<()> {
    let repo = named::whole(o, typed, "delete")?;
    let repo = repo.as_str();
    let e = &o.engine;
    let plan = delete::delete_plan(&e.db, &e.store, &e.dirs, repo)?;
    if change.json {
        println!("{}", serde_json::to_string_pretty(&plan.answer())?);
        return Ok(());
    }
    for step in &plan.deactivate {
        println!(
            "Deleting {repo} removes {} files from {}.",
            step.remove.len(),
            e.dirs.word(step.app)
        );
    }
    println!(
        "It removes {} stored files ({}) from every store.",
        plan.remove.len(),
        human(plan.bytes())
    );
    for archive in &plan.archives {
        println!(
            "  also from the archive {}: {} files ({})",
            archive.name,
            archive.files,
            human(archive.bytes)
        );
    }
    for name in &plan.away {
        println!(
            "  {name} is not attached: copies on it stay until `dedupd cleanup` runs with it attached"
        );
    }
    if !plan.keep.is_empty() {
        println!(
            "  {} files stay, because another model uses them",
            plan.keep.len()
        );
    }
    if let Some(why) = &plan.blocked {
        bail!("{why}. Nothing was deleted.");
    }
    if !change.agreed(&format!("Delete {repo}? This cannot be undone."))? {
        return Ok(());
    }
    if moved_by_daemon(o, repo, MoveKind::Delete, None)?.is_none() {
        delete::delete_apply(&e.db, &e.store, &e.dirs, repo)?;
    }
    println!("Deleted {repo}.");
    Ok(())
}

pub fn cmd_restore(
    o: &Opened,
    typed: &str,
    into: Option<&str>,
    dry_run: bool,
    json: bool,
) -> Result<()> {
    let repo = named::whole(o, typed, "restore")?;
    let repo = repo.as_str();
    let e = &o.engine;
    let plan = archive::restore_plan(&e.db, &e.sources(), &e.store, repo, into)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&plan.answer())?);
        return Ok(());
    }
    if dry_run {
        println!(
            "Restoring {repo} copies {} files ({}) into the store {}.",
            plan.copy.len(),
            human(plan.bytes),
            plan.store
        );
        if !plan.missing.is_empty() {
            println!(
                "{} files are in no store and no attached archive.",
                plan.missing.len()
            );
        }
        println!("Nothing was changed.");
        return Ok(());
    }
    if plan.copy.is_empty() && plan.missing.is_empty() {
        archive::restore(
            &e.db,
            &e.sources(),
            &e.store,
            repo,
            Some(&plan.store),
            &mut |_| {},
        )?;
        println!(
            "{repo} is in the store {} already. Nothing to copy.",
            plan.store
        );
        return Ok(());
    }
    eprintln!(
        "Copying {} files ({}) into the store {}, from {}.",
        plan.copy.len(),
        human(plan.bytes),
        plan.store,
        plan.archives.join(", ")
    );
    let started = Instant::now();
    if let Some(done) = moved_by_daemon(o, repo, MoveKind::Restore, Some(&plan.store))? {
        println!(
            "Restored {repo} in {:.0?}: {} files. It is in no app yet; `dedupd activate <model> --for <apps>` puts it into one.",
            started.elapsed(),
            done.files
        );
        return Ok(());
    }
    let mut said = Progress::new("copied", plan.bytes);
    let report = match archive::restore(
        &e.db,
        &e.sources(),
        &e.store,
        repo,
        Some(&plan.store),
        &mut |size| said.add(size),
    ) {
        Ok(report) => report,
        Err(e) => {
            // Say which files are nowhere before giving up.
            if let Some(missing) = e.downcast_ref::<archive::Missing>() {
                for blob in &missing.report.missing {
                    println!(
                        "  MISSING {} ({}): neither on the internal disk nor on the archive disk",
                        blob.sha256,
                        human(blob.size)
                    );
                }
            }
            return Err(e.context(format!("some files of {repo} could not be restored")));
        }
    };
    println!(
        "Restored {repo} in {:.0?}: {} files, {}. It is in no app yet; `dedupd activate <model> --for <apps>` puts it into one.",
        started.elapsed(),
        report.files,
        human(report.bytes)
    );
    Ok(())
}
