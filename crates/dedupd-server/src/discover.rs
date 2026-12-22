//! Looking around on the provider, for the app: search, and everything
//! about one repository before anything is downloaded.
//!
//! These go through the daemon rather than straight from the app so that
//! they use the daemon's token, share its rate limits, and can say what is
//! already here.

use crate::answer::{blocking, error, hub_error, ok};
use crate::{Call, Server, held, plain};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use dedupd_api::app::App;
use dedupd_api::family;
use dedupd_api::hub::{HubFile, HubModel, SearchHit, SearchPage, SearchQuery, SearchSort};
use dedupd_api::library::ModelMeta;
use dedupd_api::source;
use dedupd_api::url::decode_path;
use dedupd_core::db::provider_of;
use dedupd_core::fit;
use dedupd_core::hub::{HubError, TreeEntry, model_meta};
use dedupd_core::kind::Kind;
use dedupd_core::library;
use dedupd_core::profile::Installed;
use dedupd_core::provider::huggingface::made_from;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How long a search answer is reused.
const SEARCH_TTL: Duration = Duration::from_secs(180);
/// Search answers kept at once.
const SEARCH_KEPT: usize = 64;
/// Results per page unless the caller says.
const PAGE: usize = 40;
/// The most of a README that is fetched.
const README_LIMIT: u64 = 512 * 1024;
/// How long the page waits for it.
const README_WAIT: Duration = Duration::from_secs(20);
/// One model of a search answer: what the provider says, and what is here.
fn hit(
    info: &Value,
    here: &BTreeMap<String, Vec<App>>,
    busy: &[String],
    installed: &Installed,
) -> Option<SearchHit> {
    let id = info.get("id").and_then(|v| v.as_str())?;
    let meta = model_meta(info);
    Some(SearchHit {
        fit: fit::with_runners(
            fit::of_kind(
                fit::estimate(info, &meta.formats, &installed.machines),
                Kind::of(&meta),
            ),
            id,
            &meta,
            installed,
        ),
        id: id.to_string(),
        family: family::of(dedupd_core::names::without_host(id), &meta),
        meta,
        archived: here.contains_key(id),
        apps: here.get(id).cloned().unwrap_or_default(),
        downloading: busy.iter().any(|repo| repo == id),
    })
}

/// A search answer as the provider gave it, kept for a while.
#[derive(Clone)]
pub(crate) struct Found {
    models: Vec<Value>,
    next: Option<String>,
}

/// The repositories that have a download in the queue.
fn downloading(server: &Server) -> Vec<String> {
    server
        .queue
        .snapshot()
        .jobs
        .into_iter()
        .filter(|job| !job.state.is_finished())
        .map(|job| job.repo)
        .collect()
}

/// What the caller asks a source for.
fn search_query(call: &Call) -> SearchQuery {
    let param = |name: &str| call.param(name).unwrap_or_default();
    SearchQuery {
        source: param("source"),
        text: param("q"),
        format: Some(param("format"))
            .filter(|f| f != "any")
            .unwrap_or_default(),
        task: param("task"),
        license: param("license"),
        author: param("author"),
        // No word, or one that names no order, is the most downloaded first.
        sort: SearchSort::from_word(&param("sort")).unwrap_or_default(),
        cursor: call.param("cursor"),
    }
}

async fn search(server: &Arc<Server>, call: &Call) -> Response {
    let asked = search_query(call);
    let size = call.param("limit").and_then(|n| n.parse().ok());
    let size = size.unwrap_or(PAGE).clamp(1, 100);
    let Some(source) = source::from_id(&asked.source) else {
        return error(StatusCode::BAD_REQUEST, "that source is not known");
    };
    let provider = server.engine.at(source);
    if !provider.takes_cursor(asked.cursor.as_deref().unwrap_or_default(), size) {
        return error(
            StatusCode::BAD_REQUEST,
            "that page is not one of the search's",
        );
    }
    // The answer is kept by what was asked, and of whom.
    let query = format!("{} {size} {asked:?}", source.id);
    let cached = {
        let mut kept = held(&server.searches);
        kept.retain(|_, (at, _)| at.elapsed() < SEARCH_TTL);
        kept.get(&query).map(|(_, answer)| answer.clone())
    };
    let answer = match cached {
        Some(answer) => answer,
        None => {
            let answer = match provider.search(&asked, size).await {
                Ok((models, next)) => Found { models, next },
                Err(e) => return hub_error(e),
            };
            let mut kept = held(&server.searches);
            if kept.len() >= SEARCH_KEPT {
                kept.clear();
            }
            kept.insert(query, (Instant::now(), answer.clone()));
            answer
        }
    };
    // What is here changes while a search answer is kept, so it is added
    // each time.
    let (here, installed) = {
        let engine = server.engine.clone();
        let asked = blocking(move || {
            let installed = Installed::detect(&engine.dirs).on(&engine.machines());
            library::presence(&engine.db()).map(|here| (here, installed))
        });
        match asked.await {
            Ok(found) => found,
            Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
        }
    };
    let busy = downloading(server);
    ok(SearchPage {
        models: answer
            .models
            .iter()
            .filter_map(|m| hit(m, &here, &busy, &installed))
            .collect(),
        next: answer.next,
    })
}

/// Other repositories made from the same base model: the same model in
/// other formats and quantizations. An optional part of the page: any
/// failure gives none.
async fn related(server: &Arc<Server>, repo: &str, meta: &ModelMeta) -> Vec<SearchHit> {
    let base = meta
        .base_model
        .as_deref()
        .unwrap_or(dedupd_core::names::without_host(repo));
    let Ok(models) = made_from(&server.engine.hub, base).await else {
        return Vec::new();
    };
    // Optional on the page: when it cannot be read, the related models
    // are shown without what is here.
    let engine = server.engine.clone();
    let (here, installed) = blocking(move || {
        let installed = Installed::detect(&engine.dirs).on(&engine.machines());
        let here = library::presence(&engine.db()).unwrap_or_default();
        anyhow::Ok((here, installed))
    })
    .await
    .unwrap_or_default();
    let busy = downloading(server);
    models
        .iter()
        .filter(|m| m.get("id").and_then(|v| v.as_str()) != Some(repo))
        .filter_map(|m| hit(m, &here, &busy, &installed))
        .collect()
}

/// The model's README from the provider. An optional part of the page: any
/// failure gives none, and the stored one is shown when there is one.
async fn readme(
    server: &Arc<Server>,
    repo: &str,
    commit: &str,
    files: &[TreeEntry],
) -> Option<String> {
    let file = files
        .iter()
        .find(|f| f.path.eq_ignore_ascii_case("README.md"))?;
    if file.size > README_LIMIT {
        return None;
    }
    let url = server.engine.file_url(repo, commit, &file.path).ok()?;
    let body = server.engine.fetcher.prefix(&url, README_LIMIT, None);
    let body = tokio::time::timeout(README_WAIT, body).await.ok()?.ok()?;
    Some(String::from_utf8_lossy(&body).into_owned())
}

/// Note whether the provider still has the model. The Library shows it;
/// a failure to write it down is logged and the page is answered anyway.
async fn note_upstream(server: &Arc<Server>, repo: &str, gone: bool) {
    let (engine, name) = (server.engine.clone(), repo.to_string());
    let noted = blocking(move || engine.db().set_upstream(provider_of(&name), &name, gone)).await;
    if let Err(e) = noted {
        eprintln!("dedupd: could not note what the provider said about {repo}: {e:#}");
    }
}

/// What the source says of `repo` now: its info as sent, the same read,
/// the files and the commit.
type Live = (String, Value, Vec<TreeEntry>, Option<String>);

async fn live(server: &Arc<Server>, repo: &str) -> Result<Live, HubError> {
    let (provider, name) = server.engine.provider(repo)?;
    let found = provider.describe(name).await?;
    let info = serde_json::from_str::<Value>(&found.info_json)
        .map_err(|e| HubError::Malformed(format!("the info of {repo}: {e}")))?;
    Ok((found.info_json, info, found.files, found.commit))
}

async fn model(server: &Arc<Server>, repo: &str) -> Response {
    let engine = &server.engine;
    let live = live(server, repo).await;
    let (info_json, info, files, commit, from_archive) = match live {
        Ok((text, info, files, commit)) => {
            note_upstream(server, repo, false).await;
            (text, info, files, commit, false)
        }
        Err(why) => {
            if matches!(why, HubError::NotAvailable { .. }) {
                note_upstream(server, repo, true).await;
            }
            // What is archived answers when the provider cannot.
            let snapshot = {
                let (engine, repo) = (engine.clone(), repo.to_string());
                blocking(move || {
                    let db = engine.db();
                    let Some(id) = db.repo_id(provider_of(&repo), &repo)? else {
                        return Ok(None);
                    };
                    db.archived_snapshot(id, "main")
                })
                .await
            };
            match snapshot {
                Ok(Some(s)) => {
                    // Kept as the provider gave it; one that cannot be read
                    // shows the model without its details.
                    let info = serde_json::from_str(&s.info_json).unwrap_or_default();
                    (s.info_json, info, s.entries, Some(s.commit), true)
                }
                Ok(None) => return hub_error(why),
                Err(e) => {
                    eprintln!("dedupd: the kept copy of {repo} could not be read: {e:#}");
                    return hub_error(why);
                }
            }
        }
    };
    let meta = model_meta(&info);

    let (related, readme) = match (&commit, from_archive) {
        (Some(commit), false) => tokio::join!(
            related(server, repo, &meta),
            readme(server, repo, commit, &files)
        ),
        _ => (Vec::new(), None),
    };
    let local = {
        let (engine, repo) = (engine.clone(), repo.to_string());
        let (files, meta) = (files.clone(), meta.clone());
        blocking(move || {
            let db = &engine.db;
            let installed = Installed::detect(&engine.dirs).on(&engine.machines());
            let variants = library::local_variants(
                db,
                &engine.store,
                &engine.dirs,
                &repo,
                &files,
                &meta,
                &installed,
            )?;
            let detail = library::model(db, &engine.store, &engine.dirs, &repo, &installed)?;
            Ok((variants, detail))
        })
        .await
    };
    let (variants, detail) = match local {
        Ok(local) => local,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, format!("{e:#}")),
    };
    let stored: BTreeMap<&str, bool> = detail
        .iter()
        .flat_map(|d| d.revisions.iter())
        .filter(|r| Some(&r.commit) == commit.as_ref())
        .flat_map(|r| r.files.iter().map(|f| (f.path.as_str(), f.stored)))
        .collect();
    let busy = downloading(server);
    let files = files
        .iter()
        .map(|f| HubFile {
            path: f.path.clone(),
            size: f.size,
            sha256: f.lfs_sha256.clone(),
            lfs: f.lfs_sha256.is_some(),
            stored: stored.get(f.path.as_str()).copied().unwrap_or(false),
        })
        .collect();
    ok(HubModel {
        id: repo.to_string(),
        family: family::of(dedupd_core::names::without_host(repo), &meta),
        commit,
        from_archive,
        meta,
        files,
        variants,
        related,
        readme: readme.or_else(|| detail.as_ref().and_then(|d| d.readme.clone())),
        archived: detail.is_some(),
        apps: detail
            .as_ref()
            .map(|d| d.model.apps.clone())
            .unwrap_or_default(),
        downloading: busy.iter().any(|r| r == repo),
        info_json,
    })
}

pub(crate) async fn handle(server: &Arc<Server>, call: &Call, rest: &[&str]) -> Response {
    match (&call.method, rest) {
        (&Method::GET, ["search"]) => search(server, call).await,
        (&Method::GET, ["models", name @ ..]) if !name.is_empty() => {
            // The name goes into the provider's address and into the
            // database, so it is a repository's name or nothing: no part of
            // it can climb to another path on the provider.
            let repo = decode_path(&name.join("/"));
            if !dedupd_core::names::is_library_name(&repo) {
                return plain(StatusCode::BAD_REQUEST, "that is not a model's name");
            }
            model(server, &repo).await
        }
        _ => plain(StatusCode::NOT_FOUND, "no such control endpoint"),
    }
}
