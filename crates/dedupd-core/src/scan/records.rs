//! What the scanner said about each stored file, and when.
//!
//! Kept in `<home>/scans.json` rather than the database, so the schema stays
//! as it is (as `refusals.json` is). A missing or unreadable file means
//! nothing is known, and every file is scanned again.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::paths::Home;

/// What came of scanning one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Clean,
    /// The name of the signature it matched.
    Found(String),
    /// Not scanned, or not all of it, because it goes past a limit of the
    /// scanner.
    Skipped,
    /// The scan itself failed (the scanner stopped, a read error). Nothing
    /// is claimed about the file; it is tried again after a while.
    Failed,
}

/// The limits the scanner is run with, raised when a result made with the
/// ones before no longer stands. 1: ClamAV says when a file went past a
/// limit; before, it answered "OK" for one it had read in part or not at
/// all.
pub const LIMITS: u32 = 1;

/// One file's result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub sha256: String,
    /// The scanner that made it.
    pub scanner: String,
    /// The date of its signatures, seconds since 1970; 0 when it did not
    /// say.
    pub signatures_at: i64,
    pub scanned_at: i64,
    /// The [`LIMITS`] it was made with; 0 for a result an older build kept.
    #[serde(default)]
    pub limits: u32,
    pub outcome: Outcome,
}

#[derive(Debug, Default)]
pub struct Records {
    list: Vec<Record>,
}

impl Records {
    /// What is known in `home`; nothing when the file is missing or cannot
    /// be read.
    pub fn load(home: &Home) -> Self {
        let list = std::fs::read(home.scans_path())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self { list }
    }

    pub fn find(&self, sha256: &str) -> Option<&Record> {
        self.list.iter().find(|r| r.sha256 == sha256)
    }

    /// Keep `record` in place of an earlier one for the same file. Read,
    /// change and write are one step under `<home>/scans.lock`: the queue
    /// runs several jobs at once and the command line can scan beside the
    /// daemon.
    pub fn record(home: &Home, record: Record) -> Result<()> {
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(home.root().join("scans.lock"))
            .context("opening the scans lock")?;
        lock.lock().context("waiting for the scans lock")?;
        let mut known = Self::load(home);
        known.list.retain(|r| r.sha256 != record.sha256);
        known.list.push(record);
        let target = home.scans_path();
        crate::paths::write_in_one_step(&target, &serde_json::to_vec_pretty(&known.list)?)
            .with_context(|| format!("writing {}", target.display()))?;
        Ok(())
    }

    /// Keep only the results `keep` says yes to. Read, change and write are
    /// one step under the lock; the file is written only when something goes.
    pub fn retain(home: &Home, keep: impl Fn(&Record) -> bool) -> Result<()> {
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(home.root().join("scans.lock"))
            .context("opening the scans lock")?;
        lock.lock().context("waiting for the scans lock")?;
        let mut known = Self::load(home);
        let before = known.list.len();
        known.list.retain(|r| keep(r));
        if known.list.len() != before {
            let target = home.scans_path();
            crate::paths::write_in_one_step(&target, &serde_json::to_vec_pretty(&known.list)?)
                .with_context(|| format!("writing {}", target.display()))?;
        }
        Ok(())
    }
}
