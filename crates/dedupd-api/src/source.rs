//! The sites dedupd downloads models from, as data: what each is called,
//! how its models are named and where its pages are. The daemon and the
//! command read this one list, and the daemon gives it to the app with the
//! apps (`AppList`), so none of them names a site itself.
//!
//! A site with a cargo feature of its own can be left out of a build
//! (`--no-default-features`): its entry here, its client in the core and its
//! addresses are then not in the program at all.

use crate::hub::SearchSort;
use serde::{Deserialize, Serialize};

/// A site models come from.
#[derive(Debug, PartialEq, Eq)]
pub struct Source {
    /// The word for it in a request and in `config.toml`.
    pub id: &'static str,
    /// The word for it in the database (`repos.provider`).
    pub provider: &'static str,
    pub title: &'static str,
    /// What stands in front of `org/name` in the name of a model from here.
    /// Empty for Hugging Face, whose models are named by `org/name` alone.
    pub host: &'static str,
    /// The hosts whose addresses are pages of this site, the first one the
    /// site's own.
    pub web_hosts: &'static [&'static str],
    /// The part of a model's address before `org/name`; empty for none.
    pub models_under: &'static str,
    /// The orders it can list a search in, as a menu shows them.
    pub sorts: &'static [SearchSort],
    /// What its own order (`SearchSort::Trending`) is called.
    pub own_order: &'static str,
    /// Hosts that are near this site and are not supported, with their names.
    pub unsupported: &'static [(&'static str, &'static str)],
}

pub const HUGGING_FACE: Source = Source {
    id: "huggingface",
    provider: "hf",
    title: "Hugging Face",
    host: "",
    web_hosts: &["huggingface.co", "www.huggingface.co", "hf.co", "www.hf.co"],
    models_under: "",
    sorts: &SearchSort::ALL,
    own_order: "Trending",
    unsupported: &[],
};

#[cfg(feature = "modelscope")]
pub const MODELSCOPE: Source = Source {
    id: "modelscope",
    provider: "modelscope",
    title: "ModelScope",
    host: "modelscope.cn",
    web_hosts: &["modelscope.cn", "www.modelscope.cn"],
    models_under: "models",
    // It has no order by age.
    sorts: &[
        SearchSort::Trending,
        SearchSort::Downloads,
        SearchSort::Likes,
        SearchSort::Modified,
    ],
    own_order: "Default order",
    unsupported: &[
        ("modelscope.ai", "ModelScope's international site"),
        ("www.modelscope.ai", "ModelScope's international site"),
    ],
};

/// Every site this build downloads from, Hugging Face first.
pub const ALL: &[&Source] = &[
    &HUGGING_FACE,
    #[cfg(feature = "modelscope")]
    &MODELSCOPE,
];

impl Source {
    /// `org/name` of a model from here, given its name in the library.
    /// `None` when that is not a name of a model from this site.
    pub fn name_in<'a>(&self, repo: &'a str) -> Option<&'a str> {
        match self.host {
            "" => Some(repo),
            host => repo.strip_prefix(host)?.strip_prefix('/'),
        }
    }

    /// The name in the library of this site's model `org/name`.
    pub fn named(&self, name: &str) -> String {
        match self.host {
            "" => name.to_string(),
            host => format!("{host}/{name}"),
        }
    }
}

/// The site a model comes from, by its name in the library, and its name
/// there. A name with no known host in front is Hugging Face's.
pub fn of(repo: &str) -> (&'static Source, &str) {
    ALL.iter()
        .filter(|s| !s.host.is_empty())
        .find_map(|s| Some((*s, s.name_in(repo)?)))
        .unwrap_or((&HUGGING_FACE, repo))
}

/// The site a request's word names; an empty word is Hugging Face. `None`
/// for a word that names none in this build.
pub fn from_id(id: &str) -> Option<&'static Source> {
    match id {
        "" => Some(&HUGGING_FACE),
        id => ALL.iter().copied().find(|s| s.id == id),
    }
}

/// [`Source`] as the control API gives it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ModelSource {
    /// The word for it in a search (`SearchQuery.source`).
    pub id: String,
    pub title: String,
    /// What stands in front of `org/name` in the name of a model from here;
    /// empty for Hugging Face.
    pub host: String,
    /// The hosts whose addresses are pages of this site, its own first.
    pub web_hosts: Vec<String>,
    /// The part of a model's address before `org/name`; empty for none.
    pub models_under: String,
    /// The orders it can list a search in, as a menu shows them.
    #[serde(deserialize_with = "known_sorts")]
    pub sorts: Vec<SearchSort>,
    /// What its own order (`SearchSort.trending`) is called.
    pub own_order: String,
    pub unsupported: Vec<UnsupportedSite>,
}

/// A host near a source that dedupd does not download from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct UnsupportedSite {
    pub host: String,
    pub title: String,
}

/// Every site this build downloads from, Hugging Face first.
pub fn model_sources() -> Vec<ModelSource> {
    ALL.iter()
        .map(|s| ModelSource {
            id: s.id.into(),
            title: s.title.into(),
            host: s.host.into(),
            web_hosts: s.web_hosts.iter().copied().map(String::from).collect(),
            models_under: s.models_under.into(),
            sorts: s.sorts.to_vec(),
            own_order: s.own_order.into(),
            unsupported: s
                .unsupported
                .iter()
                .map(|(host, title)| UnsupportedSite {
                    host: host.to_string(),
                    title: title.to_string(),
                })
                .collect(),
        })
        .collect()
}

/// The orders this build knows of those a daemon lists. One that a newer
/// daemon has more is left out of the menu, and the answer it stands in, which
/// also carries the apps, is still read.
fn known_sorts<'de, D: serde::Deserializer<'de>>(from: D) -> Result<Vec<SearchSort>, D::Error> {
    let words = Vec::<String>::deserialize(from)?;
    Ok(words
        .iter()
        .filter_map(|w| SearchSort::from_word(w))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_order_of_a_newer_daemon_is_left_out() {
        for sort in SearchSort::ALL {
            assert_eq!(serde_json::to_value(sort).unwrap(), sort.word());
        }
        let mut sent = serde_json::to_value(&model_sources()[0]).unwrap();
        sent["sorts"] = serde_json::json!(["likes", "by-colour", "trending"]);
        let read: ModelSource = serde_json::from_value(sent).unwrap();
        assert_eq!(read.sorts, [SearchSort::Likes, SearchSort::Trending]);
    }

    #[test]
    fn every_source_is_found_by_its_word_and_by_its_names() {
        assert_eq!(ALL[0], &HUGGING_FACE);
        assert_eq!(from_id(""), Some(&HUGGING_FACE));
        assert_eq!(from_id("elsewhere"), None);
        for source in ALL {
            assert_eq!(from_id(source.id), Some(*source));
            assert_eq!(of(&source.named("org/name")), (*source, "org/name"));
            // The app starts a search in this order, at any source.
            assert!(source.sorts.contains(&SearchSort::Trending));
            let twice = |f: fn(&Source) -> &str| ALL.iter().filter(|s| f(s) == f(source)).count();
            assert_eq!(twice(|s| s.id), 1);
            assert_eq!(twice(|s| s.provider), 1);
            assert_eq!(twice(|s| s.host), 1);
        }
        // Another host in front is no source's name.
        assert_eq!(of("example.net/org/name").1, "example.net/org/name");
        assert_eq!(model_sources().len(), ALL.len());
    }

    #[cfg(not(feature = "modelscope"))]
    #[test]
    fn a_build_without_the_others_knows_hugging_face_only() {
        assert_eq!(ALL, [&HUGGING_FACE]);
    }
}
