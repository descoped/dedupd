//! A virus scanner, as one more source of findings.
//!
//! The scanner is an engine dedupd carries for itself (`engine`): the owner
//! installs it from the app or the command line into a folder of dedupd's
//! home, and dedupd runs it as a sidecar of the daemon and keeps its
//! signatures new. Nothing is installed on the Mac outside that folder, and
//! a scanner installed by other means is neither looked for nor used (a
//! `clamd` the owner names in `config.toml` is the one exception: it is
//! asked, never started or updated). The files that can hold code are sent
//! to it after they are stored and before the model is put into any app; a
//! file it knows as malware is a forbidden finding, like any other. The
//! scanner's signatures change after a download, so each result is kept
//! with the date of the signatures that made it, and a daemon pass scans
//! again what an older set of signatures called clean. With no scanner,
//! nothing is said about scanning: no result is ever "clean" without a
//! scanner and a date.
//!
//! Only files that can hold code are sent: the names `audit::listing` calls
//! code, pickle weights, archives and programs. GGUF and safetensors
//! weights are data, and a scanner has no signatures for them.

pub mod clamav;
pub mod engine;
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

/// Files larger than this are not sent to a scanner: ClamAV looks at no more
/// than 2 GiB of a file, whatever its settings say.
pub const MAX_FILE: u64 = 2000 << 20;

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
    /// Beyond a limit of the scanner (its size, the files packed in it, the
    /// time), so it was not looked at, or not all of it.
    #[error("the file goes past a limit of the scanner")]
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
    /// Bring the scanner up if it can be and is not, waiting at most `wait`,
    /// and say how it stands. For a scanner that is always up, `info`.
    /// Blocking.
    fn prepare(&self, _wait: std::time::Duration) -> ScannerInfo {
        self.info()
    }
    /// What it says about the file at `path`.
    fn scan(&self, path: &Path) -> Result<Verdict, ScanError>;
    /// The engines of dedupd's own, when this scanner runs them: only then
    /// does dedupd fetch signatures for it. A scanner that is off, or the
    /// owner's own `clamd` (`clamd_socket`), has none: nothing is set up.
    fn own_engines(&self) -> Option<Arc<engine::Engines>> {
        None
    }
}

/// How long a scan waits for an engine that has to start.
pub const START_WAIT: std::time::Duration = std::time::Duration::from_secs(180);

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
pub fn from_config(
    config: &crate::config::Config,
    engines: &Arc<engine::Engines>,
) -> Arc<dyn Scanner> {
    if config.scanner_enabled() {
        Arc::new(clamav::ClamAv::new(
            config.clamd_socket(),
            Some(engines.clone()),
        ))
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
/// signatures are, and how long a file too large for the scanner is not
/// offered again.
const UNDATED_FOR: i64 = 7 * 24 * 3600;
/// How long after a failed scan the file is left alone.
const FAILED_FOR: i64 = 15 * 60;

/// Whether `record` still answers for what `scanner` knows now. A result
/// made with newer signatures than the scanner has (it was replaced) is good.
fn still_good(record: &Record, info: &ScannerInfo) -> bool {
    let age = now() - record.scanned_at;
    // A "clean" of a scanner whose limits did not speak up is not one.
    if record.limits != records::LIMITS && !matches!(record.outcome, Outcome::Found(_)) {
        return false;
    }
    match record.outcome {
        // A matter of size and of the scanner's settings, not of signatures.
        Outcome::Skipped => age < UNDATED_FOR && record.scanner == info.name,
        Outcome::Failed => age < FAILED_FOR && record.scanner == info.name,
        Outcome::Clean | Outcome::Found(_) => {
            record.scanner == info.name
                && match info.signatures_at {
                    Some(at) => record.signatures_at >= at,
                    None => age < UNDATED_FOR,
                }
        }
    }
}

fn finding(file: &str, outcome: &Outcome, size: u64) -> Option<Finding> {
    match outcome {
        Outcome::Clean => None,
        Outcome::Failed => Some(not_scanned(file)),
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

/// The scanner is there and gave no answer about `file`.
fn not_scanned(file: &str) -> Finding {
    Finding {
        level: Level::Caution,
        kind: Kind::ScanFailed,
        file: file.to_string(),
        amount: 0,
        name: String::new(),
    }
}

/// What came of a look at one file.
#[derive(Debug, Default)]
pub struct Look {
    pub findings: Vec<Finding>,
    /// The scanner has looked at the whole file, now or before.
    pub scanned: bool,
}

impl Look {
    fn of(file: &str, outcome: &Outcome, size: u64) -> Self {
        Self {
            findings: finding(file, outcome, size).into_iter().collect(),
            scanned: matches!(outcome, Outcome::Clean | Outcome::Found(_)),
        }
    }
}

/// What the scanner says about the stored file `sha` (named `file` in the
/// repository), scanning it now when no result is good. Blocking.
///
/// A file once found is held against whether or not the scanner answers
/// now. It is let go only when the scanner, with newer signatures, calls it
/// clean (a signature that was withdrawn); with no scanner it stays held.
///
/// An empty answer is not "clean": it is also what no scanner gives. A
/// scanner that is there and does not answer is a caution, and `scanned`
/// says whether the file was looked at.
pub fn look(
    scanner: &dyn Scanner,
    home: &Home,
    file: &str,
    sha: &str,
    size: u64,
    stored: &Path,
) -> Look {
    let records = Records::load(home);
    let earlier = records.find(sha);
    let held = earlier.filter(|r| matches!(r.outcome, Outcome::Found(_)));
    let held_look = || held.map(|r| Look::of(file, &r.outcome, size));
    let unanswered = || {
        held_look().unwrap_or_else(|| Look {
            findings: vec![not_scanned(file)],
            scanned: false,
        })
    };
    let info = scanner.info();
    if !usable(info.state) {
        return held_look().unwrap_or_default();
    }
    if let Some(record) = earlier
        && still_good(record, &info)
    {
        return Look::of(file, &record.outcome, size);
    }
    // An engine that is not running is started now that a file needs it.
    let info = scanner.prepare(START_WAIT);
    if !matches!(info.state, ScannerState::Ready | ScannerState::Stale) {
        return unanswered();
    }
    let outcome = if size > MAX_FILE {
        Outcome::Skipped
    } else {
        match scanner.scan(stored) {
            Ok(Verdict::Clean) => Outcome::Clean,
            Ok(Verdict::Found(name)) => Outcome::Found(name),
            Err(ScanError::TooLarge) => Outcome::Skipped,
            Err(ScanError::Failed(why)) => {
                eprintln!("dedupd: scanning {file} failed, trying again later: {why}");
                // What was known stays; a file with no result gets a
                // back-off, so one that keeps failing does not use every
                // pass.
                if held.is_none() {
                    keep(home, sha, &info, Outcome::Failed, file);
                }
                return unanswered();
            }
        }
    };
    // Only a whole look that finds nothing lets a file go that was found.
    if outcome == Outcome::Skipped
        && let Some(look) = held_look()
    {
        return look;
    }
    let look = Look::of(file, &outcome, size);
    keep(home, sha, &info, outcome, file);
    look
}

fn keep(home: &Home, sha: &str, info: &ScannerInfo, outcome: Outcome, file: &str) {
    let record = Record {
        sha256: sha.to_string(),
        scanner: info.name.clone(),
        signatures_at: info.signatures_at.unwrap_or(0),
        scanned_at: now(),
        limits: records::LIMITS,
        outcome,
    };
    if let Err(e) = Records::record(home, record) {
        eprintln!("dedupd: keeping the result of scanning {file}: {e:#}");
    }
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
    if !usable(info.state) {
        return Ok(pass);
    }
    let home = store.home();
    let known = Records::load(home);
    let rows = held(db).scannable_files()?;
    let live: std::collections::HashSet<&str> = rows.iter().map(|r| r.sha256.as_str()).collect();
    let mut seen = std::collections::HashSet::new();
    let mut bytes = 0u64;
    for row in &rows {
        if !wants(&row.path) || !seen.insert(row.sha256.clone()) {
            continue;
        }
        let earlier = known.find(&row.sha256);
        if earlier.is_some_and(|r| still_good(r, &info)) {
            continue;
        }
        let Some(stored) = store.find(&row.sha256) else {
            continue;
        };
        if pass.scanned as usize >= PASS_FILES || bytes >= PASS_BYTES {
            pass.left += 1;
            continue;
        }
        // A file too large for the scanner costs no reading.
        if row.size <= MAX_FILE {
            bytes = bytes.saturating_add(row.size);
        }
        pass.scanned += 1;
        let findings = look(scanner, home, &row.path, &row.sha256, row.size, &stored).findings;
        let was_found = earlier.is_some_and(|r| matches!(r.outcome, Outcome::Found(_)));
        if !was_found && let Some(f) = findings.iter().find(|f| f.kind == Kind::KnownMalware) {
            // The models are named for the history; a failed lookup does
            // not lose the find, which is already kept.
            let repos = held(db).repos_holding(&row.sha256).unwrap_or_else(|e| {
                eprintln!("dedupd: naming the models that hold {}: {e:#}", row.path);
                Vec::new()
            });
            pass.found.push(NewlyFound {
                sha256: row.sha256.clone(),
                name: f.name.clone(),
                file: row.path.clone(),
                repos,
            });
        }
    }
    // What is no longer stored (removed by `gc` or a delete) is forgotten,
    // except a find, which is the only memory that the file was bad.
    if let Err(e) = Records::retain(home, |r| {
        matches!(r.outcome, Outcome::Found(_)) || live.contains(r.sha256.as_str())
    }) {
        eprintln!("dedupd: tidying the scan results: {e:#}");
    }
    Ok(pass)
}

/// Whether a scanner in this state is one files can be sent to (an idle
/// engine starts when the first one is).
fn usable(state: ScannerState) -> bool {
    matches!(
        state,
        ScannerState::Ready | ScannerState::Stale | ScannerState::Idle
    )
}

/// The database, also after a panic elsewhere left its lock poisoned.
fn held(db: &std::sync::Mutex<Db>) -> std::sync::MutexGuard<'_, Db> {
    db.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}
