//! A home that a build with ModelScope used, opened by a build without it:
//! what is kept stays as it was recorded, and nobody is asked about it.
#![cfg(not(feature = "modelscope"))]

mod common;

use dedupd_api::app::App;
use dedupd_core::db::{NewPlacement, PROVIDER_HF, PROVIDER_OLLAMA};
use dedupd_core::hub::HubError;
use dedupd_core::{Home, adopt, library};
use wiremock::MockServer;

const REPO: &str = "modelscope.cn/org/repo-gguf";

#[tokio::test]
async fn a_model_of_a_source_left_out_stays_and_is_not_asked_about() {
    let hub = MockServer::start().await;
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let apps = dir.path().join("apps");
    let e = common::engine(&home, &hub.uri(), &apps, None);
    // As the other build left it: a model of that source, in Bionic.
    let file = e.dirs.bionic.join("org/repo-gguf/model.gguf");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, common::gguf(1000)).unwrap();
    let id = e.db().upsert_repo("modelscope", REPO).unwrap();
    let sha = "ab".repeat(32);
    e.db().upsert_blob(&sha, 1000, None).unwrap();
    e.db()
        .upsert_placement(&NewPlacement {
            app: App::Bionic.as_str(),
            path: file.to_str().unwrap(),
            repo_id: id,
            rel_path: "model.gguf",
            sha256: &sha,
            size: 1000,
            mtime_ns: 0,
            origin: "placed",
            verify_state: "unchecked",
            verified_commit: None,
            shared: true,
            derived: None,
        })
        .unwrap();

    // Ollama's manifest of it is the same model, and its files in Bionic
    // are not taken for a model of the same name on Hugging Face.
    let again = e.db().upsert_repo(PROVIDER_OLLAMA, REPO).unwrap();
    assert_eq!(again, id);
    let found = adopt::scan_apps(&e.db, &e.dirs, &[App::Bionic]).unwrap();
    assert!(found.is_empty(), "{found:?}");
    assert_eq!(e.db().repo_id(PROVIDER_HF, "org/repo-gguf").unwrap(), None);

    // Nobody can be asked for it, and it is not noted as gone.
    let asked = e.snapshot(REPO, "main").await;
    assert!(matches!(asked, Err(HubError::Malformed(_))), "{asked:?}");
    let check = library::check_upstream(&e, REPO).await;
    let why = check.unwrap_err().to_string();
    assert!(why.contains("not from a source this dedupd"), "{why}");
    let why = e.db().known_source_repo(REPO).unwrap_err().to_string();
    assert!(why.contains("a source this dedupd does not"), "{why}");
    assert!(hub.received_requests().await.unwrap().is_empty());
}
