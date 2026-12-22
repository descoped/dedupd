//! The sites models come from, behind one interface.
//!
//! What a site is called and how its models are named is data
//! (`dedupd_api::source`); how it is asked is a [`Provider`]. Everything else
//! in dedupd names a model and has `Engine::provider` find who to ask, so a
//! new site is an entry in that list, a module here and its line in
//! [`others`], behind a cargo feature of its own.
//!
//! Hugging Face is always there: its own API (`HubClient`) also serves the
//! front ends, the likes and the look-up of related models. The front ends
//! speak its API and Ollama's, for its models only.

pub mod huggingface;
#[cfg(feature = "modelscope")]
pub mod modelscope;

use crate::hub::security::Signals;
use crate::hub::{HubError, Snapshot, TreeEntry};
use dedupd_api::hub::SearchQuery;
use dedupd_api::source::Source;
use serde_json::Value;
use std::future::Future;
use std::pin::Pin;

/// An answer on its way. Dropping it gives up the question.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = Result<T, HubError>> + Send + 'a>>;

/// One page of a search: each model described as Hugging Face describes one
/// (`hub::model_meta` reads it) under its name in the library, and the
/// cursor of the next page.
pub type Page = (Vec<Value>, Option<String>);

/// What a site says of a model now, for a look before a download.
pub struct Described {
    /// Its description, in the fields Hugging Face uses.
    pub info_json: String,
    pub files: Vec<TreeEntry>,
    pub commit: Option<String>,
}

/// A site that models are downloaded from.
///
/// `name` is always the model's name at the site, `org/name`, without the
/// host the library puts in front. The caller has checked it (`names`); an
/// implementation checks what the site answers, because its file names
/// become file names on this Mac. An error names the model as the library
/// does.
pub trait Provider: Send + Sync {
    /// The entry in the list of sources this is the client of.
    fn source(&self) -> &'static Source;

    /// The commit `main` stands for now, if the site says.
    fn latest<'a>(&'a self, name: &'a str) -> Answer<'a, Option<String>>;

    /// Resolve `revision` (a branch, a tag or a commit) and list its files.
    fn snapshot<'a>(&'a self, name: &'a str, revision: &'a str) -> Answer<'a, Snapshot>;

    /// The model as it is now. Its files are for showing only and need not
    /// be checked as a snapshot's are.
    fn describe<'a>(&'a self, name: &'a str) -> Answer<'a, Described> {
        Box::pin(async move {
            let snap = self.snapshot(name, "main").await?;
            Ok(Described {
                info_json: snap.info_json,
                files: snap.entries,
                commit: Some(snap.commit),
            })
        })
    }

    /// One page of at most `size` models.
    fn search<'a>(&'a self, query: &'a SearchQuery, size: usize) -> Answer<'a, Page>;

    /// Whether `cursor` can be the page after one of `size` models here.
    fn takes_cursor(&self, _cursor: &str, _size: usize) -> bool {
        true
    }

    /// The address of a file at a commit. The path is escaped here.
    fn file_url(&self, name: &str, commit: &str, path: &str) -> String;

    /// The address of the model in the site's Ollama registry.
    fn registry_url(&self, name: &str) -> String;

    /// The site's own scan of `files` at a commit, where it has one.
    fn signals<'a>(
        &'a self,
        _name: &'a str,
        _commit: &'a str,
        _files: &'a [&'a str],
    ) -> Answer<'a, Signals> {
        Box::pin(async { Ok(Signals::not_asked()) })
    }

    /// Whether a refusal with this status says the model is gone, and not
    /// only that this caller may not see it.
    fn says_gone(&self, status: u16) -> bool {
        matches!(status, 404 | 410)
    }
}

/// The clients of every source but Hugging Face. `endpoint` gives the
/// address to use for one, when it is not the site's own.
#[cfg_attr(not(feature = "modelscope"), allow(unused_variables))]
pub fn others(
    endpoint: impl Fn(&Source) -> Option<String>,
) -> Result<Vec<Box<dyn Provider>>, HubError> {
    Ok(vec![
        #[cfg(feature = "modelscope")]
        Box::new(modelscope::ModelScope::new(
            endpoint(&dedupd_api::source::MODELSCOPE)
                .unwrap_or_else(|| modelscope::DEFAULT_ENDPOINT.to_string()),
        )?),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_source_has_its_client() {
        let hub = crate::hub::HubClient::new("https://example.net", None).unwrap();
        let mut found = vec![Provider::source(&hub)];
        found.extend(others(|_| None).unwrap().iter().map(|p| p.source()));
        assert_eq!(found, dedupd_api::source::ALL);
    }
}
