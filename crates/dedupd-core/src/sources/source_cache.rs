//! The cache that the tools of another source read (`CacheLayout`): a
//! model's files as they are, each under its path in the repository.

use super::{LocalFile, LocalRepo, gone, rel_components};
use crate::place::SourceCache;
use crate::store::Fingerprint;
use anyhow::{Context, Result};
use dedupd_api::app::App;
use walkdir::WalkDir;

pub const APP: &str = App::SourceCache.as_str();

/// List the model files in the cache, one group per model and revision.
/// Links are left out, and what the tools keep for themselves.
pub fn scan(cache: &SourceCache) -> Result<Vec<LocalRepo>> {
    let layout = cache.cache.layout;
    let found = layout
        .models(&cache.root)
        .with_context(|| format!("reading {}", cache.root.display()))?;
    let mut repos = Vec::new();
    for model in found {
        let mut files = Vec::new();
        for entry in WalkDir::new(&model.folder).sort_by_file_name() {
            let entry = match entry {
                Ok(entry) => entry,
                Err(e) if gone(&e) => continue,
                Err(e) => return Err(e.into()),
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let rel_path = rel_components(entry.path(), &model.folder).join("/");
            if layout.is_own_file(&rel_path) {
                continue;
            }
            let Some(fingerprint) = Fingerprint::if_there(entry.path())? else {
                continue;
            };
            files.push(LocalFile {
                rel_path,
                abs_path: entry.path().to_path_buf(),
                fingerprint,
            });
        }
        if !files.is_empty() {
            repos.push(LocalRepo {
                app: APP,
                provider: cache.source.host,
                name: cache.source.named(&model.name),
                revision: model.revision,
                files,
            });
        }
    }
    Ok(repos)
}
