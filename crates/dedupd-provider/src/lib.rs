//! What dedupd asks of a site that models are downloaded from.
//!
//! A site is a [`Provider`]: a crate of its own that depends on this one and
//! on nothing else of dedupd but the control API's types. The core and the
//! daemon know this interface only; the `dedupd` program picks the providers
//! that are built in and hands them over.
//!
//! What a provider answers is written here once, whichever site it is from:
//! a revision's files ([`Snapshot`]), a search ([`Page`]), a failure
//! ([`ProviderError`]). Also here is what every provider needs to be a good
//! client: the checks of what comes from outside ([`names`]) and the pacing
//! of requests ([`governor`]).

mod cache;
pub mod description;
mod error;
pub mod governor;
pub mod hub_format;
pub mod names;
mod providers;
mod revision;
mod search;
mod source;

pub use cache::{CacheLayout, CachedModel, ToolCache};
pub use error::{ProviderError, is_temporary};
pub use providers::Providers;
pub use revision::{Described, Expect, RepoFile, Signals, Snapshot, is_commit, ref_name};
pub use search::{Counted, Found, Page};
pub use source::{Source, Sources};

use dedupd_api::hub::SearchQuery;
use std::future::Future;
use std::pin::Pin;

/// What dedupd calls itself when it asks a site for something.
pub const USER_AGENT: &str = concat!("dedupd/", env!("CARGO_PKG_VERSION"));

/// An answer on its way. Dropping it gives up the question.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = Result<T, ProviderError>> + Send + 'a>>;

/// A site that models are downloaded from.
///
/// `name` is always the model's name at the site, `org/name`, without the
/// host the library puts in front. The caller has checked it (`names`); an
/// implementation checks what the site answers, because its file names
/// become file names on this Mac. An error names the model as the library
/// does.
pub trait Provider: Send + Sync {
    /// What the site is called, how its models are named and where its pages
    /// are.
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

    /// Up to 30 models made from the model `base`, the most downloaded
    /// first. None where the site does not say.
    fn related<'a>(&'a self, _base: &'a str) -> Answer<'a, Vec<Found>> {
        Box::pin(async { Ok(Vec::new()) })
    }

    /// Whether `Authorization`, dedupd's own or a client's, may go with a
    /// request for `url`: only when the address is the site's own, never a
    /// download server it points at. A site that takes none says no.
    fn takes_authorization(&self, _url: &str) -> bool {
        false
    }

    /// The `Authorization` value dedupd itself sends to this site.
    fn authorization(&self) -> Option<String> {
        None
    }

    /// The owner's account at the site, where dedupd knows of one.
    fn account(&self) -> Option<&dyn Account> {
        None
    }

    /// The same site as the one the daemon's Hub API and Ollama registry
    /// answer for, where it speaks those protocols itself.
    fn hub(&self) -> Option<&dyn HubApi> {
        None
    }

    /// Whether a refusal with this status says the model is gone, and not
    /// only that this caller may not see it.
    fn says_gone(&self, status: u16) -> bool {
        matches!(status, 404 | 410)
    }
}

/// The owner's account at a site: the token dedupd was given, and the
/// models the account likes.
pub trait Account: Send + Sync {
    /// Whether there is a token.
    fn signed_in(&self) -> bool;

    /// Where the token is read from: the name of a variable or the path of a
    /// file. `None` when there is none.
    fn token_source(&self) -> Option<String>;

    /// Read the token again. Returns whether it changed.
    fn refresh(&self) -> bool;

    /// The account's name. `None` when there is no token, or when it is not
    /// a person's. A site limits how often this may be asked; the caller
    /// keeps the answer.
    fn whoami(&self) -> Answer<'_, Option<String>>;

    /// The models `user` likes, by their names at the site.
    fn likes<'a>(&'a self, user: &'a str) -> Answer<'a, Vec<String>>;
}

/// A site that speaks the Hugging Face Hub's API and has an Ollama registry.
/// The daemon serves both protocols to clients and passes on to this site
/// what it does not answer itself.
pub trait HubApi: Provider {
    /// Where the site is asked, without a slash at the end.
    fn endpoint(&self) -> &str;

    /// `Provider::snapshot`, asked with the client's own `Authorization`
    /// value when it has one, so the site decides what that client may see.
    fn snapshot_as<'a>(
        &'a self,
        name: &'a str,
        revision: &'a str,
        auth: Option<&'a str>,
    ) -> Answer<'a, Snapshot>;
}
