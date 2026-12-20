//! The scanning engines dedupd carries for itself: what each is, whether it
//! is installed, and what is being done to one. An engine lives in a folder
//! of dedupd's home (`<home>/scanners/<engine>`); nothing is installed on
//! the Mac outside it.

use serde::{Deserialize, Serialize};

/// What is being done to an engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum WorkKind {
    Install,
    /// Fetching newer signatures.
    Update,
    Remove,
}

/// How far an install or an update is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Stage {
    /// The engine's package is coming in; `done` and `total` are bytes.
    Downloading,
    /// The package is compared with what dedupd expects and its maker's
    /// signature is checked.
    Checking,
    Unpacking,
    /// The files are put in place and the engine is tried once.
    Preparing,
    /// Its signatures are being fetched.
    Signatures,
}

/// An install, an update or a removal that runs, or the last one that ran.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EngineWork {
    pub engine: String,
    pub kind: WorkKind,
    pub stage: Stage,
    /// Bytes received while downloading, else 0.
    pub done: u64,
    /// Bytes to receive, when known, else 0.
    pub total: u64,
    pub running: bool,
    /// Why it stopped, in a sentence, when it did not finish.
    pub failed: Option<String>,
}

/// One engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScannerEngine {
    /// `clamav`.
    pub id: String,
    /// `ClamAV`.
    pub name: String,
    /// The version dedupd carries for this Mac.
    pub version: String,
    /// What it is, in a sentence.
    pub about: String,
    /// Whether dedupd has a build of it for this Mac.
    pub available: bool,
    /// The size of what an install downloads, in bytes.
    pub download_bytes: u64,
    pub installed: bool,
    /// The version that is installed.
    pub installed_version: Option<String>,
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
    pub engines: Vec<ScannerEngine>,
    /// What is being done, or was done last.
    pub work: Option<EngineWork>,
}

/// The body of `POST scanner/install`, `scanner/update` and `scanner/remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineBody {
    pub engine: String,
}
