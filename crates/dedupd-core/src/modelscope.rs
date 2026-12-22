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

use crate::governor::{self, Class, Governor};
use crate::hub::{HubError, Snapshot, TreeEntry, is_commit};
use dedupd_api::url::{encode_component, encode_path};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;

pub const DEFAULT_ENDPOINT: &str = "https://modelscope.cn";

/// The host in front of a model's name.
pub const HOST: &str = "modelscope.cn";

/// The model's name at ModelScope, `org/repo`, when `repo` is a name of a
/// model from there.
pub fn bare(repo: &str) -> Option<&str> {
    repo.strip_prefix(HOST)?.strip_prefix('/')
}

/// `org/repo` of a model of either source: the name its publisher gave it.
pub fn without_host(repo: &str) -> &str {
    bare(repo).unwrap_or(repo)
}

/// What the source of `repo` is called.
pub fn source_name(repo: &str) -> &'static str {
    match bare(repo) {
        Some(_) => "ModelScope",
        None => "Hugging Face",
    }
}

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
    pub fn new(endpoint: impl Into<String>, governor: Arc<Governor>) -> Result<Self, HubError> {
        let http = reqwest::Client::builder()
            .user_agent(crate::USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            governor,
        })
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// The address of a file at a commit. `name` is the bare name; it and
    /// the commit are checked by the caller, the path is escaped here.
    pub fn file_url(&self, name: &str, commit: &str, path: &str) -> String {
        let path = encode_path(path);
        format!("{}/models/{name}/resolve/{commit}/{path}", self.endpoint)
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
                repo: format!("{HOST}/{repo}"),
                status,
            }),
            status => Err(HubError::Status { status, url }),
        }
    }

    /// The commit `revision` (a branch, a tag or a commit) stands for now.
    pub async fn commit(&self, name: &str, revision: &str) -> Result<String, HubError> {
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
                repo: format!("{HOST}/{name}@{revision}"),
                status: 404,
            }),
        }
    }

    /// Resolve `revision` and list its files. `name` is the bare name.
    pub async fn snapshot(&self, name: &str, revision: &str) -> Result<Snapshot, HubError> {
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
    let mut own = about.clone();
    if let Some(own) = own.as_object_mut() {
        own.remove("readme");
    }
    let mut info = json!({
        "id": about["id"],
        "sha": commit,
        "pipeline_tag": about["tasks"].as_array().and_then(|t| t.first()),
        "tags": tags,
        "cardData": {"license": about["license"], "base_model": base},
        "gated": about["gated"],
        "private": about["private"],
        "downloads": about["downloads"],
        "likes": about["likes"],
        "lastModified": about["last_modified"],
        "createdAt": about["created_at"],
        "modelscope": own,
    });
    if about["params"].as_u64().is_some_and(|p| p > 0) {
        info["safetensors"] = json!({"total": about["params"]});
    }
    if let Some(kind) = said.iter().find_map(|t| t.strip_prefix("model_type:")) {
        info["config"] = json!({"model_type": kind});
    }
    info
}
