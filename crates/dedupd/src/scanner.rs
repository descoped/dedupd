//! `dedupd scanner`: the scanning engines dedupd carries for itself.
//!
//! An engine is installed into a folder of dedupd's home and nowhere else.
//! When the daemon of this home runs, it does the work and this command
//! follows it; otherwise the command does it itself.

use std::time::Duration;

use anyhow::{Result, bail};
use clap::Subcommand;
use dedupd_api::scanner::{EngineWork, Stage, WorkKind};

use crate::{Opened, human};

#[derive(Subcommand)]
pub enum Action {
    /// What the engines are and which are installed
    Status,
    /// Install an engine into dedupd's own folder (about 150 MB for ClamAV, then its signatures)
    Install {
        /// The engine
        #[arg(default_value = "clamav")]
        engine: String,
    },
    /// Fetch newer signatures for an engine now (the daemon does this about once a day)
    Update {
        #[arg(default_value = "clamav")]
        engine: String,
    },
    /// Remove an engine and its folder
    Remove {
        #[arg(default_value = "clamav")]
        engine: String,
    },
}

pub async fn cmd_scanner(o: &Opened, action: Action) -> Result<()> {
    match action {
        Action::Status => status(o),
        Action::Install { engine } => work(o, WorkKind::Install, engine).await,
        Action::Update { engine } => work(o, WorkKind::Update, engine).await,
        Action::Remove { engine } => work(o, WorkKind::Remove, engine).await,
    }
}

fn status(o: &Opened) -> Result<()> {
    if !o.config.scanner_enabled() {
        println!("The virus scanner is switched off in config.toml (virus_scanner = \"off\").");
    }
    for e in o.engine.engines.list() {
        if !e.available {
            println!("{} {}: no build for this Mac", e.name, e.version);
            continue;
        }
        if !e.installed {
            println!(
                "{} {}: not installed (installing downloads {}; `dedupd scanner install {}`)",
                e.name,
                e.version,
                human(e.download_bytes),
                e.id
            );
            continue;
        }
        let signatures = e.signatures_at.map_or_else(
            || "no signatures yet".to_string(),
            |at| format!("signatures from {}", date(at)),
        );
        println!(
            "{} {}: installed, {} ({}, uses about {} while it runs)",
            e.name,
            e.installed_version.unwrap_or_default(),
            signatures,
            if e.running {
                "running"
            } else {
                "starts when a file is scanned"
            },
            human(e.memory_bytes)
        );
    }
    Ok(())
}

fn date(at: i64) -> String {
    let days = at.div_euclid(86_400);
    // Days since 1970-01-01 to a calendar date.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}")
}

fn words(w: &EngineWork) -> String {
    match w.stage {
        Stage::Downloading if w.total > 0 => {
            format!("Downloading: {} of {}", human(w.done), human(w.total))
        }
        Stage::Downloading => "Downloading".into(),
        Stage::Checking => "Checking the package".into(),
        Stage::Unpacking => "Unpacking".into(),
        Stage::Preparing => "Preparing".into(),
        Stage::Signatures => "Fetching signatures".into(),
    }
}

async fn work(o: &Opened, kind: WorkKind, engine: String) -> Result<()> {
    if let Some(daemon) = crate::daemon_here(o) {
        eprintln!("The dedupd daemon is running; it does the work.");
        // What was there before, so an earlier result is not taken for this one's.
        let previous = dedupd_client::scanner_engines(daemon.clone())?.work;
        match kind {
            WorkKind::Install => dedupd_client::scanner_install(daemon.clone(), engine)?,
            WorkKind::Update => dedupd_client::scanner_update(daemon.clone(), engine)?,
            WorkKind::Remove => dedupd_client::scanner_remove(daemon.clone(), engine)?,
        }
        return follow(&daemon, previous).await;
    }
    let engines = &o.engine.engines;
    let watching = engines.subscribe();
    let shown = tokio::spawn(show(watching));
    let done = match kind {
        WorkKind::Install => engines.install(&engine).await,
        WorkKind::Update => engines.update(&engine).await,
        WorkKind::Remove => {
            let engines = engines.clone();
            tokio::task::spawn_blocking(move || engines.remove(&engine)).await?
        }
    };
    shown.abort();
    done?;
    eprintln!("Done.");
    Ok(())
}

async fn show(mut watching: tokio::sync::watch::Receiver<Option<EngineWork>>) {
    let mut last = String::new();
    while watching.changed().await.is_ok() {
        let line = watching.borrow().as_ref().filter(|w| w.running).map(words);
        if let Some(line) = line
            && line != last
        {
            eprintln!("{line}");
            last = line;
        }
    }
}

/// Follow the daemon's work to its end.
async fn follow(daemon: &dedupd_client::Daemon, previous: Option<EngineWork>) -> Result<()> {
    let mut last = String::new();
    let (mut waited, mut seen_running) = (0u32, false);
    loop {
        let answer = dedupd_client::scanner_engines(daemon.clone())?;
        match answer.work {
            Some(w) if w.running => {
                seen_running = true;
                let line = words(&w);
                if line != last {
                    eprintln!("{line}");
                    last = line;
                }
            }
            // The record of an earlier piece of work: this one has not begun.
            Some(w) if !seen_running && Some(&w) == previous.as_ref() => {
                waited += 1;
                if waited > 30 {
                    bail!("the daemon did not start the work");
                }
            }
            Some(w) => {
                if let Some(why) = w.failed {
                    bail!("{why}");
                }
                eprintln!("Done.");
                return Ok(());
            }
            None => bail!("the daemon did not start the work"),
        }
        tokio::time::sleep(Duration::from_millis(700)).await;
    }
}
