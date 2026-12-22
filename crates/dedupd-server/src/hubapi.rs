//! The Hugging Face Hub API, as `huggingface_hub`, MLX tools and llama.cpp
//! use it.

use crate::proxy::{
    is_down, mirror_url, pass_through, relay, relay_head, relay_or_unreachable, unreachable,
    upstream,
};
use crate::{Call, Server, files, held, json, plain};
use axum::body::Body;
use axum::http::{StatusCode, header};
use axum::response::Response;
use dedupd_api::url::{decode_path, decode_query};
use dedupd_core::db::PROVIDER_HF;
use dedupd_core::fetch::Unwatched;
use dedupd_core::hub::is_commit;
use dedupd_core::hub::{HubError, Snapshot, TreeEntry};
use dedupd_core::pull::preflight::Source;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How long a branch name is trusted to still point at the same commit.
const REF_TTL: Duration = Duration::from_secs(60);

/// When each branch or tag name was last resolved, and which are being
/// asked about now.
#[derive(Default)]
pub(crate) struct Refs {
    seen: Mutex<HashMap<(String, String), Instant>>,
    /// One lock for each model, revision and `Authorization` being asked
    /// about: a burst of requests for one waits for the first one's answer.
    asking: Mutex<HashMap<Asking, Arc<tokio::sync::Mutex<()>>>>,
}

type Asking = (String, String, String);

impl Refs {
    fn is_fresh(&self, repo: &str, rev: &str) -> bool {
        held(&self.seen)
            .get(&(repo.to_string(), rev.to_string()))
            .is_some_and(|at| at.elapsed() < REF_TTL)
    }

    fn note(&self, repo: &str, rev: &str) {
        let mut seen = held(&self.seen);
        seen.retain(|_, at| at.elapsed() < REF_TTL);
        seen.insert((repo.to_string(), rev.to_string()), Instant::now());
    }

    fn asking(&self, repo: &str, rev: &str, auth: Option<&str>) -> Arc<tokio::sync::Mutex<()>> {
        let mut asking = held(&self.asking);
        // The ones nobody holds any more.
        asking.retain(|_, one| Arc::strong_count(one) > 1);
        let key = (
            repo.to_string(),
            rev.to_string(),
            auth.unwrap_or("").to_string(),
        );
        asking.entry(key).or_default().clone()
    }

    pub(crate) fn clear(&self) {
        held(&self.seen).clear();
    }
}

/// A revision dedupd can answer for.
pub(crate) struct Rev {
    pub snap: Snapshot,
    /// Upstream could not be asked, or no longer has it.
    pub from_archive: bool,
}

/// True when the archived model info says access is restricted. Such a
/// repository is checked upstream on every request. Info that cannot be
/// read says nothing, and nothing said counts as restricted.
pub(crate) fn restricted(info_json: &str) -> bool {
    let Ok(info) = serde_json::from_str::<Value>(info_json) else {
        return true;
    };
    if !info.is_object() {
        return true;
    }
    let gated = info
        .get("gated")
        .is_some_and(|g| *g != Value::Bool(false) && !g.is_null());
    let private = info.get("private") == Some(&Value::Bool(true));
    gated || private
}

/// Remove every `xetHash` so clients fetch file bytes from us over plain HTTP
/// instead of from the Xet servers.
fn strip_xet(value: &mut Value) {
    match value {
        Value::Array(items) => items.iter_mut().for_each(strip_xet),
        Value::Object(map) => {
            map.remove("xetHash");
            map.values_mut().for_each(strip_xet);
        }
        _ => {}
    }
}

impl Server {
    /// What is kept of `repo@rev`. A database that cannot be read is said
    /// in the log and counts as nothing kept.
    pub(crate) async fn archived(&self, repo: &str, rev: &str) -> Option<Snapshot> {
        let (name, at) = (repo.to_string(), rev.to_string());
        let found = self
            .off(move |e| e.db().archived(PROVIDER_HF, &name, &at))
            .await;
        match found {
            Ok(found) => found.map(|(_, snap)| snap),
            Err(e) => {
                eprintln!("dedupd: reading what is kept of {repo}@{rev}: {e:#}");
                None
            }
        }
    }

    /// Find out what `repo@rev` contains: from upstream when it answers, from
    /// the archive when it cannot or when the repository is gone. `None` means
    /// dedupd has nothing to say and the request should be passed through.
    ///
    /// `rev` is the revision as the request's path has it: one segment,
    /// in which `huggingface_hub` writes `refs/pr/3` as `refs%2Fpr%2F3`.
    /// It is decoded here, once, for every route.
    ///
    /// A restricted repository is asked about upstream on every request,
    /// with the whole listing: the Hub's yes is for this client, now.
    pub(crate) async fn revision(&self, repo: &str, rev: &str, auth: Option<&str>) -> Option<Rev> {
        let rev = &decode_path(rev);
        let is_open =
            |kept: &Option<Snapshot>| kept.as_ref().is_some_and(|s| !restricted(&s.info_json));
        // A commit never changes; a branch is trusted for a short while.
        let fresh = |kept: &Option<Snapshot>| {
            is_open(kept) && (is_commit(rev) || self.refs.is_fresh(repo, rev))
        };
        let kept = |snap: Snapshot| Rev {
            snap,
            from_archive: false,
        };
        let mut archived = self.archived(repo, rev).await;
        if fresh(&archived) {
            return archived.map(kept);
        }
        // One request asks upstream; the others of a burst (a client's
        // parallel requests for one model) wait and read what it kept. Not
        // for a repository known to be restricted: each of its requests
        // has to ask anyway.
        let _one = if archived.is_none() || is_open(&archived) {
            let one = self.refs.asking(repo, rev, auth).lock_owned().await;
            archived = self.archived(repo, rev).await;
            if fresh(&archived) {
                return archived.map(kept);
            }
            Some(one)
        } else {
            None
        };
        let open = is_open(&archived);

        match self.engine.hub.snapshot_as(repo, rev, auth).await {
            Ok(snap) => {
                let (name, at) = (repo.to_string(), rev.to_string());
                let (snap, written) = self
                    .off(move |e| {
                        let written = e.db().archive_snapshot(PROVIDER_HF, &name, &at, &snap);
                        (snap, written)
                    })
                    .await;
                if let Err(e) = written {
                    eprintln!("dedupd: archiving {repo}@{rev}: {e:#}");
                }
                self.refs.note(repo, rev);
                Some(kept(snap))
            }
            // Gone or hidden upstream: an open repository is answered from
            // the archive; a restricted one is the Hub's decision to make.
            Err(HubError::NotAvailable { status, .. }) => match archived {
                Some(snap) if open => {
                    eprintln!(
                        "dedupd: {repo}@{rev}: Hugging Face answered {status}; using the archived copy"
                    );
                    Some(Rev {
                        snap,
                        from_archive: true,
                    })
                }
                _ => None,
            },
            // Upstream is down or unreachable: the archive answers for an
            // open repository. A restricted one is served only once the Hub
            // has said yes to this client, so not while it cannot be asked.
            Err(e) => archived.filter(|_| open).map(|snap| {
                eprintln!("dedupd: {repo}@{rev}: {e}; using the archived copy");
                Rev {
                    snap,
                    from_archive: true,
                }
            }),
        }
    }
}

/// What a path under `/api/models/` asks for.
#[derive(Debug, PartialEq, Eq)]
enum Asked<'a> {
    /// The model info for the default branch: the repository's own path.
    Model(String),
    /// The model info at a revision.
    Info(String, &'a str),
    /// A listing at a revision: of a folder, or (`None`) of named paths.
    Listing(String, &'a str, Option<String>),
    Refs(String),
    Other,
}

/// Read a path under `/api/models/`. A repository is `org/name`, or a single
/// name from before Hugging Face had organisations; the word after it says
/// what is asked. A name that is itself such a word (`org/tree`) is read as
/// a name: the two-part reading is tried first, and a word is taken as one
/// only where what follows it fits.
fn asked<'a>(rest: &[&'a str]) -> Asked<'a> {
    let at = |i: usize| -> Option<Asked<'a>> {
        let repo = rest.get(..i)?.join("/");
        Some(match (*rest.get(i)?, &rest[i + 1..]) {
            ("revision", [rev]) => Asked::Info(repo, rev),
            ("tree", [rev, path @ ..]) => Asked::Listing(repo, rev, Some(path.join("/"))),
            ("paths-info", [rev]) => Asked::Listing(repo, rev, None),
            ("refs", []) => Asked::Refs(repo),
            _ => return None,
        })
    };
    let whole = |n: usize| (rest.len() == n).then(|| Asked::Model(rest.join("/")));
    at(2)
        .or_else(|| whole(2))
        .or_else(|| at(1))
        .or_else(|| whole(1))
        .unwrap_or(Asked::Other)
}

/// `/api/models/...`
pub(crate) async fn api(server: &Arc<Server>, call: &Call, rest: &[&str]) -> Response {
    match asked(rest) {
        Asked::Model(repo) if call.method == axum::http::Method::GET => {
            info(server, call, &repo, "main").await
        }
        Asked::Info(repo, rev) => info(server, call, &repo, rev).await,
        Asked::Listing(repo, rev, path) => listing(server, call, &repo, rev, path.as_deref()).await,
        Asked::Refs(repo) => refs(server, call, &repo).await,
        Asked::Model(_) => pass_through(server, call).await,
        // The one other read a client needs to fetch a model's files. The
        // rest (the list of models, which shows private ones; a token to
        // write with; discussions, commits) is the client's own business.
        Asked::Other if rest.contains(&"xet-read-token") => pass_through(server, call).await,
        Asked::Other => crate::proxy::pass_through_as_client(server, call).await,
    }
}

/// Branch and tag names, which llama.cpp asks for first. Upstream's answer is
/// relayed; when it cannot answer, the names archived for the repository are.
async fn refs(server: &Arc<Server>, call: &Call, repo: &str) -> Response {
    let answer = upstream(server, call, &mirror_url(server, call), false).await;
    if is_down(&answer) {
        let name = repo.to_string();
        let archived = server
            .off(move |e| {
                let db = e.db();
                match db.repo_id(PROVIDER_HF, &name)? {
                    Some(id) => db.refs(id),
                    None => Ok(Vec::new()),
                }
            })
            .await
            .unwrap_or_else(|e| {
                eprintln!("dedupd: reading the kept branch names of {repo}: {e:#}");
                Vec::new()
            });
        // A restricted repository is the Hub's to answer for.
        let open = server.known_open(repo).await;
        if !archived.is_empty() && open {
            eprintln!("dedupd: {repo}: branch names answered from the kept copy");
            let branches: Vec<Value> = archived
                .iter()
                .map(|(name, commit)| {
                    serde_json::json!({
                        "name": name,
                        "ref": format!("refs/heads/{name}"),
                        "targetCommit": commit,
                    })
                })
                .collect();
            return json(
                StatusCode::OK,
                &serde_json::json!({"branches": branches, "converts": [], "tags": []}),
            );
        }
    }
    relay_or_unreachable(server, call, answer)
}

/// Model info. Upstream's answer is relayed as it is; the archive answers
/// when upstream cannot.
async fn info(server: &Arc<Server>, call: &Call, repo: &str, rev: &str) -> Response {
    let answer = upstream(server, call, &mirror_url(server, call), false).await;
    if is_down(&answer)
        && let Some(found) = server
            .revision(repo, rev, call.header(header::AUTHORIZATION))
            .await
    {
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header("x-repo-commit", &found.snap.commit)
            .body(call.body_unless_head(found.snap.info_json))
            .expect("valid response");
    }
    match answer {
        Ok(resp) => {
            if resp.status().is_success() && !call.is_head() {
                // Clients ask for the model info first and then fetch by
                // commit. Archive the revision now, with the branch name, so
                // the name still resolves when upstream cannot be asked.
                let (asked, repo, rev) = (server.clone(), repo.to_string(), rev.to_string());
                let auth = call.header(header::AUTHORIZATION).map(str::to_string);
                // `revision` says in the log what it could not keep.
                server.background(async move {
                    asked.revision(&repo, &rev, auth.as_deref()).await;
                });
            }
            relay(server, call, resp)
        }
        Err(e) => unreachable(e),
    }
}

/// The paths a `paths-info` request asks about: a form or a JSON body.
fn requested_paths(call: &Call) -> Vec<String> {
    let body = String::from_utf8_lossy(&call.body);
    if let Ok(v) = serde_json::from_str::<Value>(&body) {
        return v
            .get("paths")
            .and_then(|p| p.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
    }
    body.split('&')
        .filter_map(|pair| pair.strip_prefix("paths="))
        .map(decode_query)
        .collect()
}

/// `tree` (with `tree_path`) and `paths-info` (without). The Xet hashes are
/// removed from upstream's answer; the archive answers when upstream cannot.
async fn listing(
    server: &Arc<Server>,
    call: &Call,
    repo: &str,
    rev: &str,
    tree_path: Option<&str>,
) -> Response {
    let answer = upstream(server, call, &mirror_url(server, call), true).await;
    match answer {
        Ok(resp) if resp.status().is_success() => {
            let head = relay_head(server, call, &resp, false);
            let Ok(text) = resp.text().await else {
                return unreachable("the answer was cut short");
            };
            let body = match serde_json::from_str::<Value>(&text) {
                Ok(mut v) => {
                    strip_xet(&mut v);
                    v.to_string()
                }
                Err(_) => text,
            };
            head.header(header::CONTENT_LENGTH, body.len())
                .body(call.body_unless_head(body))
                .expect("valid response")
        }
        other => {
            if is_down(&other)
                && let Some(found) = server
                    .revision(repo, rev, call.header(header::AUTHORIZATION))
                    .await
                && let Some(listed) = archived_listing(call, &found.snap, tree_path)
            {
                return listed;
            }
            relay_or_unreachable(server, call, other)
        }
    }
}

/// Answer a listing from the archived tree, which was fetched in full.
///
/// `None` when a folder was asked for that the revision does not have; the
/// caller then relays upstream's own answer.
fn archived_listing(call: &Call, snap: &Snapshot, tree_path: Option<&str>) -> Option<Response> {
    let mut tree: Value = serde_json::from_str(&snap.tree_json).unwrap_or(Value::Array(vec![]));
    strip_xet(&mut tree);
    let entries = tree.as_array().cloned().unwrap_or_default();
    let path_of = |e: &Value| {
        e.get("path")
            .and_then(|p| p.as_str())
            .unwrap_or("")
            .to_string()
    };
    let picked: Vec<Value> = match tree_path {
        None => {
            let wanted = requested_paths(call);
            entries
                .into_iter()
                .filter(|e| wanted.contains(&path_of(e)))
                .collect()
        }
        Some(prefix) => {
            let recursive = call
                .query_params("recursive")
                .any(|v| matches!(v, "true" | "1" | "True"));
            let prefix = prefix.trim_matches('/');
            entries
                .into_iter()
                .filter(|e| {
                    let path = path_of(e);
                    let inside = if prefix.is_empty() {
                        Some(path.as_str())
                    } else {
                        path.strip_prefix(prefix).and_then(|r| r.strip_prefix('/'))
                    };
                    inside.is_some_and(|r| !r.is_empty() && (recursive || !r.contains('/')))
                })
                .collect()
        }
    };
    if picked.is_empty() && tree_path.is_some_and(|p| !p.trim_matches('/').is_empty()) {
        return None;
    }
    let mut out = json(StatusCode::OK, &Value::Array(picked));
    out.headers_mut().insert(
        "x-repo-commit",
        snap.commit.parse().expect("commit is a valid header value"),
    );
    Some(out)
}

fn entry_not_found(repo: &str, rev: &Rev, path: &str) -> Response {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header("x-error-code", "EntryNotFound")
        .header("x-error-message", "Entry not found")
        .header("x-repo-commit", &rev.snap.commit)
        .body(Body::from(format!("{path} is not in {repo}")))
        .expect("valid response")
}

/// The answer to a `HEAD`: what the file is, without its bytes.
fn head_response(entry: &TreeEntry, extra: &[(&str, String)]) -> Response {
    let mut out = Response::builder()
        .status(StatusCode::OK)
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, entry.size)
        .header(header::CONTENT_TYPE, "application/octet-stream");
    for (k, v) in extra {
        out = out.header(*k, v);
    }
    out.body(Body::empty()).expect("valid response")
}

/// A small file: fetch it whole, check it, then serve it.
async fn fetch_small(
    server: &Server,
    call: &Call,
    entry: &TreeEntry,
    url: &str,
    extra: &[(&str, String)],
) -> Response {
    let engine = &server.engine;
    let fetched = engine
        .fetcher
        .fetch(
            &engine.store,
            url,
            Some(entry.size),
            &entry.expect(),
            &Unwatched,
        )
        .await;
    match fetched {
        Ok(got) => {
            // Where the fetcher found it or put it: any store.
            let file = engine
                .store
                .find(&got.sha256)
                .unwrap_or_else(|| engine.store.blob_path(&got.sha256));
            let size = got.size;
            let recorded = server
                .off(move |e| {
                    e.db()
                        .upsert_blob(&got.sha256, got.size, got.git_oid.as_deref())
                })
                .await;
            // The file is in the store all the same; the next pass
            // records what the database does not know.
            if let Err(e) = recorded {
                eprintln!("dedupd: recording {}: {e:#}", entry.path);
            }
            files::serve_file(call, &file, size, extra).await
        }
        // The client gets the provider's own answer; the log says why
        // dedupd kept no copy.
        Err(e) => {
            eprintln!("dedupd: {} was not kept: {e:#}", entry.path);
            pass_through(server, call).await
        }
    }
}

/// Relay a file that dedupd could not place in a listing (a listing it
/// refused, a revision it does not know), after the audit has looked at it
/// as it would at a file it keeps: a repository must not get past the audit
/// by making its listing unreadable.
///
/// The verdict is told to the client only when the provider would have
/// handed it the file: the provider's own answer to the same request is
/// asked for in that case, and a refusal of it is what the client gets.
async fn relay_audited(
    server: &Arc<Server>,
    call: &Call,
    repo: &str,
    rev: &str,
    path: &str,
) -> Response {
    if call.is_head() {
        return pass_through(server, call).await;
    }
    // As it comes in the address (`refs%2Fpr%2F1`), and written that way
    // again in the address the look asks.
    let rev = decode_path(rev);
    if !dedupd_core::names::is_revision(&rev) {
        return plain(StatusCode::BAD_REQUEST, "that is not a revision");
    }
    let in_address = rev.replace('/', "%2F");
    let url = server.engine.fetcher.resolve_url(repo, &in_address, path);
    let from = Source {
        url: &url,
        auth: call.header(header::AUTHORIZATION),
    };
    // A commit's files never change; a branch's do, so its verdict is kept
    // for a minute only.
    let when = if rev.len() == 40 && rev.bytes().all(|b| b.is_ascii_hexdigit()) {
        String::new()
    } else {
        format!("#{}", crate::epoch() / 60)
    };
    let key = format!("{repo}@{rev}{when}/{path}");
    match server.refuses(key, path, None, None, from, false).await {
        None => pass_through(server, call).await,
        Some(no) => {
            let relayed = pass_through(server, call).await;
            // A large file is handed out by a redirect to the provider's
            // download server.
            if relayed.status().is_success() || relayed.status().is_redirection() {
                no
            } else {
                relayed
            }
        }
    }
}

/// `HEAD` and `GET /{repo}/resolve/{rev}/{path}`: metadata and file bytes.
///
/// Answered directly, never with a redirect: the CDN upstream would redirect
/// to names files by their Xet hash, which would give the client's cache the
/// wrong blob names.
pub(crate) async fn resolve(
    server: &Arc<Server>,
    call: &Call,
    repo: &str,
    rev: &str,
    path: &str,
) -> Response {
    let path = decode_path(path);
    let auth = call.header(header::AUTHORIZATION);
    let Some(found) = server.revision(repo, rev, auth).await else {
        // Not something dedupd knows: relay upstream's own answer, error
        // headers included.
        return relay_audited(server, call, repo, rev, &path).await;
    };
    let Some(entry) = found.snap.entries.iter().find(|e| e.path == path) else {
        if found.from_archive {
            return entry_not_found(repo, &found, &path);
        }
        return relay_audited(server, call, repo, rev, &path).await;
    };
    let extra = [
        ("x-repo-commit", found.snap.commit.clone()),
        ("etag", format!("\"{}\"", entry.etag())),
    ];
    if call.is_head() {
        return head_response(entry, &extra);
    }

    // In the store, or on the archive disk?
    let asked = entry.clone();
    let known = server
        .off(move |e| e.db().blob_for_entry(&asked))
        .await
        .unwrap_or_else(|e| {
            eprintln!("dedupd: looking for {path} in the store: {e:#}");
            None
        });

    // What the audit says about the file, before any of it is handed out.
    // A kept copy is judged from the store, also a small file that has no
    // LFS hash; the provider is asked for the start of a file only when
    // there is no copy and the provider can be reached (not when the
    // revision is only known from the archive).
    let url = if found.from_archive && known.is_none() {
        String::new()
    } else {
        server
            .engine
            .fetcher
            .resolve_url(repo, &found.snap.commit, &path)
    };
    let key = format!("{repo}@{}/{path}", found.snap.commit);
    let sha = known
        .as_ref()
        .map(|b| b.sha256.as_str())
        .or(entry.lfs_sha256.as_deref());
    if let Some(no) = server
        .refuses(
            key,
            &path,
            Some(entry.size),
            sha,
            Source { url: &url, auth },
            false,
        )
        .await
    {
        return no;
    }
    if let Some(blob) = known
        && let Some(served) =
            files::serve_stored(server, call, &blob.sha256, Some(blob.size), &extra).await
    {
        return served;
    }
    if found.from_archive {
        return plain(
            StatusCode::NOT_FOUND,
            format!("{repo} is not available upstream and {path} was never archived"),
        );
    }

    let Some(sha) = &entry.lfs_sha256 else {
        return fetch_small(server, call, entry, &url, &extra).await;
    };
    // A large file: stream it to the client and keep the bytes.
    match upstream(server, call, &url, true).await {
        Ok(resp) if matches!(resp.status().as_u16(), 200 | 206) => files::tee_response(
            server,
            call,
            resp,
            sha,
            Some("application/octet-stream"),
            &extra,
        ),
        other => relay_or_unreachable(server, call, other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xet_hashes_are_removed_everywhere() {
        let mut v =
            serde_json::json!([{"path": "a", "xetHash": "x", "lfs": {"oid": "o", "xetHash": "y"}}]);
        strip_xet(&mut v);
        assert_eq!(v, serde_json::json!([{"path": "a", "lfs": {"oid": "o"}}]));
    }

    #[test]
    fn a_model_named_like_an_api_word_is_read_as_a_name() {
        let main = || "main";
        let r = |s: &str| s.to_string();
        let cases = [
            ("org/repo", Asked::Model(r("org/repo"))),
            ("org/tree", Asked::Model(r("org/tree"))),
            ("org/refs", Asked::Model(r("org/refs"))),
            ("gpt2", Asked::Model(r("gpt2"))),
            ("org/tree/revision/abc", Asked::Info(r("org/tree"), "abc")),
            (
                "org/revision/tree/main/sub",
                Asked::Listing(r("org/revision"), "main", Some(r("sub"))),
            ),
            (
                "org/repo/tree/main",
                Asked::Listing(r("org/repo"), "main", Some(r(""))),
            ),
            (
                "org/paths-info/paths-info/main",
                Asked::Listing(r("org/paths-info"), "main", None),
            ),
            ("org/refs/refs", Asked::Refs(r("org/refs"))),
            ("gpt2/revision/main", Asked::Info(r("gpt2"), main())),
            (
                "gpt2/tree/main/tree",
                Asked::Listing(r("gpt2"), main(), Some(r("tree"))),
            ),
            ("org/repo/xet-read-token/main", Asked::Other),
            ("org/repo/a/b", Asked::Other),
        ];
        for (path, want) in cases {
            let rest: Vec<&str> = path.split('/').collect();
            assert_eq!(asked(&rest), want, "{path}");
        }
    }

    #[test]
    fn restricted_repositories_are_recognised() {
        assert!(!restricted(r#"{"gated": false, "private": false}"#));
        assert!(!restricted(r#"{}"#));
        assert!(restricted(r#"{"gated": "auto"}"#));
        assert!(restricted(r#"{"private": true}"#));
        // What cannot be read does not say the model is open.
        assert!(restricted("not json"));
        assert!(restricted("null"));
    }

    #[test]
    fn decodes_form_values() {
        assert_eq!(decode_query("a%2Fb+c.gguf"), "a/b c.gguf");
        assert_eq!(decode_query("100%"), "100%");
        // In a URL path a plus sign is part of the file name.
        assert_eq!(decode_path("a%20b+c.gguf"), "a b+c.gguf");
    }
}
