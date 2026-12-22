//! ModelScope (modelscope.cn) as a source of models: what a repository's
//! revision contains, and where its files are.
//!
//! A model from here is named `modelscope.cn/org/repo`, everywhere: in the
//! library, on the command line and in Ollama, which uses the same name.
//! ModelScope lists the sha256 of every file, so a file both sources have is
//! stored once. It has no `main`: its default branch is `master`, and `main`
//! stands for that here, unless a repository has a branch of that name.
//! Only open models: no account and no token is used.

mod cache;

use dedupd_api::hub::{SearchQuery, SearchSort};
use dedupd_api::library::ModelMeta;
use dedupd_api::url::{encode_component, encode_path};
use dedupd_provider::governor::{self, Class, Governor};
use dedupd_provider::{
    Answer, Counted, Found, Page, Provider, ProviderError, RepoFile, Snapshot, Source, description,
    is_commit, names,
};
use serde::Deserialize;
use serde_json::Value;
use std::sync::Arc;

pub const SOURCE: Source = Source {
    id: "modelscope",
    title: "ModelScope",
    host: "modelscope.cn",
    endpoint: "https://modelscope.cn",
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
    cache: Some(&cache::CACHE),
};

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

fn malformed(what: &str, e: impl std::fmt::Display) -> ProviderError {
    ProviderError::Malformed(format!("ModelScope's {what}: {e}"))
}

impl ModelScope {
    pub fn new(endpoint: &str) -> Result<Self, ProviderError> {
        let http = reqwest::Client::builder()
            .user_agent(dedupd_provider::USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            endpoint: endpoint.trim_end_matches('/').to_string(),
            // Its own: a pause ModelScope asks for does not hold Hugging Face.
            governor: Governor::new(governor::DEFAULT_CONNECTIONS, 0),
        })
    }

    async fn get(&self, path_and_query: &str, repo: &str) -> Result<Value, ProviderError> {
        let url = format!("{}{path_and_query}", self.endpoint);
        let _permit = self.governor.permit(Class::Api).await;
        let resp = self.http.get(&url).send().await?;
        match resp.status().as_u16() {
            200 => resp.json().await.map_err(|e| malformed("answer", e)),
            429 | 503 => {
                let pause = governor::retry_after(resp.headers())
                    .unwrap_or(std::time::Duration::from_secs(30));
                let held = self.governor.congested(Some(pause));
                Err(ProviderError::Busy {
                    seconds: held.as_secs().max(1),
                })
            }
            status @ (401 | 403 | 404 | 410) => Err(ProviderError::NotAvailable {
                repo: SOURCE.named(repo),
                site: SOURCE.title,
                status,
            }),
            status => Err(ProviderError::Status { status, url }),
        }
    }

    /// The commit `revision` (a branch, a tag or a commit) stands for now.
    async fn commit(&self, name: &str, revision: &str) -> Result<String, ProviderError> {
        if !names::is_repo_name(name) || !names::is_revision(revision) {
            return Err(ProviderError::Malformed(format!(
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
            None => Err(ProviderError::NotAvailable {
                repo: SOURCE.named(&format!("{name}@{revision}")),
                site: SOURCE.title,
                status: 404,
            }),
        }
    }

    /// Search for models: one page, and the cursor of the next. A model whose
    /// name is not one dedupd can use is left out.
    async fn find(&self, query: &SearchQuery, page_size: usize) -> Result<Page, ProviderError> {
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
        Ok(Page {
            models: models.iter().filter_map(found).collect(),
            next: more.then(|| (page + 1).to_string()),
        })
    }

    /// Resolve `revision` and list its files. `name` is the bare name.
    async fn listing(&self, name: &str, revision: &str) -> Result<Snapshot, ProviderError> {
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
            if !names::is_file_path(&f.path) || !names::is_sha256(&f.sha256) {
                return Err(malformed(
                    "file listing",
                    format!("{name} holds a path or hash that is not one: {:?}", f.path),
                ));
            }
            entries.push(RepoFile {
                path: f.path,
                size: f.size,
                git_oid: String::new(),
                lfs_sha256: Some(f.sha256),
            });
        }
        let about = &about["data"];
        let mut meta = meta(about, &formats_of(&entries));
        if let Ok(more) = &more {
            add_base(&mut meta, &more["Data"]);
        }
        // Without the README, which is one of the files.
        let mut answer = about.clone();
        if let Some(fields) = answer.as_object_mut() {
            fields.remove("readme");
        }
        Ok(Snapshot {
            commit,
            info_json: description::keep(about["id"].as_str().unwrap_or(name), &meta, answer),
            tree_json: listing["Data"]["Files"].to_string(),
            entries,
        })
    }
}

impl Provider for ModelScope {
    fn source(&self) -> &'static Source {
        &SOURCE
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

/// One model of a search answer. Its formats are the ones ModelScope says it
/// has; its files are not known yet.
fn found(about: &Value) -> Option<Found> {
    let name = about["id"].as_str().filter(|n| names::is_repo_name(n))?;
    let stated: Vec<&str> = texts(&about["tags"])
        .filter_map(|t| t.strip_prefix("library:"))
        .collect();
    let formats: Vec<&str> = ["gguf", "safetensors"]
        .into_iter()
        .filter(|f| stated.contains(f))
        .collect();
    let meta = meta(about, &formats);
    Some(Found {
        name: name.to_string(),
        counted: Counted {
            // One count, of weights in either format.
            safetensors: meta.parameters,
            files_bytes: about["file_size"].as_u64(),
            ..Counted::default()
        },
        meta,
    })
}

/// The texts in a list of an answer.
fn texts(list: &Value) -> impl Iterator<Item = &str> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

/// The formats of the weights among `files`.
fn formats_of(files: &[RepoFile]) -> Vec<&'static str> {
    [("gguf", ".gguf"), ("safetensors", ".safetensors")]
        .into_iter()
        .filter(|(_, ext)| files.iter().any(|f| f.path.ends_with(ext)))
        .map(|(format, _)| format)
        .collect()
}

/// What ModelScope says of a model. `weights` is the formats its weights are
/// in: a tag alone also names those it was made from. The tags are read
/// without the word in front that says who gave them (`library:`,
/// `custom_tag:`).
fn meta(about: &Value, weights: &[&str]) -> ModelMeta {
    let mut tags: Vec<String> = weights.iter().map(ToString::to_string).collect();
    for tag in texts(&about["tags"]) {
        let plain = tag
            .strip_prefix("library:")
            .or_else(|| tag.strip_prefix("custom_tag:"))
            .unwrap_or(tag);
        if !tags.iter().any(|t| t == plain) && !["gguf", "safetensors"].contains(&plain) {
            tags.push(plain.to_string());
        }
    }
    let text = |field: &str| about[field].as_str().map(str::to_string);
    // Anything but a plain no is a yes, as a site can name the kind of
    // approval here.
    let yes = |field: &str| !matches!(about[field], Value::Null | Value::Bool(false));
    let task = texts(&about["tasks"]).next();
    let task = task.map(|own| TASKS.iter().find(|t| t.1 == own).map_or(own, |t| t.0));
    let size = about["file_size"].as_u64().unwrap_or(0);
    ModelMeta {
        author: about["id"]
            .as_str()
            .and_then(|id| Some(id.split_once('/')?.0.to_string())),
        pipeline_tag: task.map(str::to_string),
        license: text("license"),
        parameters: about["params"]
            .as_u64()
            .filter(|counted| *counted > size / BYTES_PER_PARAMETER),
        architecture: texts(&about["tags"])
            .find_map(|t| t.strip_prefix("model_type:"))
            .map(str::to_string),
        gated: yes("gated"),
        private: yes("private"),
        formats: ["gguf", "mlx", "safetensors", "onnx"]
            .into_iter()
            .filter(|f| tags.iter().any(|t| t == f))
            .map(str::to_string)
            .collect(),
        tags,
        downloads: about["downloads"].as_u64(),
        likes: about["likes"].as_u64(),
        last_modified: text("last_modified"),
        created_at: text("created_at"),
        ..ModelMeta::default()
    }
}

/// Add which model this one was made from, and how, with the tags Hugging
/// Face has for it: the family of a model is read from them.
fn add_base(meta: &mut ModelMeta, more: &Value) {
    let base = texts(&more["BaseModel"]).next();
    let Some(base) = base.filter(|b| names::is_repo_name(b)) else {
        return;
    };
    meta.base_model = Some(base.to_string());
    meta.tags.push(format!("base_model:{base}"));
    let relation = more["BaseModelRelation"].as_str().unwrap_or_default();
    if !relation.is_empty() {
        meta.tags.push(format!("base_model:{relation}:{base}"));
    }
}
