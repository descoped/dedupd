//! ModelScope as a source: its own API in, the same store and apps out.

#[path = "../../dedupd-core/tests/common/mod.rs"]
mod common;

use common::{COMMIT, Ranged, engine, sha256};
use dedupd_api::app::App;
use dedupd_api::library::{UpstreamState, VerifyState};
use dedupd_core::engine::Engine;
use dedupd_core::pull::{self, PullRequest};
use dedupd_core::{Home, adopt, archive, delete, library, maintain};
use dedupd_provider::{Provider, ProviderError, Sources};
use dedupd_provider_modelscope::{ModelScope, SOURCE};
use serde_json::{Value, json};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{header_exists, method, path, query_param};
use wiremock::{Mock, MockServer, ResponseTemplate};

const NAME: &str = "Org/Repo-GGUF";
const REPO: &str = "modelscope.cn/Org/Repo-GGUF";
const WEIGHTS: &str = "model-q4_k_m.gguf";

struct Source {
    server: MockServer,
    weights: Vec<u8>,
}

async fn answer(server: &MockServer, at: &str, body: Value) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_json(body))
        .mount(server)
        .await;
}

/// ModelScope with one GGUF model, answering as the real one did on
/// 2026-12-22 (its fields, cut down to those that are read).
async fn modelscope() -> Source {
    let server = MockServer::start().await;
    let weights = common::gguf(400_000);
    let readme = b"# Repo\n".to_vec();
    let file = |path: &str, body: &[u8], lfs: bool| {
        json!({"Path": path, "Name": path, "Type": "blob", "IsLFS": lfs,
               "Size": body.len(), "Sha256": sha256(body), "Revision": COMMIT})
    };
    // In any capitals, as the real one takes a name.
    for name in [NAME, "org/repo-gguf"] {
        answer(
            &server,
            &format!("/api/v1/models/{name}/revisions"),
            json!({"Code": 200, "Data": {"RevisionMap": {
                "Branches": [{"Revision": "master", "Sha": COMMIT}], "Tags": []}}}),
        )
        .await;
        answer(
            &server,
            &format!("/openapi/v1/models/{name}"),
            json!({"success": true, "data": {
                "id": NAME, "license": "apache-2.0", "tasks": ["text-generation"],
                "tags": ["license:apache-2.0", "library:gguf"], "params": 630_167_424u64,
                "downloads": 5, "likes": 2, "private": false, "gated": false, "readme": "# Repo"}}),
        )
        .await;
        answer(
            &server,
            &format!("/api/v1/models/{name}"),
            json!({"Code": 200, "Data": {"BaseModel": ["Org/Repo"],
                   "BaseModelRelation": "quantized"}}),
        )
        .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/v1/models/{name}/repo/files")))
            .and(query_param("Revision", COMMIT))
            .and(query_param("Recursive", "true"))
            .respond_with(ResponseTemplate::new(200).set_body_json(
                json!({"Code": 200, "Data": {"Files": [
                    file("README.md", &readme, false),
                    {"Path": "sub", "Type": "tree", "Size": 0, "Sha256": ""},
                    file(WEIGHTS, &weights, true)]}}),
            ))
            .mount(&server)
            .await;
    }
    for (file, body) in [("README.md", &readme), (WEIGHTS, &weights)] {
        Mock::given(method("GET"))
            .and(path(format!("/models/{NAME}/resolve/{COMMIT}/{file}")))
            .respond_with(Ranged(body.clone()))
            .mount(&server)
            .await;
    }
    let config = b"{\"model_format\":\"gguf\"}".to_vec();
    let template = b"{{ .Prompt }}".to_vec();
    Mock::given(method("GET"))
        .and(path(format!("/v2/{NAME}/manifests/Q4_K_M")))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_string(common::ollama_manifest(&config, &weights, &template)),
        )
        .mount(&server)
        .await;
    for body in [config, template] {
        Mock::given(method("GET"))
            .and(path(format!("/v2/{NAME}/blobs/sha256:{}", sha256(&body))))
            .respond_with(Ranged(body))
            .mount(&server)
            .await;
    }
    Source { server, weights }
}

struct Fixture {
    source: Source,
    dir: tempfile::TempDir,
    e: Arc<Engine>,
}

async fn fixture() -> Fixture {
    let source = modelscope().await;
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    fs::create_dir_all(dir.path().join("trunk")).unwrap();
    let trunk = Home::new(dir.path().join("trunk/dedupd"));
    let e = engine(
        &home,
        &source.server.uri(),
        &dir.path().join("apps"),
        Some(trunk),
    );
    let e = common::with_provider(e, there(&source.server));
    Fixture { source, dir, e }
}

/// The client of the made-up ModelScope at `server`.
fn there(server: &MockServer) -> ModelScope {
    ModelScope::new(&server.uri()).unwrap()
}

fn sources() -> Sources {
    [&dedupd_provider_huggingface::SOURCE, &SOURCE]
        .into_iter()
        .collect()
}

fn request(spec: &str, apps: &[App]) -> PullRequest {
    PullRequest::from_spec(&sources(), spec, vec![], apps.to_vec(), false, 4).unwrap()
}

async fn pulled(f: &Fixture, spec: &str, apps: &[App]) -> dedupd_api::jobs::PullResult {
    pull::pull(&f.e, &request(spec, apps), &Arc::default())
        .await
        .unwrap()
}

fn names(e: &Engine) -> Vec<String> {
    let rows = e.db().repo_rows(None).unwrap();
    rows.into_iter().map(|r| r.name).collect()
}

#[tokio::test]
async fn a_model_from_modelscope_is_stored_and_put_into_the_apps() {
    let f = fixture().await;
    let e = &f.e;
    // Asked for in other capitals; it is kept as ModelScope spells it.
    let done = pulled(&f, "modelscope.cn/org/repo-gguf:Q4_K_M", &App::ALL).await;
    let placed: Vec<App> = done.placed.iter().map(|p| p.app).collect();
    let takes = [App::Bionic, App::Ollama, App::SourceCache];
    assert_eq!(placed, takes, "{done:?}");
    assert_eq!(done.skipped.len(), 1);
    let why = &done.skipped[0].reason;
    assert!(
        why.contains("one from ModelScope goes into the ModelScope cache"),
        "{why}"
    );
    assert!(!done.skipped[0].temporary);

    let sha = sha256(&f.source.weights);
    assert!(e.store.contains(&sha));
    let bionic = e.dirs.bionic.join(NAME).join(WEIGHTS);
    assert_eq!(fs::read(bionic).unwrap(), f.source.weights);
    let manifest = e.dirs.ollama.join("manifests").join(REPO).join("Q4_K_M");
    assert!(manifest.is_file());
    assert_eq!(names(e), [REPO]);

    let installed = e.installed();
    let model = library::model(&e.db, &e.store, &e.dirs, REPO, &installed)
        .unwrap()
        .unwrap()
        .model;
    assert_eq!(model.meta.license.as_deref(), Some("apache-2.0"));
    assert_eq!(model.meta.parameters, Some(630_167_424));
    assert_eq!(model.meta.author.as_deref(), Some("Org"));
    // The app is told beforehand what cannot take it.
    let detail = library::model(&e.db, &e.store, &e.dirs, REPO, &installed)
        .unwrap()
        .unwrap();
    assert_eq!(detail.variants[0].usable_by, takes);
    // An edition of the same model as the publisher's on Hugging Face.
    let there = dedupd_api::family::of(NAME, &model.meta);
    assert_eq!(model.family.key, there.key);
}

/// The folder ModelScope's tools look for the model in.
fn cached(e: &Engine) -> std::path::PathBuf {
    let root = &e.dirs.source_cache.as_ref().unwrap().root;
    root.join("models/Org--Repo-GGUF/snapshots/master")
}

/// What its tools leave beside a model's folder after a download.
fn link_of_the_tools(e: &Engine) -> std::path::PathBuf {
    let models = cached(e).ancestors().nth(3).unwrap().to_path_buf();
    let link = models.join(NAME);
    fs::create_dir_all(link.parent().unwrap()).unwrap();
    std::os::unix::fs::symlink("../Org--Repo-GGUF/snapshots/master", &link).unwrap();
    link
}

async fn adopted(e: &Engine) -> Vec<adopt::RepoOutcome> {
    let found = adopt::scan_apps(
        &e.db,
        &e.sources(),
        &e.dirs,
        &e.dirs.there().collect::<Vec<_>>(),
    )
    .unwrap();
    let opts = adopt::Options::default();
    adopt::adopt(
        &e.db,
        &e.store,
        Some(&e.providers),
        found,
        &opts,
        &mut |_| {},
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn a_model_goes_into_modelscopes_cache_and_out_of_it() {
    let f = fixture().await;
    let e = &f.e;
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::SourceCache]).await;
    let folder = cached(e);
    assert_eq!(fs::read(folder.join(WEIGHTS)).unwrap(), f.source.weights);
    assert!(folder.join("README.md").is_file());
    let link = link_of_the_tools(e);
    // A scan finds the same model there, and nothing new.
    let again = adopted(e).await;
    assert_eq!(names(e), [REPO]);
    let files = again.iter().flat_map(|r| &r.files);
    assert!(files.clone().count() == 2 && files.clone().all(|f| f.verify == VerifyState::Verified));
    assert!(
        files
            .into_iter()
            .all(|f| f.action == adopt::Action::Unchanged)
    );
    let places = library::locations(&e.db, &e.store, &e.dirs).unwrap();
    let cache = places.apps.last().unwrap();
    assert_eq!((cache.app, cache.models), (Some(App::SourceCache), 1));

    let plan = maintain::unplace_plan(&e.db, &e.store, &e.dirs, REPO, App::SourceCache).unwrap();
    assert_eq!((plan.remove.len(), plan.keep.len()), (2, 0));
    maintain::deactivate(&e.db, &e.store, &e.dirs, &plan).unwrap();
    // Neither the folder nor the link to it is left, which the tools would
    // take for a download; the cache itself stays.
    let models = e.dirs.models(App::SourceCache).unwrap().join("models");
    assert!(!models.exists() && !link.is_symlink());
    assert!(e.dirs.models(App::SourceCache).unwrap().is_dir());
    assert!(e.store.contains(&sha256(&f.source.weights)));
    let told: Vec<String> = dedupd_core::activity::recent(e.store.home(), 2)
        .into_iter()
        .map(|a| a.text)
        .collect();
    assert_eq!(
        told,
        [
            "Deactivated in the ModelScope cache",
            "Activated in the ModelScope cache"
        ]
    );
}

#[tokio::test]
async fn a_link_that_cannot_be_removed_does_not_undo_a_deactivation() {
    use std::os::unix::fs::PermissionsExt;
    let f = fixture().await;
    let e = &f.e;
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::SourceCache]).await;
    let link = link_of_the_tools(e);
    let folder = link.parent().unwrap();
    let writable = |yes: bool| {
        let mode = if yes { 0o755 } else { 0o555 };
        fs::set_permissions(folder, fs::Permissions::from_mode(mode)).unwrap();
    };
    writable(false);
    let plan = maintain::unplace_plan(&e.db, &e.store, &e.dirs, REPO, App::SourceCache).unwrap();
    let done = maintain::deactivate(&e.db, &e.store, &e.dirs, &plan);
    writable(true);
    // The files are gone, so the model is out, whatever became of the link.
    assert_eq!(done.unwrap(), 2);
    assert!(link.is_symlink() && !cached(e).exists());
    let told = dedupd_core::activity::recent(e.store.home(), 1);
    assert_eq!(told[0].text, "Deactivated in the ModelScope cache");
}

#[tokio::test]
async fn what_modelscopes_tools_downloaded_is_adopted_and_shared() {
    let f = fixture().await;
    let e = &f.e;
    let folder = cached(e);
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join(WEIGHTS), &f.source.weights).unwrap();
    // A download that is not finished, and the link of the tools.
    fs::write(folder.join("other.gguf.incomplete"), b"part").unwrap();
    link_of_the_tools(e);
    let found = adopted(e).await;
    assert_eq!(names(e), [REPO]);
    assert_eq!(found.len(), 1);
    let files: Vec<_> = found[0]
        .files
        .iter()
        .map(|f| (&*f.rel_path, f.verify))
        .collect();
    assert_eq!(files, [(WEIGHTS, VerifyState::Verified)]);
    assert!(e.store.contains(&sha256(&f.source.weights)));

    // Activating it adds what is missing and leaves the file that is there.
    let before = fs::metadata(folder.join(WEIGHTS)).unwrap().ino();
    let done = pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::SourceCache]).await;
    let placed = &done.placed[0];
    assert_eq!((placed.present, placed.cloned), (1, 1), "{done:?}");
    assert_eq!(fs::metadata(folder.join(WEIGHTS)).unwrap().ino(), before);
}

#[tokio::test]
async fn a_second_copy_the_tools_download_becomes_a_clone() {
    let f = fixture().await;
    let e = &f.e;
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[]).await;
    let weights = cached(e).join(WEIGHTS);
    fs::create_dir_all(weights.parent().unwrap()).unwrap();
    fs::write(&weights, &f.source.weights).unwrap();
    adopted(e).await;
    let own = fs::metadata(&weights).unwrap().ino();
    let shared = maintain::reclaim(&e.db, &e.store, Duration::ZERO, false).unwrap();
    assert_eq!(shared.swapped, 1, "{shared:?}");
    assert_ne!(fs::metadata(&weights).unwrap().ino(), own);
    assert_eq!(fs::read(&weights).unwrap(), f.source.weights);
}

#[tokio::test]
async fn a_folder_of_an_older_version_is_used_as_its_tools_do() {
    let f = fixture().await;
    let e = &f.e;
    let old = e
        .dirs
        .models(App::SourceCache)
        .unwrap()
        .join("hub/models")
        .join(NAME);
    fs::create_dir_all(&old).unwrap();
    fs::write(old.join(".msc"), b"a record").unwrap();
    fs::write(old.join("README.md"), b"# Repo\n").unwrap();
    let done = pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::SourceCache]).await;
    assert_eq!((done.placed[0].present, done.placed[0].cloned), (1, 1));
    assert!(old.join(WEIGHTS).is_file() && !cached(e).exists());
    assert_eq!(adopted(e).await[0].files.len(), 2);
}

#[tokio::test]
async fn what_the_apps_hold_stays_modelscopes_after_a_scan() {
    let f = fixture().await;
    let e = &f.e;
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::Bionic, App::Ollama]).await;
    // A file the owner adds to the folder belongs to the same model.
    fs::write(e.dirs.bionic.join(NAME).join("note.txt"), "x").unwrap();
    let found = adopt::scan_apps(&e.db, &e.sources(), &e.dirs, &App::ALL).unwrap();
    adopt::adopt(
        &e.db,
        &e.store,
        Some(&e.providers),
        found,
        &Default::default(),
        &mut |_| {},
    )
    .await
    .unwrap();
    assert_eq!(names(e), [REPO]);
}

#[tokio::test]
async fn a_modelscope_model_is_archived_restored_and_deleted_like_another() {
    let f = fixture().await;
    let e = &f.e;
    let sha = sha256(&f.source.weights);
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::Bionic, App::Ollama]).await;
    archive::archive_apply(
        &e.db,
        &e.sources(),
        &e.store,
        &e.dirs,
        REPO,
        None,
        &mut |_| {},
    )
    .unwrap();
    assert!(!e.store.contains(&sha));
    assert!(!e.dirs.bionic.join(NAME).join(WEIGHTS).exists());
    archive::restore(&e.db, &e.sources(), &e.store, REPO, None, &mut |_| {}).unwrap();
    assert!(e.store.contains(&sha));
    delete::delete_apply(&e.db, &e.store, &e.dirs, REPO).unwrap();
    assert!(!e.store.contains(&sha) && names(e).is_empty());
    let left = f.dir.path().join("trunk/dedupd");
    assert!(!Home::new(left).blob_path(&sha).exists());
}

#[tokio::test]
async fn bionic_is_not_given_the_same_folder_twice() {
    let f = fixture().await;
    let e = &f.e;
    // The same name from Hugging Face is in Bionic already.
    let file = e.dirs.bionic.join(NAME).join(WEIGHTS);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, &f.source.weights).unwrap();
    let found = adopt::scan_apps(&e.db, &e.sources(), &e.dirs, &[App::Bionic]).unwrap();
    adopt::adopt(
        &e.db,
        &e.store,
        None,
        found,
        &Default::default(),
        &mut |_| {},
    )
    .await
    .unwrap();
    let done = pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::Bionic]).await;
    assert!(done.placed.is_empty());
    let why = &done.skipped[0].reason;
    assert!(
        why.contains("already has this model from Hugging Face"),
        "{why}"
    );
    // The weights were in the store: only the README came over the network.
    assert_eq!(done.downloaded, 1);
    let owners: Vec<String> = e
        .db()
        .placements()
        .unwrap()
        .into_iter()
        .map(|p| p.repo)
        .collect();
    assert_eq!(owners, [NAME]);
}

#[tokio::test]
async fn the_hugging_face_token_is_never_sent_to_modelscope() {
    let f = fixture().await;
    let hf = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let e = common::engine_with_token(
        &home,
        &hf.uri(),
        &dir.path().join("apps"),
        None,
        Some("secret"),
    );
    let e = common::with_provider(e, there(&f.source.server));
    Mock::given(header_exists("authorization"))
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .expect(0)
        .mount(&f.source.server)
        .await;
    let done = pull::pull(
        &e,
        &request(&format!("{REPO}:Q4_K_M"), &[App::Ollama]),
        &Arc::default(),
    )
    .await
    .unwrap();
    assert_eq!(done.placed.len(), 1, "{done:?}");
    // And Hugging Face is asked nothing about ModelScope's model.
    assert!(hf.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn modelscopes_answers_are_checked() {
    let f = fixture().await;
    let e = &f.e;
    let gone = e.snapshot("modelscope.cn/nobody/nothing", "main").await;
    assert!(matches!(
        gone,
        Err(ProviderError::NotAvailable { status: 404, .. })
    ));
    let branch = e.snapshot(REPO, "dev").await;
    assert!(matches!(
        branch,
        Err(ProviderError::NotAvailable { status: 404, .. })
    ));
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[]).await;
    let check = library::check_upstream(e, REPO).await.unwrap();
    assert_eq!((check.upstream, check.changed), (UpstreamState::Ok, false));

    // A listing with a path that climbs out of its folder is refused whole.
    let bad = MockServer::start().await;
    answer(
        &bad,
        "/api/v1/models/Org/Bad/repo/files",
        json!({"Data": {"Files": [{"Path": "../x.gguf", "Type": "blob", "Size": 1,
                                   "Sha256": "a".repeat(64)}]}}),
    )
    .await;
    answer(
        &bad,
        "/openapi/v1/models/Org/Bad",
        json!({"data": {"id": "Org/Bad"}}),
    )
    .await;
    let client = there(&bad);
    let refused = client.snapshot("Org/Bad", COMMIT).await;
    assert!(
        matches!(refused, Err(ProviderError::Malformed(_))),
        "{refused:?}"
    );
}

#[tokio::test]
async fn a_model_an_older_build_took_for_ollamas_goes_on_under_its_source() {
    use dedupd_core::db::PROVIDER_OLLAMA;
    let f = fixture().await;
    let e = &f.e;
    let id = e
        .db()
        .upsert_repo(PROVIDER_OLLAMA, "modelscope.cn/org/repo-gguf")
        .unwrap();
    pulled(&f, &format!("{REPO}:Q4_K_M"), &[App::Ollama]).await;
    assert_eq!(names(e), [REPO]);
    let now = e.db().repo_id("modelscope.cn", REPO).unwrap();
    assert_eq!(now, Some(id));
}

#[tokio::test]
async fn a_search_is_asked_in_modelscopes_words() {
    use dedupd_api::hub::{SearchQuery, SearchSort};
    use dedupd_api::library::FitState;
    let f = fixture().await;
    let model = |id: &str, tags: &[&str], task: &str, size: u64| {
        json!({"id": id, "tasks": [task], "tags": tags, "params": 1_000_000_000u64,
               "file_size": size, "license": "mit", "downloads": 7, "likes": 1,
               "private": false, "gated": false})
    };
    let mlx = ["library:mlx", "library:safetensors", "custom_tag:gguf"];
    Mock::given(method("GET"))
        .and(path("/openapi/v1/models"))
        .and(query_param("search", "qwen 3"))
        .and(query_param("filter.library", "mlx"))
        .and(query_param("filter.task", "auto-speech-recognition"))
        .and(query_param("sort", "last_modified"))
        .and(query_param("page_size", "50"))
        .respond_with(|r: &wiremock::Request| {
            let page = r.url.query_pairs().find(|(n, _)| n == "page_number");
            let page: usize = page.unwrap().1.parse().unwrap();
            assert!(page <= 60, "beyond what ModelScope lists");
            ResponseTemplate::new(200).set_body_json(json!({"success": true, "data": {
                "total_count": 9000, "models": [
                    {"id": format!("org/page-{page}"), "tasks": [], "tags": []}]}}))
        })
        .with_priority(2)
        .mount(&f.source.server)
        .await;
    Mock::given(method("GET"))
        .and(path("/openapi/v1/models"))
        .and(query_param("search", "one"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"data": {
            "total_count": 2, "models": [
                model("org/one", &mlx, "auto-speech-recognition", 3_000_000_000),
                model("org/\u{6a21}\u{578b}", &[], "text-generation", 1)]}})))
        .mount(&f.source.server)
        .await;
    let mut query = SearchQuery {
        source: SOURCE.id.into(),
        text: " qwen 3 ".into(),
        format: "mlx".into(),
        task: "automatic-speech-recognition".into(),
        sort: SearchSort::Modified,
        ..Default::default()
    };
    let search = f.e.providers.at(SOURCE.id).unwrap();
    let page = search.search(&query, 100).await.unwrap();
    assert_eq!(page.models[0].name, "org/page-1");
    assert_eq!(page.next.as_deref(), Some("2"));
    // It lists 3000 at the most, whatever it counts.
    query.cursor = Some("60".into());
    assert_eq!(search.search(&query, 100).await.unwrap().next, None);
    for bad in ["61", "0", "-1", "x&page_size=9"] {
        query.cursor = Some(bad.into());
        let refused = search.search(&query, 100).await;
        assert!(matches!(refused, Err(ProviderError::Malformed(_))), "{bad}");
    }

    let one = SearchQuery {
        text: "one".into(),
        ..Default::default()
    };
    let page = search.search(&one, 40).await.unwrap();
    assert_eq!(
        (page.models.len(), page.next),
        (1, None),
        "a name that is none is out"
    );
    let found = &page.models[0];
    let meta = &found.meta;
    assert_eq!(meta.formats, ["mlx", "safetensors"]);
    assert_eq!(meta.author.as_deref(), Some("org"));
    let task = meta.pipeline_tag.as_deref();
    assert_eq!(task, Some("automatic-speech-recognition"));
    // Judged by the size of its files, not by its count of parameters.
    let fit = dedupd_core::fit::estimate(found, &[common::test_machine()]);
    assert_eq!((fit.state, fit.need), (FitState::Fits, 3_000_000_000));

    // The weights in two formats are counted once.
    let mut twice = found.clone();
    twice.counted.files_bytes = Some(9_000_000_000);
    twice.meta.formats = vec!["safetensors".to_string()];
    let fit = dedupd_core::fit::estimate(&twice, &[common::test_machine()]);
    assert_eq!(fit.need, 2_000_000_000);

    // A count of a helper file, as ModelScope gives for some, says nothing.
    let judged = |params: u64| {
        let helper = json!({"total_count": 1, "models": [
            {"id": "org/big-GGUF", "tasks": [], "tags": ["library:gguf"],
             "params": params, "file_size": 5_888_000_000_000u64}]});
        async move {
            let server = MockServer::start().await;
            answer(&server, "/openapi/v1/models", json!({"data": helper})).await;
            let there = there(&server);
            let page = there.search(&SearchQuery::default(), 9).await.unwrap();
            dedupd_core::fit::estimate(&page.models[0], &[common::test_machine()]).state
        }
    };
    assert_eq!(judged(485_268_480).await, FitState::Unknown);
    assert_eq!(judged(284_000_000_000).await, FitState::TooLarge);
}
