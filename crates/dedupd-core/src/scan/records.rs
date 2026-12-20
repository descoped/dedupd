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
    /// Not scanned, because the scanner does not take a file this large.
    Skipped,
}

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

    /// Forget the result for a file that is gone from the store.
    pub fn forget(home: &Home, sha256: &str) -> Result<()> {
        let lock = std::fs::File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(home.root().join("scans.lock"))
            .context("opening the scans lock")?;
        lock.lock().context("waiting for the scans lock")?;
        let mut known = Self::load(home);
        let before = known.list.len();
        known.list.retain(|r| r.sha256 != sha256);
        if known.list.len() != before {
            let target = home.scans_path();
            crate::paths::write_in_one_step(&target, &serde_json::to_vec_pretty(&known.list)?)
                .with_context(|| format!("writing {}", target.display()))?;
        }
        Ok(())
    }
}
