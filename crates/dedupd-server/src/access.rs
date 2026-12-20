//! The caller token of the control API (`dedupd_api::access`).
//!
//! A new token is made every time a `Server` is built, so each start of the
//! daemon has its own. That is on purpose: a client reads the file before
//! each call and sends the token to whatever listens at the daemon's
//! address. If another program took the port while the daemon was down, it
//! would get the last token, which no daemon accepts any longer.

use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use anyhow::{Context, Result};
use dedupd_api::access;
use dedupd_core::paths::Home;

/// What a caller must send to use `/dedupd/v1`.
pub struct CallerToken {
    value: String,
}

impl CallerToken {
    /// Make a new token and write it to the home's token file, readable by
    /// the owner alone, replacing the last one in one step: a reader sees
    /// the old file or the new, never a part. Fails if the system's random
    /// numbers cannot be read or the file cannot be written; the daemon
    /// then does not start, because it would have no way to tell its owner
    /// from anyone else.
    pub fn issue(home: &Home) -> Result<Self> {
        let value = random_hex(access::BYTES)?;
        debug_assert!(access::is_token(&value));
        write_private(&home.control_token_path(), &value)?;
        Ok(Self { value })
    }

    /// Whether `sent` is this token.
    pub fn accepts(&self, sent: Option<&str>) -> bool {
        sent.is_some_and(|sent| access::same(&self.value, sent))
    }

    /// The token, for the tests that call as a client would.
    pub fn value(&self) -> &str {
        &self.value
    }
}

/// `bytes` random bytes from the system, as hexadecimal.
pub(crate) fn random_hex(bytes: usize) -> Result<String> {
    let mut random = vec![0u8; bytes];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut random))
        .context("reading random numbers from /dev/urandom")?;
    Ok(random.iter().map(|b| format!("{b:02x}")).collect())
}

/// `text` as a file at `path`, mode 0600 from the moment it exists, under a
/// name of its own beside it and then renamed over it.
fn write_private(path: &Path, text: &str) -> Result<()> {
    let name = path
        .file_name()
        .context("the token file has no name")?
        .to_string_lossy()
        .into_owned();
    let temporary = path.with_file_name(format!("{name}.{}.tmp", std::process::id()));
    // A file of that name from an earlier process of the same number.
    let _ = std::fs::remove_file(&temporary);
    let written = (|| -> Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temporary)
            .with_context(|| format!("creating {}", temporary.display()))?;
        file.write_all(text.as_bytes())?;
        file.sync_all()?;
        std::fs::rename(&temporary, path).with_context(|| format!("writing {}", path.display()))
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    written
}
