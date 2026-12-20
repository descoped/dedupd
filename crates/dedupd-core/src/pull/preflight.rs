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
use crate::audit::{Finding, Kind, Level, listing, safetensors, template, worst};
use crate::engine::{Engine, blocking};
use crate::hub::TreeEntry;
use anyhow::{Context, Result};
use dedupd_api::audit::SafetyCheck;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

/// What a first look reads of a file at most, then more as the header needs.
const FIRST_LOOK: u64 = 1 << 20;

/// The model has findings that stop it: it is not downloaded unless the
/// owner overrides, in the app.
#[derive(Debug, thiserror::Error)]
#[error("{}", crate::audit::words::stopped(.findings))]
pub struct Forbidden {
    pub findings: Vec<Finding>,
    /// What the look that stopped it covered.
    pub check: SafetyCheck,
}

/// What a look came to: the findings that do not stop the pull, and a
/// record of what was looked at and what was asked of others.
pub struct Checked {
    pub findings: Vec<Finding>,
    pub check: SafetyCheck,
}

/// Judge the plan's files. `Ok` holds the findings that do not stop the
/// pull; a forbidden one is the error [`Forbidden`], found by downcast.
pub async fn check(engine: &Arc<Engine>, req: &PullRequest, plan: &Plan) -> Result<Vec<Finding>> {
    Ok(check_with(engine, req, plan, None).await?.findings)
}

/// How long a scan waits for newer signatures when its own are a day old. A start of `clamd` (`scan::START_WAIT`) may come on top.
const SIGNATURES_WAIT: std::time::Duration = std::time::Duration::from_secs(120);

/// [`check`] for a job the owner has agreed to (`consent`): the digest of
/// the forbidden findings that the owner's signature stood for. Those
/// findings do not stop it; any others, new or different, still do, and the
/// owner is asked again for them.
///
/// Hugging Face's own scan result is asked for too (not when offline), and
/// what it lists for these files joins the findings. A failed or missing
/// answer says nothing, and the look is made without it.
pub async fn check_with(
    engine: &Arc<Engine>,
    req: &PullRequest,
    plan: &Plan,
    consent: Option<&str>,
) -> Result<Checked> {
    let mut findings = listing::judge(plan.entries.iter().map(|e| e.path.as_str()));
    let signals = if req.offline {
        crate::hub::security::Signals::not_asked()
    } else {
        let names: Vec<&str> = plan.entries.iter().map(|e| e.path.as_str()).collect();
        engine
            .hub
            .security_signals(&req.repo, &plan.snap.commit, &names)
            .await
            .unwrap_or_else(|_| crate::hub::security::Signals::unavailable())
    };
    let hub = signals.scan;
    findings.extend(signals.findings);
    let mut scan_files = 0u32;
    for entry in &plan.entries {
        let format = Format::of(&entry.path);
        let template = is_template_file(&entry.path);
        let scanned = crate::scan::wants(&entry.path);
        if format.is_none() && !template && !scanned {
            continue;
        }
        let copy = stored_copy(engine, entry).await?;
        if copy.is_none() && (req.offline || (format.is_none() && !template)) {
            // Nothing to look at yet: a scan needs the file in the store.
            continue;
        }
        let url = engine
            .fetcher
            .resolve_url(&req.repo, &plan.snap.commit, &entry.path);
        let (path, size) = (&entry.path, Some(entry.size));
        let stored = copy.as_ref().map(|(p, _)| p.clone());
        if format.is_some() {
            let looked = header_findings(engine, format, path, size, stored, &url).await;
            findings.extend(looked.with_context(|| format!("looking at {path}"))?);
        } else if template {
            let looked = template_findings(engine, path, size, stored, &url).await;
            findings.extend(looked.with_context(|| format!("looking at {path}"))?);
        }
        if scanned && let Some((stored, sha)) = copy {
            if scan_files == 0 {
                // The first file to scan, which is in the look after the
                // download: today's signatures, if they can be had, and only
                // for the engines dedupd runs itself (not when scanning is
                // off or the owner's own clamd is asked).
                if let Some(own) = engine.scanner.own_engines() {
                    own.refresh_before_scan(SIGNATURES_WAIT).await;
                }
            }
            scan_files += 1;
            // The virus scanner, if the owner has one, on what is stored.
            let (file, bytes) = (path.clone(), entry.size);
            findings.extend(
                blocking(engine, move |e| {
                    Ok(crate::scan::look(
                        &*e.scanner,
                        e.store.home(),
                        &file,
                        &sha,
                        bytes,
                        &stored,
                    ))
                })
                .await?,
            );
        }
    }
    let scanner = engine.scanner.info();
    let check = SafetyCheck {
        at: crate::now(),
        files: u32::try_from(plan.entries.len()).unwrap_or(u32::MAX),
        findings: u32::try_from(findings.len()).unwrap_or(u32::MAX),
        scan_files,
        scanner: scanner.state,
        signatures_at: scanner.signatures_at,
        hub,
    };
    if worst(&findings) == Some(Level::Forbidden)
        && !consent.is_some_and(|agreed| agreed == crate::consent::digest(&findings))
    {
        return Err(Forbidden { findings, check }.into());
    }
    Ok(Checked { findings, check })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Gguf,
    Safetensors,
}

impl Format {
    /// What a file's name says it is.
    pub fn of(path: &str) -> Option<Self> {
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".gguf") {
            Some(Self::Gguf)
        } else if lower.ends_with(".safetensors") {
            Some(Self::Safetensors)
        } else {
            None
        }
    }

    /// What the first bytes of a file say it is.
    fn sniff(prefix: &[u8]) -> Option<Self> {
        if prefix.starts_with(b"GGUF") {
            return Some(Self::Gguf);
        }
        let len = u64::from_le_bytes(prefix.get(..8)?.try_into().ok()?);
        (prefix.get(8) == Some(&b'{') && (2..=100_000_000).contains(&len))
            .then_some(Self::Safetensors)
    }
}

/// Judge one file for a front end that is about to hand it out: its name,
/// then its header, from the store when `sha` is kept, otherwise by asking
/// `url` for the first bytes. The format is the name's when `format` is
/// given (a file named `.gguf` that is not one is a finding), and the
/// bytes' otherwise. A file that is neither is not judged further. `size`
/// is the file's, when it is known; the server's answer says it if not.
/// `sniff` asks for a look at the bytes of a file whose name says nothing
/// (a layer of the registry).
pub async fn judge_file(
    engine: &Arc<Engine>,
    file: &str,
    size: Option<u64>,
    sha: Option<&str>,
    url: &str,
    sniff: bool,
) -> Result<Vec<Finding>> {
    let mut findings = listing::judge([file]);
    if let Some(sha) = sha
        && crate::scan::wants(file)
    {
        // What the virus scanner already said, if it found something. A file
        // is not scanned on a request: the scan is made when it is stored
        // and again when the scanner's signatures are newer.
        let (file, sha, bytes) = (file.to_string(), sha.to_string(), size.unwrap_or(0));
        findings.extend(
            blocking(engine, move |e| {
                Ok(crate::scan::recorded(e.store.home(), &file, &sha, bytes))
            })
            .await?,
        );
    }
    let stored = match sha {
        Some(sha) => {
            let sha = sha.to_string();
            blocking(engine, move |engine| Ok(engine.store.find(&sha))).await?
        }
        None => None,
    };
    let format = Format::of(file);
    if format.is_some() || sniff {
        findings.extend(header_findings(engine, format, file, size, stored, url).await?);
    } else if is_template_file(file) {
        findings.extend(template_findings(engine, file, size, stored, url).await?);
    }
    Ok(findings)
}

async fn header_findings(
    engine: &Arc<Engine>,
    format: Option<Format>,
    file: &str,
    mut size: Option<u64>,
    stored: Option<std::path::PathBuf>,
    url: &str,
) -> Result<Vec<Finding>> {
    if size.is_none()
        && let Some(path) = &stored
    {
        let path = path.clone();
        size = tokio::task::spawn_blocking(move || std::fs::metadata(path).ok().map(|m| m.len()))
            .await?;
    }
    let mut asked = FIRST_LOOK.min(size.unwrap_or(FIRST_LOOK));
    loop {
        let (prefix, total) = match &stored {
            Some(path) => {
                let path = path.clone();
                let bytes = tokio::task::spawn_blocking(move || read_start(&path, asked)).await??;
                (bytes, size)
            }
            None => engine.fetcher.prefix_sized(url, asked).await?,
        };
        let size_now = size.or(total).unwrap_or(prefix.len() as u64);
        let Some(format) = format.or_else(|| Format::sniff(&prefix)) else {
            return Ok(Vec::new());
        };
        let judged = match format {
            Format::Gguf => gguf::judge_prefix(&prefix, size_now, file),
            Format::Safetensors => safetensors::judge_prefix(&prefix, size_now, file),
        };
        match judged {
            Judged::Findings(mut findings, layout) => {
                if let Some(text) = layout.and_then(|l| l.template) {
                    findings.extend(template::judge(&text, file));
                }
                return Ok(findings);
            }
            Judged::NeedMore => {
                let next = match format {
                    Format::Gguf => asked.saturating_mul(4).min(gguf::MAX_HEADER),
                    Format::Safetensors => safetensors::needed(&prefix),
                }
                .min(size_now);
                if next <= asked {
                    return Ok(vec![Finding {
                        name: String::new(),
                        level: Level::Caution,
                        kind: Kind::HeaderNotUnderstood,
                        file: file.to_string(),
                        amount: 0,
                    }]);
                }
                size = Some(size_now);
                asked = next;
            }
        }
    }
}

/// Where the file is kept on this Mac, if it is.
async fn stored_copy(
    engine: &Arc<Engine>,
    entry: &TreeEntry,
) -> Result<Option<(std::path::PathBuf, String)>> {
    let entry = entry.clone();
    // The database and the disks are read off the async runtime. A copy
    // is brought back from the archive disk when that is where it is, as
    // the fetch that follows would; a copy that cannot be had is not
    // judged here and is downloaded again.
    blocking(engine, move |engine| {
        let Some(blob) = engine.db().blob_for_entry(&entry)? else {
            return Ok(None);
        };
        Ok(match engine.store.ensure_stored(&blob.sha256) {
            Ok(true) => engine.store.find(&blob.sha256).map(|p| (p, blob.sha256)),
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

/// The files that hold a chat template.
fn is_template_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    matches!(
        name,
        "tokenizer_config.json" | "chat_template.json" | "chat_template.jinja"
    )
}

/// What the chat templates in a file say. A file longer than a template can
/// be is not read.
async fn template_findings(
    engine: &Arc<Engine>,
    file: &str,
    size: Option<u64>,
    stored: Option<std::path::PathBuf>,
    url: &str,
) -> Result<Vec<Finding>> {
    let cap = template::MAX_LEN as u64;
    if size.is_some_and(|n| n > cap) {
        return Ok(Vec::new());
    }
    let bytes = match stored {
        Some(path) => tokio::task::spawn_blocking(move || read_start(&path, cap + 1)).await??,
        None => engine.fetcher.prefix(url, cap + 1).await?,
    };
    if bytes.len() as u64 > cap {
        return Ok(Vec::new());
    }
    let text = String::from_utf8_lossy(&bytes);
    let templates = if file.ends_with(".jinja") {
        vec![text.into_owned()]
    } else {
        template::templates_in_json(&text)
    };
    Ok(templates
        .iter()
        .flat_map(|t| template::judge(t, file))
        .collect())
}

/// Judge the template layer of an Ollama manifest: the text Ollama shows
/// the model with every conversation, which Hugging Face makes from the
/// repository's own template. Read from the store when `sha` is kept,
/// otherwise from `url`. A layer too long to be a template is not read.
pub async fn judge_template_layer(
    engine: &Arc<Engine>,
    label: &str,
    sha: &str,
    url: &str,
) -> Result<Vec<Finding>> {
    let cap = template::MAX_LEN as u64;
    let kept = {
        let sha = sha.to_string();
        blocking(engine, move |engine| Ok(engine.store.find(&sha))).await?
    };
    let bytes = match kept {
        Some(path) => tokio::task::spawn_blocking(move || read_start(&path, cap + 1)).await??,
        None => engine.fetcher.prefix(url, cap + 1).await?,
    };
    if bytes.len() as u64 > cap {
        return Ok(Vec::new());
    }
    Ok(template::judge(&String::from_utf8_lossy(&bytes), label))
}
