//! The request sequences `huggingface_hub` and Ollama send, replayed against
//! the front ends with a fake Hugging Face behind them.
#![cfg(target_os = "macos")]

#[path = "../../dedupd-core/tests/common/mod.rs"]
mod common;

use common::{COMMIT, REPO, Ranged, git_oid, sha256};
use dedupd_api::app::App;
use dedupd_api::daemon::{DaemonEvent, Setting, SettingChange, SettingValue};
use dedupd_api::hub::SearchQuery;
use dedupd_api::jobs::{FileStage, JobAction, JobKind, JobState};
use dedupd_api::library::{Cost, DecisionState, UpstreamState};
use dedupd_api::moves::{ModelMove, MoveKind};
use dedupd_core::Home;
use dedupd_core::config::Config;
use dedupd_core::ollama::MANIFEST_TYPE;
use dedupd_server::Server;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{method, path, path_regex};
use wiremock::{Mock, MockServer, ResponseTemplate};

const OLLAMA_UA: &str = "ollama/0.40.16 (arm64 darwin) Go/go1.24.0";

/// The header a caller of the control API sends.
const TOKEN_HEADER: &str = "x-dedupd-token";

struct Fixture {
    _dir: tempfile::TempDir,
    upstream: MockServer,
    server: Arc<Server>,
    base: String,
    http: reqwest::Client,
    weights: Vec<u8>,
    config: Vec<u8>,
    template: Vec<u8>,
    manifest: String,
}

async fn fixture() -> Fixture {
    fixture_with(false, None).await
}

/// The fixture with a daemon that holds a Hugging Face token of its own.
async fn fixture_with_token() -> Fixture {
    fixture_with(false, Some("owner-token")).await
}

/// The fixture with an archive folder on a disk that is attached.
async fn fixture_with_archive() -> Fixture {
    fixture_with(true, None).await
}

async fn fixture_with(archive: bool, token: Option<&str>) -> Fixture {
    fixture_built(archive, token, 0, None).await
}

/// The fixture whose weights have `slack` bytes after their last tensor.
async fn fixture_with_slack(slack: usize) -> Fixture {
    fixture_built(false, None, slack, None).await
}

/// The fixture whose Ollama template layer is `template`.
async fn fixture_with_template(template: &[u8]) -> Fixture {
    fixture_built(false, None, 0, Some(template.to_vec())).await
}

async fn fixture_built(
    archive: bool,
    token: Option<&str>,
    slack: usize,
    template: Option<Vec<u8>>,
) -> Fixture {
    let mut weights = common::gguf(300_000);
    weights.extend(vec![0xAAu8; slack]);
    let config = b"{\"a\":1}\n".to_vec();
    let ollama_config = b"{\"model_format\":\"gguf\"}".to_vec();
    let template: Vec<u8> =
        template.unwrap_or_else(|| (0..5000u32).map(|i| (i % 97) as u8).collect());
    let manifest = common::ollama_manifest(&ollama_config, &weights, &template);

    let upstream = MockServer::start().await;
    let info = json!({
        "sha": COMMIT, "id": REPO, "gated": false, "private": false,
        "pipeline_tag": "text-generation",
        "tags": ["gguf", "text-generation", "license:apache-2.0", "base_model:org/Base"],
        "downloads": 1200, "likes": 7,
        "lastModified": "2026-01-02T03:04:05.000Z",
        "gguf": {"total": 134515008u64, "architecture": "llama", "context_length": 8192},
        "siblings": [
            {"rfilename": "model.gguf", "blobId": "pointer", "size": weights.len(),
             "lfs": {"sha256": sha256(&weights), "size": weights.len(), "pointerSize": 134}},
            {"rfilename": "sub/config.json", "blobId": git_oid(&config), "size": config.len()}
        ]
    });
    for p in [
        format!("/api/models/{REPO}/revision/main"),
        format!("/api/models/{REPO}"),
    ] {
        Mock::given(method("GET"))
            .and(path(p))
            .respond_with(ResponseTemplate::new(200).set_body_json(info.clone()))
            .mount(&upstream)
            .await;
    }
    let tree = json!([
        {"type": "directory", "path": "sub", "oid": "d", "size": 0},
        {"type": "file", "path": "model.gguf", "size": weights.len(), "oid": "pointer",
         "lfs": {"oid": sha256(&weights), "size": weights.len(), "pointerSize": 134},
         "xetHash": "feedface"},
        {"type": "file", "path": "sub/config.json", "size": config.len(), "oid": git_oid(&config)}
    ]);
    // The first page of a listing names a next page; the cursor page is empty.
    Mock::given(method("GET"))
        .and(path_regex(format!(
            "^/api/models/{REPO}/tree/(main|{COMMIT})$"
        )))
        .and(wiremock::matchers::query_param("cursor", "zzz"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&upstream)
        .await;
    Mock::given(method("GET"))
        .and(path_regex(format!(
            "^/api/models/{REPO}/tree/(main|{COMMIT})$"
        )))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "link",
                    format!(
                        r#"<{}/api/models/{REPO}/tree/{COMMIT}?cursor=zzz>; rel="next", <https://cas.example/t>; rel="xet-auth""#,
                        upstream.uri()
                    )
                    .as_str(),
                )
                .insert_header("x-xet-hash", "feedface")
                .set_body_json(tree),
        )
        .mount(&upstream)
        .await;
    for (file, body) in [("model.gguf", &weights), ("sub/config.json", &config)] {
        Mock::given(method("GET"))
            .and(path(format!("/{REPO}/resolve/{COMMIT}/{file}")))
            .respond_with(Ranged(body.clone()))
            .mount(&upstream)
            .await;
    }
    Mock::given(method("GET"))
        .and(path(format!("/v2/{REPO}/manifests/latest")))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "content-type",
                    "application/vnd.docker.distribution.manifest.v2+json",
                )
                .set_body_string(manifest.clone()),
        )
        .mount(&upstream)
        .await;
    for body in [&ollama_config, &template, &weights] {
        Mock::given(method("GET"))
            .and(path(format!("/v2/{REPO}/blobs/sha256:{}", sha256(body))))
            .respond_with(Ranged(body.clone()))
            .mount(&upstream)
            .await;
    }

    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let settings = Config {
        archive: archive.then(|| dir.path().join("trunk/dedupd")),
        ..Config::default()
    };
    if archive {
        std::fs::create_dir_all(dir.path().join("trunk")).unwrap();
    }
    let engine = common::engine_with_token(
        &home,
        &upstream.uri(),
        &dir.path().join("apps"),
        settings.archive_home(),
        token,
    );
    // The sources of the program as it is released.
    let modelscope = dedupd_provider_modelscope::ModelScope::new(&upstream.uri()).unwrap();
    let engine = common::with_provider(engine, modelscope);
    let server = Server::new(engine, settings, home).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(dedupd_server::serve(
        server.clone(),
        listener,
        std::future::pending(),
    ));
    let http = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    Fixture {
        _dir: dir,
        upstream,
        server,
        base,
        http,
        weights,
        config,
        template,
        manifest,
    }
}

/// The daemon of the fixture as its own command line and the app address it.
fn daemon_of(fx: &Fixture) -> dedupd_client::Daemon {
    dedupd_client::Daemon {
        address: fx.base.trim_start_matches("http://").to_string(),
        home: fx.server.home.root().to_string_lossy().into_owned(),
    }
}

async fn wait_for_store(fx: &Fixture, sha: &str) {
    for _ in 0..200 {
        if fx.server.engine.store.contains(sha) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("{sha} never reached the store");
}

async fn upstream_hits(fx: &Fixture, suffix: &str) -> usize {
    fx.upstream
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with(suffix))
        .count()
}

/// Take Hugging Face away: every request now gets the Hub's "not found".
async fn remove_upstream(fx: &Fixture) {
    fx.upstream.reset().await;
    Mock::given(path_regex(".*"))
        .respond_with(
            ResponseTemplate::new(404)
                .insert_header("x-error-code", "RepoNotFound")
                .insert_header("x-error-message", "Repository not found"),
        )
        .mount(&fx.upstream)
        .await;
    fx.server.forget_refs();
}

/// Hugging Face is out of reach: every request gets a server error.
async fn upstream_down(fx: &Fixture) {
    fx.upstream.reset().await;
    Mock::given(path_regex(".*"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&fx.upstream)
        .await;
    fx.server.forget_refs();
}

#[tokio::test]
async fn a_gated_model_is_not_served_from_the_kept_copy_without_asking() {
    for gated in [false, true] {
        let fx = fixture().await;
        let snap = dedupd_provider::Snapshot {
            commit: COMMIT.into(),
            info_json: json!({"sha": COMMIT, "id": REPO, "gated": if gated { json!("manual") } else { json!(false) }})
                .to_string(),
            tree_json: "[]".into(),
            entries: vec![],
        };
        {
            let mut db = fx.server.engine.db();
            let id = db.archive_snapshot("hf", REPO, "main", &snap).unwrap();
            db.save_manifest(id, "latest", "", MANIFEST_TYPE, &fx.manifest)
                .unwrap();
        }
        upstream_down(&fx).await;
        let get = |p: String| fx.http.get(format!("{}{p}", fx.base)).send();
        let info = get(format!("/api/models/{REPO}/revision/main"))
            .await
            .unwrap();
        let manifest = get(format!("/v2/{REPO}/manifests/latest")).await.unwrap();
        let served = (info.status() == 200, manifest.status() == 200);
        // An open model is answered from what is kept; a gated one waits
        // until the Hub can say whether this client may have it.
        assert_eq!(served, (!gated, !gated), "gated: {gated}");
    }
}

#[tokio::test]
async fn a_gated_model_pulled_only_by_ollama_is_not_served_without_asking() {
    let fx = fixture().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"sha": COMMIT, "id": REPO, "gated": "manual"})),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    let manifest = || {
        fx.http
            .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
            .send()
    };
    assert_eq!(manifest().await.unwrap().status(), 200);
    // The registry keeps the model's Hub info beside the manifest, which
    // says the model is gated.
    wait_for_info(&fx).await;
    upstream_down(&fx).await;
    assert_ne!(manifest().await.unwrap().status(), 200);
}

#[tokio::test]
async fn a_gated_models_stored_layer_is_not_served_without_asking() {
    let fx = fixture().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"sha": COMMIT, "id": REPO, "gated": "manual"})),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    let sha = sha256(&fx.template);
    let asked = format!("/v2/{REPO}/blobs/sha256:{sha}");
    let direct = format!("{}/dedupd/blob/sha256:{sha}?repo={REPO}", fx.base);
    let whole = || fx.http.get(&direct).header("range", "bytes=0-").send();
    let head = || fx.http.head(format!("{}{asked}", fx.base)).send();

    // The model comes in through the registry and its layer is stored.
    let manifest = format!("{}/v2/{REPO}/manifests/latest", fx.base);
    assert_eq!(fx.http.get(&manifest).send().await.unwrap().status(), 200);
    assert_eq!(whole().await.unwrap().bytes().await.unwrap(), fx.template);
    wait_for_store(&fx, &sha).await;
    wait_for_info(&fx).await;

    // While the Hub says yes, the stored copy answers. The Hub's yes is a
    // redirect to its download server, whose address is made for a GET and
    // refuses anything else: the Hub's own answer decides, and the redirect
    // is not followed (the address here answers nothing at all).
    Mock::given(method("HEAD"))
        .and(path(&asked))
        .respond_with(
            ResponseTemplate::new(307).insert_header("location", "http://127.0.0.1:1/signed"),
        )
        .with_priority(2)
        .mount(&fx.upstream)
        .await;
    let before = upstream_hits(&fx, &asked).await;
    for _ in 0..3 {
        let served = whole().await.unwrap();
        assert_eq!(served.status(), 206);
        assert_eq!(served.bytes().await.unwrap(), fx.template);
    }
    // The Hub was asked once for the three parts, and no bytes were
    // fetched again.
    let asked_about = fx.upstream.received_requests().await.unwrap();
    let asked_about: Vec<_> = asked_about[..]
        .iter()
        .filter(|r| r.url.path() == asked)
        .skip(before)
        .map(|r| r.method.to_string())
        .collect();
    assert_eq!(asked_about, ["HEAD"]);
    // A yes stands for a minute; from here on the Hub is asked each time.
    fx.server.forget_refs();

    // The Hub says no: holding the bytes is not reason enough.
    Mock::given(method("HEAD"))
        .and(path(&asked))
        .respond_with(
            ResponseTemplate::new(401).insert_header("www-authenticate", "Bearer realm=\"x\""),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    let no = whole().await.unwrap();
    assert_eq!(no.status(), 401);
    // Ollama refuses a challenge that names another host.
    assert!(no.headers().get("www-authenticate").is_none());
    assert!(no.bytes().await.unwrap().is_empty());
    assert_eq!(head().await.unwrap().status(), 401);
    fx.server.forget_refs();
    // Nor under no name, or under a name that is not a model's.
    for name in ["", "..%2F.."] {
        let nameless = format!("{}/dedupd/blob/sha256:{sha}?repo={name}", fx.base);
        let got = fx.http.get(&nameless).send().await.unwrap();
        assert_eq!(got.status(), 404, "{name:?}");
    }
    // Nor while the Hub cannot be asked.
    upstream_down(&fx).await;
    assert_eq!(whole().await.unwrap().status(), 503);
}

/// Wait until the registry has kept the model's Hub info.
async fn wait_for_info(fx: &Fixture) {
    for _ in 0..300 {
        if matches!(
            fx.server.engine.db().archived("hf", REPO, "main"),
            Ok(Some(_))
        ) {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the model's Hub info was not kept");
}

#[tokio::test]
async fn a_model_whose_hub_info_could_not_be_kept_is_not_served_without_asking() {
    let fx = fixture().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(ResponseTemplate::new(503))
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    let manifest = || {
        fx.http
            .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
            .send()
    };
    assert_eq!(manifest().await.unwrap().status(), 200);
    // The registry has asked the Hub for the info. Every answer it can get
    // from now on is a failure, so nothing is ever kept, however long the
    // background read takes.
    for _ in 0..300 {
        if upstream_hits(&fx, "/revision/main").await > 0 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(upstream_hits(&fx, "/revision/main").await > 0);
    // Nothing says whether the model is gated: it waits for the Hub.
    upstream_down(&fx).await;
    assert_ne!(manifest().await.unwrap().status(), 200);
}

#[tokio::test]
async fn the_hub_info_is_read_with_the_clients_own_token() {
    let fx = fixture().await;
    // Only the client's token may read this gated model's info.
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .and(wiremock::matchers::header(
            "authorization",
            "Bearer client-token",
        ))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"sha": COMMIT, "id": REPO, "gated": "manual"})),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(2)
        .mount(&fx.upstream)
        .await;
    let got = fx
        .http
        .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
        .header("authorization", "Bearer client-token")
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), 200);
    wait_for_info(&fx).await;
    let kept = fx.server.engine.db().archived("hf", REPO, "main").unwrap();
    assert!(kept.unwrap().1.info_json.contains("manual"));
}

#[tokio::test]
async fn a_revision_with_a_slash_is_kept_and_answered_when_the_hub_is_away() {
    let fx = fixture().await;
    // As `huggingface_hub` writes `refs/pr/3` into the address, and as the
    // daemon asks the provider for it.
    let asked = format!("/api/models/{REPO}/revision/refs%2Fpr%2F3");
    Mock::given(method("GET"))
        .and(path(asked.as_str()))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "sha": COMMIT, "id": REPO, "gated": false, "private": false,
        })))
        .mount(&fx.upstream)
        .await;
    let get = || async {
        let resp = fx
            .http
            .get(format!("{}{asked}", fx.base))
            .send()
            .await
            .unwrap();
        (resp.status().as_u16(), resp.json::<Value>().await.ok())
    };
    let (status, info) = get().await;
    assert_eq!(status, 200);
    assert_eq!(info.unwrap()["sha"], COMMIT);
    // Kept, a moment after the answer, under its own name and not under
    // the address's spelling of it.
    let kept = || {
        fx.server
            .engine
            .db()
            .archived(dedupd_core::db::PROVIDER_HF, REPO, "refs/pr/3")
            .unwrap()
            .is_some()
    };
    for _ in 0..500 {
        if kept() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(kept(), "the revision was not kept");

    upstream_down(&fx).await;
    let (status, info) = get().await;
    assert_eq!(status, 200);
    assert_eq!(info.unwrap()["sha"], COMMIT);
}

#[tokio::test]
async fn hub_client_download_sequence_then_offline() {
    let fx = fixture().await;
    let weights_sha = sha256(&fx.weights);
    let url = |p: &str| format!("{}{p}", fx.base);

    // The listing loses its Xet hashes, and pagination points back at us.
    let resp = fx
        .http
        .get(url(&format!("/api/models/{REPO}/tree/main?recursive=true")))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);
    assert!(resp.headers().get("x-xet-hash").is_none());
    assert_eq!(
        resp.headers().get("link").unwrap().to_str().unwrap(),
        format!(
            r#"<{}/api/models/{REPO}/tree/{COMMIT}?cursor=zzz>; rel="next""#,
            fx.base
        )
    );
    let tree: Value = resp.json().await.unwrap();
    assert_eq!(tree.as_array().unwrap().len(), 3);
    assert!(!tree.to_string().contains("xetHash"));
    assert_eq!(tree[1]["lfs"]["oid"], weights_sha);

    // HEAD is answered here, with the names the client's cache needs.
    let head = fx
        .http
        .head(url(&format!("/{REPO}/resolve/main/model.gguf")))
        .send()
        .await
        .unwrap();
    assert_eq!(head.status(), 200);
    assert!(head.headers().get("location").is_none());
    assert_eq!(head.headers()["x-repo-commit"], COMMIT);
    assert_eq!(
        head.headers()["etag"],
        format!("\"{weights_sha}\"").as_str()
    );
    assert_eq!(
        head.headers()["content-length"],
        fx.weights.len().to_string().as_str()
    );

    // A small file is fetched, checked and served; its etag is the git id.
    let small = fx
        .http
        .get(url(&format!("/{REPO}/resolve/{COMMIT}/sub/config.json")))
        .send()
        .await
        .unwrap();
    assert_eq!(
        small.headers()["etag"],
        format!("\"{}\"", git_oid(&fx.config)).as_str()
    );
    assert_eq!(small.bytes().await.unwrap(), fx.config);

    // The weights stream through, and the store keeps them.
    let big = fx
        .http
        .get(url(&format!("/{REPO}/resolve/{COMMIT}/model.gguf")))
        .send()
        .await
        .unwrap();
    assert_eq!(big.status(), 200);
    assert_eq!(big.bytes().await.unwrap(), fx.weights);
    wait_for_store(&fx, &weights_sha).await;
    // The audit's look at the start of the file, and the download.
    assert_eq!(upstream_hits(&fx, "/model.gguf").await, 2);

    // From now on the store answers, ranges included.
    let part = fx
        .http
        .get(url(&format!("/{REPO}/resolve/main/model.gguf")))
        .header("range", "bytes=10-19")
        .send()
        .await
        .unwrap();
    assert_eq!(part.status(), 206);
    assert_eq!(
        part.headers()["content-range"],
        format!("bytes 10-19/{}", fx.weights.len()).as_str()
    );
    assert_eq!(part.bytes().await.unwrap(), fx.weights[10..20]);
    // Still the audit's look and the download: the store answered.
    assert_eq!(upstream_hits(&fx, "/model.gguf").await, 2);

    // The repository is removed upstream. Everything a client needs for the
    // archived model still works; anything else gets the Hub's own error.
    remove_upstream(&fx).await;
    let info: Value = fx
        .http
        .get(url(&format!("/api/models/{REPO}/revision/main")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(info["sha"], COMMIT);
    let tree: Value = fx
        .http
        .get(url(&format!("/api/models/{REPO}/tree/main?recursive=true")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(tree.as_array().unwrap().len(), 3);
    assert!(!tree.to_string().contains("xetHash"));
    let top: Value = fx
        .http
        .get(url(&format!("/api/models/{REPO}/tree/main")))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(top.as_array().unwrap().len(), 2);
    let paths: Value = fx
        .http
        .post(url(&format!("/api/models/{REPO}/paths-info/{COMMIT}")))
        .header("content-type", "application/x-www-form-urlencoded")
        .body("paths=sub%2Fconfig.json&expand=false")
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(paths.as_array().unwrap().len(), 1);
    assert_eq!(paths[0]["path"], "sub/config.json");

    let head = fx
        .http
        .head(url(&format!("/{REPO}/resolve/main/model.gguf")))
        .send()
        .await
        .unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["x-repo-commit"], COMMIT);
    let again = fx
        .http
        .get(url(&format!("/{REPO}/resolve/main/model.gguf")))
        .send()
        .await
        .unwrap();
    assert_eq!(again.bytes().await.unwrap(), fx.weights);
    let missing = fx
        .http
        .head(url(&format!("/{REPO}/resolve/main/nope.bin")))
        .send()
        .await
        .unwrap();
    assert_eq!(missing.status(), 404);
    assert_eq!(missing.headers()["x-error-code"], "EntryNotFound");

    // A repository that was never archived: the Hub's answer, verbatim.
    let other = fx
        .http
        .head(url("/org/never-seen/resolve/main/model.gguf"))
        .send()
        .await
        .unwrap();
    assert_eq!(other.status(), 404);
    assert_eq!(other.headers()["x-error-code"], "RepoNotFound");
    assert_eq!(other.headers()["x-error-message"], "Repository not found");
}

#[tokio::test]
async fn ollama_pull_sequence_then_offline() {
    let fx = fixture().await;
    let url = |p: &str| format!("{}{p}", fx.base);
    let template_sha = sha256(&fx.template);

    assert_eq!(fx.http.get(url("/v2/")).send().await.unwrap().status(), 200);

    let m = fx
        .http
        .get(url(&format!("/v2/{REPO}/manifests/latest")))
        .header("user-agent", OLLAMA_UA)
        .send()
        .await
        .unwrap();
    assert_eq!(m.status(), 200);
    assert_eq!(
        m.headers()["docker-content-digest"],
        format!("sha256:{}", sha256(fx.manifest.as_bytes())).as_str()
    );
    assert_eq!(m.text().await.unwrap(), fx.manifest);

    // Without Range, Ollama must be redirected: it takes the target as the
    // download URL.
    let blob = format!("/v2/{REPO}/blobs/sha256:{template_sha}");
    let first = fx.http.get(url(&blob)).send().await.unwrap();
    assert_eq!(first.status(), 307);
    let location = first.headers()["location"].to_str().unwrap().to_string();
    // Ollama only treats a redirect to another hostname as the download
    // URL, so the target is this server under its other loopback name.
    assert_eq!(
        location,
        format!(
            "{}/dedupd/blob/sha256:{template_sha}?repo={REPO}",
            fx.base.replace("127.0.0.1", "localhost")
        )
    );
    let location = location.replace("localhost", "127.0.0.1");

    // It then downloads parts in parallel. Once every byte has passed
    // through, the layer is in the store.
    let size = fx.template.len();
    let (a, b) = tokio::join!(
        fx.http
            .get(&location)
            .header("range", format!("bytes=2000-{}", size - 1))
            .send(),
        fx.http
            .get(&location)
            .header("range", "bytes=0-1999")
            .send(),
    );
    let (a, b) = (a.unwrap(), b.unwrap());
    assert_eq!((a.status().as_u16(), b.status().as_u16()), (206, 206));
    assert_eq!(a.bytes().await.unwrap(), fx.template[2000..]);
    assert_eq!(b.bytes().await.unwrap(), fx.template[..2000]);
    wait_for_store(&fx, &template_sha).await;
    // The model's Hub info is kept beside the manifest: it says the model
    // is open, so the manifest can be served without asking.
    wait_for_info(&fx).await;

    // Hugging Face goes away: the manifest and the layer are still served.
    remove_upstream(&fx).await;
    let m = fx
        .http
        .get(url(&format!("/v2/{REPO}/manifests/latest")))
        .header("user-agent", OLLAMA_UA)
        .send()
        .await
        .unwrap();
    assert_eq!(m.text().await.unwrap(), fx.manifest);
    let head = fx.http.head(url(&blob)).send().await.unwrap();
    assert_eq!(head.status(), 200);
    assert_eq!(head.headers()["content-length"], size.to_string().as_str());
    let whole = fx.http.get(&location).send().await.unwrap();
    assert_eq!(whole.status(), 200);
    assert_eq!(whole.bytes().await.unwrap(), fx.template);
    let unknown = fx
        .http
        .get(url("/v2/org/never-seen/manifests/latest"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 404);
    // The Hub says 401 for a repository that is gone when the request has
    // no token. For a model known to be open that means "gone": the kept
    // manifest still answers, as it does for the Hub API.
    fx.upstream.reset().await;
    Mock::given(path_regex(".*"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&fx.upstream)
        .await;
    fx.server.forget_refs();
    let m = fx
        .http
        .get(url(&format!("/v2/{REPO}/manifests/latest")))
        .header("user-agent", OLLAMA_UA)
        .send()
        .await
        .unwrap();
    assert_eq!(m.status(), 200);
    assert_eq!(m.text().await.unwrap(), fx.manifest);
    let unknown = fx
        .http
        .get(url("/v2/org/never-seen/manifests/latest"))
        .send()
        .await
        .unwrap();
    assert_eq!(unknown.status(), 401);
}

/// What the mock upstream was sent as `Authorization` for each request whose
/// path ends in `suffix`.
async fn upstream_auth(fx: &Fixture, suffix: &str) -> Vec<Option<String>> {
    fx.upstream
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|r| r.url.path().ends_with(suffix))
        .map(|r| {
            r.headers
                .get("authorization")
                .map(|v| v.to_str().unwrap().to_string())
        })
        .collect()
}

#[tokio::test]
async fn the_daemons_token_is_lent_only_to_read_a_model() {
    let fx = fixture_with_token().await;
    Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({})))
        .with_priority(250)
        .mount(&fx.upstream)
        .await;
    let owner = Some("Bearer owner-token".to_string());

    // The rest of the Hub: the account, datasets, spaces, anything unknown.
    for other in [
        "/api/whoami-v2",
        "/api/models",
        "/api/models/org/repo/discussions",
        "/api/models/org/repo/xet-write-token/main",
        "/api/datasets/org/data",
        "/datasets/org/data/resolve/main/f",
        "/spaces/org/space",
        "/somewhere/else/entirely",
    ] {
        fx.http
            .get(format!("{}{other}", fx.base))
            .send()
            .await
            .unwrap();
        assert_eq!(upstream_auth(&fx, other).await, [None], "{other}");
    }
    // A request that changes something, also on a model's path.
    let commit = format!("/api/models/{REPO}/commit/main");
    fx.http
        .post(format!("{}{commit}", fx.base))
        .body("{}")
        .send()
        .await
        .unwrap();
    assert_eq!(upstream_auth(&fx, &commit).await, [None]);
    // A client with a token of its own keeps it, here too.
    fx.http
        .get(format!("{}/api/whoami-v2", fx.base))
        .header("authorization", "Bearer client-token")
        .send()
        .await
        .unwrap();
    assert_eq!(
        upstream_auth(&fx, "/api/whoami-v2").await[1],
        Some("Bearer client-token".into())
    );

    // Reading a model: Ollama has no token of its own for a gated one.
    fx.http
        .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
        .header("user-agent", OLLAMA_UA)
        .send()
        .await
        .unwrap();
    assert_eq!(upstream_auth(&fx, "/manifests/latest").await[0], owner);
    let about = format!("/api/models/{REPO}/xet-read-token/main");
    fx.http
        .get(format!("{}{about}", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(upstream_auth(&fx, &about).await, [owner]);
}

#[tokio::test]
async fn no_route_answers_a_web_page_or_another_name() {
    let fx = fixture().await;
    let port = fx.base.rsplit_once(':').unwrap().1.to_string();
    for route in [
        "/dedupd/v1/status".to_string(),
        format!("/api/models/{REPO}"),
        format!("/{REPO}/resolve/main/sub/config.json"),
        format!("/v2/{REPO}/manifests/latest"),
        "/api/whoami-v2".to_string(),
    ] {
        let url = format!("{}{route}", fx.base);
        // A page on another site: the browser says where it came from.
        let page = fx
            .http
            .get(&url)
            .header("origin", "https://evil.example")
            .send()
            .await
            .unwrap();
        assert_eq!(page.status(), 403, "{route}");
        // A page whose own name was pointed at this Mac sends no Origin,
        // but asks for itself.
        let rebound = fx
            .http
            .get(&url)
            .header("host", format!("evil.example:{port}"))
            .send()
            .await
            .unwrap();
        assert_eq!(rebound.status(), 421, "{route}");
        // The loopback names are the daemon's own.
        for name in ["localhost", "127.0.0.1", "[::1]"] {
            let ours = fx
                .http
                .get(&url)
                .header("host", format!("{name}:{port}"))
                .send()
                .await
                .unwrap();
            assert!(
                !matches!(ours.status().as_u16(), 403 | 421),
                "{route} as {name}"
            );
        }
    }
    // Nothing a refused request asked for went upstream.
    assert_eq!(upstream_hits(&fx, "/api/whoami-v2").await, 3);
}

#[tokio::test]
async fn control_api_is_closed_to_web_pages() {
    let fx = fixture().await;
    let status = format!("{}/dedupd/v1/status", fx.base);
    let ok: Value = fx
        .http
        .get(&status)
        .header(TOKEN_HEADER, fx.server.caller.value())
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(ok["store_files"], 0);
    // The client the command line and the app use speaks the same API.
    let (a, b) = (daemon_of(&fx), daemon_of(&fx));
    let seen = tokio::task::spawn_blocking(move || dedupd_client::status(a))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(seen.store_files, 0);
    assert_eq!(seen.version, dedupd_api::VERSION);
    let pulled = tokio::task::spawn_blocking(move || {
        dedupd_client::pull(
            b,
            REPO.into(),
            vec![App::Bionic],
            vec![],
            false,
            JobKind::Download,
        )
    })
    .await
    .unwrap()
    .unwrap();
    assert_eq!((pulled.files, pulled.downloaded), (2, 2));
    assert_eq!(pulled.placed[0].app, App::Bionic);
    assert_eq!(pulled.placed[0].cloned, 2);
    let nobody = tokio::task::spawn_blocking(|| {
        dedupd_client::status(dedupd_client::Daemon {
            address: "127.0.0.1:1".into(),
            home: "/nonexistent/dedupd-home".into(),
        })
    })
    .await
    .unwrap();
    assert!(matches!(
        nobody,
        Err(dedupd_client::ClientError::NotRunning { .. })
    ));

    let blocked = fx
        .http
        .get(&status)
        .header(TOKEN_HEADER, fx.server.caller.value())
        .header("origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 403);
    // Discover is behind the same guard.
    let search = format!("{}/dedupd/v1/hub/search?q=repo", fx.base);
    let blocked = fx
        .http
        .get(&search)
        .header(TOKEN_HEADER, fx.server.caller.value())
        .header("origin", "https://evil.example")
        .send()
        .await
        .unwrap();
    assert_eq!(blocked.status(), 403);
}

#[tokio::test]
async fn the_control_api_asks_for_the_token_in_the_home() {
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture().await;
    let file = fx.server.home.control_token_path();
    // The file is the owner's alone, and holds the token the server wants.
    let mode = std::fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        fx.server.caller.value()
    );

    // Every kind of control route refuses a caller without it, or with
    // another, before it does anything.
    let wrong = "0".repeat(64);
    for path in ["status", "config", "events", "hub/search?q=repo", "models"] {
        let url = format!("{}/dedupd/v1/{path}", fx.base);
        for sent in [None, Some(""), Some(wrong.as_str()), Some("short")] {
            let mut req = fx.http.get(&url);
            if let Some(token) = sent {
                req = req.header(TOKEN_HEADER, token);
            }
            let answer = req.send().await.unwrap();
            assert_eq!(answer.status(), 401, "{path} with {sent:?}");
            let text = answer.text().await.unwrap();
            assert!(!text.contains(fx.server.caller.value()), "{text}");
        }
    }
    // A change of settings is refused too, and changes nothing.
    let before = fx.server.home.config_path().exists();
    let put = fx
        .http
        .put(format!("{}/dedupd/v1/config", fx.base))
        .json(&json!({ "hf_endpoint": "http://127.0.0.1:9" }))
        .send()
        .await
        .unwrap();
    assert_eq!(put.status(), 401);
    assert_eq!(fx.server.home.config_path().exists(), before);

    // The token is not taken from Authorization, which is the owner's
    // Hugging Face token on other routes.
    let answer = fx
        .http
        .get(format!("{}/dedupd/v1/status", fx.base))
        .bearer_auth(fx.server.caller.value())
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 401);

    // The right one is taken.
    let answer = fx
        .http
        .get(format!("{}/dedupd/v1/status", fx.base))
        .header(TOKEN_HEADER, fx.server.caller.value())
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 200);

    // The client reads the file itself, and says a refusal in its own word.
    let right = daemon_of(&fx);
    let status = tokio::task::spawn_blocking(move || dedupd_client::status(right))
        .await
        .unwrap();
    assert!(status.is_ok(), "{status:?}");
    let elsewhere = dedupd_client::Daemon {
        home: "/nonexistent/dedupd-home".into(),
        ..daemon_of(&fx)
    };
    let refused = tokio::task::spawn_blocking(move || dedupd_client::status(elsewhere))
        .await
        .unwrap();
    assert!(
        matches!(refused, Err(dedupd_client::ClientError::NotTrusted { .. })),
        "{refused:?}"
    );
}

#[tokio::test]
async fn the_routes_of_the_apps_ask_for_no_token() {
    let fx = fixture().await;
    for path in ["/v2", "/api/whoami-v2"] {
        let answer = fx
            .http
            .get(format!("{}{path}", fx.base))
            .send()
            .await
            .unwrap();
        assert_ne!(answer.status(), 401, "{path}");
    }
}

#[tokio::test]
async fn each_start_of_the_daemon_has_a_token_of_its_own() {
    let fx = fixture().await;
    let first = fx.server.caller.value().to_string();
    // A second server on the same home, as after a restart.
    let again = Server::new(
        fx.server.engine.clone(),
        fx.server.config.clone(),
        fx.server.home.clone(),
    )
    .unwrap();
    assert_ne!(again.caller.value(), first);
    assert_eq!(
        std::fs::read_to_string(fx.server.home.control_token_path()).unwrap(),
        again.caller.value()
    );
    // What was left of writing it is gone.
    let left: Vec<_> = std::fs::read_dir(fx.server.home.root())
        .unwrap()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    assert!(dedupd_api::access::is_token(&first));
}

#[tokio::test]
async fn a_model_an_app_downloaded_itself_is_shared_by_the_next_pass() {
    use dedupd_server::daemon;
    let fx = fixture().await;
    let dirs = fx.server.engine.dirs.clone();
    let zero = Duration::ZERO;

    // Bionic downloads the repository on its own, past the daemon.
    let bionic = dirs.bionic.join(REPO);
    std::fs::create_dir_all(bionic.join("sub")).unwrap();
    std::fs::write(bionic.join("model.gguf"), &fx.weights).unwrap();
    std::fs::write(bionic.join("sub/config.json"), &fx.config).unwrap();

    // Not yet settled: a download may still be writing.
    let early = daemon::pass_with(&fx.server, Duration::from_secs(3600), zero)
        .await
        .unwrap();
    assert_eq!(early.adopted, 0);

    let first = daemon::pass_with(&fx.server, zero, zero).await.unwrap();
    assert_eq!((first.adopted, first.errors.len()), (2, 0));
    assert!(fx.server.engine.store.contains(&sha256(&fx.weights)));

    // The Hugging Face client can now get the model from the daemon without
    // any download from upstream.
    let got = fx
        .http
        .get(format!("{}/{REPO}/resolve/main/model.gguf", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(got.bytes().await.unwrap(), fx.weights);
    assert_eq!(upstream_hits(&fx, "/model.gguf").await, 0);

    // Ollama then pulls the same model itself and writes a second copy of
    // the weights. The next pass replaces that copy with a clone.
    let blob = dirs
        .ollama
        .join(format!("blobs/sha256-{}", sha256(&fx.weights)));
    std::fs::create_dir_all(blob.parent().unwrap()).unwrap();
    std::fs::write(&blob, &fx.weights).unwrap();
    let manifest = dirs
        .ollama
        .join("manifests/hf.co")
        .join(REPO)
        .join("latest");
    std::fs::create_dir_all(manifest.parent().unwrap()).unwrap();
    std::fs::write(&manifest, &fx.manifest).unwrap();
    let ino = std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&blob).unwrap());

    let second = daemon::pass_with(&fx.server, zero, zero).await.unwrap();
    assert_eq!((second.adopted, second.reclaimed), (1, 1));
    assert_eq!(second.reclaimed_bytes, fx.weights.len() as u64);
    assert_ne!(
        std::os::unix::fs::MetadataExt::ino(&std::fs::metadata(&blob).unwrap()),
        ino
    );
    assert_eq!(std::fs::read(&blob).unwrap(), fx.weights);

    // The manifest Ollama wrote is archived, and an idle pass does nothing.
    let quiet = daemon::pass_with(&fx.server, zero, zero).await.unwrap();
    assert_eq!((quiet.adopted, quiet.reclaimed, quiet.forgotten), (0, 0, 0));
    remove_upstream(&fx).await;
    let m = fx
        .http
        .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(m.text().await.unwrap(), fx.manifest);

    // The model is deleted in Bionic: forgotten there, kept in the store.
    std::fs::remove_dir_all(&bionic).unwrap();
    let after = daemon::pass_with(&fx.server, zero, zero).await.unwrap();
    assert_eq!(after.forgotten, 2);
    assert!(fx.server.engine.store.contains(&sha256(&fx.weights)));
}

#[tokio::test]
async fn a_download_a_client_left_part_of_the_way_is_swept() {
    let fx = fixture().await;
    let sha = sha256(&fx.template);
    let layer = format!("{}/dedupd/blob/sha256:{sha}?repo={REPO}", fx.base);
    let kept = || {
        std::fs::read_dir(fx.server.home.tmp_dir())
            .map(|dir| {
                dir.flatten()
                    .filter(|e| e.file_name().to_string_lossy().ends_with(".asm"))
                    .count()
            })
            .unwrap_or(0)
    };

    // Asking only for the headers starts no copy.
    fx.http.head(&layer).send().await.unwrap();
    assert_eq!((fx.server.assemblies_open(), kept()), (0, 0));

    // One part of the layer, and then the client goes away.
    let part = fx
        .http
        .get(&layer)
        .header("range", "bytes=0-1999")
        .send()
        .await
        .unwrap();
    assert_eq!(part.bytes().await.unwrap().len(), 2000);
    assert_eq!((fx.server.assemblies_open(), kept()), (1, 1));

    // Still fresh: the pass leaves it. Once idle, it and its file go. The
    // daemon's side of the part ends a moment after the client has its
    // bytes, and only then is the assembly idle.
    assert_eq!(fx.server.drop_idle_assemblies(Duration::from_secs(60)), 0);
    let mut swept = 0;
    for _ in 0..500 {
        swept = fx.server.drop_idle_assemblies(Duration::ZERO);
        if swept == 1 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(swept, 1);
    assert_eq!((fx.server.assemblies_open(), kept()), (0, 0));

    // The layer can still be downloaded whole afterwards.
    let whole = fx
        .http
        .get(&layer)
        .header("range", "bytes=0-")
        .send()
        .await
        .unwrap();
    assert_eq!(whole.bytes().await.unwrap(), fx.template);
    wait_for_store(&fx, &sha).await;
    // The file is in the store a moment before its assembly is let go.
    for _ in 0..500 {
        if (fx.server.assemblies_open(), kept()) == (0, 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!((fx.server.assemblies_open(), kept()), (0, 0));
}

#[tokio::test]
async fn a_restart_does_not_wait_for_a_pull_that_is_waiting() {
    let fx = fixture().await;
    // So slow that the download is still going when the restart is asked.
    fx.server.engine.governor.configure(8, 1_000);
    let ask = json!({"model": REPO, "apps": []});
    let (pulling, restarting) = tokio::join!(control(&fx, "POST", "pull", Some(ask)), async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        fx.server.shutdown.cancel();
    });
    let ((status, said), ()) = (pulling, restarting);
    assert_eq!(status, 503, "{said}");
    assert!(
        said["error"].as_str().unwrap().contains("restarting"),
        "{said}"
    );
}

/// Ask the control API and read the answer as JSON.
async fn control(fx: &Fixture, verb: &str, path: &str, body: Option<Value>) -> (u16, Value) {
    let url = format!("{}/dedupd/v1/{path}", fx.base);
    let req = match verb {
        "GET" => fx.http.get(url),
        "PUT" => fx.http.put(url),
        _ => fx.http.post(url),
    }
    .header(TOKEN_HEADER, fx.server.caller.value());
    let req = match body {
        Some(body) => req.json(&body),
        None => req,
    };
    let resp = req.send().await.unwrap();
    let status = resp.status().as_u16();
    let text = resp.text().await.unwrap();
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    (status, value)
}

/// Queue a download through the control API and wait until it has ended.
async fn download(fx: &Fixture, body: Value) -> Value {
    let (status, queued) = control(fx, "POST", "downloads", Some(body)).await;
    assert_eq!(status, 200, "{queued}");
    let id = queued["id"].as_i64().unwrap();
    for _ in 0..500 {
        let (_, job) = control(fx, "GET", &format!("downloads/{id}"), None).await;
        if matches!(
            job["job"]["state"].as_str(),
            Some("done" | "needs_attention")
        ) {
            return job;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("download {id} never ended");
}

/// The provider's search and the model the fixture serves, as search results.
async fn mount_search(fx: &Fixture) {
    let hit = |id: &str, tags: Value| {
        json!({"id": id, "author": id.split('/').next().unwrap(), "downloads": 1200, "likes": 7,
               "gated": false, "tags": tags, "pipeline_tag": "text-generation",
               "lastModified": "2026-01-02T03:04:05.000Z", "createdAt": "2025-12-01T00:00:00.000Z"})
    };
    Mock::given(method("GET"))
        .and(path("/api/models"))
        .respond_with(
            ResponseTemplate::new(200)
                .insert_header(
                    "link",
                    format!(
                        r#"<{}/api/models?search=repo&limit=40&cursor=abc%3D>; rel="next""#,
                        fx.upstream.uri()
                    )
                    .as_str(),
                )
                .insert_header("ratelimit", r#""api";r=498;t=120"#)
                .insert_header("ratelimit-policy", r#""fixed window";"api";q=500;w=300"#)
                .set_body_json(json!([
                    hit(
                        REPO,
                        json!(["gguf", "license:apache-2.0", "base_model:org/Base"])
                    ),
                    hit(
                        "mlx-community/Repo-4bit",
                        json!([
                            "mlx",
                            "safetensors",
                            "license:apache-2.0",
                            "base_model:org/Base"
                        ])
                    ),
                ])),
        )
        .mount(&fx.upstream)
        .await;
}

#[tokio::test]
async fn the_app_downloads_looks_removes_and_cleans_up() {
    let fx = fixture().await;
    let job = download(&fx, json!({"model": REPO, "apps": ["bionic", "hf"]})).await;
    assert_eq!(job["job"]["state"], "done", "{job}");
    assert_eq!(job["files"].as_array().unwrap().len(), 2);
    assert_eq!(job["job"]["bytes_done"], job["job"]["bytes_total"]);
    // Asking for the same thing again starts nothing new once it is done,
    // and names the running download while it is not.
    let (_, list) = control(&fx, "GET", "downloads", None).await;
    assert_eq!(list["jobs"].as_array().unwrap().len(), 1);
    assert_eq!(list["jobs"][0]["files_done"], 2);
    assert!(list["jobs"][0].get("files").is_none());
    assert_eq!(list["governor"]["max_connections"], 8);

    let (_, models) = control(&fx, "GET", "models", None).await;
    let model = &models["models"][0];
    assert_eq!(model["repo"], REPO);
    assert_eq!(model["meta"]["formats"], json!(["gguf"]));
    assert_eq!(model["meta"]["license"], "apache-2.0");
    assert_eq!(model["upstream"], "ok");
    assert_eq!(model["apps"].as_array().unwrap().len(), 2);

    let (status, detail) = control(&fx, "GET", &format!("models/{REPO}"), None).await;
    assert_eq!(status, 200);
    assert_eq!(detail["variants"][0]["spec"], format!("{REPO}:model"));
    assert_eq!(detail["variants"][0]["placed_in"], json!(["bionic", "hf"]));
    assert_eq!(
        detail["variants"][0]["usable_by"],
        json!(["bionic", "ollama", "hf"])
    );
    // Each app's answer comes from its profile; no app is installed in the
    // scratch folder, so no version is known.
    assert_eq!(
        detail["variants"][0]["decisions"][1],
        json!({
            "app": "ollama",
            "state": "ready",
            "method": "clone",
            "cost": "none",
            "reason": "Shares the stored file",
            "version": null,
            "version_state": "unknown",
        })
    );
    assert_eq!(
        detail["revisions"][0]["files"][0]["apps"],
        json!(["bionic", "hf"])
    );
    assert_eq!(detail["placements"].as_array().unwrap().len(), 4);
    let (status, _) = control(&fx, "GET", "models/org/Nothing", None).await;
    assert_eq!(status, 404);

    let (_, places) = control(&fx, "GET", "locations", None).await;
    // The two files of the model, and Ollama's settings and template for it.
    assert_eq!(places["store"]["files"], 4);
    assert_eq!(places["apps"][0]["app"], "bionic");
    assert_eq!(places["apps"][0]["models"], 1);
    assert_eq!(places["apps"][1]["models"], 0);

    // Removing from an app: first what would go, then exactly that.
    let ask = json!({"repo": REPO, "app": "bionic"});
    let (_, plan) = control(&fx, "POST", "unplace", Some(ask.clone())).await;
    assert_eq!(plan["remove"].as_array().unwrap().len(), 2);
    assert_eq!(plan["removed"], Value::Null);
    let bionic = fx.server.engine.dirs.bionic.join(REPO);
    assert!(bionic.join("model.gguf").is_file());
    let agreed = json!({"repo": REPO, "app": "bionic", "apply": true,
                        "paths": [plan["remove"][0]["path"]]});
    let (_, done) = control(&fx, "POST", "unplace", Some(agreed)).await;
    assert_eq!(done["removed"], 1);
    assert!(!bionic.join("model.gguf").exists());
    assert!(bionic.join("sub/config.json").is_file());

    // A model that apps still hold cannot be forgotten.
    let (status, refused) = control(&fx, "POST", "forget", Some(json!({"repo": REPO}))).await;
    assert_eq!(status, 409, "{refused}");
    for app in ["bionic", "hf"] {
        let all = json!({"repo": REPO, "app": app, "apply": true});
        control(&fx, "POST", "unplace", Some(all)).await;
    }
    let (_, nothing) = control(&fx, "GET", "gc", None).await;
    assert_eq!(nothing["orphans"], json!([]));
    let (status, _) = control(&fx, "POST", "forget", Some(json!({"repo": REPO}))).await;
    assert_eq!(status, 200);
    let (_, plan) = control(&fx, "GET", "gc", None).await;
    let orphans: Vec<Value> = plan["orphans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["sha256"].clone())
        .collect();
    assert_eq!(orphans.len(), 4);
    // Only what was agreed to is removed.
    let (_, freed) = control(&fx, "POST", "gc", Some(json!({"orphans": [orphans[0]]}))).await;
    assert_eq!(freed["orphans"].as_array().unwrap().len(), 1);
    let (_, left) = control(&fx, "GET", "gc", None).await;
    assert_eq!(left["orphans"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn the_event_stream_follows_a_download() {
    use futures_util::StreamExt;
    let fx = fixture().await;
    let resp = fx
        .http
        .get(format!("{}/dedupd/v1/events", fx.base))
        .header(TOKEN_HEADER, fx.server.caller.value())
        .send()
        .await
        .unwrap();
    assert_eq!(resp.headers()["content-type"], "application/x-ndjson");
    let mut bytes = resp.bytes_stream();
    let mut pending = String::new();
    let mut lines: Vec<Value> = Vec::new();
    let mut started = false;
    let seen_done = |lines: &[Value]| {
        lines
            .iter()
            .any(|l| l["downloads"]["jobs"][0]["state"] == "done")
    };
    while !seen_done(&lines) {
        let chunk = tokio::time::timeout(Duration::from_secs(10), bytes.next())
            .await
            .expect("the stream went quiet")
            .expect("the stream ended")
            .unwrap();
        pending.push_str(std::str::from_utf8(&chunk).unwrap());
        while let Some(end) = pending.find('\n') {
            lines.push(serde_json::from_str(&pending[..end]).unwrap());
            pending.drain(..=end);
        }
        // The first line arrives at once and says nothing is going on.
        if !started {
            assert_eq!(lines[0]["seq"], 1);
            assert_eq!(lines[0]["downloads"]["jobs"], json!([]));
            control(
                &fx,
                "POST",
                "downloads",
                Some(json!({"model": REPO, "apps": []})),
            )
            .await;
            started = true;
        }
    }
    let seqs: Vec<u64> = lines.iter().map(|l| l["seq"].as_u64().unwrap()).collect();
    assert!(seqs.windows(2).all(|w| w[1] == w[0] + 1), "{seqs:?}");
    // The stream ends when the daemon stops, so stopping does not hang.
    fx.server.shutdown.cancel();
    let ended = tokio::time::timeout(Duration::from_secs(5), async {
        while let Some(Ok(_)) = bytes.next().await {}
    })
    .await;
    assert!(ended.is_ok(), "the stream outlived the daemon");
}

/// The library number the event stream gives right now.
async fn library_number(fx: &Fixture) -> u64 {
    use futures_util::StreamExt;
    let resp = fx
        .http
        .get(format!("{}/dedupd/v1/events", fx.base))
        .header(TOKEN_HEADER, fx.server.caller.value())
        .send()
        .await
        .unwrap();
    let mut bytes = resp.bytes_stream();
    let mut pending = String::new();
    loop {
        let chunk = tokio::time::timeout(Duration::from_secs(10), bytes.next())
            .await
            .expect("the stream went quiet")
            .expect("the stream ended")
            .unwrap();
        pending.push_str(std::str::from_utf8(&chunk).unwrap());
        if let Some(end) = pending.find('\n') {
            let line: Value = serde_json::from_str(&pending[..end]).unwrap();
            return line["library"].as_u64().unwrap();
        }
    }
}

/// Ask for a model in these apps and wait until the job is done.
async fn activated(fx: &Fixture, apps: Value) {
    let (_, job) = control(
        fx,
        "POST",
        "downloads",
        Some(json!({"model": REPO, "apps": apps})),
    )
    .await;
    let id = job["id"].as_i64().unwrap();
    for _ in 0..500 {
        let (_, queue) = control(fx, "GET", "downloads", None).await;
        let done = queue["jobs"]
            .as_array()
            .unwrap()
            .iter()
            .any(|j| j["id"] == id && j["state"] == "done");
        if done {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the job never finished");
}

/// A model that is stored is deactivated in an app and activated again:
/// nothing is downloaded, adopted or copied, and whoever follows the daemon
/// is still told that the library changed, so the app shows the new state.
#[tokio::test]
async fn activating_a_stored_model_says_the_library_changed() {
    let fx = fixture().await;
    activated(&fx, json!(["bionic"])).await;
    let all = json!({"repo": REPO, "app": "bionic", "apply": true});
    let (status, _) = control(&fx, "POST", "unplace", Some(all)).await;
    assert_eq!(status, 200);
    // Let what the first job and the deactivation announced arrive first.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = library_number(&fx).await;

    activated(&fx, json!(["bionic"])).await;
    let (_, model) = control(&fx, "GET", &format!("models/{REPO}"), None).await;
    assert_eq!(model["model"]["apps"][0]["app"], "bionic", "{model}");
    let mut after = before;
    for _ in 0..300 {
        after = library_number(&fx).await;
        if after > before {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(after > before, "the library number stayed at {before}");
}

/// A name that is not a repository's name is refused before anything is
/// asked of the provider or looked up: it cannot climb to another path
/// there, and it cannot be queued for download.
#[tokio::test]
async fn a_name_that_is_not_a_models_name_is_refused() {
    let fx = fixture().await;
    let asked_before = fx.upstream.received_requests().await.unwrap().len();
    for name in [
        "org/..",
        "org/%2E%2E",
        "org/..%2F..%2Fapi%2Fwhoami-v2",
        "..%2F..%2Fapi/whoami-v2",
        "org/repo%3Fx=1",
        "org/re%20po",
        "org/repo.git",
        "org/re--po",
        "org/-repo",
    ] {
        // A plain `..` is taken out of the address by the HTTP client
        // already, so that request finds no endpoint at all.
        let (status, _) = control(&fx, "GET", &format!("hub/models/{name}"), None).await;
        assert!(status == 400 || status == 404, "{name}: {status}");
    }
    for model in [
        "org/..",
        "../../etc/passwd",
        "org/repo:../../x",
        "org/repo@../../main",
        "https://evil.example/org/repo",
    ] {
        let ask = json!({"model": model, "apps": ["ollama"]});
        let (status, _) = control(&fx, "POST", "downloads", Some(ask)).await;
        assert_eq!(status, 400, "{model}");
    }
    let (_, queue) = control(&fx, "GET", "downloads", None).await;
    assert_eq!(queue["jobs"], json!([]));
    let asked_after = fx.upstream.received_requests().await.unwrap().len();
    assert_eq!(asked_before, asked_after, "the provider was asked");
}

#[tokio::test]
async fn every_order_the_app_can_ask_for_reaches_the_provider_as_its_own() {
    use dedupd_api::hub::{SearchQuery, SearchSort};
    let fx = fixture().await;
    mount_search(&fx).await;
    let address = daemon_of(&fx);
    let mut asked_for = Vec::new();
    for sort in SearchSort::ALL {
        let (a, text) = (address.clone(), format!("order {}", sort.word()));
        // Through the client the app uses, so the two ends are tried together.
        tokio::task::spawn_blocking(move || {
            let query = SearchQuery {
                text,
                sort,
                ..Default::default()
            };
            dedupd_client::search(a, query)
        })
        .await
        .unwrap()
        .unwrap();
        let asked = fx.upstream.received_requests().await.unwrap();
        let query: std::collections::HashMap<String, String> = asked
            .last()
            .unwrap()
            .url
            .query_pairs()
            .into_owned()
            .collect();
        asked_for.push(query["sort"].clone());
    }
    assert_eq!(
        asked_for,
        [
            "trendingScore",
            "downloads",
            "likes",
            "lastModified",
            "createdAt"
        ]
    );
}

#[tokio::test]
async fn search_and_model_info_say_what_is_already_here() {
    let fx = fixture().await;
    mount_search(&fx).await;
    let find = "hub/search?q=repo&format=gguf&license=apache-2.0&sort=likes";
    let (status, found) = control(&fx, "GET", find, None).await;
    assert_eq!(status, 200, "{found}");
    assert_eq!(found["next"], "abc=");
    assert_eq!(found["models"][0]["id"], REPO);
    assert_eq!(found["models"][0]["archived"], false);
    assert_eq!(
        found["models"][1]["meta"]["formats"],
        json!(["mlx", "safetensors"])
    );
    let asked = fx.upstream.received_requests().await.unwrap();
    let query = asked.last().unwrap().url.query().unwrap().to_string();
    for part in [
        "search=repo",
        "filter=gguf",
        "filter=license%3Aapache-2.0",
        "sort=likes",
        "expand[]=downloads",
    ] {
        assert!(query.contains(part), "{part} is not in {query}");
    }
    // The provider's limits are followed for searches too.
    let (_, list) = control(&fx, "GET", "downloads", None).await;
    assert_eq!(list["governor"]["budgets"][0]["remaining"], 498);

    let (status, info) = control(&fx, "GET", &format!("hub/models/{REPO}"), None).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["commit"], COMMIT);
    assert_eq!(info["meta"]["context_length"], 8192);
    assert_eq!(info["files"].as_array().unwrap().len(), 2);
    assert_eq!(info["variants"][0]["stored_bytes"], 0);
    assert_eq!(info["related"][0]["id"], "mlx-community/Repo-4bit");
    assert_eq!(info["archived"], false);

    // Once it is downloaded, both say so; the search answer is reused.
    download(&fx, json!({"model": REPO, "apps": ["ollama"]})).await;
    let before = fx.upstream.received_requests().await.unwrap().len();
    let (_, found) = control(&fx, "GET", find, None).await;
    assert_eq!(fx.upstream.received_requests().await.unwrap().len(), before);
    assert_eq!(found["models"][0]["archived"], true);
    assert_eq!(found["models"][0]["apps"], json!(["ollama"]));
    let (_, info) = control(&fx, "GET", &format!("hub/models/{REPO}"), None).await;
    assert_eq!(info["variants"][0]["placed_in"], json!(["ollama"]));
    assert_eq!(info["files"][0]["stored"], true);

    // With the provider gone, what is archived still answers.
    remove_upstream(&fx).await;
    let (status, info) = control(&fx, "GET", &format!("hub/models/{REPO}"), None).await;
    assert_eq!(status, 200, "{info}");
    assert_eq!(info["from_archive"], true);
    assert_eq!(info["files"].as_array().unwrap().len(), 2);
    let (status, _) = control(&fx, "GET", "hub/models/org/Unknown", None).await;
    assert_eq!(status, 404);
    let (_, checked) = control(&fx, "POST", "check", Some(json!({"repo": REPO}))).await;
    assert_eq!(checked["upstream"], "gone");
    let (_, models) = control(&fx, "GET", "models", None).await;
    assert_eq!(models["models"][0]["upstream"], "gone");
}

#[tokio::test]
async fn settings_are_changed_through_the_daemon() {
    let fx = fixture().await;
    let (_, before) = control(&fx, "GET", "config", None).await;
    assert_eq!(before["max_connections"], 8);
    assert_eq!(before["restart_needed"], false);
    // The download limits apply at once.
    let change = json!({"max_connections": 3, "speed_limit": 1_000_000});
    let (status, after) = control(&fx, "PUT", "config", Some(change)).await;
    assert_eq!(status, 200, "{after}");
    assert_eq!(after["restart_needed"], false);
    let (_, state) = control(&fx, "GET", "status", None).await;
    assert_eq!(state["daemon"]["max_connections"], 3);
    assert_eq!(state["daemon"]["speed_limit"], 1_000_000);
    // Other settings wait for the next start.
    let (_, after) = control(&fx, "PUT", "config", Some(json!({"verify_days": 30}))).await;
    assert_eq!(
        (&after["verify_days"], &after["restart_needed"]),
        (&json!(30), &json!(true))
    );
    let (status, refused) = control(&fx, "PUT", "config", Some(json!({"nonsense": 1}))).await;
    assert_eq!(status, 400, "{refused}");

    // A check of the store runs in the background and leaves its result.
    control(&fx, "POST", "verify", None).await;
    for _ in 0..200 {
        let (_, check) = control(&fx, "GET", "verify", None).await;
        if check["running"] == false && check["finished_at"].is_number() {
            assert_eq!(check["damaged"], json!([]));
            let (_, log) = control(&fx, "GET", "log?lines=5", None).await;
            assert_eq!(log["lines"], json!([]));
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the store check never finished");
}

/// Everything the app does, through the client it links: each call reads
/// what the daemon really sends.
#[tokio::test(flavor = "multi_thread")]
async fn the_client_reads_everything_the_daemon_sends() {
    use dedupd_client as client;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Seen {
        events: Mutex<Vec<DaemonEvent>>,
        connections: Mutex<Vec<bool>>,
        unreadable: Mutex<Vec<String>>,
    }
    impl client::events::EventListener for Seen {
        fn on_event(&self, event: DaemonEvent) {
            self.events.lock().unwrap().push(event);
        }
        fn on_connection(&self, connected: bool) {
            self.connections.lock().unwrap().push(connected);
        }
        fn on_unreadable(&self, reason: String) {
            self.unreadable.lock().unwrap().push(reason);
        }
        fn on_refused(&self) {}
    }

    let fx = fixture().await;
    mount_search(&fx).await;
    let address = daemon_of(&fx);
    let seen = Arc::new(Seen::default());
    let subscription = client::events::subscribe(address.clone(), seen.clone());

    let a = address.clone();
    let done = tokio::task::spawn_blocking(move || -> Result<(), client::ClientError> {
        let query = SearchQuery {
            text: "repo".into(),
            format: "gguf".into(),
            sort: dedupd_api::hub::SearchSort::Likes,
            ..Default::default()
        };
        let page = client::search(a.clone(), query)?;
        assert_eq!(page.next.as_deref(), Some("abc="));
        assert_eq!(page.models[1].meta.formats, ["mlx", "safetensors"]);
        let hub = client::hub_model(a.clone(), REPO.into())?;
        assert_eq!(
            hub.variants[0].usable_by,
            [App::Bionic, App::Ollama, App::Hf]
        );
        let ollama = &hub.variants[0].decisions[1];
        assert_eq!(
            (ollama.app, ollama.state),
            (App::Ollama, DecisionState::Ready)
        );
        assert_eq!(ollama.cost, Some(Cost::None));
        assert_eq!(hub.related.len(), 1);

        let spec = hub.variants[0].spec.clone();
        let queued = client::enqueue(
            a.clone(),
            spec,
            vec![App::Bionic],
            vec![],
            false,
            JobKind::Download,
        )?;
        assert!(!queued.existing);
        let job = loop {
            let job = client::download(a.clone(), queued.id)?;
            if job.job.state == JobState::Done {
                break job;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        assert_eq!((job.job.files_total, job.job.files_done), (2, 2));
        assert_eq!(job.files[0].stage, FileStage::Stored);
        assert_eq!(job.job.actions, [JobAction::Remove]);
        assert!(job.events.iter().any(|e| e.text == "done"));
        assert_eq!(client::downloads(a.clone())?.jobs.len(), 1);

        let library = client::models(a.clone())?;
        assert_eq!(library[0].apps[0].app, App::Bionic);
        let detail = client::model(a.clone(), REPO.into())?;
        assert_eq!(detail.placements.len(), 2);
        assert_eq!(detail.revisions[0].files.len(), 2);
        let places = client::locations(a.clone())?;
        assert_eq!(places.store.files, 2);
        assert!(places.volume_free > 0);
        assert_eq!(
            client::check_upstream(a.clone(), REPO.into())?.upstream,
            UpstreamState::Ok
        );
        let status = client::status(a.clone())?;
        assert_eq!(status.daemon.pid, std::process::id());
        assert!(!status.daemon.token);

        let plan = client::unplace(a.clone(), REPO.into(), App::Bionic, false, None)?;
        assert_eq!((plan.remove.len(), plan.removed), (2, None));
        let gone = client::unplace(a.clone(), REPO.into(), App::Bionic, true, None)?;
        assert_eq!(gone.removed, Some(2));
        client::forget(a.clone(), REPO.into())?;
        let plan = client::gc_plan(a.clone(), false)?;
        assert_eq!(plan.orphans.len(), 2);
        let shas = plan.orphans.iter().map(|b| b.sha256.clone()).collect();
        let freed = client::gc_apply(a.clone(), shas, vec![])?;
        assert_eq!(freed.freed, Some(300_008));

        let change = SettingChange {
            key: Setting::SpeedLimit,
            value: SettingValue::Number { value: 5_000_000 },
        };
        let settings = client::update_settings(a.clone(), vec![change])?;
        assert_eq!(settings.speed_limit, 5_000_000);
        assert!(!client::settings(a.clone())?.restart_needed);
        client::start_store_check(a.clone())?;
        while client::store_check(a.clone())?.finished_at.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(client::log_tail(a.clone(), 10)?.lines.is_empty());
        let refused = client::download_action(a, 99, JobAction::Pause);
        assert!(matches!(refused, Err(client::ClientError::Failed { .. })));
        Ok(())
    })
    .await
    .unwrap();
    done.unwrap();

    // The subscription was told how the download ended and that what the
    // library holds has changed. Quick changes arrive as one event.
    let finished = |e: &DaemonEvent| {
        e.library > 0
            && e.downloads
                .jobs
                .first()
                .is_some_and(|j| j.state == JobState::Done)
    };
    for _ in 0..300 {
        if seen.events.lock().unwrap().last().is_some_and(finished) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    {
        let events = seen.events.lock().unwrap();
        assert_eq!(events[0].seq, 1);
        assert!(events.last().is_some_and(finished), "{events:?}");
        assert_eq!(*seen.connections.lock().unwrap(), [true]);
    }
    let a = address.clone();
    let cleared = tokio::task::spawn_blocking(move || client::clear_downloads(a))
        .await
        .unwrap();
    assert_eq!(cleared.unwrap(), 1);
    for _ in 0..300 {
        let emptied = |e: &DaemonEvent| e.downloads.jobs.is_empty() && e.seq > 1;
        if seen.events.lock().unwrap().last().is_some_and(emptied) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(
        seen.events
            .lock()
            .unwrap()
            .last()
            .is_some_and(|e| e.downloads.jobs.is_empty())
    );
    // When the daemon goes away the listener is told, once.
    fx.server.shutdown.cancel();
    for _ in 0..300 {
        if seen.connections.lock().unwrap().len() == 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(*seen.connections.lock().unwrap(), [true, false]);
    subscription.cancel();
}

/// Wait until the archive or restore the daemon is doing has ended, and
/// give what it says about it.
async fn moved(fx: &Fixture) -> Value {
    for _ in 0..500 {
        let (_, state) = control(fx, "GET", "move", None).await;
        if state["running"] == false {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the move never finished");
}

/// The owner archives a model from the app and restores it: the daemon does
/// the work in the background and says how it went.
#[tokio::test(flavor = "multi_thread")]
async fn a_model_is_archived_and_restored_through_the_daemon() {
    use dedupd_client as client;
    use std::sync::Mutex;

    #[derive(Default)]
    struct Seen(Mutex<Vec<DaemonEvent>>);
    impl client::events::EventListener for Seen {
        fn on_event(&self, event: DaemonEvent) {
            self.0.lock().unwrap().push(event);
        }
        fn on_connection(&self, _connected: bool) {}
        fn on_unreadable(&self, reason: String) {
            panic!("the daemon's own line could not be read: {reason}");
        }
        fn on_refused(&self) {}
    }

    // Without an archive disk the daemon says so and starts nothing.
    let plain = fixture().await;
    download(&plain, json!({"model": REPO, "apps": ["bionic"]})).await;
    let ask = json!({"repo": REPO});
    let (code, refused) = control(&plain, "POST", "archive", Some(ask.clone())).await;
    assert_eq!(code, 409);
    assert!(refused["error"].as_str().unwrap().contains("archive"));
    let (code, _) = control(&plain, "POST", "restore", Some(ask)).await;
    assert_eq!(code, 409);
    let (_, none) = control(&plain, "GET", "move", None).await;
    assert!(none.is_null());
    // Asked to start, the daemon refuses both too, and both refusals are
    // in the activity list as failures with the reason. Plans are not.
    let go = json!({"repo": REPO, "apply": true});
    let (code, _) = control(&plain, "POST", "archive", Some(go.clone())).await;
    assert_eq!(code, 409);
    let (code, _) = control(&plain, "POST", "restore", Some(go)).await;
    assert_eq!(code, 409);
    let (_, activity) = control(&plain, "GET", "activity", None).await;
    let refusals: Vec<(&str, bool)> = activity["entries"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["action"] != "activate")
        .map(|e| (e["action"].as_str().unwrap(), e["ok"].as_bool().unwrap()))
        .collect();
    assert_eq!(refusals, [("restore", false), ("archive", false)]);

    let fx = fixture_with_archive().await;
    download(&fx, json!({"model": REPO, "apps": ["bionic", "hf"]})).await;
    let address = daemon_of(&fx);
    let seen = Arc::new(Seen::default());
    let subscription = client::events::subscribe(address.clone(), seen.clone());
    let sha = sha256(&fx.weights);
    let bionic = fx.server.engine.dirs.bionic.join(REPO).join("model.gguf");
    assert!(bionic.is_file());

    let a = address.clone();
    let done = tokio::task::spawn_blocking(move || -> Result<(), client::ClientError> {
        let wait = |kind: MoveKind| -> Result<ModelMove, client::ClientError> {
            loop {
                let state = client::model_move(a.clone())?.expect("a move was started");
                if !state.running {
                    assert_eq!(state.kind, kind);
                    return Ok(state);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        // A model the daemon does not have is refused before anything starts.
        let unknown = client::archive_model(a.clone(), "org/Nope".into(), None);
        assert!(matches!(unknown, Err(client::ClientError::Failed { .. })));
        assert_eq!(client::model_move(a.clone())?, None);

        let plan = client::archive_plan(a.clone(), REPO.into(), None)?;
        let apps: Vec<App> = plan.deactivate.iter().map(|d| d.app).collect();
        assert_eq!(apps, [App::Bionic, App::Hf]);
        assert_eq!((plan.files, plan.bytes), (4, 305_031));
        assert!(plan.archive.ends_with("trunk/dedupd"));
        assert!(plan.keep.is_empty());

        client::archive_model(a.clone(), REPO.into(), None)?;
        let state = wait(MoveKind::Archive)?;
        assert_eq!(state.error, None);
        assert_eq!((state.files, state.bytes_done, state.kept), (4, 305_031, 0));
        let library = client::models(a.clone())?;
        assert!(library[0].archived_at.is_some());
        assert!(library[0].apps.is_empty());

        let plan = client::restore_plan(a.clone(), REPO.into(), None)?;
        assert_eq!((plan.files, plan.bytes, plan.missing), (4, 305_031, 0));
        assert!(plan.free > plan.bytes);
        client::restore_model(a.clone(), REPO.into(), None)?;
        let state = wait(MoveKind::Restore)?;
        assert_eq!((state.error, state.files), (None, 4));
        let library = client::models(a.clone())?;
        assert_eq!(library[0].archived_at, None);
        assert!(library[0].apps.is_empty());
        Ok(())
    })
    .await
    .unwrap();
    done.unwrap();

    // Restored to the store, and in no app until the owner activates it.
    assert!(fx.server.engine.store.contains(&sha));
    assert!(!bionic.exists());
    // The event stream told about both moves.
    let told = |kind: MoveKind| {
        let events = seen.0.lock().unwrap();
        events
            .iter()
            .filter_map(|e| e.moving.as_ref())
            .any(|m| m.kind == kind && m.repo == REPO && !m.running)
    };
    for _ in 0..300 {
        if told(MoveKind::Restore) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(told(MoveKind::Restore));
    subscription.cancel();
}

/// The control API's answers, as the macOS app's tests decode them through
/// the client. Paths, the upstream address and the version differ from run to
/// run and are replaced, so the files change only when the answers do.
///
/// Re-record with `DEDUPD_UPDATE_FIXTURES=1 cargo test -p dedupd-server --test
/// frontends control_api_answers_match_the_recorded_ones` (`just fixtures`).
#[tokio::test]
async fn control_api_answers_match_the_recorded_ones() {
    let fx = fixture().await;
    mount_search(&fx).await;
    let root = fx._dir.path().to_string_lossy().into_owned();
    let real = std::fs::canonicalize(fx._dir.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let upstream = fx.upstream.uri();
    // What differs from run to run gets a fixed value.
    fn steady(value: &mut Value) {
        match value {
            Value::Array(items) => items.iter_mut().for_each(steady),
            Value::Object(fields) => {
                for (key, field) in fields.iter_mut() {
                    let fixed = match key.as_str() {
                        "version" if field.is_string() => json!("0.0.0"),
                        "executable" => json!("/Users/example/bin/dedupd"),
                        "pid" => json!(1),
                        "volume_total" | "total" if field.is_number() => {
                            json!(1_000_000_000_000u64)
                        }
                        "volume_free" | "free" => json!(400_000_000_000u64),
                        "speed" => json!(0),
                        "resets_in" => json!(100),
                        "window" => json!(2),
                        "started_at" | "created_at" | "updated_at" | "finished_at"
                        | "fetched_at" | "checked_at" | "at" | "enrolled_at"
                            if field.is_number() =>
                        {
                            json!(1_700_000_000)
                        }
                        _ => {
                            steady(field);
                            continue;
                        }
                    };
                    *field = fixed;
                }
            }
            _ => {}
        }
    }
    let normalise = |value: &Value| -> String {
        let body = value
            .to_string()
            .replace(&real, "/Users/example")
            .replace(&root, "/Users/example")
            .replace(&upstream, "https://huggingface.co");
        let mut value: Value = serde_json::from_str(&body).unwrap();
        steady(&mut value);
        serde_json::to_string_pretty(&value).unwrap() + "\n"
    };

    let first_event = {
        use futures_util::StreamExt;
        let resp = fx
            .http
            .get(format!("{}/dedupd/v1/events", fx.base))
            .header(TOKEN_HEADER, fx.server.caller.value())
            .send()
            .await
            .unwrap();
        let chunk = resp.bytes_stream().next().await.unwrap().unwrap();
        serde_json::from_slice::<Value>(&chunk).unwrap()
    };
    let (_, search) = control(&fx, "GET", "hub/search?q=repo", None).await;
    let (_, hub_model) = control(&fx, "GET", &format!("hub/models/{REPO}"), None).await;
    let (_, pull) = control(
        &fx,
        "POST",
        "pull",
        Some(json!({"model": REPO, "apps": ["bionic"]})),
    )
    .await;
    let (_, scan) = control(&fx, "POST", "scan", Some(json!({}))).await;
    let bad = json!({"model": "not a model", "apps": []});
    let (_, error) = control(&fx, "POST", "pull", Some(bad)).await;
    let (_, status) = control(&fx, "GET", "status", None).await;
    let again = json!({"model": format!("{REPO}:model"), "apps": ["hf"], "offline": true,
                       "kind": "activation"});
    let (_, enqueue) = control(&fx, "POST", "downloads", Some(again.clone())).await;
    download(&fx, again).await;
    let (_, downloads) = control(&fx, "GET", "downloads", None).await;
    let (_, job) = control(&fx, "GET", "downloads/2", None).await;
    let (_, apps) = control(&fx, "GET", "apps", None).await;
    let (_, models) = control(&fx, "GET", "models", None).await;
    let (_, model) = control(&fx, "GET", &format!("models/{REPO}"), None).await;
    let (_, family) = control(&fx, "GET", &format!("families/{REPO}"), None).await;
    assert_eq!(family["editions"].as_array().unwrap().len(), 1, "{family}");
    let (code, _) = control(&fx, "GET", "families/org/not-here", None).await;
    assert_eq!(code, 404);
    let (_, locations) = control(&fx, "GET", "locations", None).await;
    let (_, config) = control(&fx, "GET", "config", None).await;
    let (_, check) = control(&fx, "POST", "check", Some(json!({"repo": REPO}))).await;
    let ask = json!({"repo": REPO, "app": "bionic"});
    let (_, unplace) = control(&fx, "POST", "unplace", Some(ask)).await;
    let (_, gc) = control(&fx, "GET", "gc?offload=true", None).await;
    let (_, verify) = control(&fx, "GET", "verify", None).await;
    let (_, log) = control(&fx, "GET", "log", None).await;

    // Archive and restore need an archive disk, which the answers above do
    // not have; these come from a daemon that has one.
    let with_disk = fixture_with_archive().await;
    download(&with_disk, json!({"model": REPO, "apps": ["bionic", "hf"]})).await;
    let disk_root = with_disk._dir.path().to_string_lossy().into_owned();
    let disk_real = std::fs::canonicalize(with_disk._dir.path())
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let on_disk = |value: Value| -> Value {
        let body = value
            .to_string()
            .replace(&disk_real, &root)
            .replace(&disk_root, &root);
        serde_json::from_str(&body).unwrap()
    };
    // The backup is made first, so the plan has nothing left to copy.
    control(&with_disk, "POST", "scan", Some(json!({}))).await;
    let ask = json!({"repo": REPO});
    let (_, archive) = control(&with_disk, "POST", "archive", Some(ask.clone())).await;
    // What deleting it would remove, asked while the apps have it.
    let (code, delete) = control(&with_disk, "POST", "delete", Some(ask.clone())).await;
    assert_eq!(code, 200, "{delete}");
    assert_eq!(delete["blocked"], json!(null));
    let go = json!({"repo": REPO, "apply": true});
    let (_, started) = control(&with_disk, "POST", "archive", Some(go)).await;
    assert_eq!(started, json!({"started": true}));
    let moving = moved(&with_disk).await;
    let (_, restore) = control(&with_disk, "POST", "restore", Some(ask)).await;
    // What happened to the model: two activations, then the archive. The
    // ids are times, so they get fixed values.
    let (_, mut activity) = control(&with_disk, "GET", "activity", None).await;
    let entries = activity["entries"].as_array_mut().unwrap();
    let count = entries.len();
    assert_eq!(count, 3, "{entries:?}");
    for (i, entry) in entries.iter_mut().enumerate() {
        entry["id"] = json!(1_700_000_000_000i64 + (count - i) as i64);
    }
    // A second archive beside the backup, added through the daemon: it
    // takes effect at once, without a restart.
    let backup = with_disk
        ._dir
        .path()
        .join("trunk/dedupd")
        .to_string_lossy()
        .into_owned();
    let drawer = with_disk._dir.path().join("drawer");
    std::fs::create_dir_all(&drawer).unwrap();
    let list = json!({
        "archives": [
            {"name": "", "path": backup},
            {"name": "Drawer", "path": drawer.to_string_lossy()},
        ],
        "backup": backup,
    });
    let (code, archives) = control(&with_disk, "PUT", "config/archives", Some(list)).await;
    assert_eq!(code, 200, "{archives}");
    assert_eq!(archives["restart_needed"], false);
    assert_eq!(archives["archives"][1]["name"], "Drawer");
    assert_eq!(archives["archives"][1]["backup"], false);
    let (_, places) = control(&with_disk, "GET", "locations", None).await;
    assert_eq!(places["archives"].as_array().unwrap().len(), 2);
    let twice = json!({"archives": [{"name": "A", "path": backup}, {"name": "a", "path": drawer.to_string_lossy()}]});
    let (code, refused) = control(&with_disk, "PUT", "config/archives", Some(twice)).await;
    assert_eq!(code, 400, "{refused}");
    let (archive, moving, restore) = (on_disk(archive), on_disk(moving), on_disk(restore));
    let delete = on_disk(delete);
    let archives = on_disk(archives);
    // A favorite, starred in dedupd; the test daemon has no token, so no
    // likes are read. The time gets a fixed value.
    let star = json!({"repo": REPO, "favorite": true});
    let (code, mut favorites) = control(&with_disk, "POST", "favorites", Some(star)).await;
    assert_eq!(code, 200, "{favorites}");
    assert_eq!(favorites["favorites"][0]["source"], "dedupd");
    assert_eq!(favorites["likes"]["has_token"], false);
    favorites["favorites"][0]["added_at"] = json!(1_700_000_000i64);
    let (_, listed) = control(&with_disk, "GET", "favorites", None).await;
    assert_eq!(listed["favorites"].as_array().unwrap().len(), 1);
    let (code, _) = control(
        &with_disk,
        "POST",
        "favorites",
        Some(json!({"repo": "../x", "favorite": true})),
    )
    .await;
    assert_eq!(code, 400, "a name that is not a model's is refused");
    let (_, synced) = control(&with_disk, "POST", "favorites/sync", Some(json!({}))).await;
    assert_eq!(
        synced["likes"]["synced_at"],
        json!(null),
        "no token, nothing read"
    );

    // A refused download, the owner's key and what the owner is asked to sign.
    let refused = fixture_with_slack(64).await;
    let stopped = download(&refused, json!({"model": REPO, "apps": ["bionic"]})).await;
    let (_, key_before) = control(&refused, "GET", "override/key", None).await;
    let (_, public) = owners_key(7);
    let (_, key) = control(
        &refused,
        "PUT",
        "override/key",
        Some(json!({"public_key": public})),
    )
    .await;
    let id = stopped["job"]["id"].as_i64().unwrap();
    let (_, mut ask) = ask_to_agree(&refused, id).await;
    // The request's id, its text and its time differ from run to run.
    ask["id"] = json!("0123456789abcdef0123456789abcdef");
    ask["message"] = json!(
        "dedupd-override-v1\ndownload\n1\norg/Repo-GGUF\n0123456789abcdef0123456789abcdef01234567\ndigest\n1700000120\nnonce"
    );
    ask["expires_at"] = json!(1_700_000_120);

    let (_, scanner) = control(&fx, "GET", "scanner", None).await;

    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/control");
    let update = std::env::var_os("DEDUPD_UPDATE_FIXTURES").is_some();
    for (name, body) in [
        ("scanner.json", scanner),
        ("download-refused.json", stopped),
        ("override-key-none.json", key_before),
        ("override-key.json", key),
        ("consent-request.json", ask),
        ("status.json", status),
        ("pull.json", pull),
        ("scan.json", scan),
        ("error.json", error),
        ("event.json", first_event),
        ("search.json", search),
        ("hub-model.json", hub_model),
        ("enqueue.json", enqueue),
        ("downloads.json", downloads),
        ("download.json", job),
        ("apps.json", apps),
        ("models.json", models),
        ("model.json", model),
        ("family.json", family),
        ("locations.json", locations),
        ("config.json", config),
        ("config-archives.json", archives),
        ("check.json", check),
        ("unplace.json", unplace),
        ("delete.json", delete),
        ("gc.json", gc),
        ("verify.json", verify),
        ("log.json", log),
        ("archive.json", archive),
        ("move.json", moving),
        ("restore.json", restore),
        ("activity.json", activity),
        ("favorites.json", favorites),
    ] {
        let now = normalise(&body);
        let file = dir.join(name);
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(&file, &now).unwrap();
            continue;
        }
        let recorded = std::fs::read_to_string(&file)
            .unwrap_or_else(|_| panic!("{} is missing; record it", file.display()));
        assert_eq!(
            recorded, now,
            "{name} changed; re-record with DEDUPD_UPDATE_FIXTURES=1 and check the app still reads it"
        );
    }
}

#[tokio::test]
async fn a_pass_goes_on_when_one_apps_folder_cannot_be_read() {
    use dedupd_server::daemon;
    use std::os::unix::fs::PermissionsExt;
    let fx = fixture().await;
    let dirs = fx.server.engine.dirs.clone();
    let zero = Duration::ZERO;
    let bionic = dirs.bionic.join(REPO);
    std::fs::create_dir_all(bionic.join("sub")).unwrap();
    std::fs::write(bionic.join("model.gguf"), &fx.weights).unwrap();
    std::fs::write(bionic.join("sub/config.json"), &fx.config).unwrap();
    // Ollama's manifests cannot be read.
    let closed = dirs.ollama.join("manifests/hf.co");
    std::fs::create_dir_all(closed.join("org")).unwrap();
    let shut = |mode| std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(mode));
    shut(0o000).unwrap();

    let pass = daemon::pass_with(&fx.server, zero, zero).await;
    shut(0o755).unwrap();
    let pass = pass.unwrap();
    // Bionic's model is adopted all the same, and the pass says what it
    // could not look at.
    assert_eq!(pass.adopted, 2, "{:?}", pass.errors);
    assert_eq!(pass.errors.len(), 1, "{:?}", pass.errors);
    assert!(
        pass.errors[0].starts_with("the folder of Ollama could not be read"),
        "{:?}",
        pass.errors
    );
    assert!(fx.server.engine.store.contains(&sha256(&fx.weights)));
}

#[tokio::test]
async fn a_download_that_is_not_there_and_one_that_cannot_be_paused_are_two_answers() {
    let fx = fixture().await;
    let (status, said) = control(&fx, "POST", "downloads/41/pause", None).await;
    assert_eq!(status, 404, "{said}");
    let (status, _) = control(&fx, "GET", "downloads/41", None).await;
    assert_eq!(status, 404);
    let job = download(&fx, json!({"model": REPO, "apps": []})).await;
    let id = job["job"]["id"].as_i64().unwrap();
    let (status, said) = control(&fx, "POST", &format!("downloads/{id}/pause"), None).await;
    assert_eq!(status, 409, "{said}");
    assert!(
        said["error"].as_str().unwrap().contains("cannot be paused"),
        "{said}"
    );
    // A name that is none is the caller's mistake.
    let (status, said) = control(&fx, "POST", "downloads", Some(json!({"model": "no"}))).await;
    assert_eq!(status, 400, "{said}");
}

/// Send a request line as it is written here: an HTTP client would tidy the
/// path before it is sent. Returns the status.
async fn raw_status(fx: &Fixture, line: &str) -> u16 {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let addr = fx.base.strip_prefix("http://").unwrap();
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    let request = format!("{line} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let answer = String::from_utf8_lossy(&answer);
    answer.split(' ').nth(1).unwrap().parse().unwrap()
}

#[tokio::test]
async fn a_path_or_a_name_that_climbs_reaches_nothing_on_the_provider() {
    let fx = fixture_with_token().await;
    for line in [
        format!("GET /{REPO}/resolve/main/../../../api/whoami-v2"),
        format!("GET /{REPO}/resolve/main/%2e%2e/%2E%2e/%2e%2e/api/whoami-v2"),
        "GET /api/models/../whoami-v2".to_string(),
        "GET /v2/org/../api/whoami-v2/manifests/latest".to_string(),
    ] {
        assert_eq!(raw_status(&fx, &line).await, 400, "{line}");
    }
    // The registry takes a model's name and a tag, and nothing else.
    let sha = sha256(&fx.weights);
    for path in [
        "/v2/one/manifests/latest".to_string(),
        "/v2/a/b/c/manifests/latest".to_string(),
        format!("/v2/{REPO}/manifests/la%3Ftest"),
        format!("/v2/org/blobs/sha256:{sha}"),
        format!("/dedupd/blob/sha256:{sha}?repo=org"),
        format!("/dedupd/blob/sha256:{sha}?repo=../api/whoami-v2?x="),
    ] {
        let answer = fx.http.get(format!("{}{path}", fx.base)).send().await;
        assert_eq!(answer.unwrap().status(), 404, "{path}");
    }
    assert!(
        fx.upstream.received_requests().await.unwrap().is_empty(),
        "nothing of this reaches the provider"
    );
}

#[tokio::test]
async fn a_caller_without_the_token_is_turned_away_before_its_body_is_read() {
    let fx = fixture().await;
    // Past the limit: if the body were read first, this would be a 413.
    let long = vec![b'a'; 16 * 1024 * 1024 + 1];
    let answer = fx
        .http
        .post(format!("{}/dedupd/v1/downloads", fx.base))
        .body(long)
        .send()
        .await;
    // The daemon may close the connection before the body is sent; that is
    // as good a refusal. If it answers, it is 401.
    if let Ok(answer) = answer {
        assert_eq!(answer.status(), 401);
    }
}

#[tokio::test]
async fn a_body_that_is_too_long_is_said_to_be_that() {
    let fx = fixture().await;
    let long = vec![b'a'; 16 * 1024 * 1024 + 1];
    let answer = fx
        .http
        .post(format!("{}/dedupd/v1/downloads", fx.base))
        .header(TOKEN_HEADER, fx.server.caller.value())
        .body(long)
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 413);
    assert!(answer.text().await.unwrap().contains("16 MiB"));
}

#[tokio::test]
async fn a_burst_of_requests_for_one_model_asks_the_provider_once() {
    let fx = fixture().await;
    let ask = || {
        fx.http
            .head(format!("{}/{REPO}/resolve/main/model.gguf", fx.base))
            .send()
    };
    let answers = futures_util::future::join_all((0..8).map(|_| ask())).await;
    for answer in answers {
        assert_eq!(answer.unwrap().status(), 200);
    }
    assert_eq!(upstream_hits(&fx, "/revision/main").await, 1);
}

#[tokio::test]
async fn the_registrys_failures_and_a_range_past_the_end_are_answered_as_they_are() {
    let fx = fixture().await;
    // The Hub's token challenge is not passed on: Ollama refuses one that
    // names another host.
    Mock::given(method("GET"))
        .and(path(format!("/v2/{REPO}/manifests/Q8_0")))
        .respond_with(ResponseTemplate::new(401).insert_header(
            "www-authenticate",
            "Bearer realm=\"https://huggingface.co/v2/token\"",
        ))
        .mount(&fx.upstream)
        .await;
    let refused = fx
        .http
        .get(format!("{}/v2/{REPO}/manifests/Q8_0", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(refused.status(), 401);
    assert!(refused.headers().get("www-authenticate").is_none());

    // A layer that is not stored: the Hub's own answer to the HEAD.
    let sha = sha256(b"not a layer anyone has");
    let head = fx
        .http
        .head(format!("{}/v2/{REPO}/blobs/sha256:{sha}", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(head.status(), 404);

    // A stored file asked for past its end.
    let whole = fx
        .http
        .get(format!("{}/{REPO}/resolve/main/model.gguf", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(whole.bytes().await.unwrap(), fx.weights);
    wait_for_store(&fx, &sha256(&fx.weights)).await;
    let past = fx
        .http
        .get(format!("{}/{REPO}/resolve/main/model.gguf", fx.base))
        .header("range", "bytes=999999999-")
        .send()
        .await
        .unwrap();
    assert_eq!(past.status(), 416);
    assert_eq!(
        past.headers()["content-range"],
        format!("bytes */{}", fx.weights.len()).as_str()
    );
}

/// The owner deletes a model from the app: the daemon does it in the
/// background, and the model is then in no app, no library and no archive.
#[tokio::test(flavor = "multi_thread")]
async fn a_model_is_deleted_through_the_daemon() {
    let fx = fixture_with_archive().await;
    download(&fx, json!({"model": REPO, "apps": ["bionic", "hf"]})).await;
    // A pass copies to the archive what it does not have yet.
    let (code, _) = control(&fx, "POST", "scan", Some(json!({}))).await;
    assert_eq!(code, 200);
    let (code, plan) = control(&fx, "POST", "delete", Some(json!({"repo": REPO}))).await;
    assert_eq!(code, 200, "{plan}");
    assert_eq!(plan["blocked"], json!(null));
    assert!(plan["files"].as_u64().unwrap() > 0, "{plan}");
    assert_eq!(plan["archives"][0]["files"], plan["files"]);
    let (_, models) = control(&fx, "GET", "models", None).await;
    assert!(models.to_string().contains(REPO), "a plan changes nothing");

    let go = json!({"repo": REPO, "apply": true});
    let (code, started) = control(&fx, "POST", "delete", Some(go.clone())).await;
    assert_eq!(code, 200, "{started}");
    let done = moved(&fx).await;
    assert_eq!(done["kind"], "delete");
    assert_eq!(done["error"], json!(null), "{done}");
    let (_, models) = control(&fx, "GET", "models", None).await;
    assert!(!models.to_string().contains(REPO), "{models}");
    let (_, activity) = control(&fx, "GET", "activity", None).await;
    assert_eq!(activity["entries"][0]["action"], "delete", "{activity}");
    let (code, gone) = control(&fx, "POST", "delete", Some(go)).await;
    assert!(code >= 400, "{gone}");
}

#[tokio::test]
async fn a_file_with_bytes_after_its_tensors_is_not_handed_out_by_either_front_end() {
    let fx = fixture_with_slack(64).await;

    // The Hub route.
    let got = fx
        .http
        .get(format!("{}/{REPO}/resolve/main/model.gguf", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), 403);
    let words = got.text().await.unwrap();
    assert!(
        words.starts_with("Not downloaded: model.gguf has 64 bytes"),
        "{words}"
    );

    // The Ollama registry's layer, with and without a range. The Hub lets
    // this client have it (its answer to a HEAD is a redirect), so the
    // reason is told.
    let sha = sha256(&fx.weights);
    let layer = format!("{}/v2/{REPO}/blobs/sha256:{sha}", fx.base);
    Mock::given(method("HEAD"))
        .and(path(format!("/v2/{REPO}/blobs/sha256:{sha}")))
        .respond_with(
            ResponseTemplate::new(307).insert_header("location", "http://127.0.0.1:1/signed"),
        )
        .mount(&fx.upstream)
        .await;
    assert_eq!(fx.http.get(&layer).send().await.unwrap().status(), 403);
    let ranged = fx
        .http
        .get(&layer)
        .header("range", "bytes=0-99")
        .send()
        .await
        .unwrap();
    assert_eq!(ranged.status(), 403);

    // The other files are served as before, and nothing was kept.
    let small = fx
        .http
        .get(format!(
            "{}/{REPO}/resolve/{COMMIT}/sub/config.json",
            fx.base
        ))
        .send()
        .await
        .unwrap();
    assert_eq!(small.status(), 200);
    assert!(!fx.server.engine.store.contains(&sha));
}

/// A key of the test's own, standing for the one in the Secure Enclave.
fn owners_key(seed: u8) -> (p256::ecdsa::SigningKey, String) {
    let signing = p256::ecdsa::SigningKey::from_bytes(&[seed; 32].into()).unwrap();
    let public: String = signing
        .verifying_key()
        .to_sec1_point(false)
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    (signing, public)
}

fn signed(key: &p256::ecdsa::SigningKey, message: &str) -> String {
    use p256::ecdsa::signature::hazmat::PrehashSigner;
    use sha2::Digest;
    let sig: p256::ecdsa::Signature = key
        .sign_prehash(&sha2::Sha256::digest(message.as_bytes()))
        .unwrap();
    sig.to_der()
        .as_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

async fn ask_to_agree(fx: &Fixture, id: i64) -> (u16, Value) {
    control(
        fx,
        "POST",
        &format!("downloads/{id}/override/request"),
        None,
    )
    .await
}

async fn agree(fx: &Fixture, id: i64, request_id: &str, signature: String) -> (u16, Value) {
    control(
        fx,
        "POST",
        &format!("downloads/{id}/override"),
        Some(json!({"id": request_id, "signature": signature})),
    )
    .await
}

#[tokio::test]
async fn the_owner_can_agree_to_a_forbidden_model_with_a_signature_and_it_is_only_stored() {
    let fx = fixture_with_slack(64).await;
    let job = download(&fx, json!({"model": REPO, "apps": ["bionic"]})).await;
    let id = job["job"]["id"].as_i64().unwrap();
    assert_eq!(job["job"]["state"], "needs_attention", "{job}");
    assert_eq!(job["job"]["overridable"], true, "{job}");
    let sha = sha256(&fx.weights);
    assert!(!fx.server.engine.store.contains(&sha));

    // No key is enrolled: nothing can be asked for yet.
    let (code, said) = ask_to_agree(&fx, id).await;
    assert_eq!(code, 409, "{said}");
    let (_, key) = control(&fx, "GET", "override/key", None).await;
    assert_eq!(key["enrolled"], false);

    // The key is enrolled once; another cannot take its place unsigned.
    let (owner, public) = owners_key(7);
    let (code, key) = control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": public})),
    )
    .await;
    assert_eq!(code, 200, "{key}");
    assert_eq!(key["public_key"], public.as_str());
    let (stranger, other_public) = owners_key(9);
    let (code, _) = control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": other_public})),
    )
    .await;
    assert_eq!(code, 403);
    let (code, _) = control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": "00ff"})),
    )
    .await;
    assert_eq!(code, 400);

    // A request names the findings it is for.
    let (code, request) = ask_to_agree(&fx, id).await;
    assert_eq!(code, 200, "{request}");
    assert_eq!(request["action"], "download");
    assert_eq!(request["repo"], REPO);
    assert_eq!(
        request["findings"][0]["kind"], "bytes_after_tensors",
        "{request}"
    );
    let message = request["message"].as_str().unwrap().to_string();
    assert!(
        message.contains(&format!("\n{id}\n{REPO}\n{COMMIT}\n")),
        "{message}"
    );
    let request_id = request["id"].as_str().unwrap().to_string();

    // Another key's signature is refused, and the request is spent.
    let (code, said) = agree(&fx, id, &request_id, signed(&stranger, &message)).await;
    assert_eq!(code, 403, "{said}");
    let (code, _) = agree(&fx, id, &request_id, signed(&owner, &message)).await;
    assert_eq!(code, 409, "a request is used once");
    // A signature of other words than the request's is refused too.
    let (_, again) = ask_to_agree(&fx, id).await;
    let (code, _) = agree(
        &fx,
        id,
        again["id"].as_str().unwrap(),
        signed(&owner, "dedupd-override-v1\ndownload\n1"),
    )
    .await;
    assert_eq!(code, 403);
    // Still waiting, nothing stored.
    let (_, still) = control(&fx, "GET", &format!("downloads/{id}"), None).await;
    assert_eq!(still["job"]["state"], "needs_attention");
    assert!(!fx.server.engine.store.contains(&sha));

    // The owner's signature of the request lets it go on.
    let (_, request) = ask_to_agree(&fx, id).await;
    let message = request["message"].as_str().unwrap().to_string();
    let (code, said) = agree(
        &fx,
        id,
        request["id"].as_str().unwrap(),
        signed(&owner, &message),
    )
    .await;
    assert_eq!(code, 200, "{said}");
    let mut job = Value::Null;
    for _ in 0..500 {
        let (_, now) = control(&fx, "GET", &format!("downloads/{id}"), None).await;
        if matches!(
            now["job"]["state"].as_str(),
            Some("done" | "needs_attention")
        ) {
            job = now;
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(job["job"]["state"], "done", "{job}");
    assert_eq!(job["job"]["overridden"], true);
    // The job tells what each look covered: both ran, and the second saw
    // the stored files.
    assert_eq!(job["job"]["checked_before"]["files"], 2, "{job}");
    assert_eq!(job["job"]["checked_after"]["files"], 2, "{job}");
    assert_eq!(job["job"]["checked_after"]["hub"], "unavailable", "{job}");
    // Stored, and put into no app, although Bionic was asked for.
    assert!(fx.server.engine.store.contains(&sha));
    assert_eq!(job["job"]["activated"], json!([]), "{job}");
    assert!(job["job"]["apps"].as_array().unwrap().is_empty(), "{job}");
    // The history says what was agreed to.
    let (_, activity) = control(&fx, "GET", "activity", None).await;
    let entries = activity["entries"].as_array().unwrap();
    assert!(
        entries.iter().any(
            |e| e["action"] == "override" && e.to_string().contains("despite the safety check")
        ),
        "{activity}"
    );

    // The key is replaced only with the old key's signature of the new one.
    let words = format!(
        "dedupd-override-key-v1\n{public}\n{}\n{other_public}",
        key["enrolled_at"]
    );
    let (code, _) = control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": other_public, "signature": signed(&stranger, &words)})),
    )
    .await;
    assert_eq!(code, 403);
    let (code, _) = control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": other_public, "signature": signed(&owner, &words)})),
    )
    .await;
    assert_eq!(code, 200);
}

#[tokio::test]
async fn asking_again_for_a_job_replaces_its_open_request() {
    let fx = fixture_with_slack(64).await;
    let job = download(&fx, json!({"model": REPO, "apps": []})).await;
    let id = job["job"]["id"].as_i64().unwrap();
    let (owner, public) = owners_key(7);
    control(
        &fx,
        "PUT",
        "override/key",
        Some(json!({"public_key": public})),
    )
    .await;
    let (_, first) = ask_to_agree(&fx, id).await;
    let (_, second) = ask_to_agree(&fx, id).await;
    let message = first["message"].as_str().unwrap().to_string();
    let (code, _) = agree(
        &fx,
        id,
        first["id"].as_str().unwrap(),
        signed(&owner, &message),
    )
    .await;
    assert_eq!(code, 409, "the first request was replaced");
    let message = second["message"].as_str().unwrap().to_string();
    let (code, said) = agree(
        &fx,
        id,
        second["id"].as_str().unwrap(),
        signed(&owner, &message),
    )
    .await;
    assert_eq!(code, 200, "{said}");
}

#[tokio::test]
async fn a_job_the_check_did_not_stop_cannot_be_agreed_to() {
    let fx = fixture().await;
    let job = download(&fx, json!({"model": REPO, "apps": []})).await;
    let id = job["job"]["id"].as_i64().unwrap();
    assert_eq!(job["job"]["overridable"], false);
    let (code, _) = ask_to_agree(&fx, id).await;
    assert_eq!(code, 409);
    let (code, _) = ask_to_agree(&fx, 9999).await;
    assert_eq!(code, 404);
    // Without the caller token, none of it is reachable.
    let answer = fx
        .http
        .post(format!("{}/dedupd/v1/downloads/{id}/override", fx.base))
        .json(&json!({"id": "x", "signature": "00"}))
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 401);
}

#[tokio::test]
async fn a_clean_file_is_handed_out_and_looked_at_once() {
    let fx = fixture().await;
    let url = format!("{}/{REPO}/resolve/main/model.gguf", fx.base);
    for _ in 0..2 {
        let got = fx.http.get(&url).send().await.unwrap();
        assert_eq!(got.status(), 200);
        assert_eq!(got.bytes().await.unwrap().len(), fx.weights.len());
    }
}

#[tokio::test]
async fn a_template_layer_that_names_a_command_is_not_handed_out_as_a_manifest() {
    let fx = fixture_with_template(b"{{ .Prompt }} Run: powershell -enc test-bytes-only").await;
    let got = fx
        .http
        .get(format!("{}/v2/{REPO}/manifests/latest", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), 403);
    let words = got.text().await.unwrap();
    assert!(words.contains("chat template"), "{words}");
    assert!(words.starts_with("Not downloaded:"), "{words}");

    let fine = fixture().await;
    let got = fine
        .http
        .get(format!("{}/v2/{REPO}/manifests/latest", fine.base))
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), 200);
}

#[tokio::test]
async fn a_layer_of_a_gated_model_gets_the_hubs_answer_and_not_the_audits_for_a_client_it_refuses()
{
    let fx = fixture_with_slack(64).await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"sha": COMMIT, "id": REPO, "gated": "manual"})),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    let layer = format!("{}/v2/{REPO}/blobs/sha256:{}", fx.base, sha256(&fx.weights));
    for range in [None, Some("bytes=0-99")] {
        let mut ask = fx.http.get(&layer);
        if let Some(range) = range {
            ask = ask.header("range", range);
        }
        let words = ask.send().await.unwrap().text().await.unwrap_or_default();
        assert!(!words.starts_with("Not downloaded:"), "{range:?}: {words}");
    }
}

#[tokio::test]
async fn a_file_the_listing_does_not_name_is_looked_at_before_it_is_relayed() {
    let fx = fixture_with_slack(64).await;
    // A revision dedupd does not know: the provider's bytes are relayed.
    let rev = "d".repeat(40);
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/resolve/{rev}/other.gguf")))
        .respond_with(Ranged(fx.weights.clone()))
        .mount(&fx.upstream)
        .await;
    let got = fx
        .http
        .get(format!("{}/{REPO}/resolve/{rev}/other.gguf", fx.base))
        .send()
        .await
        .unwrap();
    assert_eq!(got.status(), 403);
    let words = got.text().await.unwrap();
    assert!(
        words.starts_with("Not downloaded: other.gguf has 64 bytes"),
        "{words}"
    );
}

#[tokio::test]
async fn the_scanner_is_listed_and_a_fetch_of_signatures_is_started_in_the_background() {
    let fx = fixture().await;
    let (code, answer) = control(&fx, "GET", "scanner", None).await;
    assert_eq!(code, 200, "{answer}");
    assert_eq!(answer["off"], false);
    assert_eq!(answer["own_socket"], false);
    let clam = &answer["engines"][0];
    // No ClamAV is looked for outside the fixture's own search list.
    assert_eq!(
        (
            clam["id"].as_str(),
            clam["found"].as_bool(),
            clam["set_up"].as_bool()
        ),
        (Some("clamav"), Some(false), Some(false))
    );
    assert!(clam["problem"].as_str().unwrap().contains("not installed"));
    assert!(answer["work"].is_null());

    // A scanner that does not exist is not found, and the body is strict.
    let (code, _) = control(
        &fx,
        "POST",
        "scanner/update",
        Some(json!({"engine": "nothing"})),
    )
    .await;
    assert_eq!(code, 404);
    let (code, _) = control(
        &fx,
        "POST",
        "scanner/update",
        Some(json!({"engine": "clamav", "x": 1})),
    )
    .await;
    assert_eq!(code, 400);
    // dedupd installs and removes nothing: those routes do not exist.
    for action in ["install", "remove", "destroy"] {
        let (code, _) = control(
            &fx,
            "POST",
            &format!("scanner/{action}"),
            Some(json!({"engine": "clamav"})),
        )
        .await;
        assert_eq!(code, 404, "{action}");
    }

    // With no ClamAV the fetch is a piece of work that ends at once, saying
    // why.
    let (code, started) = control(
        &fx,
        "POST",
        "scanner/update",
        Some(json!({"engine": "clamav"})),
    )
    .await;
    assert_eq!(
        (code, &started["started"]),
        (200, &json!(true)),
        "{started}"
    );
    let mut last = Value::Null;
    for _ in 0..50 {
        let (_, now) = control(&fx, "GET", "scanner", None).await;
        last = now["work"].clone();
        if last["running"] == false {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(last["running"], false, "{last}");
    assert!(
        last["failed"].as_str().unwrap().contains("not installed"),
        "{last}"
    );
    // The event stream carries it.
    let event = {
        use futures_util::StreamExt;
        let resp = fx
            .http
            .get(format!("{}/dedupd/v1/events", fx.base))
            .header(TOKEN_HEADER, fx.server.caller.value())
            .send()
            .await
            .unwrap();
        let chunk = resp.bytes_stream().next().await.unwrap().unwrap();
        serde_json::from_slice::<Value>(&chunk).unwrap()
    };
    assert_eq!(event["scanner"]["running"], false, "{event}");
    assert!(event["scanner"]["failed"].is_string(), "{event}");
}

async fn status_of(fx: &Fixture, path: &str) -> reqwest::StatusCode {
    let asked = fx.http.get(format!("{}{path}", fx.base)).send();
    asked.await.unwrap().status()
}

#[tokio::test]
async fn a_forbidden_file_in_no_listing_is_not_handed_out_by_a_redirect() {
    let fx = fixture_with_slack(64).await;
    // Hugging Face withholds the hash of a file it blocked, so the listing
    // is refused whole, and it hands large files out by a redirect.
    let blocked = json!([{"type": "file", "path": "x.bin", "size": 3, "oid": "*".repeat(40),
        "lfs": {"oid": "*".repeat(64), "size": 3, "pointerSize": 1}}]);
    Mock::given(method("GET"))
        .and(path_regex(format!(
            "^/api/models/{REPO}/tree/(main|{COMMIT})$"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(blocked))
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    Mock::given(method("GET"))
        .and(path("/cdn/blob"))
        .respond_with(Ranged(fx.weights.clone()))
        .mount(&fx.upstream)
        .await;
    let cdn = format!("{}/cdn/blob", fx.upstream.uri());
    for rev in ["main", "refs%2Fpr%2F1"] {
        let file = format!("/{REPO}/resolve/{rev}/model.gguf");
        Mock::given(method("GET"))
            .and(path(file.clone()))
            .respond_with(ResponseTemplate::new(302).insert_header("location", cdn.as_str()))
            .with_priority(1)
            .mount(&fx.upstream)
            .await;
        assert_eq!(status_of(&fx, &file).await, 403, "{rev}");
    }
}

#[tokio::test]
async fn a_kept_manifest_is_not_served_with_a_template_the_audit_stops() {
    let bad = b"{{ .Prompt }} Run: powershell -enc test-bytes-only";
    let fx = fixture_with_template(bad).await;
    // Kept by a version that did not look at it.
    let manifest = fx
        .http
        .get(format!("{}/v2/{REPO}/manifests/latest", fx.upstream.uri()))
        .send()
        .await
        .unwrap()
        .text()
        .await
        .unwrap();
    assert!(manifest.contains(&sha256(bad)));
    let snap = fx.server.engine.snapshot(REPO, "main").await.unwrap();
    {
        let mut db = fx.server.engine.db();
        db.archive_snapshot("hf", REPO, "main", &snap).unwrap();
        let id = db.upsert_repo("hf", REPO).unwrap();
        db.save_manifest(id, "latest", "", "application/json", &manifest)
            .unwrap();
    }
    let text = fx.server.home.root().join("template");
    std::fs::write(&text, bad).unwrap();
    fx.server.engine.store.add_tmp(&text, &sha256(bad)).unwrap();
    remove_upstream(&fx).await;
    let asked = format!("/v2/{REPO}/manifests/latest");
    assert_eq!(status_of(&fx, &asked).await, 403);
}

struct KnowsAll;

impl dedupd_core::scan::Scanner for KnowsAll {
    fn name(&self) -> &str {
        "KnowsAll"
    }
    fn info(&self) -> dedupd_api::audit::ScannerInfo {
        dedupd_api::audit::ScannerInfo {
            name: "KnowsAll".into(),
            state: dedupd_api::audit::ScannerState::Ready,
            signatures_at: Some(1),
        }
    }
    fn scan(
        &self,
        _: &std::path::Path,
    ) -> Result<dedupd_core::scan::Verdict, dedupd_core::scan::ScanError> {
        Ok(dedupd_core::scan::Verdict::Found("Test.Hit".into()))
    }
}

#[tokio::test]
async fn a_file_found_by_a_later_scan_is_no_longer_handed_out() {
    let fx = fixture().await;
    let body = b"print('inert')".to_vec();
    let sha = sha256(&body);
    let listing = json!([{"type": "file", "path": "run.py", "size": body.len(), "oid": "pointer",
        "lfs": {"oid": sha, "size": body.len(), "pointerSize": 1}}]);
    Mock::given(method("GET"))
        .and(path_regex(format!(
            "^/api/models/{REPO}/tree/(main|{COMMIT})$"
        )))
        .respond_with(ResponseTemplate::new(200).set_body_json(listing))
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/{REPO}/resolve/{COMMIT}/run.py")))
        .respond_with(Ranged(body.clone()))
        .mount(&fx.upstream)
        .await;
    let file = format!("/{REPO}/resolve/main/run.py");
    assert_eq!(status_of(&fx, &file).await, 200);
    wait_for_store(&fx, &sha).await;
    let found = dedupd_core::scan::look(
        &KnowsAll,
        &fx.server.home,
        "run.py",
        &sha,
        body.len() as u64,
        std::path::Path::new("/dev/null"),
    );
    assert_eq!(found.findings.len(), 1);
    assert_eq!(status_of(&fx, &file).await, 403);
}

#[tokio::test]
async fn a_gated_file_is_looked_at_with_the_clients_own_token() {
    let fx = fixture_with_slack(64).await;
    let file = format!("/{REPO}/resolve/{COMMIT}/model.gguf");
    let auth = wiremock::matchers::header("authorization", "Bearer client");
    Mock::given(method("GET"))
        .and(path(file.clone()))
        .and(auth)
        .respond_with(Ranged(fx.weights.clone()))
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    Mock::given(method("GET"))
        .and(path(file.clone()))
        .respond_with(ResponseTemplate::new(401))
        .with_priority(2)
        .mount(&fx.upstream)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/{COMMIT}")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"sha": COMMIT, "id": REPO, "gated": "auto"})),
        )
        .with_priority(1)
        .mount(&fx.upstream)
        .await;
    for _ in 0..2 {
        let asked = fx.http.get(format!("{}{file}", fx.base));
        let answer = asked.header("authorization", "Bearer client").send();
        assert_eq!(answer.await.unwrap().status(), 403);
    }
}

/// The first key is trusted when it comes, so only one of several that come
/// at once may be the first.
#[tokio::test(flavor = "multi_thread", worker_threads = 8)]
async fn of_several_keys_enrolled_at_once_one_is_taken() {
    let fx = fixture().await;
    let keys: Vec<String> = (1..=16).map(|seed| owners_key(seed).1).collect();
    let answers = futures_util::future::join_all(keys.iter().map(|public| {
        control(
            &fx,
            "PUT",
            "override/key",
            Some(json!({"public_key": public})),
        )
    }))
    .await;
    let taken: Vec<_> = answers
        .iter()
        .zip(&keys)
        .filter(|((status, _), _)| *status == 200)
        .collect();
    assert_eq!(taken.len(), 1);
    let (_, held) = control(&fx, "GET", "override/key", None).await;
    assert_eq!(held["public_key"], taken[0].1.as_str());
    // The key that is held may be enrolled again, which changes nothing.
    let same = json!({"public_key": taken[0].1});
    let (status, again) = control(&fx, "PUT", "override/key", Some(same)).await;
    assert_eq!((status, &again), (200, &held));
}

#[tokio::test]
async fn discover_searches_the_source_it_is_asked_for() {
    let fx = fixture().await;
    let answer = serde_json::json!({"success": true, "data": {"total_count": 90, "models": [
        {"id": "Org/There-GGUF", "tasks": ["text-generation"], "params": 7_000_000_000u64,
         "tags": ["library:gguf"], "license": "mit", "private": false, "gated": false}]}});
    Mock::given(method("GET"))
        .and(path("/openapi/v1/models"))
        .and(wiremock::matchers::query_param("filter.library", "gguf"))
        .respond_with(ResponseTemplate::new(200).set_body_json(answer))
        .expect(1)
        .mount(&fx.upstream)
        .await;
    let find = "hub/search?source=modelscope&q=there&format=gguf";
    // The second is answered from what was kept.
    for _ in 0..2 {
        let (status, found) = control(&fx, "GET", find, None).await;
        assert_eq!(status, 200, "{found}");
        assert_eq!(found["models"][0]["id"], "modelscope.cn/Org/There-GGUF");
        assert_eq!(found["models"][0]["meta"]["author"], "Org");
        assert_eq!(found["models"][0]["archived"], false);
        assert_eq!(found["next"], "2");
    }
    for bad in ["source=elsewhere&q=there", "source=modelscope&cursor=zz"] {
        let (status, _) = control(&fx, "GET", &format!("hub/search?{bad}"), None).await;
        assert_eq!(status, 400, "{bad}");
    }
}

#[tokio::test]
async fn a_daemon_without_hugging_face_serves_its_other_sources() {
    let mut fx = fixture().await;
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let engine = common::engine(&home, "http://127.0.0.1:9", &dir.path().join("apps"), None);
    let mut engine = Arc::into_inner(engine).unwrap();
    engine.providers = Default::default();
    let there = dedupd_provider_modelscope::ModelScope::new(&fx.upstream.uri()).unwrap();
    let engine = common::with_provider(Arc::new(engine), there);
    let server = Server::new(engine, Config::default(), home).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    fx.base = format!("http://{}", listener.local_addr().unwrap());
    fx.server = server.clone();
    tokio::spawn(dedupd_server::serve(
        server,
        listener,
        std::future::pending(),
    ));

    // There is no Hub to answer for or to pass anything on to.
    for asked in [
        "api/models/org/Repo-GGUF",
        "org/Repo-GGUF/resolve/main/model.gguf",
        "v2/org/Repo-GGUF/manifests/latest",
        "api/whoami-v2",
        "datasets/org/data",
    ] {
        let url = format!("{}/{asked}", fx.base);
        let status = fx.http.get(url).send().await.unwrap().status();
        assert_eq!(status, 404, "{asked}");
    }
    assert!(fx.upstream.received_requests().await.unwrap().is_empty());

    // The control API works, with the sources there are.
    let (status, now) = control(&fx, "GET", "status", None).await;
    assert_eq!(status, 200, "{now}");
    assert_eq!(
        (&now["endpoint"], &now["daemon"]["token"]),
        (&json!(""), &json!(false))
    );
    let (_, apps) = control(&fx, "GET", "apps", None).await;
    let ids: Vec<_> = apps["sources"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| &s["id"])
        .collect();
    assert_eq!(ids, ["modelscope"]);
    for path in ["favorites", "config"] {
        let (status, answer) = control(&fx, "GET", path, None).await;
        assert_eq!(status, 200, "{path}: {answer}");
    }
    // A plain name is Hugging Face's, so it is no model here.
    let asked = json!({"model": "org/Repo-GGUF"});
    let (status, said) = control(&fx, "POST", "pull", Some(asked)).await;
    assert_eq!(status, 400, "{said}");
}
