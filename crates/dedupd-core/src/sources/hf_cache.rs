//! The Hugging Face cache: `models--org--repo/snapshots/<commit>/<path>` are
//! links to `blobs/<etag>`. The cache records the commit each file belongs to.

use super::{LocalFile, LocalRepo, rel_components};
use crate::store::Fingerprint;
use anyhow::{Context, Result};
use dedupd_api::app::App;
use std::collections::HashSet;
use std::path::Path;
use walkdir::WalkDir;

pub const APP: &str = App::Hf.as_str();

/// The folders in `dir`, by name. A folder that is not there has none; one
/// that cannot be read is an error with its name, not an empty folder.
fn dirs(dir: &Path) -> Result<Vec<(String, std::path::PathBuf)>> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e).with_context(|| format!("reading {}", dir.display())),
    };
    let mut out: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    out.sort();
    Ok(out)
}

/// The branch names the cache knows, as `(repository, name, commit)`.
pub fn refs(hub_dir: &Path) -> Result<Vec<(String, String, String)>> {
    let mut out = Vec::new();
    for (dir_name, repo_dir) in dirs(hub_dir)? {
        let Some(name) = dir_name.strip_prefix("models--") else {
            continue;
        };
        let repo = name.replacen("--", "/", 1);
        for entry in std::fs::read_dir(repo_dir.join("refs"))
            .into_iter()
            .flatten()
            .flatten()
        {
            let commit = std::fs::read_to_string(entry.path()).unwrap_or_default();
            let commit = commit.trim();
            if dedupd_provider::is_commit(commit) {
                out.push((
                    repo.clone(),
                    entry.file_name().to_string_lossy().into_owned(),
                    commit.to_string(),
                ));
            }
        }
    }
    Ok(out)
}

/// List the model files in the cache, one group per repository and commit.
/// A missing cache folder is an empty cache.
pub fn scan(hub_dir: &Path) -> Result<Vec<LocalRepo>> {
    let mut repos = Vec::new();
    for (dir_name, repo_dir) in dirs(hub_dir)? {
        let Some(name) = dir_name.strip_prefix("models--") else {
            continue;
        };
        let name = name.replacen("--", "/", 1);
        // Only a link into this repository's own `blobs` folder is a cache
        // file. People also link files they keep elsewhere into a snapshot;
        // such a file is not the cache's to share or to remove.
        let Ok(blobs) = std::fs::canonicalize(repo_dir.join("blobs")) else {
            continue;
        };
        let mut seen = HashSet::new();
        for (commit, snapshot) in dirs(&repo_dir.join("snapshots"))? {
            let mut files = Vec::new();
            for entry in WalkDir::new(&snapshot).sort_by_file_name() {
                let entry = match entry {
                    Ok(entry) => entry,
                    Err(e) if super::gone(&e) => continue,
                    Err(e) => return Err(e.into()),
                };
                if entry.file_type().is_dir() {
                    continue;
                }
                // Follow the link to the blob; a dangling link or a download
                // still in progress has nothing to adopt.
                let Ok(blob) = std::fs::canonicalize(entry.path()) else {
                    continue;
                };
                if !blob.starts_with(&blobs) || !blob.is_file() || !seen.insert(blob.clone()) {
                    continue;
                }
                let Some(fingerprint) = Fingerprint::if_there(&blob)? else {
                    continue;
                };
                files.push(LocalFile {
                    rel_path: rel_components(entry.path(), &snapshot).join("/"),
                    fingerprint,
                    abs_path: blob,
                });
            }
            if !files.is_empty() {
                repos.push(LocalRepo {
                    app: APP,
                    provider: crate::db::PROVIDER_HF,
                    name: name.clone(),
                    revision: Some(commit),
                    files,
                });
            }
        }
    }
    Ok(repos)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn reads_snapshots_through_their_links() {
        let dir = tempfile::tempdir().unwrap();
        let hub = fs::canonicalize(dir.path()).unwrap();
        let repo = hub.join("models--org--Repo-GGUF");
        let commit = "0123456789abcdef0123456789abcdef01234567";
        fs::create_dir_all(repo.join("blobs")).unwrap();
        fs::create_dir_all(repo.join("snapshots").join(commit).join("sub")).unwrap();
        fs::write(repo.join("blobs/aaa"), b"weights").unwrap();
        fs::write(repo.join("blobs/bbb.incomplete"), b"part").unwrap();
        std::os::unix::fs::symlink(
            "../../../blobs/aaa",
            repo.join("snapshots").join(commit).join("sub/m.gguf"),
        )
        .unwrap();
        std::os::unix::fs::symlink(
            "../../blobs/gone",
            repo.join("snapshots").join(commit).join("dangling"),
        )
        .unwrap();
        // A file kept elsewhere and linked into the snapshot is not the
        // cache's: it is left out, so nothing later treats it as an app file.
        fs::write(hub.join("kept-elsewhere.gguf"), b"someone's own").unwrap();
        std::os::unix::fs::symlink(
            hub.join("kept-elsewhere.gguf"),
            repo.join("snapshots").join(commit).join("linked.gguf"),
        )
        .unwrap();
        fs::create_dir_all(hub.join("datasets--x--y/snapshots/c")).unwrap();

        let repos = scan(&hub).unwrap();
        assert_eq!(repos.len(), 1);
        assert_eq!(repos[0].name, "org/Repo-GGUF");
        assert_eq!(repos[0].revision.as_deref(), Some(commit));
        assert_eq!(repos[0].files.len(), 1);
        assert_eq!(repos[0].files[0].rel_path, "sub/m.gguf");
        assert_eq!(repos[0].files[0].abs_path, repo.join("blobs/aaa"));
        assert!(scan(&hub.join("missing")).unwrap().is_empty());
    }
}
