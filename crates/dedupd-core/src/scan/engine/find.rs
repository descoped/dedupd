//! Finding the owner's ClamAV: its two programs, where they are, and
//! whether they may be run.
//!
//! dedupd installs nothing. It looks in the usual places for the owner's own
//! installation (Homebrew, MacPorts, Cisco's package) and, first, in the
//! folder `clamav_dir` of `config.toml` names. A program is run only when it
//! is a plain file that the owner or the system owns and that no one else
//! may write to, and the version it states is one dedupd has been written
//! for.

use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

/// Where the programs usually are, after the owner's own folder.
const USUAL: [&str; 8] = [
    "/opt/homebrew/sbin",
    "/opt/homebrew/bin",
    "/usr/local/sbin",
    "/usr/local/bin",
    "/opt/local/sbin",
    "/opt/local/bin",
    "/usr/local/clamav/sbin",
    "/usr/local/clamav/bin",
];
/// The oldest ClamAV dedupd runs: the 1.4 line, which is supported for
/// long. dedupd was tried with 1.5.
pub const OLDEST: (u32, u32) = (1, 4);
/// How the owner gets ClamAV.
pub const INSTALL_HINT: &str = "brew install clamav";

/// The programs found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// The `clamd` program, where it really is.
    pub clamd: PathBuf,
    pub freshclam: PathBuf,
    /// `1.5.5`.
    pub version: String,
}

/// The folders to look in: the owner's first, then the usual places.
pub fn search_list(owner: &[PathBuf]) -> Vec<PathBuf> {
    owner
        .iter()
        .cloned()
        .chain(USUAL.iter().map(PathBuf::from))
        .collect()
}

/// A program that can be run: a plain file (a link is followed to the
/// file), made to run, owned by this user or by root, and not writable by
/// the group or by others.
fn trusted(path: &Path) -> Option<PathBuf> {
    let real = path.canonicalize().ok()?;
    let meta = std::fs::metadata(&real).ok()?;
    // SAFETY: `geteuid` takes no argument and touches no memory.
    let me = unsafe { libc::geteuid() };
    let ok = meta.is_file()
        && meta.mode() & 0o111 != 0
        && meta.mode() & 0o022 == 0
        && (meta.uid() == me || meta.uid() == 0);
    ok.then_some(real)
}

/// The first usable `name` in `dirs`, and whether one was there that was
/// refused as unsafe.
fn locate(name: &str, dirs: &[PathBuf]) -> (Option<PathBuf>, Option<PathBuf>) {
    let mut refused = None;
    for dir in dirs {
        let candidate = dir.join(name);
        if !candidate.exists() {
            continue;
        }
        match trusted(&candidate) {
            Some(real) => return (Some(real), refused),
            None => refused = refused.or(Some(candidate)),
        }
    }
    (None, refused)
}

/// `1.5.5` and `(1, 5)` out of what `clamd --version` prints
/// (`ClamAV 1.5.5/27500/Fri Dec 19 ...`).
pub fn parse_version(output: &str) -> Option<(String, (u32, u32))> {
    let text = output.trim().strip_prefix("ClamAV ")?;
    let version = text.split('/').next()?.trim();
    let mut parts = version.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    Some((version.to_string(), (major, minor)))
}

/// Look for the programs in `dirs`, the first one first. `ask_version` runs
/// `clamd --version` for the program found and gives what it printed (the
/// caller owns how a program is run). The error is a sentence for the owner.
pub fn find(dirs: &[PathBuf], ask_version: impl Fn(&Path) -> Result<String>) -> Result<Found> {
    let (clamd, refused_clamd) = locate("clamd", dirs);
    let (freshclam, refused_fresh) = locate("freshclam", dirs);
    if let Some(path) = refused_clamd
        .or(refused_fresh)
        .filter(|_| clamd.is_none() || freshclam.is_none())
    {
        bail!(
            "{} is not safe to run: it must be a plain file of yours or the system's that no one else can write to",
            path.display()
        );
    }
    let (Some(clamd), Some(freshclam)) = (clamd, freshclam) else {
        bail!(
            "ClamAV is not installed on this Mac ({} installs it), or its programs clamd and freshclam are not in a usual place (clamav_dir in config.toml names the folder)",
            INSTALL_HINT
        );
    };
    let printed = ask_version(&clamd)?;
    let Some((version, line)) = parse_version(&printed) else {
        bail!(
            "{} did not say which version of ClamAV it is",
            clamd.display()
        );
    };
    if line < OLDEST {
        bail!(
            "ClamAV {version} is older than {}.{}, the oldest dedupd runs; upgrade it (brew upgrade clamav)",
            OLDEST.0,
            OLDEST.1
        );
    }
    Ok(Found {
        clamd,
        freshclam,
        version,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_is_read_from_what_clamd_prints() {
        assert_eq!(
            parse_version("ClamAV 1.5.5/27500/Fri Dec 19 06:27:00 2026\n"),
            Some(("1.5.5".to_string(), (1, 5)))
        );
        assert_eq!(
            parse_version("ClamAV 1.4.0"),
            Some(("1.4.0".to_string(), (1, 4)))
        );
        for bad in ["", "clamd 1.5.5", "ClamAV x.y", "ClamAV 1"] {
            assert_eq!(parse_version(bad), None, "{bad}");
        }
    }
}
