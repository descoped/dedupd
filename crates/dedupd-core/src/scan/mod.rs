//! A virus scanner on this Mac, as one more source of findings.
//!
//! dedupd does not bring a scanner and does not run one. When the owner has
//! installed one (ClamAV, whose `clamd` is a daemon of its own) and it
//! answers on its socket, the files that can hold code are sent to it after
//! they are stored and before the model is put into any app; a file it
//! knows as malware is a forbidden finding, like any other. The scanner's
//! signatures change after a download, so each result is kept with the date
//! of the signatures that made it, and a daemon pass scans again what an
//! older set of signatures called clean. With no scanner, nothing is said
//! about scanning: no result is ever "clean" without a scanner and a date.
//!
//! Only files that can hold code are sent: the names `audit::listing` calls
//! code, pickle weights, archives and programs. GGUF and safetensors
//! weights are data, and a scanner has no signatures for them.

pub mod clamav;
mod records;

use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use dedupd_api::audit::{Finding, Kind, Level, ScannerInfo, ScannerState};

use crate::audit::listing;
use crate::db::Db;
use crate::paths::Home;
use crate::store::Store;
pub use records::{Outcome, Record, Records};

/// Files larger than this are not sent to a scanner (reading them takes
/// longer than a person waits, and no scanner has a limit this high).
pub const MAX_FILE: u64 = 4 << 30;

/// What a scanner said about one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Clean,
    /// The name of the signature it matched.
    Found(String),
}

/// Why a file was not scanned.
#[derive(Debug, thiserror::Error)]
pub enum ScanError {
    /// Larger than the scanner takes in one stream.
    #[error("the file is larger than the scanner takes")]
    TooLarge,
    #[error("{0}")]
    Failed(String),
}

/// A scanner. Calls block: they run off the async runtime.
pub trait Scanner: Send + Sync {
    /// Its name as the status shows it.
    fn name(&self) -> &str;
    /// Whether it answers now, and how old its signatures are.
    fn info(&self) -> ScannerInfo;
    /// What it says about the file at `path`.
    fn scan(&self, path: &Path) -> Result<Verdict, ScanError>;
}

/// No scanner: switched off in `config.toml`.
pub struct Off;

impl Scanner for Off {
    fn name(&self) -> &str {
        "none"
    }
    fn info(&self) -> ScannerInfo {
        ScannerInfo {
            name: String::new(),
            state: ScannerState::Off,
            signatures_at: None,
        }
    }
    fn scan(&self, _: &Path) -> Result<Verdict, ScanError> {
        Err(ScanError::Failed("no scanner".into()))
    }
}

/// The scanner `config` asks for.
pub fn from_config(config: &crate::config::Config) -> Arc<dyn Scanner> {
    if config.scanner_enabled() {
        Arc::new(clamav::ClamAv::new(config.clamd_socket()))
    } else {
        Arc::new(Off)
    }
}

/// Whether a file of this name is one a scanner is asked about.
pub fn wants(path: &str) -> bool {
    !listing::judge([path]).is_empty()
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// How long a result stays good when the scanner does not say how old its
/// signatures are.
const UNDATED_FOR: i64 = 7 * 24 * 3600;

/// Whether `record` still answers for what `scanner` knows now.
fn still_good(record: &Record, info: &ScannerInfo) -> bool {
    if record.scanner != info.name {
        return false;
    }
    match (&record.outcome, info.signatures_at) {
        // A file found is found until someone says otherwise.
        (Outcome::Found(_), _) => true,
        (_, Some(at)) => record.signatures_at >= at,
        (_, None) => now() - record.scanned_at < UNDATED_FOR,
    }
}

fn finding(file: &str, outcome: &Outcome, size: u64) -> Option<Finding> {
    match outcome {
        Outcome::Clean => None,
        Outcome::Found(name) => Some(Finding {
            level: Level::Forbidden,
            kind: Kind::KnownMalware,
            file: file.to_string(),
            amount: 0,
            name: name.clone(),
        }),
        Outcome::Skipped => Some(Finding {
            level: Level::Caution,
            kind: Kind::ScanSkipped,
            file: file.to_string(),
            amount: size,
            name: String::new(),
        }),
    }
}

/// What the scanner says about the stored file `sha` (named `file` in the
/// repository), scanning it now when no result is good. Blocking.
///
/// An empty answer is not "clean": it is also what no scanner gives.
pub fn look(
    scanner: &dyn Scanner,
    home: &Home,
    file: &str,
    sha: &str,
    size: u64,
    stored: &Path,
) -> Vec<Finding> {
    let records = Records::load(home);
    // A file once found stays found, whether or not the scanner answers now.
    if let Some(record) = records.find(sha)
        && matches!(record.outcome, Outcome::Found(_))
    {
        return finding(file, &record.outcome, size).into_iter().collect();
    }
    let info = scanner.info();
    if !matches!(info.state, ScannerState::Ready | ScannerState::Stale) {
        return Vec::new();
    }
    if let Some(record) = records.find(sha)
        && still_good(record, &info)
    {
        return finding(file, &record.outcome, size).into_iter().collect();
    }
    let outcome = if size > MAX_FILE {
        Outcome::Skipped
    } else {
        match scanner.scan(stored) {
            Ok(Verdict::Clean) => Outcome::Clean,
            Ok(Verdict::Found(name)) => Outcome::Found(name),
            Err(ScanError::TooLarge) => Outcome::Skipped,
            Err(ScanError::Failed(why)) => {
                // Not kept, and nothing is claimed: the next look asks again.
                eprintln!("dedupd: scanning {file}: {why}");
                return Vec::new();
            }
        }
    };
    let record = Record {
        sha256: sha.to_string(),
        scanner: info.name.clone(),
        signatures_at: info.signatures_at.unwrap_or(0),
        scanned_at: now(),
        outcome,
    };
    let found = finding(file, &record.outcome, size);
    if let Err(e) = Records::record(home, record) {
        eprintln!("dedupd: keeping the result of scanning {file}: {e:#}");
    }
    found.into_iter().collect()
}

/// What is already known about `sha`, with no scan: for the front ends,
/// which must not wait for a scanner to hand a file out.
pub fn recorded(home: &Home, file: &str, sha: &str, size: u64) -> Vec<Finding> {
    Records::load(home)
        .find(sha)
        .filter(|r| matches!(r.outcome, Outcome::Found(_)))
        .and_then(|r| finding(file, &r.outcome, size))
        .into_iter()
        .collect()
}

/// A stored file that was found to be malware by a pass, and the models
/// that hold it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewlyFound {
    pub sha256: String,
    pub name: String,
    pub file: String,
    pub repos: Vec<String>,
}

/// What one pass over the stored files did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Pass {
    pub scanned: u64,
    pub found: Vec<NewlyFound>,
    /// Files still waiting for a scan after this pass's budget.
    pub left: u64,
}

/// How many files, and how many bytes, one pass scans at most.
pub const PASS_FILES: usize = 40;
pub const PASS_BYTES: u64 = 2 << 30;

/// Scan the stored files that can hold code and have no good result: new
/// since a scanner was installed, or called clean by older signatures.
/// Blocking, bounded by [`PASS_FILES`] and [`PASS_BYTES`]; what is left is
/// for the next pass. Returns what was newly found.
pub fn rescan(scanner: &dyn Scanner, db: &std::sync::Mutex<Db>, store: &Store) -> Result<Pass> {
    let info = scanner.info();
    let mut pass = Pass::default();
    if !matches!(info.state, ScannerState::Ready | ScannerState::Stale) {
        return Ok(pass);
    }
    let home = store.home();
    let known = Records::load(home);
    let rows = held(db).scannable_files()?;
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0u64;
    for row in rows {
        if !wants(&row.path) || !seen.insert(row.sha256.clone()) {
            continue;
        }
        if known
            .find(&row.sha256)
            .is_some_and(|r| still_good(r, &info))
        {
            continue;
        }
        let Some(stored) = store.find(&row.sha256) else {
            continue;
        };
        if pass.scanned as usize >= PASS_FILES || bytes >= PASS_BYTES {
            pass.left += 1;
            continue;
        }
        bytes = bytes.saturating_add(row.size);
        pass.scanned += 1;
        let findings = look(scanner, home, &row.path, &row.sha256, row.size, &stored);
        if let Some(f) = findings.iter().find(|f| f.kind == Kind::KnownMalware) {
            pass.found.push(NewlyFound {
                sha256: row.sha256.clone(),
                name: f.name.clone(),
                file: row.path.clone(),
                repos: held(db).repos_holding(&row.sha256)?,
            });
        }
    }
    Ok(pass)
}

/// The database, also after a panic elsewhere left its lock poisoned.
fn held(db: &std::sync::Mutex<Db>) -> std::sync::MutexGuard<'_, Db> {
    db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
