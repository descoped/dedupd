//! What every operation needs: the database, the store, the provider and
//! the app folders. Shared by the command line, the daemon and its queue.

use crate::db::{self, Db};
use crate::fetch::Fetcher;
use crate::hub::HubClient;
use crate::machine::FitLimits;
use crate::place::AppDirs;
use crate::profile::Installed;
use crate::store::Store;
use anyhow::Result;
use dedupd_api::app::Machine;
use dedupd_provider::governor::Governor;
use dedupd_provider::{Provider, ProviderError, Snapshot, Sources};
use std::sync::{Arc, Mutex};

/// Everything an operation needs.
pub struct Engine {
    pub db: Mutex<Db>,
    pub store: Store,
    pub hub: HubClient,
    /// The providers of the other sources that are built in; the program
    /// picks them.
    pub others: Vec<Box<dyn Provider>>,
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

    /// Who to ask about `repo`, and the model's name there. Fails for a name
    /// of no source this build has.
    pub fn provider<'a>(&self, repo: &'a str) -> Result<(&dyn Provider, &'a str), ProviderError> {
        let (host, name) = crate::names::split_host(repo);
        self.providers()
            .find(|p| p.source().host == host.unwrap_or_default())
            .filter(|_| crate::names::is_model_name(name))
            .map(|p| (p, name))
            .ok_or_else(|| {
                ProviderError::Malformed(format!(
                    "{repo} is not from a source this dedupd downloads from"
                ))
            })
    }

    /// Every provider there is, Hugging Face first.
    fn providers(&self) -> impl Iterator<Item = &dyn Provider> {
        let others = self.others.iter().map(|p| p.as_ref() as &dyn Provider);
        std::iter::once(&self.hub as &dyn Provider).chain(others)
    }

    /// The provider a request's word names (`Source::id`); an empty word is
    /// the first one.
    pub fn at(&self, id: &str) -> Option<&dyn Provider> {
        self.providers()
            .find(|p| id.is_empty() || p.source().id == id)
    }

    /// The sites models can be downloaded from.
    pub fn sources(&self) -> Sources {
        self.providers().map(|p| p.source()).collect()
    }

    /// The apps that are installed, on the Macs models are judged against
    /// and for models from these sources.
    pub fn installed(&self) -> Installed {
        Installed::detect(&self.dirs)
            .on(&self.machines())
            .for_sources(self.sources())
    }

    /// What the source of `repo` says of a revision of it.
    pub async fn snapshot(&self, repo: &str, revision: &str) -> Result<Snapshot, ProviderError> {
        let (provider, name) = self.provider(repo)?;
        provider.snapshot(name, revision).await
    }

    /// The address of a file of `repo` at a commit, at its source.
    pub fn file_url(&self, repo: &str, commit: &str, path: &str) -> Result<String, ProviderError> {
        let (provider, name) = self.provider(repo)?;
        Ok(provider.file_url(name, commit, path))
    }

    /// The address of `repo` in its source's Ollama registry.
    pub fn registry_url(&self, repo: &str) -> Result<String, ProviderError> {
        let (provider, name) = self.provider(repo)?;
        Ok(provider.registry_url(name))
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
