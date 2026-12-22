//! Looking around on the provider: search, and one repository before
//! anything is downloaded.

use crate::app::App;
use crate::family::Family;
use crate::library::{AppPresence, Fit, ModelMeta, Variant};
use serde::{Deserialize, Serialize};

/// One model of a search answer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchHit {
    pub id: String,
    /// The model it is an edition of.
    #[serde(default)]
    pub family: Family,
    pub meta: ModelMeta,
    /// dedupd keeps this model.
    pub archived: bool,
    /// The apps that have it.
    pub apps: Vec<App>,
    pub downloading: bool,
    /// An estimate from the count of its parameters.
    #[serde(default)]
    pub fit: Fit,
}

/// One page of a search on the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchPage {
    pub models: Vec<SearchHit>,
    /// Hand this back as `cursor` to get the next page.
    pub next: Option<String>,
}

/// The orders a search can be listed in. The app, the client and the daemon
/// share this one list, so none of them can ask for an order the others do
/// not know.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SearchSort {
    #[default]
    Downloads,
    Likes,
    Modified,
    Created,
    Trending,
}

// In the order the app's menu lists them.
crate::all_variants!(SearchSort: Trending, Downloads, Likes, Modified, Created);

impl SearchSort {
    /// The word for this order in a `hub/search` request.
    pub fn word(self) -> &'static str {
        match self {
            Self::Downloads => "downloads",
            Self::Likes => "likes",
            Self::Modified => "modified",
            Self::Created => "created",
            Self::Trending => "trending",
        }
    }

    /// The order a request's word names. `None` for a word that names none.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|sort| sort.word() == word)
    }
}

/// Where a model comes from. Its name says so: `org/name` is on Hugging
/// Face, `modelscope.cn/org/name` on ModelScope.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum ModelSource {
    #[default]
    HuggingFace,
    ModelScope,
}

crate::all_variants!(ModelSource: HuggingFace, ModelScope);

impl ModelSource {
    /// The word for this source in a `hub/search` request.
    pub fn word(self) -> &'static str {
        match self {
            Self::HuggingFace => "huggingface",
            Self::ModelScope => "modelscope",
        }
    }

    /// The source a request's word names. `None` for a word that names none.
    pub fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|source| source.word() == word)
    }

    /// The orders the source can list a search in, as a menu shows them.
    /// `Trending` is the source's own order when none is asked for.
    pub fn sorts(self) -> Vec<SearchSort> {
        SearchSort::ALL
            .into_iter()
            .filter(|sort| self == Self::HuggingFace || *sort != SearchSort::Created)
            .collect()
    }
}

/// [`ModelSource::sorts`] for callers across the FFI.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn search_sorts(source: ModelSource) -> Vec<SearchSort> {
    source.sorts()
}

/// What to search a source for. Empty fields are not asked about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SearchQuery {
    pub source: ModelSource,
    pub text: String,
    /// `gguf`, `mlx`, `safetensors`, or empty for any.
    pub format: String,
    /// The provider's task name, for example `text-generation`.
    pub task: String,
    pub license: String,
    pub author: String,
    pub sort: SearchSort,
    pub cursor: Option<String>,
}

/// A file of a repository on the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HubFile {
    pub path: String,
    pub size: u64,
    pub sha256: Option<String>,
    pub lfs: bool,
    /// On the internal disk.
    pub stored: bool,
}

/// Everything about one repository on the provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct HubModel {
    pub id: String,
    /// The model it is an edition of.
    #[serde(default)]
    pub family: Family,
    pub commit: Option<String>,
    /// The provider could not be asked; this is what dedupd kept.
    pub from_archive: bool,
    pub meta: ModelMeta,
    pub files: Vec<HubFile>,
    pub variants: Vec<Variant>,
    /// Other repositories made from the same base model. Those of the same
    /// `family` are this model in another package.
    pub related: Vec<SearchHit>,
    pub readme: Option<String>,
    /// dedupd keeps this model.
    pub archived: bool,
    pub apps: Vec<AppPresence>,
    pub downloading: bool,
    /// The provider's own description, as it sent it.
    pub info_json: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_order_has_its_own_word() {
        for sort in SearchSort::ALL {
            assert_eq!(SearchSort::from_word(sort.word()), Some(sort));
        }
        assert_eq!(SearchSort::from_word("trendingScore"), None);
        for source in ModelSource::ALL {
            assert_eq!(ModelSource::from_word(source.word()), Some(source));
        }
        assert_eq!(ModelSource::HuggingFace.sorts(), SearchSort::ALL);
        assert!(
            !ModelSource::ModelScope
                .sorts()
                .contains(&SearchSort::Created)
        );
    }
}
