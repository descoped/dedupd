//! Placement: putting stored files where each app looks for them, as clones.

use crate::clone::{already_there, clone_into_new_place};
use crate::db::{Db, NewPlacement, ORIGIN_ADOPTED, ORIGIN_PLACED, lock};
use crate::hash::hash_file;
use crate::ollama;
use crate::store::{Fingerprint, Store};
use anyhow::{Context, Result, bail};
use dedupd_api::app::App;
use dedupd_api::library::VerifyState;
use dedupd_provider::{Source, Sources, ToolCache, names};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The cache of a source's own tools on this Mac (`App::SourceCache`).
#[derive(Debug, Clone)]
pub struct SourceCache {
    pub source: &'static Source,
    pub cache: &'static ToolCache,
    pub root: PathBuf,
}

impl SourceCache {
    /// Its name in a sentence.
    pub fn title(&self) -> String {
        format!("the {}", self.cache.title)
    }

    /// The model's name at the source, when it is from there.
    pub fn name_of<'a>(&self, repo: &'a str) -> Option<&'a str> {
        let (host, name) = names::split_host(repo);
        (host.unwrap_or_default() == self.source.host).then_some(name)
    }
}

/// Where each app keeps its models.
#[derive(Debug, Clone)]
pub struct AppDirs {
    pub bionic: PathBuf,
    pub ollama: PathBuf,
    pub hf_cache: PathBuf,
    /// For a source whose tools have a cache of their own; none when no
    /// source of this build has one.
    pub source_cache: Option<SourceCache>,
    /// Where the apps themselves are installed; their versions are read
    /// from there.
    pub apps: PathBuf,
}

impl AppDirs {
    /// The folders the apps use by default, honouring the environment
    /// variables each app itself reads, then the config file. Each is taken
    /// as its real path, without symbolic links, because a scan names files
    /// by their real paths and a placement by the folder: one file must have
    /// one name in the database.
    pub fn resolve(config: &crate::config::Config, sources: &Sources) -> Result<Self> {
        let dirs = Self::named(config, sources)?;
        Ok(Self {
            bionic: real_path(&dirs.bionic),
            ollama: real_path(&dirs.ollama),
            hf_cache: real_path(&dirs.hf_cache),
            source_cache: dirs.source_cache.map(|c| SourceCache {
                root: real_path(&c.root),
                ..c
            }),
            apps: dirs.apps,
        })
    }

    fn named(config: &crate::config::Config, sources: &Sources) -> Result<Self> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let env = |k: &str| {
            std::env::var_os(k)
                .filter(|v| !v.is_empty())
                .map(PathBuf::from)
        };
        let source_cache = sources.with_cache();
        let set = config.caches.clone().unwrap_or_default();
        if let Some(id) = set
            .keys()
            .find(|id| source_cache.is_none_or(|(s, _)| s.id != id.as_str()))
        {
            bail!("[caches] in the settings names {id}, which is no source with a cache");
        }
        Ok(Self {
            source_cache: source_cache.map(|(source, cache)| SourceCache {
                source,
                cache,
                root: set
                    .get(source.id)
                    .cloned()
                    .unwrap_or_else(|| cache.layout.root(&env, &home)),
            }),
            bionic: config
                .bionic_models
                .clone()
                .unwrap_or_else(|| home.join(".lmstudio/models")),
            ollama: config
                .ollama_models
                .clone()
                .or_else(|| env("OLLAMA_MODELS"))
                .unwrap_or_else(|| home.join(".ollama/models")),
            hf_cache: config
                .hf_cache
                .clone()
                .or_else(|| env("HF_HUB_CACHE"))
                .or_else(|| env("HF_HOME").map(|h| h.join("hub")))
                .unwrap_or_else(|| home.join(".cache/huggingface/hub")),
            apps: PathBuf::from("/Applications"),
        })
    }

    /// All of them under one folder; for tests and trials.
    pub fn under(root: &Path) -> Self {
        Self {
            bionic: root.join("lmstudio/models"),
            ollama: root.join("ollama/models"),
            hf_cache: root.join("huggingface/hub"),
            source_cache: None,
            apps: root.join("Applications"),
        }
    }

    /// The same with the cache of a source's tools under `root` too.
    pub fn with_cache_under(mut self, root: &Path, sources: &Sources) -> Self {
        self.source_cache = sources.with_cache().map(|(source, cache)| SourceCache {
            source,
            cache,
            root: root.join(source.id),
        });
        self
    }

    /// The folder an app keeps its models in. None for the cache of a
    /// source's tools when no source here has one.
    pub fn models(&self, app: App) -> Option<&Path> {
        match app {
            App::Bionic => Some(&self.bionic),
            App::Ollama => Some(&self.ollama),
            App::Hf => Some(&self.hf_cache),
            App::SourceCache => self.source_cache.as_ref().map(|c| c.root.as_path()),
        }
    }

    /// The apps there are here, in the order of `App::ALL`.
    pub fn there(&self) -> impl Iterator<Item = App> {
        App::ALL
            .into_iter()
            .filter(|app| self.models(*app).is_some())
    }

    /// The word for an app on the command line: the cache of a source's
    /// tools goes by the source's.
    pub fn word(&self, app: App) -> &'static str {
        match &self.source_cache {
            Some(cache) if app == App::SourceCache => cache.source.id,
            _ => app.as_str(),
        }
    }

    /// What an app is called in a sentence.
    pub fn title(&self, app: App) -> String {
        match &self.source_cache {
            Some(cache) if app == App::SourceCache => cache.title(),
            _ => app.title().to_string(),
        }
    }
}

/// `path` without symbolic links. A part that does not exist yet is kept
/// as it is, after the real path of the part that does.
fn real_path(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut existing = path;
    loop {
        if let Ok(real) = fs::canonicalize(existing) {
            return rest.iter().rev().fold(real, |p, name| p.join(name));
        }
        match (existing.parent(), existing.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                existing = parent;
            }
            _ => return path.to_path_buf(),
        }
    }
}

/// One file of a revision, with its content in the store.
#[derive(Debug, Clone)]
pub struct Item {
    pub rel_path: String,
    pub sha256: String,
    pub size: u64,
    /// The name the Hugging Face cache gives the file: the sha256 for an LFS
    /// file, the git blob id otherwise.
    pub etag: String,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Placed {
    /// Files created as clones.
    pub cloned: usize,
    /// Files that were already there with the right content.
    pub present: usize,
    /// Files that exist with other content and were left alone.
    pub conflicts: Vec<String>,
}

/// Where a repository's files are being placed, and the records to keep.
pub struct Dest<'a> {
    pub db: &'a Mutex<Db>,
    pub store: &'a Store,
    pub dirs: &'a AppDirs,
    pub repo_id: i64,
    /// `org/name`.
    pub repo: &'a str,
}

pub(crate) struct Target<'a> {
    pub(crate) app: App,
    pub(crate) rel_path: &'a str,
    pub(crate) sha256: &'a str,
    pub(crate) size: u64,
    pub(crate) commit: Option<&'a str>,
}

/// Put a clone of a stored file at `dst`. An existing file is never
/// overwritten: the same content counts as present, anything else is a
/// conflict for the owner to resolve.
///
/// The database is locked only for its own calls, never while a file is
/// hashed or brought back from the archive disk.
pub(crate) fn place_clone(
    dest: &Dest<'_>,
    t: &Target<'_>,
    dst: &Path,
    out: &mut Placed,
) -> Result<()> {
    let dst_str = dst.to_string_lossy().into_owned();
    let record = |shared: bool, origin: &str| -> Result<()> {
        let fp = Fingerprint::of(dst)?;
        let verify = if t.commit.is_some() {
            VerifyState::Verified
        } else {
            VerifyState::Unchecked
        };
        lock(dest.db).upsert_placement(&NewPlacement {
            app: t.app.as_str(),
            path: &dst_str,
            repo_id: dest.repo_id,
            rel_path: t.rel_path,
            sha256: t.sha256,
            size: fp.size,
            mtime_ns: fp.mtime_ns,
            origin,
            verify_state: verify.as_str(),
            verified_commit: t.commit,
            shared,
            derived: None,
        })
    };

    if let Ok(meta) = fs::symlink_metadata(dst) {
        if !meta.is_file() {
            out.conflicts
                .push(format!("{dst_str} exists and is not a regular file"));
            return Ok(());
        }
        let known = lock(dest.db).placement(&dst_str)?;
        if let Some(known) = known
            && known.sha256 == t.sha256
            && Fingerprint::of(dst)? == known.fingerprint()
        {
            out.present += 1;
            return Ok(());
        }
        if meta.len() == t.size && hash_file(dst, false)?.sha256 == t.sha256 {
            // The app has its own copy of the same bytes. Leave it; the
            // reclaim pass can swap it for a clone.
            record(false, ORIGIN_ADOPTED)?;
            out.present += 1;
        } else {
            out.conflicts
                .push(format!("{dst_str} exists with different content"));
        }
        return Ok(());
    }

    let parent = dst.parent().context("destination has no parent folder")?;
    // The clone is made from the store on the disk of the app's folder;
    // a file it lacks is copied in first, from another store or an archive.
    let store = dest.store.for_folder(parent)?;
    if !store.ensure_local(t.sha256)? {
        bail!("{} is not in the store", t.sha256);
    }
    fs::create_dir_all(parent).with_context(|| format!("creating {}", parent.display()))?;
    let blob = store.blob_path(t.sha256);
    if !crate::clone::same_volume(parent, &blob)? {
        return Err(crate::clone::OtherVolume(parent.to_path_buf()).into());
    }
    let mut cloned = false;
    // Nothing was at `dst` when it was looked at above, but bringing the
    // file back from the archive disk can take minutes: the clone is placed
    // only if still nothing is there.
    let placed = clone_into_new_place(&blob, dst, |tmp| {
        cloned = true;
        // Store files are read-only; an app's own file is not.
        fs::set_permissions(tmp, fs::Permissions::from_mode(0o644))?;
        Ok(())
    });
    match placed {
        Ok(()) => {}
        Err(e) if already_there(&e) => {
            out.conflicts
                .push(format!("{dst_str} appeared while it was being placed"));
            return Ok(());
        }
        Err(e) if cloned => return Err(e),
        Err(e) => return Err(e.context(format!("cloning into {}", parent.display()))),
    }
    record(true, ORIGIN_PLACED)?;
    out.cloned += 1;
    Ok(())
}

/// Bionic and LM Studio: `<models>/<org>/<repo>/<file>`.
pub fn place_bionic(dest: &Dest<'_>, commit: &str, items: &[Item]) -> Result<Placed> {
    let mut out = Placed::default();
    let base = dest.dirs.bionic.join(crate::names::without_host(dest.repo));
    for item in items {
        let t = Target {
            app: App::Bionic,
            rel_path: &item.rel_path,
            sha256: &item.sha256,
            size: item.size,
            commit: Some(commit),
        };
        place_clone(dest, &t, &base.join(&item.rel_path), &mut out)?;
    }
    Ok(out)
}

/// The cache of the model's own source: its files as they are, in the
/// folder the source's tools look for `revision` in.
pub fn place_source_cache(
    dest: &Dest<'_>,
    cache: &SourceCache,
    commit: &str,
    revision: &str,
    items: &[Item],
) -> Result<Placed> {
    let mut out = Placed::default();
    let name = cache
        .name_of(dest.repo)
        .with_context(|| format!("{} is not from {}", dest.repo, cache.source.title))?;
    let base = cache.cache.layout.folder(&cache.root, name, revision);
    for item in items {
        let t = Target {
            app: App::SourceCache,
            rel_path: &item.rel_path,
            sha256: &item.sha256,
            size: item.size,
            commit: Some(commit),
        };
        place_clone(dest, &t, &base.join(&item.rel_path), &mut out)?;
    }
    Ok(out)
}

/// The folder the Hugging Face cache uses for a model repository.
pub fn hf_repo_dir(dirs: &AppDirs, repo: &str) -> PathBuf {
    dirs.hf_cache
        .join(format!("models--{}", repo.replace('/', "--")))
}

/// The Hugging Face cache: `blobs/<etag>`, a `snapshots/<commit>/<path>` link
/// to each blob, and `refs/<branch>` naming the commit.
///
/// The branch file is written last, in one step, and only when every file
/// was placed: a branch never names a commit whose snapshot is not whole.
/// A branch that already names another commit is moved only when the
/// commit is `fresh`, the provider's answer of this moment; a placement
/// from the kept copy leaves it, so it never moves a branch back from a
/// newer commit the owner's own tools fetched.
pub fn place_hf(
    dest: &Dest<'_>,
    commit: &str,
    ref_name: Option<&str>,
    fresh: bool,
    items: &[Item],
) -> Result<Placed> {
    let mut out = Placed::default();
    let base = hf_repo_dir(dest.dirs, dest.repo);
    for item in items {
        let t = Target {
            app: App::Hf,
            rel_path: &item.rel_path,
            sha256: &item.sha256,
            size: item.size,
            commit: Some(commit),
        };
        let conflicts = out.conflicts.len();
        place_clone(dest, &t, &base.join("blobs").join(&item.etag), &mut out)?;
        if out.conflicts.len() > conflicts {
            continue;
        }
        let link = base.join("snapshots").join(commit).join(&item.rel_path);
        if fs::symlink_metadata(&link).is_err() {
            let depth = item.rel_path.matches('/').count();
            let target = format!("{}blobs/{}", "../".repeat(depth + 2), item.etag);
            fs::create_dir_all(link.parent().expect("link has a parent"))?;
            std::os::unix::fs::symlink(&target, &link)
                .with_context(|| format!("linking {}", link.display()))?;
        }
    }
    if let Some(name) = ref_name
        && out.conflicts.is_empty()
    {
        let path = base.join("refs").join(name);
        let names = fs::read_to_string(&path).ok();
        let names = names.as_deref().map(str::trim);
        let write = match names {
            Some(there) if there == commit => false,
            // Another commit: only the provider's answer of now moves it.
            Some(there) if dedupd_provider::is_commit(there) => fresh,
            // Nothing there, or nothing that is a commit.
            _ => true,
        };
        if write {
            fs::create_dir_all(path.parent().expect("ref has a parent"))?;
            crate::clone::clear_leftovers_beside(&path);
            crate::paths::write_in_one_step(&path, commit.as_bytes())?;
        }
    }
    Ok(out)
}

/// Where Ollama keeps the manifest for `hf.co/<repo>:<tag>`; a model from
/// another source has its host in its name already.
pub fn ollama_manifest_path(dirs: &AppDirs, repo: &str, tag: &str) -> PathBuf {
    let manifests = dirs.ollama.join("manifests");
    match crate::names::host(repo) {
        None => manifests.join(ollama::HOST).join(repo),
        Some(_) => manifests.join(repo),
    }
    .join(tag)
}

/// Ollama: each layer as `blobs/sha256-<hex>`, then the manifest that names
/// them. The manifest is written last so Ollama never sees a model whose
/// layers are missing. `manifest` is `manifest_body` parsed; the body is
/// written as it is.
///
/// A manifest that is there with another body is replaced only when it is
/// this model's: it names the same layers, or it is a manifest dedupd
/// keeps for the model (one it wrote before, or one Ollama pulled and
/// dedupd adopted). Any other is the owner's, a model made under the same
/// name, and is left alone as a conflict, as a layer with other content is.
pub fn place_ollama(
    dest: &Dest<'_>,
    tag: &str,
    manifest: &ollama::Manifest,
    manifest_body: &str,
) -> Result<Placed> {
    let mut out = Placed::default();
    for layer in manifest.all() {
        let sha = layer.sha256()?;
        let known = lock(dest.db).blob(sha)?;
        let size = match known {
            Some(b) => b.size,
            None => bail!("layer {} is not in the store", layer.digest),
        };
        let rel = format!("blobs/sha256-{sha}");
        let t = Target {
            app: App::Ollama,
            rel_path: &rel,
            sha256: sha,
            size,
            commit: None,
        };
        place_clone(dest, &t, &dest.dirs.ollama.join(&rel), &mut out)?;
    }
    if !out.conflicts.is_empty() {
        return Ok(out);
    }
    let path = ollama_manifest_path(dest.dirs, dest.repo, tag);
    let there = match fs::read_to_string(&path) {
        Ok(there) => Some(there),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
    };
    if let Some(there) = there.as_deref().filter(|there| *there != manifest_body) {
        let layers = |m: &ollama::Manifest| -> std::collections::BTreeSet<String> {
            m.all().map(|l| l.digest.clone()).collect()
        };
        let same_layers =
            ollama::Manifest::parse(there).is_ok_and(|m| layers(&m) == layers(manifest));
        if !same_layers && !lock(dest.db).keeps_manifest(dest.repo_id, there)? {
            out.conflicts
                .push(format!("{} exists and names another model", path.display()));
            return Ok(out);
        }
    }
    if there.as_deref() != Some(manifest_body) {
        let parent = path.parent().expect("manifest has a parent");
        fs::create_dir_all(parent)?;
        // What a write that was cut off left in Ollama's folder.
        crate::clone::clear_leftovers_beside(&path);
        crate::paths::write_in_one_step(&path, manifest_body.as_bytes())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_folder_is_named_by_its_real_path() {
        let dir = tempfile::tempdir().unwrap();
        let real = fs::canonicalize(dir.path()).unwrap();
        fs::create_dir_all(real.join("disk/hub")).unwrap();
        std::os::unix::fs::symlink(real.join("disk"), real.join("cache")).unwrap();
        assert_eq!(real_path(&real.join("cache/hub")), real.join("disk/hub"));
        // Not there yet: the part that exists is resolved, the rest kept.
        assert_eq!(
            real_path(&real.join("cache/new/hub")),
            real.join("disk/new/hub")
        );
        assert_eq!(real_path(Path::new("relative")), PathBuf::from("relative"));
    }
}
