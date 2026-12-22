//! Hugging Face as a source of models: the parts of its API that find and
//! describe a model, over the client the rest of dedupd shares.

use super::{Answer, Described, Page, Provider};
use crate::hub::security::Signals;
use crate::hub::{HubClient, HubError, Snapshot, TreeEntry, next_link};
use dedupd_api::hub::{SearchQuery, SearchSort};
use dedupd_api::source::{HUGGING_FACE, Source};
use dedupd_api::url::{decode_query, encode_component, encode_path};
use reqwest::header;
use serde_json::Value;

/// What a search result carries about each model.
const EXPAND: [&str; 11] = [
    "author",
    "createdAt",
    "downloads",
    "gated",
    "gguf",
    "lastModified",
    "library_name",
    "likes",
    "pipeline_tag",
    "safetensors",
    "tags",
];

/// The Hub's words for what is asked.
fn search_query(asked: &SearchQuery, size: usize) -> String {
    let mut query = Vec::new();
    let mut add = |name: &str, value: &str| {
        if !value.is_empty() {
            query.push(format!("{name}={}", encode_component(value)));
        }
    };
    add("search", asked.text.trim());
    add("author", asked.author.trim());
    add("pipeline_tag", asked.task.trim());
    add("filter", &asked.format);
    if !asked.license.is_empty() {
        add("filter", &format!("license:{}", asked.license));
    }
    let sort = match asked.sort {
        SearchSort::Downloads => "downloads",
        SearchSort::Likes => "likes",
        SearchSort::Modified => "lastModified",
        SearchSort::Created => "createdAt",
        SearchSort::Trending => "trendingScore",
    };
    add("sort", sort);
    add("direction", "-1");
    add("limit", &size.clamp(1, 100).to_string());
    add("cursor", asked.cursor.as_deref().unwrap_or_default());
    query.extend(EXPAND.iter().map(|field| format!("expand[]={field}")));
    query.join("&")
}

/// Up to 30 repositories made from the model `base`, the most downloaded
/// first, each described as a search describes it.
pub async fn made_from(hub: &HubClient, base: &str) -> Result<Vec<Value>, HubError> {
    let mut query = format!(
        "filter={}&sort=downloads&direction=-1&limit=30",
        encode_component(&format!("base_model:{base}"))
    );
    for field in EXPAND {
        query.push_str(&format!("&expand[]={field}"));
    }
    let path = format!("/api/models?{query}");
    let found = hub.api(&path, "related models").await?;
    Ok(found.json().await?)
}

/// The files the model info lists, as the rest of dedupd knows files.
/// These entries are not checked as a listing is (`HubClient::snapshot_as`):
/// they only say what Discover shows and which formats a model has, and must
/// never be given to a placer or become a path.
fn siblings(info: &Value) -> Vec<TreeEntry> {
    let list = info.get("siblings").and_then(|s| s.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|file| {
            Some(TreeEntry {
                path: file.get("rfilename")?.as_str()?.to_string(),
                size: file.get("size").and_then(|v| v.as_u64()).unwrap_or(0),
                git_oid: file
                    .get("blobId")
                    .and_then(|v| v.as_str())
                    .unwrap_or_default()
                    .to_string(),
                lfs_sha256: file
                    .get("lfs")
                    .and_then(|l| l.get("sha256"))
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
            })
        })
        .collect()
}

impl Provider for HubClient {
    fn source(&self) -> &'static Source {
        &HUGGING_FACE
    }

    fn latest<'a>(&'a self, name: &'a str) -> Answer<'a, Option<String>> {
        Box::pin(async move {
            let path = format!("/api/models/{}/revision/main", encode_path(name));
            let info: Value = self.api(&path, name).await?.json().await?;
            Ok(info["sha"].as_str().map(str::to_string))
        })
    }

    fn snapshot<'a>(&'a self, name: &'a str, revision: &'a str) -> Answer<'a, Snapshot> {
        Box::pin(self.snapshot_as(name, revision, None))
    }

    fn describe<'a>(&'a self, name: &'a str) -> Answer<'a, Described> {
        Box::pin(async move {
            let path = format!("/api/models/{}?blobs=true", encode_path(name));
            let info_json = self.api(&path, name).await?.text().await?;
            // An answer that is not JSON is the Hub failing, not a model
            // with no commit and no files.
            let info: Value = serde_json::from_str(&info_json)
                .map_err(|e| HubError::Malformed(format!("the info of {name}: {e}")))?;
            Ok(Described {
                files: siblings(&info),
                commit: info["sha"].as_str().map(str::to_string),
                info_json,
            })
        })
    }

    fn search<'a>(&'a self, query: &'a SearchQuery, size: usize) -> Answer<'a, Page> {
        Box::pin(async move {
            let path = format!("/api/models?{}", search_query(query, size));
            let resp = self.api(&path, "the search").await?;
            // The next page is named by a cursor; hand that on, not the
            // Hub's own address.
            let next = resp
                .headers()
                .get(header::LINK)
                .and_then(|v| v.to_str().ok())
                .and_then(next_link)
                .and_then(|url| {
                    let query = url.split_once('?')?.1.to_string();
                    let cursor = query.split('&').find_map(|p| p.strip_prefix("cursor="))?;
                    Some(decode_query(cursor))
                });
            Ok((resp.json().await?, next))
        })
    }

    fn file_url(&self, name: &str, commit: &str, path: &str) -> String {
        crate::fetch::resolve_url(self.endpoint(), name, commit, path)
    }

    fn registry_url(&self, name: &str) -> String {
        format!("{}/v2/{name}", self.endpoint())
    }

    fn signals<'a>(
        &'a self,
        name: &'a str,
        commit: &'a str,
        files: &'a [&'a str],
    ) -> Answer<'a, Signals> {
        Box::pin(self.security_signals(name, commit, files))
    }

    /// 401 is what the Hub answers for a missing model when no token is
    /// sent, so it says gone only then: with a token, 401 is the token's own
    /// trouble (expired, taken back). 403 is a model whose terms were not
    /// accepted.
    fn says_gone(&self, status: u16) -> bool {
        matches!(status, 404 | 410) || (status == 401 && !self.has_token())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_not_a_model_that_is_gone() {
        let hub = |token: Option<&str>| {
            HubClient::new("https://example.net", token.map(str::to_string)).unwrap()
        };
        let (with, without) = (hub(Some("t")), hub(None));
        // Not there, with or without a token.
        assert!(with.says_gone(404) && without.says_gone(404) && with.says_gone(410));
        // What the Hub answers for a missing model when no token is sent.
        assert!(without.says_gone(401));
        // A token that expired, and terms that were not accepted.
        assert!(!with.says_gone(401) && !with.says_gone(403) && !without.says_gone(403));
    }
}
