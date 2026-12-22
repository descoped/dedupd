//! The model a command is about, by the name the owner typed.

use crate::Opened;
use anyhow::{Result, bail};
use dedupd_core::names::parse_model;

/// A model of the library.
pub struct Named {
    /// Its name in the library.
    pub repo: String,
    /// What was typed behind the name: a quantization or a revision, with
    /// the sign in front (`:Q4_K_M`, `@v1.0`).
    pub part: Option<String>,
}

/// The library's model called `typed`: a name as the library shows it, with
/// or without a quantization, or the address of its page. One it does not
/// have is an error, so a typing mistake never looks like nothing to do.
pub fn in_library(o: &Opened, typed: &str) -> Result<Named> {
    let typed = typed.trim();
    let db = o.engine.db();
    // First as it stands: an app can hold a model whose name no source has.
    if db.known_repo(typed).is_ok() {
        return Ok(Named {
            repo: typed.to_string(),
            part: None,
        });
    }
    let (repo, part) = match parse_model(&o.engine.sources(), typed) {
        Ok((repo, Some(quant), _)) => (repo, Some(format!(":{quant}"))),
        Ok((repo, None, revision)) if revision != "main" => (repo, Some(format!("@{revision}"))),
        Ok((repo, None, _)) => (repo, None),
        // `registry.ollama.ai/library/name:tag` is from no source of dedupd's.
        Err(e) => match typed.rsplit_once(':') {
            Some((repo, tag)) if db.known_repo(repo).is_ok() => {
                (repo.to_string(), Some(format!(":{tag}")))
            }
            _ => return Err(e),
        },
    };
    if let Err(e) = db.known_repo(&repo) {
        let known = db.spelled(&repo)?;
        if known != repo {
            return Err(e);
        }
        bail!("{repo} is not in the library; `dedupd list` shows the models that are");
    }
    Ok(Named { repo, part })
}

/// The same for a command that works on every file of the model, which
/// refuses a part of one.
pub fn whole(o: &Opened, typed: &str, command: &str) -> Result<String> {
    let named = in_library(o, typed)?;
    if let Some(part) = named.part {
        bail!(
            "`{command}` works on the whole model, not on {part} alone; use `dedupd {command} {}`",
            named.repo
        );
    }
    Ok(named.repo)
}
