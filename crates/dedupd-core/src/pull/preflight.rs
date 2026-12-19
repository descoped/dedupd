//! The look at a model before any of its weights are downloaded.
//!
//! It judges the names of the files the pull would fetch, and the header
//! of each GGUF and safetensors file among them: from the store when the
//! file is already kept, otherwise by asking the provider for the first
//! bytes only. A model with a [`Level::Forbidden`] finding is refused with
//! [`Forbidden`] before a weights file is fetched; the findings of lesser
//! level are returned for the owner to see.
//!
//! Nothing here executes, unpickles or renders a file, and no weights are
//! read: only a header, which is bounded where it is read.

use super::{Plan, PullRequest};
use crate::audit::gguf::{self, Judged};
use crate::audit::{Finding, Kind, Level, listing, safetensors, worst};
use crate::engine::{Engine, blocking};
use crate::hub::TreeEntry;
use anyhow::{Context, Result};
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// What a first look reads of a file at most, then more as the header needs.
const FIRST_LOOK: u64 = 1 << 20;

/// The model has findings that stop it: it is not downloaded unless the
/// owner overrides, in the app.
#[derive(Debug, thiserror::Error)]
#[error("{} of the files of this model are not ordinary model files", findings.len())]
pub struct Forbidden {
    pub findings: Vec<Finding>,
}

/// Judge the plan's files. `Ok` holds the findings that do not stop the
/// pull; a forbidden one is the error [`Forbidden`], found by downcast.
pub async fn check(engine: &Arc<Engine>, req: &PullRequest, plan: &Plan) -> Result<Vec<Finding>> {
    let mut findings = listing::judge(plan.entries.iter().map(|e| e.path.as_str()));
    for entry in &plan.entries {
        let Some(format) = Format::of(&entry.path) else {
            continue;
        };
        let stored = stored_copy(engine, entry).await?;
        if stored.is_none() && req.offline {
            continue;
        }
        let url = engine
            .fetcher
            .resolve_url(&req.repo, &plan.snap.commit, &entry.path);
        findings.extend(
            header_findings(engine, format, entry, stored, &url)
                .await
                .with_context(|| format!("looking at the start of {}", entry.path))?,
        );
    }
    if worst(&findings) == Some(Level::Forbidden) {
        return Err(Forbidden { findings }.into());
    }
    Ok(findings)
}

#[derive(Clone, Copy)]
enum Format {
    Gguf,
    Safetensors,
}

impl Format {
    fn of(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".gguf") {
            Some(Self::Gguf)
        } else if lower.ends_with(".safetensors") {
            Some(Self::Safetensors)
        } else {
            None
        }
    }
}

/// Where the file is kept on this Mac, if it is.
async fn stored_copy(
    engine: &Arc<Engine>,
    entry: &TreeEntry,
) -> Result<Option<std::path::PathBuf>> {
    let Some(blob) = engine.db().blob_for_entry(entry)? else {
        return Ok(None);
    };
    let sha = blob.sha256;
    // Brought back from the archive disk when that is where it is, as the
    // fetch that follows would; a copy that cannot be had is not judged
    // here and is downloaded again.
    blocking(engine, move |engine| {
        Ok(match engine.store.ensure_stored(&sha) {
            Ok(true) => engine.store.find(&sha),
            _ => None,
        })
    })
    .await
}

/// The first `n` bytes of a file on disk (all of it when it is shorter).
fn read_start(path: &Path, n: u64) -> std::io::Result<Vec<u8>> {
    let mut out = Vec::new();
    std::fs::File::open(path)?.take(n).read_to_end(&mut out)?;
    Ok(out)
}

async fn header_findings(
    engine: &Arc<Engine>,
    format: Format,
    entry: &TreeEntry,
    stored: Option<std::path::PathBuf>,
    url: &str,
) -> Result<Vec<Finding>> {
    let file = entry.path.as_str();
    let size = entry.size;
    let mut asked = FIRST_LOOK.min(size);
    loop {
        let prefix = match &stored {
            Some(path) => {
                let path = path.clone();
                tokio::task::spawn_blocking(move || read_start(&path, asked)).await??
            }
            None => engine.fetcher.prefix(url, asked).await?,
        };
        let judged = match format {
            Format::Gguf => gguf::judge_prefix(&prefix, size, file),
            Format::Safetensors => safetensors::judge_prefix(&prefix, size, file),
        };
        match judged {
            Judged::Findings(findings, _) => return Ok(findings),
            Judged::NeedMore => {
                let next = match format {
                    Format::Gguf => asked.saturating_mul(4).min(gguf::MAX_HEADER),
                    Format::Safetensors => safetensors::needed(&prefix),
                }
                .min(size);
                if next <= asked {
                    return Ok(vec![Finding {
                        level: Level::Caution,
                        kind: Kind::HeaderNotUnderstood,
                        file: file.to_string(),
                        amount: 0,
                    }]);
                }
                asked = next;
            }
        }
    }
}
