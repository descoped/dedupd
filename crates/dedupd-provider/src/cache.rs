//! The cache on this Mac that a site's own tools read, for a site whose
//! tools do not use the Hugging Face cache: what it is called, where it is
//! and how a model lies in it. dedupd activates the site's models in it and
//! adopts those that are there.

use std::path::{Path, PathBuf};

/// The cache of a site's tools. A `Source` names it.
#[derive(Debug)]
pub struct ToolCache {
    /// Its name without an article: "Example cache".
    pub title: &'static str,
    /// The same for a narrow place.
    pub short_title: &'static str,
    /// The tools that read it, as a list in words.
    pub tools: &'static str,
    pub layout: &'static dyn CacheLayout,
}

/// Two are the same when they are called the same: `Source` is compared in
/// tests, and a layout is only code.
impl PartialEq for ToolCache {
    fn eq(&self, other: &Self) -> bool {
        self.title == other.title
    }
}

impl Eq for ToolCache {}

/// A model in a cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CachedModel {
    /// `org/name`, checked with `names::is_repo_name`.
    pub name: String,
    /// The revision the folder is for; `None` for the default branch, or
    /// where the layout does not say.
    pub revision: Option<String>,
    /// The folder its files are in, each under its path in the repository.
    pub folder: PathBuf,
}

/// Where files are in a cache that holds a model's files as they are, each
/// under its path in the repository.
pub trait CacheLayout: std::fmt::Debug + Send + Sync {
    /// The cache's folder, by the rules of the site's tools. `env` reads a
    /// variable that is set and not empty.
    fn root(&self, env: &dyn Fn(&str) -> Option<PathBuf>, home: &Path) -> PathBuf;

    /// The folder the tools look for `name` at `revision` in, whether or not
    /// it is there. `main` is the default branch.
    fn folder(&self, root: &Path, name: &str, revision: &str) -> PathBuf;

    /// The models in the cache. A cache that is not there has none.
    fn models(&self, root: &Path) -> std::io::Result<Vec<CachedModel>>;

    /// Whether the file at `path` in a model's folder is the tools' own and
    /// not the model's: a part of a download, a record.
    fn is_own_file(&self, path: &str) -> bool;

    /// Remove the links to folders of `name` that are no longer there.
    fn clear_links(&self, root: &Path, name: &str) -> std::io::Result<()>;
}
