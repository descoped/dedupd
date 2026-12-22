use crate::{Account, HubApi, Provider, Source, Sources, names};
use std::sync::Arc;

/// The sites models can be downloaded from: every provider the program was
/// built with. The core, the daemon and the downloads share one list.
#[derive(Clone, Default)]
pub struct Providers(Vec<Arc<dyn Provider>>);

impl Providers {
    pub fn push(&mut self, provider: impl Provider + 'static) {
        self.0.push(Arc::new(provider));
    }

    pub fn iter(&self) -> impl Iterator<Item = &dyn Provider> {
        self.0.iter().map(|p| p.as_ref())
    }

    /// Who to ask about the model `repo`, and its name there. `None` for a
    /// name of no source there is.
    pub fn of<'a>(&self, repo: &'a str) -> Option<(&dyn Provider, &'a str)> {
        let (host, name) = names::split_host(repo);
        self.iter()
            .find(|p| p.source().host == host.unwrap_or_default())
            .filter(|_| names::is_model_name(name))
            .map(|p| (p, name))
    }

    /// The provider a request's word names (`Source::id`); an empty word is
    /// the first one.
    pub fn at(&self, id: &str) -> Option<&dyn Provider> {
        self.iter().find(|p| id.is_empty() || p.source().id == id)
    }

    /// The one that `Authorization` may be sent to with a request for `url`.
    pub fn trusting(&self, url: &str) -> Option<&dyn Provider> {
        self.iter().find(|p| p.takes_authorization(url))
    }

    /// The one that speaks the Hub's API.
    pub fn hub(&self) -> Option<&dyn HubApi> {
        self.iter().find_map(|p| p.hub())
    }

    /// The owner's account.
    pub fn account(&self) -> Option<&dyn Account> {
        self.iter().find_map(|p| p.account())
    }

    pub fn sources(&self) -> Sources {
        let sources = self.iter().map(|p| p.source());
        sources
            .collect::<Vec<&'static Source>>()
            .into_iter()
            .collect()
    }
}
