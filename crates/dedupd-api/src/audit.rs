//! What the audit of a model's files found: typed, so the app words it and
//! never reads a reason out of a sentence.
//!
//! A finding is a fact about a file (a [`Kind`]) and how seriously it is
//! taken (a [`Level`]). The levels are the signs the app shows: a
//! [`Level::Forbidden`] model is not downloaded unless the owner overrides
//! it in the app with the system's authentication; a [`Level::Caution`] one
//! is shown with its reason and asks a plain confirmation.

use serde::{Deserialize, Serialize};

/// How seriously a finding is taken. Ordered: `Caution` is less than
/// `Forbidden`, so the worst finding of a model is its maximum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Level {
    /// Suspicious, or not checkable. Shown with the reason.
    Caution,
    /// A fact that no ordinary model has. Not downloaded by default.
    Forbidden,
}

/// What was found. Each case says what the app tells the owner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Kind {
    /// A GGUF file has bytes after its last tensor, more than the padding
    /// the format allows: room for something that is not the model. The
    /// number of bytes is the finding's `amount`.
    BytesAfterTensors,
    /// A GGUF or safetensors file has bytes between two tensors, more than
    /// the padding the format allows: room for something that is not the
    /// model. The number of bytes is the finding's `amount`.
    BytesBetweenTensors,
    /// A file named as a GGUF does not start as one.
    NotTheFormatItIsNamedAs,
    /// A GGUF names a tensor type this version of dedupd does not know, so
    /// where its data ends could not be checked.
    UnknownTensorType,
    /// A GGUF is shorter than its tensors need: cut off or damaged.
    EndsInsideTheTensors,
    /// A GGUF's header could not be read to the end: a count or a length
    /// that no real file has, or a version this dedupd does not know.
    HeaderNotUnderstood,
    /// A program, library or installer is among the files of a model:
    /// nothing a model needs.
    ExecutableFile,
    /// A script or Python code: a loader may run it (`trust_remote_code`,
    /// a conversion script).
    CodeFile,
    /// Weights in the pickle family, which load by running code.
    PickleWeights,
    /// An archive among the files of a model; it holds files nobody has
    /// listed.
    ArchiveFile,
    /// A chat template that names a command to run (a shell, PowerShell, a
    /// downloader). The template is text the model is shown with every
    /// conversation; a command in it is an instruction to run it.
    TemplateCommand,
    /// A chat template that reaches into the template engine's objects
    /// (`__class__`, `os.`, `eval`), as an attack on the engine does.
    TemplateCodeAccess,
    /// A chat template that gives the model an order that is not about the
    /// conversation ("system directive", "ignore previous").
    TemplateInstruction,
    /// A chat template that holds a web address.
    TemplateUrl,
    /// A chat template that holds a long run of encoded data.
    TemplateEncoded,
    /// A chat template that could not be read (too long, or in a file that
    /// is not valid), so it was not checked.
    TemplateNotRead,
    /// The virus scanner on this Mac found a file it knows as malware; the
    /// finding's `name` is the signature's.
    KnownMalware,
    /// A file that can hold code was not scanned, or not all of it, though
    /// a scanner is there, because it goes past a limit of the scanner (its
    /// size, or what is packed in it). The finding's `amount` is the file's
    /// size.
    ScanSkipped,
    /// A scanner is there and gave no answer about the file: it did not
    /// start, or the scan failed. It is tried again later.
    ScanFailed,
    /// Hugging Face's own scanners list the file as holding a virus. The
    /// finding's `name` is empty: the Hub's answer is not parsed further.
    HubMalware,
    /// Hugging Face's own scanners list the file as unsafe or dangerous
    /// (for instance, a pickle that imports something harmful).
    HubUnsafe,
    /// Hugging Face lists the file among its files with issues, without
    /// calling it unsafe.
    HubFlagged,
}

/// One finding about one file of a model.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Finding {
    pub level: Level,
    pub kind: Kind,
    /// The file, as the repository names it.
    pub file: String,
    /// The number the kind speaks of (bytes after the tensors, the type's
    /// number), 0 when it has none.
    pub amount: u64,
    /// The name a scanner gave what it found (`Win.Test.EICAR_HDB-1`); empty
    /// for the findings that have none.
    #[serde(default)]
    pub name: String,
}

/// What Hugging Face's own scan says of the files of a download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum HubScan {
    /// Not asked (offline), the answer could not be had or carries no scan
    /// status. Nothing is said.
    #[default]
    NotAsked,
    /// The Hub has not finished scanning this revision.
    NotScanned,
    /// The Hub was asked and its answer could not be had or read (a failed
    /// request, or an entry whose file could not be told). Said, so that a
    /// missing signal is not mistaken for a good one.
    Unavailable,
    /// The Hub finished and lists no issue with these files. This is the
    /// Hub's statement, not dedupd's.
    Clean,
    /// The Hub lists issues with files of this download; they are findings.
    Flagged,
}

/// One look at a download's files, before or after the weights were
/// fetched: what was looked at and what was asked of others.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SafetyCheck {
    /// Seconds since 1970.
    pub at: i64,
    /// The files of the download whose names and headers were judged.
    pub files: u32,
    /// How many findings the look came to, of any level.
    pub findings: u32,
    /// Files the virus scanner has looked at in full (stored code, scripts,
    /// pickle, archives, programs). Never GGUF or safetensors weights.
    pub scan_files: u32,
    /// Such files it was asked about and did not scan, or not in full.
    #[serde(default)]
    pub scan_missed: u32,
    /// The virus scanner as it was then.
    pub scanner: ScannerState,
    /// The date of its signatures when it said.
    pub signatures_at: Option<i64>,
    /// What Hugging Face's own scan said.
    pub hub: HubScan,
}

/// Whether a virus scanner is there to ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ScannerState {
    /// Switched off in `config.toml`.
    Off,
    /// No engine is installed (or one named in `config.toml` does not
    /// answer). Nothing is said about scanning.
    #[default]
    Absent,
    /// dedupd's own engine is installed and not running now: it starts when
    /// a file is to be scanned, and stops after a while without work.
    Idle,
    /// It answers and its signatures are recent.
    Ready,
    /// It answers, and its signatures are more than a week old.
    Stale,
}

/// The virus scanner, as the status shows it: the engine dedupd carries
/// when the owner has installed it (`scanner` in the control API), else one
/// named in `config.toml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScannerInfo {
    /// Its name (`ClamAV`); empty when it is off.
    pub name: String,
    pub state: ScannerState,
    /// The date of its signatures, seconds since 1970, when it says.
    pub signatures_at: Option<i64>,
}

/// The worst level among findings, if there are any.
pub fn worst(findings: &[Finding]) -> Option<Level> {
    findings.iter().map(|f| f.level).max()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(level: Level) -> Finding {
        Finding {
            name: String::new(),
            level,
            kind: Kind::BytesAfterTensors,
            file: "m.gguf".into(),
            amount: 1,
        }
    }

    #[test]
    fn forbidden_outranks_caution() {
        assert!(Level::Forbidden > Level::Caution);
        assert_eq!(worst(&[]), None);
        assert_eq!(worst(&[finding(Level::Caution)]), Some(Level::Caution));
        let both = [finding(Level::Caution), finding(Level::Forbidden)];
        assert_eq!(worst(&both), Some(Level::Forbidden));
    }

    #[test]
    fn words_on_the_wire_are_snake_case() {
        let json = serde_json::to_string(&Kind::BytesAfterTensors).unwrap();
        assert_eq!(json, "\"bytes_after_tensors\"");
        assert_eq!(
            serde_json::to_string(&Level::Forbidden).unwrap(),
            "\"forbidden\""
        );
    }
}
