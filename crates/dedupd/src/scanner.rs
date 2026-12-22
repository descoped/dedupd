//! `dedupd scanner`: the virus scanner dedupd uses, which is the owner's
//! ClamAV run with settings and signatures of dedupd's own.
//!
//! dedupd installs nothing. When the daemon of this home runs, it does the
//! work and this command follows it; otherwise the command does it itself.

use std::time::Duration;

use anyhow::{Result, bail};
use clap::Subcommand;
use dedupd_api::scanner::EngineWork;

use crate::{Opened, human};

#[derive(Subcommand)]
pub enum Action {
    /// Show whether ClamAV is on this Mac and set up for dedupd
    Status {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Fetch virus signatures now; the first time this sets ClamAV up for dedupd
    ///
    /// The first fetch is about 115 MB from clamav.net. The daemon then fetches about once a day.
    Update {
        /// The scanner
        #[arg(default_value = "clamav")]
        engine: String,
    },
}

pub async fn cmd_scanner(o: &Opened, action: Action) -> Result<()> {
    match action {
        Action::Status { json: false } => status(o),
        Action::Status { json: true } => {
            let engines = &o.engine.engines;
            let answer = dedupd_api::scanner::ScannerEngines {
                off: !o.config.scanner_enabled(),
                own_socket: o.config.clamd_socket().is_some(),
                engines: engines.list(),
                work: engines.work(),
            };
            println!("{}", serde_json::to_string_pretty(&answer)?);
            Ok(())
        }
        Action::Update { engine } => update(o, engine).await,
    }
}

fn status(o: &Opened) -> Result<()> {
    if !o.config.scanner_enabled() {
        println!("The virus scanner is switched off in config.toml (virus_scanner = \"off\").");
    }
    if let Some(socket) = o.config.clamd_socket() {
        println!(
            "dedupd asks the clamd on {} (clamd_socket in config.toml) and sets nothing up.",
            socket.display()
        );
    }
    for e in o.engine.engines.list() {
        if !e.found {
            println!(
                "{}: {}",
                e.name,
                e.problem.unwrap_or_else(|| "not found".to_string())
            );
            continue;
        }
        let version = e.version.unwrap_or_default();
        let place = e.location.unwrap_or_default();
        if !e.set_up {
            println!(
                "{} {version} found in {place}, not set up for dedupd yet: `dedupd scanner update` fetches its signatures (about {}) into dedupd's own folder",
                e.name,
                human(e.signatures_bytes)
            );
            continue;
        }
        let signatures = e.signatures_at.map_or_else(
            || "no signatures yet".to_string(),
            |at| format!("signatures from {}", date(at)),
        );
        println!(
            "{} {version} found in {place}, set up: {signatures} ({}, uses about {} while it runs)",
            e.name,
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

async fn update(o: &Opened, engine: String) -> Result<()> {
    if let Some(daemon) = crate::daemon_here(o) {
        eprintln!("The dedupd daemon is running; it does the work.");
        // What was there before, so an earlier result is not taken for this one's.
        let previous = dedupd_client::scanner_engines(daemon.clone())?.work;
        dedupd_client::scanner_update(daemon.clone(), engine)?;
        return follow(&daemon, previous).await;
    }
    let engines = &o.engine.engines;
    if !engines.knows(&engine) {
        bail!("there is no scanner called {engine}");
    }
    eprintln!("Fetching signatures");
    engines.update().await?;
    eprintln!("Done.");
    Ok(())
}

/// Follow the daemon's work to its end.
async fn follow(daemon: &dedupd_client::Daemon, previous: Option<EngineWork>) -> Result<()> {
    let (mut waited, mut seen_running) = (0u32, false);
    loop {
        let answer = dedupd_client::scanner_engines(daemon.clone())?;
        match answer.work {
            Some(w) if w.running => {
                if !seen_running {
                    eprintln!("Fetching signatures");
                }
                seen_running = true;
            }
            // The record of an earlier piece of work: this one has not begun.
            Some(w) if !seen_running && Some(&w) == previous.as_ref() => {
                waited += 1;
                if waited > 30 {
                    // The same record again: the same fetch failed the same way.
                    bail!(
                        "{}",
                        w.failed
                            .unwrap_or_else(|| "the daemon did not start the work".into())
                    );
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
