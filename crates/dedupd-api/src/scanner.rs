//! The virus scanner dedupd uses: what is found on this Mac, what dedupd has
//! set up for it, and what is being done to it. dedupd installs nothing: it
//! runs the owner's ClamAV with settings and signatures of its own, kept in
//! a folder of dedupd's home (`<home>/scanners/<engine>`).

use serde::{Deserialize, Serialize};

/// What dedupd is doing to the scanner: fetching its signatures.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EngineWork {
    pub engine: String,
    pub running: bool,
    /// Why it stopped, in a sentence, when it did not finish.
    pub failed: Option<String>,
}

/// One scanner.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScannerEngine {
    /// `clamav`.
    pub id: String,
    /// `ClamAV`.
    pub name: String,
    /// What it is, in a sentence.
    pub about: String,
    /// Its programs are on this Mac and can be used.
    pub found: bool,
    /// The version of the programs found.
    pub version: Option<String>,
    /// The folder they were found in.
    pub location: Option<String>,
    /// Why what was found cannot be used (too old, not safe to run), or that
    /// nothing was found, in a sentence the owner can act on.
    pub problem: Option<String>,
    /// dedupd has fetched signatures for it, so it can be started.
    pub set_up: bool,
    /// About how much the first fetch of signatures downloads, in bytes.
    pub signatures_bytes: u64,
    /// Its process is up now (it starts when a file is to be scanned and
    /// stops when it has been idle for a while).
    pub running: bool,
    /// The date of its signatures, seconds since 1970, when it has some.
    pub signatures_at: Option<i64>,
    /// Memory it uses while it runs, in bytes, as far as dedupd knows.
    pub memory_bytes: u64,
}

/// The answer of `GET scanner`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScannerEngines {
    /// `virus_scanner = "off"` in `config.toml`.
    pub off: bool,
    /// `clamd_socket` in `config.toml` names a `clamd` the owner runs; dedupd
    /// then uses that one and sets nothing up.
    pub own_socket: bool,
    pub engines: Vec<ScannerEngine>,
    /// What is being done, or was done last.
    pub work: Option<EngineWork>,
}

/// The body of `POST scanner/update`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBody {
    pub engine: String,
}
