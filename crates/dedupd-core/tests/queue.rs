//! The download queue against a fake Hub: parts, waiting out a busy server,
//! pause, cancel, and continuing after a restart.
#![cfg(target_os = "macos")]

mod common;

use common::{COMMIT, PART_SIZE, REPO, Ranged, engine, git_oid, sha256};
use dedupd_api::app::App;
use dedupd_api::jobs::{FileStage, JobAction, JobKind, JobState};
use dedupd_core::Home;
use dedupd_core::engine::Engine;
use dedupd_core::queue::record::JobRecord;
use dedupd_core::queue::{Queue, QueueError};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const MODEL: &str = "org/Repo-GGUF:Q4_K_M";
const WEIGHTS: &str = "model-Q4_K_M.gguf";

struct Upstream {
    server: MockServer,
    weights: Vec<u8>,
    config: Vec<u8>,
}

impl Upstream {
    fn weights_path() -> String {
        format!("/{REPO}/resolve/{COMMIT}/{WEIGHTS}")
    }

    /// The range of the one look at the start of the weights that the audit
    /// takes before anything is downloaded (the file is smaller than its
    /// first look, so it is the whole file).
    fn first_look(&self) -> String {
        format!("bytes=0-{}", self.weights.len() - 1)
    }

    /// The `Range` headers of the requests for the weights, in order,
    /// without the audit's look at the start.
    async fn weight_ranges(&self) -> Vec<String> {
        let requests = self.server.received_requests().await.unwrap();
        requests
            .iter()
            .filter(|r| r.url.path() == Self::weights_path())
            .map(|r| {
                r.headers
                    .get("range")
                    .map(|v| v.to_str().unwrap().to_string())
                    .unwrap_or_default()
            })
            .filter(|range| *range != self.first_look())
            .collect()
    }
}

/// A Hub with one repository: weights of four parts and a small config.
/// With `files`, the files themselves are served too.
async fn upstream(files: bool) -> Upstream {
    let weights = common::gguf(4 * PART_SIZE as usize);
    let config = b"{\"a\":1}\n".to_vec();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT, "id": REPO})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/{COMMIT}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT, "id": REPO})))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/tree/{COMMIT}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"type": "file", "path": WEIGHTS, "size": weights.len(), "oid": "pointer",
             "lfs": {"oid": sha256(&weights), "size": weights.len(), "pointerSize": 134}},
            {"type": "file", "path": "config.json", "size": config.len(), "oid": git_oid(&config)}
        ])))
        .mount(&server)
        .await;
    let up = Upstream {
        server,
        weights,
        config,
    };
    if files {
        serve_files(&up).await;
    }
    up
}

async fn serve_files(up: &Upstream) {
    for (file, body) in [(WEIGHTS, &up.weights), ("config.json", &up.config)] {
        Mock::given(method("GET"))
            .and(path(format!("/{REPO}/resolve/{COMMIT}/{file}")))
            .respond_with(Ranged(body.clone()))
            .mount(&up.server)
            .await;
    }
}

struct Scene {
    _dir: tempfile::TempDir,
    home: Home,
    engine: Arc<Engine>,
    queue: Arc<Queue>,
}

fn scene(up: &Upstream) -> Scene {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let engine = engine(&home, &up.server.uri(), &dir.path().join("apps"), None);
    engine.fetcher.set_patient(true);
    let queue = Queue::open(engine.clone()).unwrap();
    Scene {
        _dir: dir,
        home,
        engine,
        queue,
    }
}

fn add(queue: &Arc<Queue>) -> i64 {
    queue
        .add(MODEL, vec![], vec![App::Bionic], false, JobKind::Download)
        .unwrap()
}

async fn settled(queue: &Arc<Queue>, id: i64) -> JobRecord {
    tokio::time::timeout(Duration::from_secs(30), queue.settled(id))
        .await
        .expect("the job settles in time")
        .unwrap()
}

/// Wait until the job has some bytes but not all of them.
async fn under_way(queue: &Arc<Queue>, id: i64) -> JobRecord {
    for _ in 0..600 {
        let record = queue.get(id).unwrap();
        if record.bytes_done > 0 {
            assert_ne!(
                record.state,
                JobState::Done,
                "the download was too fast to stop"
            );
            return record;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the download never started");
}

fn leftovers(home: &Home) -> Vec<String> {
    fs::read_dir(home.tmp_dir())
        .map(|dir| {
            dir.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn placed(engine: &Engine) -> std::path::PathBuf {
    engine.dirs.bionic.join(REPO).join(WEIGHTS)
}

fn history(record: &JobRecord) -> String {
    record
        .events
        .iter()
        .map(|e| e.text.as_str())
        .collect::<Vec<_>>()
        .join(" | ")
}

#[tokio::test]
async fn a_job_downloads_in_parts_verifies_and_places() {
    let up = upstream(true).await;
    let s = scene(&up);
    let id = add(&s.queue);
    let record = settled(&s.queue, id).await;

    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    // The job said it was checking, before the download and after it.
    let said = history(&record);
    assert!(
        said.contains("checking: Looking at the file names"),
        "before the download: {said}"
    );
    assert!(
        said.contains("checking: Looking at the stored files again")
            || said.contains("checking: Checking the stored files"),
        "after the download: {said}"
    );
    let at = |word: &str| {
        said.find(word)
            .unwrap_or_else(|| panic!("{word} in {said}"))
    };
    assert!(at("checking: Looking at the file names") < at("downloading"));
    assert!(at("downloading") < at("placing"));
    assert_eq!(record.commit.as_deref(), Some(COMMIT));
    assert_eq!(record.bytes_total, record.bytes_done);
    assert_eq!(record.files.len(), 2);
    assert!(record.files.iter().all(|f| f.stage == FileStage::Stored));
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
    let outcome = record.outcome.unwrap();
    assert_eq!(outcome.downloaded, 2);

    let mut ranges = up.weight_ranges().await;
    ranges.sort();
    assert_eq!(
        ranges,
        [
            "bytes=0-99999",
            "bytes=100000-199999",
            "bytes=200000-299999",
            "bytes=300000-399999"
        ]
    );
    assert!(leftovers(&s.home).is_empty(), "{:?}", leftovers(&s.home));
    // The queue is in the database: a second queue on it sees the job.
    let again = Queue::open(s.engine.clone()).unwrap();
    assert_eq!(again.get(id).unwrap().state, JobState::Done);
}

#[tokio::test]
async fn parts_that_are_already_there_are_not_fetched_again() {
    let up = upstream(true).await;
    let s = scene(&up);
    let sha = sha256(&up.weights);
    // The first two parts of an earlier attempt, and the note of them.
    let mut partial = up.weights.clone();
    partial[2 * PART_SIZE as usize..].fill(0);
    fs::write(s.engine.store.tmp_path(&format!("{sha}.part")), partial).unwrap();
    fs::write(
        s.engine.store.tmp_path(&format!("{sha}.parts")),
        json!({"size": up.weights.len(), "part": PART_SIZE, "done": [0, 1]}).to_string(),
    )
    .unwrap();

    let id = add(&s.queue);
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
    let mut ranges = up.weight_ranges().await;
    ranges.sort();
    assert_eq!(ranges, ["bytes=200000-299999", "bytes=300000-399999"]);
}

#[tokio::test]
async fn a_busy_server_is_waited_out_and_the_window_is_cut() {
    let up = upstream(false).await;
    // The audit's look at the start is answered; the first two requests
    // for the weights after it are told to come back later.
    Mock::given(method("GET"))
        .and(path(Upstream::weights_path()))
        .and(wiremock::matchers::header(
            "range",
            up.first_look().as_str(),
        ))
        .respond_with(Ranged(up.weights.clone()))
        .with_priority(1)
        .mount(&up.server)
        .await;
    Mock::given(method("GET"))
        .and(path(Upstream::weights_path()))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "1")
                .insert_header("ratelimit", r#""resolvers";r=2000;t=600"#)
                .insert_header(
                    "ratelimit-policy",
                    r#""fixed window";"resolvers";q=3000;w=300"#,
                ),
        )
        .up_to_n_times(2)
        .with_priority(2)
        .mount(&up.server)
        .await;
    serve_files(&up).await;
    let s = scene(&up);
    let started = std::time::Instant::now();
    let id = add(&s.queue);
    let record = settled(&s.queue, id).await;

    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert!(
        history(&record).contains("waiting server: Hugging Face asked for a pause"),
        "{}",
        history(&record)
    );
    assert!(
        started.elapsed() >= Duration::from_secs(1),
        "the pause was kept"
    );
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
    let state = s.engine.governor.state();
    assert_eq!(state.budgets[0].name, "resolvers");
    assert_eq!(state.budgets[0].quota, 3000);
}

#[tokio::test]
async fn pause_keeps_what_is_there_and_resume_finishes() {
    let up = upstream(true).await;
    let s = scene(&up);
    // Slow enough to stop half way.
    s.engine.governor.configure(8, 100_000);
    let id = add(&s.queue);
    under_way(&s.queue, id).await;
    s.queue.pause(id).await.unwrap();

    let paused = s.queue.get(id).unwrap();
    assert_eq!(paused.state, JobState::Paused);
    let sha = sha256(&up.weights);
    assert!(
        leftovers(&s.home).contains(&format!("{sha}.part")),
        "the partial file is kept: {:?}",
        leftovers(&s.home)
    );
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        s.queue.get(id).unwrap().state,
        JobState::Paused,
        "it stays paused"
    );

    s.engine.governor.configure(8, 0);
    s.queue.resume(id).unwrap();
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert_eq!(record.bytes_done, record.bytes_total);
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
    assert!(leftovers(&s.home).is_empty());
}

#[tokio::test]
async fn an_action_whose_caller_goes_away_is_still_finished() {
    let up = upstream(true).await;
    let s = scene(&up);
    s.engine.governor.configure(8, 100_000);
    let id = add(&s.queue);
    under_way(&s.queue, id).await;

    // The request is dropped at its first wait, as when the app quits or
    // the client's time runs out.
    let asked = s.queue.act(id, JobAction::Pause);
    let _ = tokio::time::timeout(Duration::ZERO, asked).await;

    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Paused, "{}", history(&record));
    // The job gave its place back and can be continued.
    s.engine.governor.configure(8, 0);
    s.queue.resume(id).unwrap();
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
}

#[tokio::test]
async fn a_job_is_started_once_and_not_cut_off_while_placing() {
    // Placing offers nothing: files are not left half put into an app.
    assert!(JobState::Placing.actions().is_empty());

    let up = upstream(true).await;
    let s = scene(&up);
    s.engine.governor.configure(8, 100_000);
    let id = add(&s.queue);
    under_way(&s.queue, id).await;
    // A job that is working is not started a second time.
    assert!(s.queue.act(id, JobAction::Start).await.is_err());
    // Pause and Cancel at the same time: Cancel has the last word.
    let (paused, cancelled) = tokio::join!(
        s.queue.act(id, JobAction::Pause),
        s.queue.act(id, JobAction::Cancel)
    );
    assert!(cancelled.is_ok() || paused.is_ok());
    if cancelled.is_ok() {
        assert_eq!(s.queue.get(id).unwrap().state, JobState::Cancelled);
        assert!(leftovers(&s.home).is_empty(), "{:?}", leftovers(&s.home));
    }
}

#[tokio::test]
async fn cancel_removes_what_was_downloaded() {
    let up = upstream(true).await;
    let s = scene(&up);
    s.engine.governor.configure(8, 100_000);
    let id = add(&s.queue);
    under_way(&s.queue, id).await;
    s.queue.cancel(id).await.unwrap();

    let record = s.queue.get(id).unwrap();
    assert_eq!(record.state, JobState::Cancelled);
    assert!(leftovers(&s.home).is_empty(), "{:?}", leftovers(&s.home));
    assert!(!placed(&s.engine).exists());
    assert!(
        s.queue.pause(id).await.is_err(),
        "a finished job cannot be paused"
    );
    assert_eq!(s.queue.clear_finished().unwrap(), 1);
    assert!(s.queue.get(id).is_err());
}

#[tokio::test]
async fn a_job_that_was_working_continues_after_a_restart() {
    let up = upstream(true).await;
    let s = scene(&up);
    s.engine.governor.configure(8, 100_000);
    let id = add(&s.queue);
    under_way(&s.queue, id).await;

    // The daemon stops without a word: the job is "downloading" in the
    // database, and nothing is running.
    let saved: Vec<String> = s
        .engine
        .db()
        .downloads()
        .unwrap()
        .into_iter()
        .map(|(_, text)| text)
        .collect();
    assert!(
        saved[0].contains(r#""state":"downloading""#),
        "{}",
        saved[0]
    );
    s.queue.pause(id).await.unwrap();
    s.engine
        .db()
        .save_download(id, "downloading", &saved[0])
        .unwrap();
    s.engine.governor.configure(8, 0);

    let restarted = Queue::open(s.engine.clone()).unwrap();
    assert_eq!(restarted.get(id).unwrap().state, JobState::Queued);
    restarted.start();
    let record = settled(&restarted, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert!(history(&record).contains("continued after the daemon restarted"));
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
}

#[tokio::test]
async fn a_model_the_hub_will_not_show_needs_the_owner() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let up = Upstream {
        server,
        weights: vec![],
        config: vec![],
    };
    let s = scene(&up);
    let id = add(&s.queue);
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::NeedsAttention);
    let why = record.detail.unwrap();
    assert!(why.contains("gated") && why.contains("HTTP 401"), "{why}");

    // Asking again is allowed, and ends the same way.
    s.queue.resume(id).unwrap();
    assert_eq!(settled(&s.queue, id).await.state, JobState::NeedsAttention);
    assert!(
        s.queue
            .add("not a model", vec![], vec![], false, JobKind::Download)
            .is_err()
    );
}

#[tokio::test]
async fn a_file_that_arrives_damaged_twice_needs_the_owner() {
    let up = upstream(false).await;
    let mut damaged = up.weights.clone();
    let last = damaged.len() - 5;
    damaged[last] ^= 0xff;
    for (file, body) in [(WEIGHTS, &damaged), ("config.json", &up.config)] {
        Mock::given(method("GET"))
            .and(path(format!("/{REPO}/resolve/{COMMIT}/{file}")))
            .respond_with(Ranged(body.clone()))
            .mount(&up.server)
            .await;
    }
    let s = scene(&up);
    let id = add(&s.queue);
    let record = settled(&s.queue, id).await;
    assert_eq!(
        record.state,
        JobState::NeedsAttention,
        "{}",
        history(&record)
    );
    assert!(record.detail.unwrap().contains("damaged twice"));
    assert_eq!(
        up.weight_ranges().await.len(),
        8,
        "fetched twice, part by part"
    );
    assert!(leftovers(&s.home).is_empty(), "{:?}", leftovers(&s.home));
    assert!(!Path::new(&placed(&s.engine)).exists());
}

#[tokio::test]
async fn a_job_says_which_apps_took_the_model_and_why_the_others_did_not() {
    // The fake Hub has no Ollama manifest for the model, so Ollama cannot
    // be given it; Bionic can.
    let up = upstream(true).await;
    let s = scene(&up);

    // Into none of its apps: the download is done and kept, and the job
    // says the app did not take it. Trying again would get the same answer,
    // so it does not wait for the owner.
    let id = s
        .queue
        .add(MODEL, vec![], vec![App::Ollama], false, JobKind::Activation)
        .unwrap();
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert_eq!(record.detail, None);
    assert!(record.activated().is_empty(), "{:?}", record.activated());
    let not = record.not_activated();
    assert_eq!(not.len(), 1, "{not:?}");
    assert_eq!(not[0].app, App::Ollama);
    assert!(!not[0].temporary);
    assert!(not[0].reason.contains("HTTP 404"), "{}", not[0].reason);
    assert_eq!(record.bytes_done, record.bytes_total);
    assert!(s.engine.store.contains(&sha256(&up.weights)));

    // Into one of two: the one that took it is named, and the note says why
    // the other did not.
    let id = s
        .queue
        .add(
            MODEL,
            vec![],
            vec![App::Bionic, App::Ollama],
            false,
            JobKind::Download,
        )
        .unwrap();
    let record = settled(&s.queue, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert_eq!(record.activated(), [App::Bionic]);
    assert!(
        history(&record).contains("not activated in Ollama: "),
        "{}",
        history(&record)
    );
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
    // Asked as a download, it found every file stored: it is shown with
    // the activations.
    assert_eq!(record.kind, JobKind::Download);
    assert_eq!(record.shown_as(), JobKind::Activation);

    // Each app's answer is in the activity list, newest first.
    let entries = dedupd_core::activity::recent(&s.home, 10);
    let seen: Vec<(Option<App>, bool)> = entries.iter().map(|e| (e.app, e.ok)).collect();
    assert_eq!(
        seen,
        [
            (Some(App::Ollama), false),
            (Some(App::Bionic), true),
            (Some(App::Ollama), false)
        ]
    );
    assert_eq!(entries[1].text, "Activated in Bionic");
    assert!(
        !entries[0].text.starts_with("not placed"),
        "{}",
        entries[0].text
    );
}

#[tokio::test]
async fn an_activation_cut_off_while_placing_finishes_after_a_restart() {
    let up = upstream(true).await;
    let s = scene(&up);
    let id = s
        .queue
        .add(MODEL, vec![], vec![App::Bionic], false, JobKind::Activation)
        .unwrap();
    let done = settled(&s.queue, id).await;
    assert_eq!(done.state, JobState::Done, "{}", history(&done));

    // The daemon stopped while the job was placing, part of the way: the
    // record says "placing" and the app's copy is missing.
    fs::remove_file(placed(&s.engine)).unwrap();
    let mut cut = done.clone();
    cut.state = JobState::Placing;
    cut.finished_at = None;
    s.engine
        .db()
        .save_download(id, "placing", &serde_json::to_string(&cut).unwrap())
        .unwrap();

    let restarted = Queue::open(s.engine.clone()).unwrap();
    restarted.start();
    let record = settled(&restarted, id).await;
    assert_eq!(record.state, JobState::Done, "{}", history(&record));
    assert_eq!(record.activated(), [App::Bionic]);
    assert_eq!(fs::read(placed(&s.engine)).unwrap(), up.weights);
}

#[tokio::test]
async fn an_app_that_could_not_be_asked_just_now_waits_for_the_owner() {
    // Hugging Face fails on its side when asked for the Ollama manifest:
    // trying again may work, so the job waits with Try Again.
    let up = upstream(true).await;
    Mock::given(method("GET"))
        .and(path(format!("/v2/{REPO}/manifests/Q4_K_M")))
        .respond_with(ResponseTemplate::new(503))
        .mount(&up.server)
        .await;
    let s = scene(&up);
    let id = s
        .queue
        .add(MODEL, vec![], vec![App::Ollama], false, JobKind::Activation)
        .unwrap();
    let record = settled(&s.queue, id).await;
    assert_eq!(
        record.state,
        JobState::NeedsAttention,
        "{}",
        history(&record)
    );
    let detail = record.detail.clone().unwrap_or_default();
    assert!(detail.starts_with("not activated in Ollama: "), "{detail}");
    assert!(record.not_activated()[0].temporary);
    // The file is stored all the same.
    assert!(s.engine.store.contains(&sha256(&up.weights)));
}

#[tokio::test]
async fn a_job_another_build_saved_is_removed_when_the_queue_opens() {
    let up = upstream(true).await;
    let s = scene(&up);
    let db = s.engine.db();
    let foreign = db.insert_download("queued").unwrap();
    db.save_download(
        foreign,
        "queued",
        r#"{"repo":"org/Repo","state":"teleporting"}"#,
    )
    .unwrap();
    assert!(db.has_unfinished_job("org/Repo").unwrap());
    drop(db);
    let queue = Queue::open(s.engine.clone()).unwrap();
    assert!(queue.get(foreign).is_err());
    let db = s.engine.db();
    assert!(db.downloads().unwrap().is_empty());
    assert!(!db.has_unfinished_job("org/Repo").unwrap());
}

#[tokio::test]
async fn trying_again_asks_only_the_apps_that_did_not_take_the_model() {
    let up = upstream(true).await;
    Mock::given(method("GET"))
        .and(path(format!("/v2/{REPO}/manifests/Q4_K_M")))
        .respond_with(ResponseTemplate::new(503))
        .mount(&up.server)
        .await;
    let s = scene(&up);
    let told = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let count = told.clone();
    s.queue.on_placed(move || {
        count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    });
    let told = || told.load(std::sync::atomic::Ordering::SeqCst);
    let id = s
        .queue
        .add(
            MODEL,
            vec![],
            vec![App::Bionic, App::Ollama],
            false,
            JobKind::Activation,
        )
        .unwrap();
    let first = settled(&s.queue, id).await;
    assert_eq!(first.state, JobState::NeedsAttention, "{}", history(&first));
    assert_eq!(first.activated(), [App::Bionic]);
    // Bionic has new files, so whoever follows the daemon is told, also
    // though the job now waits for the owner.
    assert_eq!(told(), 1);

    // Try Again: Ollama still cannot be asked. Bionic is not placed or told
    // about again, and the job still says it took the model.
    s.queue.resume(id).unwrap();
    let again = settled(&s.queue, id).await;
    assert_eq!(again.state, JobState::NeedsAttention, "{}", history(&again));
    assert_eq!(again.activated(), [App::Bionic]);
    assert_eq!(again.not_activated()[0].app, App::Ollama);
    // The second run placed nothing, and says nothing.
    assert_eq!(told(), 1);
    // What the first run downloaded is still part of the job.
    let downloaded = |r: &JobRecord| r.outcome.as_ref().unwrap().downloaded;
    assert!(downloaded(&first) > 0, "{}", history(&first));
    assert_eq!(downloaded(&again), downloaded(&first));
    let told = dedupd_core::activity::recent(&s.home, 10)
        .iter()
        .filter(|e| e.app == Some(App::Bionic))
        .count();
    assert_eq!(told, 1);
}

/// A Hub that answers nothing but "try later": a job stays at work, waiting
/// for the network, for as long as a test needs.
async fn away() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(wiremock::matchers::path_regex(".*"))
        .respond_with(ResponseTemplate::new(503))
        .mount(&server)
        .await;
    server
}

fn scene_at(server: &MockServer) -> Scene {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let engine = engine(&home, &server.uri(), &dir.path().join("apps"), None);
    let queue = Queue::open(engine.clone()).unwrap();
    Scene {
        _dir: dir,
        home,
        engine,
        queue,
    }
}

fn add_model(queue: &Arc<Queue>, model: &str) -> i64 {
    queue
        .add(model, vec![], vec![App::Bionic], false, JobKind::Download)
        .unwrap()
}

/// Wait until the job's state is one of `states`.
async fn in_state(queue: &Arc<Queue>, id: i64, states: &[JobState]) -> JobState {
    for _ in 0..1500 {
        let state = queue.get(id).unwrap().state;
        if states.contains(&state) {
            return state;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!(
        "download {id} is {:?}, not one of {states:?}",
        queue.get(id).unwrap().state
    );
}

/// What a job is while the Hub only answers "try later": asking, or waiting
/// for the network or the server, as the governor reads the answers.
const AT_WORK: [JobState; 3] = [
    JobState::Resolving,
    JobState::WaitingNetwork,
    JobState::WaitingServer,
];

#[tokio::test]
async fn three_jobs_work_at_once_and_the_next_starts_when_one_ends() {
    let server = away().await;
    let s = scene_at(&server);
    let ids: Vec<i64> = ["org/a", "org/b", "org/c", "org/d", "org/e"]
        .iter()
        .map(|model| add_model(&s.queue, model))
        .collect();
    for id in &ids[..3] {
        in_state(&s.queue, *id, &AT_WORK).await;
    }
    assert_eq!(s.queue.get(ids[3]).unwrap().state, JobState::Queued);
    assert_eq!(s.queue.get(ids[4]).unwrap().state, JobState::Queued);

    // One ends: the next in line gets its turn, and only that one.
    s.queue.act(ids[0], JobAction::Cancel).await.unwrap();
    in_state(&s.queue, ids[3], &AT_WORK).await;
    assert_eq!(s.queue.get(ids[4]).unwrap().state, JobState::Queued);

    // The owner starts the last one ahead of the queue.
    s.queue.act(ids[4], JobAction::Start).await.unwrap();
    in_state(&s.queue, ids[4], &AT_WORK).await;
    // A restart finds its new state written down, not "queued".
    let saved = s.engine.db().downloads().unwrap();
    let row = &saved.iter().find(|(id, _)| *id == ids[4]).unwrap().1;
    assert!(!row.contains("\"state\":\"queued\""), "{row}");
    for id in &ids[1..] {
        s.queue.act(*id, JobAction::Cancel).await.unwrap();
    }
}

#[tokio::test]
async fn a_job_that_waits_for_its_turn_can_be_paused_and_cancelled() {
    let server = away().await;
    let s = scene_at(&server);
    let ids: Vec<i64> = ["org/a", "org/b", "org/c", "org/d", "org/e"]
        .iter()
        .map(|model| add_model(&s.queue, model))
        .collect();
    in_state(&s.queue, ids[2], &AT_WORK).await;

    s.queue.act(ids[3], JobAction::Pause).await.unwrap();
    assert_eq!(s.queue.get(ids[3]).unwrap().state, JobState::Paused);
    s.queue.act(ids[4], JobAction::Cancel).await.unwrap();
    assert_eq!(s.queue.get(ids[4]).unwrap().state, JobState::Cancelled);
    // A paused job does not take the turn of one that ends.
    s.queue.act(ids[0], JobAction::Cancel).await.unwrap();
    assert_eq!(s.queue.get(ids[3]).unwrap().state, JobState::Paused);
    for id in [ids[1], ids[2], ids[3]] {
        s.queue.act(id, JobAction::Cancel).await.unwrap();
    }
    assert!(leftovers(&s.home).is_empty(), "{:?}", leftovers(&s.home));
}

#[tokio::test]
async fn the_queue_says_which_kind_of_no_it_is() {
    let server = away().await;
    let s = scene_at(&server);
    let kind = |e: anyhow::Error| match e.downcast::<QueueError>() {
        Ok(QueueError::NoSuchJob(id)) => format!("none {id}"),
        Ok(QueueError::NotAllowed(why)) => format!("no: {why}"),
        Err(other) => format!("failure: {other:#}"),
    };
    assert_eq!(
        kind(s.queue.act(41, JobAction::Pause).await.unwrap_err()),
        "none 41"
    );
    assert_eq!(kind(s.queue.get(41).unwrap_err()), "none 41");
    let id = add_model(&s.queue, "org/a");
    in_state(&s.queue, id, &AT_WORK).await;
    let said = kind(s.queue.act(id, JobAction::Remove).await.unwrap_err());
    assert!(
        said.starts_with("no: ") && said.ends_with("it cannot be removed now"),
        "{said}"
    );
    s.queue.act(id, JobAction::Cancel).await.unwrap();
    s.queue.act(id, JobAction::Remove).await.unwrap();
    assert_eq!(kind(s.queue.get(id).unwrap_err()), format!("none {id}"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn equal_requests_at_the_same_moment_are_one_job() {
    let server = away().await;
    let s = scene_at(&server);
    let ask = |queue: Arc<Queue>| {
        tokio::task::spawn_blocking(move || {
            queue
                .add_or_find("org/a", vec![], vec![App::Bionic], false, JobKind::Download)
                .unwrap()
        })
    };
    let asked: Vec<_> = (0..12).map(|_| ask(s.queue.clone())).collect();
    let mut answers = Vec::new();
    for one in asked {
        answers.push(one.await.unwrap());
    }
    let id = answers[0].0;
    assert!(answers.iter().all(|(found, _)| *found == id), "{answers:?}");
    assert_eq!(answers.iter().filter(|(_, there)| !there).count(), 1);
    assert_eq!(s.queue.snapshot().jobs.len(), 1);

    // Other apps are another job; a paused one is set going again.
    let other = s
        .queue
        .add_or_find("org/a", vec![], vec![App::Hf], false, JobKind::Download)
        .unwrap();
    assert!(other.0 != id && !other.1);
    in_state(&s.queue, id, &AT_WORK).await;
    s.queue.act(id, JobAction::Pause).await.unwrap();
    assert_eq!(s.queue.get(id).unwrap().state, JobState::Paused);
    let again = s
        .queue
        .add_or_find("org/a", vec![], vec![App::Bionic], false, JobKind::Download)
        .unwrap();
    assert_eq!(again, (id, true));
    assert_ne!(s.queue.get(id).unwrap().state, JobState::Paused);
    for job in [id, other.0] {
        s.queue.act(job, JobAction::Cancel).await.unwrap();
    }
}
