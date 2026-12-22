//! What a search answers.

use dedupd_api::library::ModelMeta;
use std::collections::BTreeMap;

/// One page of a search.
#[derive(Debug, Clone, Default)]
pub struct Page {
    pub models: Vec<Found>,
    /// The cursor of the next page, if there is one.
    pub next: Option<String>,
}

/// One model of a search answer.
#[derive(Debug, Clone, Default)]
pub struct Found {
    /// Its name at the site, `org/name`.
    pub name: String,
    pub meta: ModelMeta,
    pub counted: Counted,
}

/// What a site counted of a model's weights. The files are not listed in a
/// search answer, so this is what the memory needed is estimated from.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Counted {
    /// The parameters of its GGUF weights.
    pub gguf: Option<u64>,
    /// The parameters of its safetensors weights.
    pub safetensors: Option<u64>,
    /// The same by data type (`BF16`, `U32`), where the site says.
    pub by_type: BTreeMap<String, u64>,
    /// The size of all the files of the repository.
    pub files_bytes: Option<u64>,
}
