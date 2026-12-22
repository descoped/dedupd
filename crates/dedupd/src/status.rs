//! `dedupd status`: the daemon, the disks and what needs the owner. The
//! models themselves are `dedupd list`.

use crate::{Opened, human, launchd};
use anyhow::Result;
use dedupd_api::app::App;
use dedupd_api::audit::ScannerState;
use dedupd_api::daemon::DaemonStatus;
use dedupd_api::jobs::JobState;
use dedupd_core::status;
use serde_json::json;

/// The apps whose folders are on the disk of the store at `root`.
fn served(o: &Opened, root: &std::path::Path) -> Vec<App> {
    let e = &o.engine;
    App::ALL
        .into_iter()
        .filter(|app| {
            e.store
                .for_folder(e.dirs.models(*app))
                .is_ok_and(|v| v.root().home.root() == root)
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
            .map(App::as_str)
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
            format!("{}: {} files, {}", a.app, a.files, human(a.bytes)),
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
    let waiting = daemon.map_or(Ok(0), |(d, _)| {
        dedupd_client::downloads(d).map(|list| {
            list.jobs
                .iter()
                .filter(|j| j.state == JobState::NeedsAttention)
                .count()
        })
    });
    let differ: Vec<&str> = totals
        .repos
        .iter()
        .filter(|r| r.mismatch > 0)
        .map(|r| r.name.as_str())
        .collect();
    let waiting = waiting.unwrap_or(0);
    if waiting > 0 || !differ.is_empty() {
        println!();
    }
    if waiting > 0 {
        println!("{waiting} downloads need your attention; the app's Downloads screen says why.");
    }
    for name in differ {
        println!("Files of {name} differ from its source; `dedupd show {name}` has the count.");
    }
    Ok(())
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
