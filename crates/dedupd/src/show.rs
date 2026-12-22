//! `dedupd show`: everything about one model of the library.

use crate::{Opened, human, named, short};
use anyhow::{Context, Result, bail};
use dedupd_api::library::{DecisionState, ModelDetail, Variant};
use dedupd_core::library;

/// The model `typed` names, with only the quantization it names if any.
pub fn detail(o: &Opened, typed: &str) -> Result<ModelDetail> {
    let named = named::in_library(o, typed)?;
    let e = &o.engine;
    let repo = &named.repo;
    let mut detail = library::model(&e.db, &e.store, &e.dirs, repo, &e.installed())?
        .with_context(|| format!("{repo} is not in the library"))?;
    if let Some(part) = &named.part {
        let Some(quant) = part.strip_prefix(':') else {
            bail!("name a quantization ({repo}:Q4_K_M), not a revision");
        };
        detail
            .variants
            .retain(|v| v.name.eq_ignore_ascii_case(quant));
        if detail.variants.is_empty() {
            bail!("{repo} has no {quant}; `dedupd show {repo} --all` lists what it has");
        }
    }
    Ok(detail)
}

pub fn cmd_show(o: &Opened, typed: &str, all: bool, json: bool) -> Result<()> {
    let detail = detail(o, typed)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&detail)?);
        return Ok(());
    }
    let others: Vec<String> = {
        let models = library::models(&o.engine.db(), &o.engine.installed())?;
        models
            .into_iter()
            .filter(|m| m.family.key == detail.model.family.key && m.repo != detail.model.repo)
            .map(|m| m.repo)
            .collect()
    };
    print_model(o, &detail, &others);
    // One that was named is shown whether it is stored or not.
    print_variants(o, &detail, all || detail.variants.len() == 1);
    Ok(())
}

fn line(name: &str, text: impl std::fmt::Display) {
    println!("  {name:<10} {text}");
}

fn print_model(o: &Opened, detail: &ModelDetail, others: &[String]) {
    let m = &detail.model;
    println!("{}", m.repo);
    let sources = o.engine.sources();
    let source = sources.title(&m.repo).to_string();
    match &m.commit {
        Some(commit) => line("source", format!("{source}, main at {}", short(commit))),
        None => line("source", source),
    }
    if !others.is_empty() {
        line(
            "editions",
            format!("also in the library: {}", others.join(", ")),
        );
    }
    if let Some(license) = &m.meta.license {
        line("licence", license);
    }
    line(
        "stored",
        format!("{} files, {}", m.stored_files, human(m.stored_bytes)),
    );
    if m.apps.is_empty() {
        line("apps", "none");
    }
    for app in &m.apps {
        line(
            "apps",
            format!(
                "{}: {} files, {}",
                o.engine.dirs.word(app.app),
                app.files,
                human(app.bytes)
            ),
        );
    }
    let checks: Vec<String> = [
        (m.verified, "match the source"),
        (m.mismatch, "differ from the source"),
        (m.not_upstream, "not listed by the source"),
        (m.unchecked, "not checked"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    if !checks.is_empty() {
        line("app files", checks.join(", "));
    }
    if m.archived_at.is_some() {
        line("archived", "yes; `dedupd restore` copies it back");
    }
    if !detail.archives.is_empty() {
        line(
            "copies in",
            format!("archive {}", detail.archives.join(", ")),
        );
    }
}

/// How much of a variant is stored.
fn stored(v: &Variant) -> String {
    if v.weights_stored {
        "stored".to_string()
    } else if v.stored_bytes > 0 {
        format!("{} of it stored", human(v.stored_bytes))
    } else {
        "not stored".to_string()
    }
}

/// The versions of a model with what each app can do. Those without their
/// weights in the store are counted only, unless `all`.
pub fn print_variants(o: &Opened, detail: &ModelDetail, all: bool) {
    let (here, away): (Vec<_>, Vec<_>) = detail
        .variants
        .iter()
        .partition(|v| all || v.weights_stored);
    for v in here {
        let mark = if v.recommended {
            ", recommended for this Mac"
        } else {
            ""
        };
        println!();
        println!("{}  {}, {}{mark}", v.spec, human(v.bytes), stored(v));
        if !v.fit.reason.is_empty() {
            line(
                "memory",
                format!("about {}; {}", human(v.fit.memory), v.fit.reason),
            );
        }
        for d in &v.decisions {
            let answer = match d.state {
                DecisionState::Ready if v.placed_in.contains(&d.app) => "active",
                DecisionState::Ready => "yes",
                DecisionState::Planned => "not yet",
                DecisionState::No => "no",
            };
            // The caches of the other sites hold none of this one's models.
            if d.app.is_cache() && d.state == DecisionState::No {
                continue;
            }
            line(
                o.engine.dirs.word(d.app),
                format!("{answer:<8} {}", d.reason),
            );
        }
    }
    if !away.is_empty() {
        println!();
        println!("{} versions are not stored; --all shows them.", away.len());
    }
}
