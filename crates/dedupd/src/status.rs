//! `dedupd status`: the daemon, the disks and what needs the owner. The
//! models themselves are `dedupd list`.

use crate::{Opened, human, launchd};
use anyhow::Result;
use dedupd_api::app::App;
use dedupd_api::audit::ScannerState;
use dedupd_api::daemon::DaemonStatus;
use dedupd_api::jobs::{Job, JobKind, JobState};
use dedupd_core::status;
use serde_json::json;

/// The apps whose folders are on the disk of the store at `root`.
fn served(o: &Opened, root: &std::path::Path) -> Vec<App> {
    let e = &o.engine;
    e.dirs
        .there()
        .filter(|app| {
            let folder = e.dirs.models(*app);
            folder
                .and_then(|dir| e.store.for_folder(dir).ok())
                .is_some_and(|v| v.root().home.root() == root)
        })
        .collect()
}

fn line(name: &str, text: impl std::fmt::Display) {
    println!("{name:<9} {text}");
}

fn away(attached: bool) -> &'static str {
    if attached { "" } else { " (disk not attached)" }
}

pub fn cmd_status(o: &Opened, as_json: bool) -> Result<()> {
    let e = &o.engine;
    let totals = status::status(&e.db(), &e.store)?;
    let daemon = crate::daemon_on(&o.home, &o.config);
    let scanner = e.scanner.info();
    if as_json {
        let mut answer = serde_json::to_value(&totals)?;
        answer["version"] = json!(dedupd_api::VERSION);
        answer["home"] = json!(o.home.root());
        answer["daemon"] = json!({
            "running": daemon.is_some(),
            "version": daemon.as_ref().map(|(_, s)| &s.version),
            "listen": o.config.listen(),
        });
        answer["stores"] = e
            .store
            .stores()
            .iter()
            .map(|s| {
                json!({
                    "name": s.name,
                    "path": s.home.root(),
                    "primary": s.primary,
                    "attached": s.home.store_dir().is_dir(),
                    "apps": served(o, s.home.root()),
                })
            })
            .collect();
        answer["archives"] = e
            .store
            .archives()
            .iter()
            .map(|a| {
                json!({
                    "name": a.name,
                    "path": a.home.root(),
                    "backup": a.backup,
                    "attached": a.home.attached(),
                })
            })
            .collect();
        answer["scanner"] = json!(scanner);
        println!("{}", serde_json::to_string_pretty(&answer)?);
        return Ok(());
    }

    line("dedupd", dedupd_api::VERSION);
    line("daemon", daemon_words(o, daemon.as_ref().map(|(_, s)| s)));
    let archived = totals.repos.iter().filter(|r| r.archived).count();
    line(
        "models",
        match (totals.repos.len(), archived) {
            (0, _) => "none yet".to_string(),
            (n, 0) => format!("{n}; `dedupd list` shows them"),
            (n, a) => format!("{n}, {a} of them archived; `dedupd list` shows them"),
        },
    );
    line(
        "stored",
        format!(
            "{} files, {}; {} of app files share their disk space",
            totals.store_files,
            human(totals.store_bytes),
            human(totals.shared_bytes)
        ),
    );
    println!();
    for s in e.store.stores() {
        let apps: Vec<&str> = served(o, s.home.root())
            .into_iter()
            .map(|app| e.dirs.word(app))
            .collect();
        line(
            "store",
            format!(
                "{}: {}{}{}",
                s.name,
                s.home.store_dir().display(),
                away(s.home.store_dir().is_dir()),
                match apps.is_empty() {
                    true => String::new(),
                    false => format!(", serves {}", apps.join(", ")),
                }
            ),
        );
    }
    for a in e.store.archives() {
        line(
            "archive",
            format!(
                "{}{}: {}{}",
                a.name,
                if a.backup { " (backup)" } else { "" },
                a.home.root().display(),
                away(a.home.attached())
            ),
        );
    }
    for a in &totals.apps {
        line(
            "app",
            format!(
                "{}: {} files, {}",
                e.dirs.word(a.app),
                a.files,
                human(a.bytes)
            ),
        );
    }
    line(
        "scanner",
        match scanner.state {
            ScannerState::Off => "off (virus_scanner in config.toml)",
            ScannerState::Absent => "not set up; `dedupd scanner status` says what is missing",
            ScannerState::Idle | ScannerState::Ready => "ready",
            ScannerState::Stale => {
                "ready, with old signatures; `dedupd scanner update` renews them"
            }
        },
    );
    let jobs = daemon
        .and_then(|(d, _)| dedupd_client::downloads(d).ok())
        .map_or_else(Vec::new, |list| list.jobs);
    let waiting = waiting(&jobs);
    let differ: Vec<&str> = totals
        .repos
        .iter()
        .filter(|r| r.mismatch > 0)
        .map(|r| r.name.as_str())
        .collect();
    if !waiting.is_empty() || !differ.is_empty() {
        println!();
    }
    for sentence in waiting {
        println!("{sentence}");
    }
    for name in differ {
        println!("Files of {name} differ from its source; `dedupd show {name}` has the count.");
    }
    Ok(())
}

/// The jobs that stopped for the owner, by the screen that tells of them.
fn waiting(jobs: &[Job]) -> Vec<String> {
    [
        (JobKind::Download, "Downloads"),
        (JobKind::Activation, "Activity"),
    ]
    .into_iter()
    .filter_map(|(kind, screen)| {
        let models: Vec<&str> = jobs
            .iter()
            .filter(|j| j.kind == kind && j.state == JobState::NeedsAttention)
            .map(|j| j.model.as_str())
            .collect();
        (!models.is_empty()).then(|| {
            format!(
                "Stopped, and waiting for you: {}. The app's {screen} screen says why.",
                models.join(", ")
            )
        })
    })
    .collect()
}

fn daemon_words(o: &Opened, running: Option<&DaemonStatus>) -> String {
    match running {
        Some(s) if s.version == dedupd_api::VERSION => format!("running on {}", s.daemon.listen),
        Some(s) => format!("running on {}, version {}", s.daemon.listen, s.version),
        None if launchd::installed_for(o.home.root()) => {
            "stopped; `dedupd daemon start` starts it".to_string()
        }
        None => "not running; `dedupd daemon install` runs it at login".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_that_waits_for_the_owner_is_told_with_the_screen_that_shows_it() {
        let recorded = include_str!("../../dedupd-server/tests/fixtures/control/downloads.json");
        let recorded: dedupd_api::jobs::Downloads = serde_json::from_str(recorded).unwrap();
        let job = |model: &str, kind, state| Job {
            model: model.into(),
            kind,
            state,
            ..recorded.jobs[0].clone()
        };
        let jobs = [
            job("o/done", JobKind::Download, JobState::Done),
            job("o/a", JobKind::Download, JobState::NeedsAttention),
            job("o/b", JobKind::Activation, JobState::NeedsAttention),
            job("o/c", JobKind::Download, JobState::NeedsAttention),
        ];
        let said = waiting(&jobs);
        assert_eq!(said.len(), 2);
        assert!(said[0].contains("o/a, o/c.") && said[0].contains("Downloads screen"));
        assert!(said[1].contains("o/b.") && said[1].contains("Activity screen"));
        assert!(waiting(&jobs[..1]).is_empty());
    }
}
