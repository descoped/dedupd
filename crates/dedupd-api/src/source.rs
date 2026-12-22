//! The sites dedupd downloads models from, as the daemon tells the app and
//! the command about them (`AppList`). Which there are is the daemon's to
//! say: no list of them is written here.

use crate::hub::SearchSort;
use serde::{Deserialize, Serialize};

/// A site models come from: what it is called, how its models are named and
/// where its pages are.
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
    /// The cache its own tools read, when that is not the Hugging Face
    /// cache; its models can be activated in it (`App::SourceCache`).
    #[serde(default)]
    pub cache: Option<ToolCache>,
}

/// The cache on this Mac that the tools of a source read.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ToolCache {
    /// Its name without an article: "Example cache".
    pub title: String,
    pub short_title: String,
    /// The tools that read it, as a list in words.
    pub tools: String,
}

/// A host near a source that dedupd does not download from.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct UnsupportedSite {
    pub host: String,
    pub title: String,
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
        let sent = serde_json::json!({
            "id": "there", "title": "There", "host": "there.example",
            "web_hosts": ["there.example"], "models_under": "", "own_order": "Trending",
            "unsupported": [], "sorts": ["likes", "by-colour", "trending"]});
        let read: ModelSource = serde_json::from_value(sent).unwrap();
        assert_eq!(read.sorts, [SearchSort::Likes, SearchSort::Trending]);
    }
}
