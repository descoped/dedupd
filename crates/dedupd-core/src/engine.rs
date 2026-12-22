//! What every operation needs: the database, the store, the provider and
//! the app folders. Shared by the command line, the daemon and its queue.

use crate::db::{self, Db};
use crate::fetch::Fetcher;
use crate::governor::Governor;
use crate::hub::{HubClient, HubError, Snapshot};
use crate::machine::FitLimits;
use crate::modelscope::ModelScope;
use crate::place::AppDirs;
use crate::store::Store;
use anyhow::Result;
use dedupd_api::app::Machine;
use std::sync::{Arc, Mutex};

/// Everything an operation needs.
pub struct Engine {
    pub db: Mutex<Db>,
    pub store: Store,
    pub hub: HubClient,
    pub modelscope: ModelScope,
    pub fetcher: Fetcher,
    pub dirs: AppDirs,
    /// The Macs models can be run on, this one first, as they were read.
    pub machines: Vec<Machine>,
    /// What the owner counts as fitting; `machines()` applies it.
    pub fit_limits: Mutex<FitLimits>,
    /// Paces every request to the provider; shared by `hub` and `fetcher`.
    pub governor: Arc<Governor>,
    /// The virus scanner the owner has, or none.
    pub scanner: Arc<dyn crate::scan::Scanner>,
    /// The scanning engines dedupd carries (installed from the app or the
    /// command line).
    pub engines: Arc<crate::scan::engine::Engines>,
}

impl Engine {
    /// The Macs models are judged against, by the owner's limits.
    pub fn machines(&self) -> Vec<Machine> {
        let limits = *self
            .fit_limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.machines
            .iter()
            .cloned()
            .map(|m| limits.on(m))
            .collect()
    }

    /// Judge by other limits from now on.
    pub fn set_fit_limits(&self, limits: FitLimits) {
        *self
            .fit_limits
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = limits;
    }

    /// What the source of `repo` says of a revision of it. This and the
    /// addresses below are the only places that know which source that is.
    pub async fn snapshot(&self, repo: &str, revision: &str) -> Result<Snapshot, HubError> {
        match crate::names::at_modelscope(repo) {
            Some(name) => self.modelscope.snapshot(name, revision).await,
            None => self.hub.snapshot(repo, revision).await,
        }
    }

    /// The address of a file of `repo` at a commit, at its source.
    pub fn file_url(&self, repo: &str, commit: &str, path: &str) -> String {
        match crate::names::at_modelscope(repo) {
            Some(name) => self.modelscope.file_url(name, commit, path),
            None => self.fetcher.resolve_url(repo, commit, path),
        }
    }

    /// The address of `repo` in its source's Ollama registry.
    pub fn registry_url(&self, repo: &str) -> String {
        match crate::names::at_modelscope(repo) {
            Some(name) => format!("{}/v2/{name}", self.modelscope.endpoint()),
            None => format!("{}/v2/{repo}", self.fetcher.endpoint()),
        }
    }

    /// The database, locked until the guard is dropped. Not held across
    /// an `.await`, and not while a disk that may be slow is read.
    pub fn db(&self) -> std::sync::MutexGuard<'_, Db> {
        db::lock(&self.db)
    }
}

/// Run blocking store work (a file may be copied back from the archive disk)
/// off the async runtime.
pub(crate) async fn blocking<T: Send + 'static>(
    engine: &Arc<Engine>,
    work: impl FnOnce(&Engine) -> Result<T> + Send + 'static,
) -> Result<T> {
    let engine = engine.clone();
    tokio::task::spawn_blocking(move || work(&engine)).await?
}
