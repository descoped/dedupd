//! The client as dedupd's interface knows it: the source, the owner's
//! account, and the site behind the daemon's Hub API.

use crate::{HuggingFace, next_link, token};
use dedupd_api::hub::{SearchQuery, SearchSort};
use dedupd_api::url::{decode_query, encode_component, encode_path};
use dedupd_provider::hub_format::model_meta;
use dedupd_provider::{
    Account, Answer, Counted, Described, Found, HubApi, Page, Provider, ProviderError, RepoFile,
    Signals, Snapshot, Source, names,
};
use reqwest::header;
use serde_json::Value;

pub const SOURCE: Source = Source {
    id: "huggingface",
    title: "Hugging Face",
    host: "",
    endpoint: "https://huggingface.co",
    web_hosts: &["huggingface.co", "www.huggingface.co", "hf.co", "www.hf.co"],
    models_under: "",
    sorts: &SearchSort::ALL,
    own_order: "Trending",
    unsupported: &[],
    // Its tools' cache is the Hugging Face cache (`App::Hf`).
    cache: None,
};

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

/// One model of a search answer. One without a name dedupd can use is left
/// out.
fn found(info: &Value) -> Option<Found> {
    let name = info["id"].as_str().filter(|n| names::is_model_name(n))?;
    let total = |part: &str| info[part]["total"].as_u64();
    let by_type = info["safetensors"]["parameters"].as_object();
    Some(Found {
        name: name.to_string(),
        meta: model_meta(info),
        counted: Counted {
            gguf: total("gguf"),
            safetensors: total("safetensors"),
            by_type: by_type
                .into_iter()
                .flatten()
                .filter_map(|(kind, count)| Some((kind.clone(), count.as_u64()?)))
                .collect(),
            files_bytes: None,
        },
    })
}

/// The files the model info lists, as the rest of dedupd knows files.
/// These entries are not checked as a listing is (`HuggingFace::listing`):
/// they only say what Discover shows and which formats a model has, and must
/// never be given to a placer or become a path.
fn siblings(info: &Value) -> Vec<RepoFile> {
    let list = info.get("siblings").and_then(|s| s.as_array());
    list.into_iter()
        .flatten()
        .filter_map(|file| {
            Some(RepoFile {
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

impl Provider for HuggingFace {
    fn source(&self) -> &'static Source {
        &SOURCE
    }

    fn latest<'a>(&'a self, name: &'a str) -> Answer<'a, Option<String>> {
        Box::pin(async move {
            let path = format!("/api/models/{}/revision/main", encode_path(name));
            let info: Value = self.api(&path, name).await?.json().await?;
            Ok(info["sha"].as_str().map(str::to_string))
        })
    }

    fn snapshot<'a>(&'a self, name: &'a str, revision: &'a str) -> Answer<'a, Snapshot> {
        Box::pin(self.listing(name, revision, None))
    }

    fn describe<'a>(&'a self, name: &'a str) -> Answer<'a, Described> {
        Box::pin(async move {
            let path = format!("/api/models/{}?blobs=true", encode_path(name));
            let info_json = self.api(&path, name).await?.text().await?;
            // An answer that is not JSON is the Hub failing, not a model
            // with no commit and no files.
            let info: Value = serde_json::from_str(&info_json)
                .map_err(|e| ProviderError::Malformed(format!("the info of {name}: {e}")))?;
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
            let models: Vec<Value> = resp.json().await?;
            Ok(Page {
                models: models.iter().filter_map(found).collect(),
                next,
            })
        })
    }

    fn file_url(&self, name: &str, commit: &str, path: &str) -> String {
        format!(
            "{}/{name}/resolve/{commit}/{}",
            self.endpoint,
            encode_path(path)
        )
    }

    fn registry_url(&self, name: &str) -> String {
        format!("{}/v2/{name}", self.endpoint)
    }

    fn signals<'a>(
        &'a self,
        name: &'a str,
        commit: &'a str,
        files: &'a [&'a str],
    ) -> Answer<'a, Signals> {
        Box::pin(self.security_signals(name, commit, files))
    }

    fn related<'a>(&'a self, base: &'a str) -> Answer<'a, Vec<Found>> {
        Box::pin(async move {
            let mut query = format!(
                "filter={}&sort=downloads&direction=-1&limit=30",
                encode_component(&format!("base_model:{base}"))
            );
            for field in EXPAND {
                query.push_str(&format!("&expand[]={field}"));
            }
            let path = format!("/api/models?{query}");
            let answer = self.api(&path, "related models").await?;
            let models: Vec<Value> = answer.json().await?;
            Ok(models.iter().filter_map(found).collect())
        })
    }

    fn takes_authorization(&self, url: &str) -> bool {
        token::goes_to(&self.endpoint, url)
    }

    fn authorization(&self) -> Option<String> {
        self.token.get().map(|t| format!("Bearer {t}"))
    }

    fn account(&self) -> Option<&dyn Account> {
        Some(self)
    }

    fn hub(&self) -> Option<&dyn HubApi> {
        Some(self)
    }

    /// 401 is what the Hub answers for a missing model when no token is
    /// sent, so it says gone only then: with a token, 401 is the token's own
    /// trouble (expired, taken back). 403 is a model whose terms were not
    /// accepted.
    fn says_gone(&self, status: u16) -> bool {
        matches!(status, 404 | 410) || (status == 401 && !self.has_token())
    }
}

impl Account for HuggingFace {
    fn signed_in(&self) -> bool {
        self.has_token()
    }

    fn token_source(&self) -> Option<String> {
        token::source()
    }

    fn refresh(&self) -> bool {
        self.token.refresh()
    }

    fn whoami(&self) -> Answer<'_, Option<String>> {
        Box::pin(self.user())
    }

    fn likes<'a>(&'a self, user: &'a str) -> Answer<'a, Vec<String>> {
        Box::pin(self.liked_models(user))
    }
}

impl HubApi for HuggingFace {
    fn endpoint(&self) -> &str {
        &self.endpoint
    }

    fn snapshot_as<'a>(
        &'a self,
        name: &'a str,
        revision: &'a str,
        auth: Option<&'a str>,
    ) -> Answer<'a, Snapshot> {
        Box::pin(self.listing(name, revision, auth))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_not_a_model_that_is_gone() {
        let hub = |token: Option<&str>| {
            HuggingFace::new("https://example.net", token.map(str::to_string)).unwrap()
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
