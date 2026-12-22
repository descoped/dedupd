//! ModelScope (modelscope.cn) as a source of models: what a repository's
//! revision contains, in the terms the rest of dedupd uses for Hugging Face
//! (`hub::Snapshot`), and where its files are.
//!
//! A model from here is named `modelscope.cn/org/repo`, everywhere: in the
//! library, on the command line and in Ollama, which uses the same name.
//! ModelScope lists the sha256 of every file, so a file both sources have is
//! stored once. It has no `main`: its default branch is `master`, and `main`
//! stands for that here, unless a repository has a branch of that name.
//! Only open models: no account and no token is used.

use super::{Answer, Page, Provider};
use crate::governor::{self, Class, Governor};
use crate::hub::{HubError, Snapshot, TreeEntry, is_commit};
use dedupd_api::hub::{SearchQuery, SearchSort};
use dedupd_api::source::{MODELSCOPE, Source};
use dedupd_api::url::{encode_component, encode_path};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

pub const DEFAULT_ENDPOINT: &str = "https://modelscope.cn";

pub struct ModelScope {
    http: reqwest::Client,
    endpoint: String,
    governor: Arc<Governor>,
}

#[derive(Deserialize)]
struct File {
    #[serde(rename = "Path")]
    path: String,
    #[serde(rename = "Type")]
    kind: String,
    #[serde(rename = "Size", default)]
    size: u64,
    #[serde(rename = "Sha256", default)]
    sha256: String,
}

fn malformed(what: &str, e: impl std::fmt::Display) -> HubError {
    HubError::Malformed(format!("ModelScope's {what}: {e}"))
}

impl ModelScope {
    pub fn new(endpoint: impl Into<String>) -> Result<Self, HubError> {
        let http = reqwest::Client::builder()
            .user_agent(crate::USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            // Its own: a pause ModelScope asks for does not hold Hugging Face.
            governor: Governor::new(governor::DEFAULT_CONNECTIONS, 0),
        })
    }

    async fn get(&self, path_and_query: &str, repo: &str) -> Result<Value, HubError> {
        let url = format!("{}{path_and_query}", self.endpoint);
        let _permit = self.governor.permit(Class::Api).await;
        let resp = self.http.get(&url).send().await?;
        match resp.status().as_u16() {
            200 => resp.json().await.map_err(|e| malformed("answer", e)),
            429 | 503 => {
                let pause = governor::retry_after(resp.headers())
                    .unwrap_or(std::time::Duration::from_secs(30));
                let held = self.governor.congested(Some(pause));
                Err(HubError::Busy {
                    seconds: held.as_secs().max(1),
                })
            }
            status @ (401 | 403 | 404 | 410) => Err(HubError::NotAvailable {
                repo: MODELSCOPE.named(repo),
                status,
            }),
            status => Err(HubError::Status { status, url }),
        }
    }

    /// The commit `revision` (a branch, a tag or a commit) stands for now.
    async fn commit(&self, name: &str, revision: &str) -> Result<String, HubError> {
        if !crate::names::is_repo_name(name) || !crate::names::is_revision(revision) {
            return Err(HubError::Malformed(format!(
                "{name}@{revision} is not a model and a revision"
            )));
        }
        if is_commit(revision) {
            return Ok(revision.to_string());
        }
        let answer = self
            .get(&format!("/api/v1/models/{name}/revisions"), name)
            .await?;
        let map = &answer["Data"]["RevisionMap"];
        let find = |wanted: &str| {
            ["Branches", "Tags"]
                .iter()
                .filter_map(|kind| map[kind].as_array())
                .flatten()
                .find(|r| r["Revision"].as_str() == Some(wanted))
                .and_then(|r| r["Sha"].as_str())
        };
        let found = find(revision).or_else(|| (revision == "main").then(|| find("master"))?);
        match found {
            Some(sha) if is_commit(sha) => Ok(sha.to_string()),
            Some(sha) => Err(malformed("commit", format!("{sha:?}"))),
            None => Err(HubError::NotAvailable {
                repo: MODELSCOPE.named(&format!("{name}@{revision}")),
                status: 404,
            }),
        }
    }

    /// Search for models: one page, each described as the Hub describes a
    /// search result, and the cursor of the next page. A model whose name is
    /// not one dedupd can use is left out.
    async fn find(&self, query: &SearchQuery, page_size: usize) -> Result<Page, HubError> {
        let size = page_size.clamp(1, MAX_PAGE);
        let cursor = query.cursor.as_deref().unwrap_or_default();
        let page = page_of(cursor, size).ok_or_else(|| malformed("page", format!("{cursor:?}")))?;
        let mut path = format!("/openapi/v1/models?page_size={size}&page_number={page}");
        let sort = match query.sort {
            SearchSort::Downloads => "downloads",
            SearchSort::Likes => "likes",
            SearchSort::Modified => "last_modified",
            // It has no order by age; the menu does not offer it.
            SearchSort::Trending | SearchSort::Created => "default",
        };
        let task = query.task.trim();
        let task = TASKS
            .iter()
            .find(|(hub, _)| *hub == task)
            .map_or(task, |t| t.1);
        for (name, value) in [
            ("search", query.text.trim()),
            ("author", query.author.trim()),
            ("filter.library", query.format.trim()),
            ("filter.task", task),
            ("filter.license", query.license.trim()),
            ("sort", sort),
        ] {
            if !value.is_empty() {
                path.push_str(&format!("&{name}={}", encode_component(value)));
            }
        }
        let answer = self.get(&path, "the search").await?;
        let data = &answer["data"];
        let Some(models) = data["models"].as_array() else {
            return Err(malformed("search", "it lists no models"));
        };
        let total = data["total_count"].as_u64().unwrap_or(0);
        let more =
            !models.is_empty() && ((page * size) as u64) < total && (page + 1) * size <= MAX_LISTED;
        let found = models.iter().filter_map(found).collect();
        Ok((found, more.then(|| (page + 1).to_string())))
    }

    /// Resolve `revision` and list its files. `name` is the bare name.
    async fn listing(&self, name: &str, revision: &str) -> Result<Snapshot, HubError> {
        let commit = self.commit(name, revision).await?;
        let about = self
            .get(&format!("/openapi/v1/models/{name}"), name)
            .await?;
        // What the model was made from is in the older API only. It says
        // which model this is an edition of, and is not worth a failure.
        let more = self.get(&format!("/api/v1/models/{name}"), name).await;
        let listing = self
            .get(
                &format!(
                    "/api/v1/models/{name}/repo/files?Revision={}&Recursive=true",
                    encode_component(&commit)
                ),
                name,
            )
            .await?;
        let files: Vec<File> = Deserialize::deserialize(&listing["Data"]["Files"])
            .map_err(|e| malformed("file listing", e))?;
        let mut entries = Vec::new();
        for f in files.into_iter().filter(|f| f.kind == "blob") {
            // These become file names on this Mac, as Hugging Face's do.
            if !crate::names::is_file_path(&f.path) || !crate::names::is_sha256(&f.sha256) {
                return Err(malformed(
                    "file listing",
                    format!("{name} holds a path or hash that is not one: {:?}", f.path),
                ));
            }
            entries.push(TreeEntry {
                path: f.path,
                size: f.size,
                git_oid: String::new(),
                lfs_sha256: Some(f.sha256),
            });
        }
        let tree: Vec<Value> = entries
            .iter()
            .map(|e| {
                json!({"type": "file", "path": e.path, "size": e.size, "oid": "",
                       "lfs": {"oid": e.lfs_sha256, "size": e.size}})
            })
            .collect();
        let info = info(&about["data"], more.ok().as_ref(), &commit, &entries);
        Ok(Snapshot {
            commit,
            info_json: info.to_string(),
            tree_json: Value::Array(tree).to_string(),
            entries,
        })
    }
}

impl Provider for ModelScope {
    fn source(&self) -> &'static Source {
        &MODELSCOPE
    }

    fn latest<'a>(&'a self, name: &'a str) -> Answer<'a, Option<String>> {
        Box::pin(async move { self.commit(name, "main").await.map(Some) })
    }

    fn snapshot<'a>(&'a self, name: &'a str, revision: &'a str) -> Answer<'a, Snapshot> {
        Box::pin(self.listing(name, revision))
    }

    fn search<'a>(&'a self, query: &'a SearchQuery, size: usize) -> Answer<'a, Page> {
        Box::pin(self.find(query, size))
    }

    fn takes_cursor(&self, cursor: &str, size: usize) -> bool {
        page_of(cursor, size).is_some()
    }

    fn file_url(&self, name: &str, commit: &str, path: &str) -> String {
        let path = encode_path(path);
        format!("{}/models/{name}/resolve/{commit}/{path}", self.endpoint)
    }

    fn registry_url(&self, name: &str) -> String {
        format!("{}/v2/{name}", self.endpoint)
    }
}

/// Tasks that have another name on ModelScope: Hugging Face's, and its own.
const TASKS: [(&str, &str); 2] = [
    ("automatic-speech-recognition", "auto-speech-recognition"),
    ("text-to-image", "text-to-image-synthesis"),
];

/// The most bytes a repository holds for each parameter of its model, with
/// two dozen quantizations and the full weights in it (about 20 in those
/// seen). ModelScope counts one file, which for one in fifteen of the most
/// downloaded GGUF models is a small helper (2026-12-22): 14 parameters for
/// a model of 120 billion. A count this far under the size is not used.
const BYTES_PER_PARAMETER: u64 = 40;

/// The most models ModelScope lists on one page.
const MAX_PAGE: usize = 50;
/// The most it lists of one search, over all its pages.
const MAX_LISTED: usize = 3000;

/// The page a search's cursor names, 1 for an empty one. `None` when it is
/// no page ModelScope would list with `page_size` models on each.
fn page_of(cursor: &str, page_size: usize) -> Option<usize> {
    if cursor.is_empty() {
        return Some(1);
    }
    let last = MAX_LISTED / page_size.clamp(1, MAX_PAGE);
    let page = cursor.parse::<usize>().ok()?;
    (1..=last).contains(&page).then_some(page)
}

/// One model of a search answer, as the Hub describes one. Its formats are
/// the ones ModelScope says it has; its files are not known yet.
fn found(about: &Value) -> Option<Value> {
    let name = about["id"]
        .as_str()
        .filter(|n| crate::names::is_repo_name(n))?;
    let mut info = info(about, None, "", &[]);
    let tags = info["tags"].as_array_mut()?;
    for format in ["gguf", "safetensors"] {
        let stated = about["tags"].as_array().is_some_and(|t| {
            t.iter()
                .any(|t| t.as_str().and_then(|t| t.strip_prefix("library:")) == Some(format))
        });
        if stated {
            tags.push(format.into());
        }
    }
    info["id"] = MODELSCOPE.named(name).into();
    info["author"] = name.split_once('/')?.0.into();
    Some(info)
}

/// What ModelScope says of a model, under the names Hugging Face uses, so
/// that `hub::model_meta` reads both. ModelScope's own answer is kept beside
/// them, without the README, which is one of the files.
fn info(about: &Value, more: Option<&Value>, commit: &str, entries: &[TreeEntry]) -> Value {
    let mut tags: Vec<String> = Vec::new();
    let mut said = Vec::new();
    for tag in about["tags"].as_array().into_iter().flatten() {
        said.extend(tag.as_str());
    }
    let has = |ext: &str| entries.iter().any(|e| e.path.ends_with(ext));
    if has(".gguf") {
        tags.push("gguf".into());
    }
    if has(".safetensors") {
        tags.push("safetensors".into());
    }
    for tag in &said {
        let plain = tag
            .strip_prefix("library:")
            .or_else(|| tag.strip_prefix("custom_tag:"))
            .unwrap_or(tag);
        if !tags.iter().any(|t| t == plain) && !["gguf", "safetensors"].contains(&plain) {
            tags.push(plain.to_string());
        }
    }
    let base = more
        .and_then(|m| m["Data"]["BaseModel"].as_array())
        .and_then(|b| b.first())
        .and_then(Value::as_str)
        .filter(|b| crate::names::is_repo_name(b));
    let relation = more.and_then(|m| m["Data"]["BaseModelRelation"].as_str());
    if let Some(base) = base {
        tags.push(format!("base_model:{base}"));
        if let Some(relation) = relation.filter(|r| !r.is_empty()) {
            tags.push(format!("base_model:{relation}:{base}"));
        }
    }
    let task = about["tasks"].as_array().and_then(|t| t.first()?.as_str());
    let task = task.map(|own| TASKS.iter().find(|t| t.1 == own).map_or(own, |t| t.0));
    let mut own = about.clone();
    if let Some(own) = own.as_object_mut() {
        own.remove("readme");
    }
    let mut info = json!({
        "id": about["id"],
        "sha": commit,
        "pipeline_tag": task,
        "tags": tags,
        "cardData": {"license": about["license"], "base_model": base},
        "gated": about["gated"],
        "private": about["private"],
        "downloads": about["downloads"],
        "likes": about["likes"],
        "lastModified": about["last_modified"],
        "createdAt": about["created_at"],
        // Read by `fit`: the size of all the files.
        "source": own,
    });
    let size = about["file_size"].as_u64().unwrap_or(0);
    let counted = about["params"].as_u64().unwrap_or(0);
    if counted > size / BYTES_PER_PARAMETER {
        info["safetensors"] = json!({"total": counted});
    }
    if let Some(kind) = said.iter().find_map(|t| t.strip_prefix("model_type:")) {
        info["config"] = json!({"model_type": kind});
    }
    info
}
