//! What every operation needs: the database, the store, the provider and
//! the app folders. Shared by the command line, the daemon and its queue.

use crate::db::{self, Db};
use crate::fetch::Fetcher;
use crate::governor::Governor;
use crate::hub::HubClient;
use crate::machine::FitLimits;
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
    /// The layers of Ollama manifests with a finding that stops a model,
    /// which the owner has agreed to: the repository and the layer's sha256.
    pub agreed_layers: Mutex<std::collections::HashSet<(String, String)>>,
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

    /// The layers of `repo` that stop it and may be placed all the same,
    /// because the owner agreed; those of an earlier look no longer count.
    pub(crate) fn agree_to_layers(&self, repo: &str, layers: impl Iterator<Item = String>) {
        let mut agreed = self
            .agreed_layers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        agreed.retain(|(of, _)| of != repo);
        agreed.extend(layers.map(|sha| (repo.to_string(), sha)));
    }

    pub(crate) fn has_agreed_to_layer(&self, repo: &str, sha: &str) -> bool {
        self.agreed_layers
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(&(repo.to_string(), sha.to_string()))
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
