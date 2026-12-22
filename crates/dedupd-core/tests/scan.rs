//! The virus scanner as a source of findings: the ClamAV client against a
//! fake `clamd` that speaks its protocol on a Unix socket, and the pull,
//! the front-end gate and the pass that scans again, against a fake Hub.
//! The "malware" is a marker string of our own in an inert file; no real
//! sample is used.
#![cfg(target_os = "macos")]

mod common;

use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use common::{COMMIT, Ranged, engine_with_scanner, git_oid, sha256};
use dedupd_api::audit::{Kind, Level, ScannerInfo, ScannerState};
use dedupd_core::Home;
use dedupd_core::pull::preflight::Forbidden;
use dedupd_core::pull::{self, PullRequest};
use dedupd_core::scan::{self, ScanError, Scanner, Verdict, clamav::ClamAv};
use dedupd_core::select::Selection;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

const REPO: &str = "org/Probe";
/// What the fake scanner takes for malware.
const MARKER: &[u8] = b"DEDUPD-TEST-MARKER-NOT-A-VIRUS";
const NAME: &str = "Test.Dedupd.Marker";

/// A `clamd` that answers PING, VERSION and INSTREAM on a socket.
struct FakeClamd {
    socket: std::path::PathBuf,
    /// Seconds since 1970 of its signatures.
    signatures: Arc<AtomicI64>,
    /// Whether its signatures know the marker.
    knows: Arc<AtomicBool>,
    /// The longest stream it takes, in bytes.
    limit: Arc<AtomicUsize>,
    streams: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

fn fake_clamd() -> FakeClamd {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("c.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let signatures = Arc::new(AtomicI64::new(now() - 3600));
    let knows = Arc::new(AtomicBool::new(true));
    let limit = Arc::new(AtomicUsize::new(usize::MAX));
    let streams = Arc::new(AtomicUsize::new(0));
    let (sigs, know, lim, count) = (
        signatures.clone(),
        knows.clone(),
        limit.clone(),
        streams.clone(),
    );
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let (sigs, know, lim, count) = (sigs.clone(), know.clone(), lim.clone(), count.clone());
            std::thread::spawn(move || {
                let mut command = Vec::new();
                let mut byte = [0u8; 1];
                while stream.read_exact(&mut byte).is_ok() {
                    if byte[0] == 0 {
                        break;
                    }
                    command.push(byte[0]);
                }
                let reply: String = match command.as_slice() {
                    b"zPING" => "PONG".into(),
                    b"zVERSION" => {
                        format!(
                            "ClamAV 1.4.1/27490/{}",
                            clam_date(sigs.load(Ordering::SeqCst))
                        )
                    }
                    b"zINSTREAM" => {
                        count.fetch_add(1, Ordering::SeqCst);
                        let mut data = Vec::new();
                        loop {
                            let mut len = [0u8; 4];
                            if stream.read_exact(&mut len).is_err() {
                                return;
                            }
                            let len = u32::from_be_bytes(len) as usize;
                            if len == 0 {
                                break;
                            }
                            let mut chunk = vec![0u8; len];
                            if stream.read_exact(&mut chunk).is_err() {
                                return;
                            }
                            data.extend_from_slice(&chunk);
                        }
                        if data.len() > lim.load(Ordering::SeqCst) {
                            "INSTREAM size limit exceeded. ERROR".into()
                        } else if know.load(Ordering::SeqCst)
                            && data.windows(MARKER.len()).any(|w| w == MARKER)
                        {
                            format!("stream: {NAME} FOUND")
                        } else {
                            "stream: OK".into()
                        }
                    }
                    _ => "UNKNOWN COMMAND".into(),
                };
                let _ = stream.write_all(format!("{reply}\0").as_bytes());
            });
        }
    });
    FakeClamd {
        socket,
        signatures,
        knows,
        limit,
        streams,
        _dir: dir,
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs() as i64
}

/// A date the way `clamd` writes it: `Fri Dec 18 08:25:10 2026`.
fn clam_date(epoch: i64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let days = epoch.div_euclid(86_400);
    let secs = epoch.rem_euclid(86_400);
    // Civil date from days since 1970 (the inverse of the client's).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{} {} {:2} {:02}:{:02}:{:02} {}",
        DAYS[days.rem_euclid(7) as usize],
        MONTHS[(month - 1) as usize],
        day,
        secs / 3600,
        secs % 3600 / 60,
        secs % 60,
        year
    )
}

#[test]
fn the_client_reads_the_state_and_scans_over_the_socket() {
    let clamd = fake_clamd();
    let client = ClamAv::new(Some(clamd.socket.clone()), None);
    let info = client.info();
    assert_eq!(info.state, ScannerState::Ready);
    assert_eq!(info.name, "ClamAV");
    let at = info.signatures_at.unwrap();
    assert!(
        (at - clamd.signatures.load(Ordering::SeqCst)).abs() <= 1,
        "{at}"
    );

    let dir = tempfile::tempdir().unwrap();
    let (clean, bad) = (dir.path().join("a.py"), dir.path().join("b.py"));
    std::fs::write(&clean, b"print('hello')\n".repeat(10_000)).unwrap();
    let mut body = b"print('x')\n".repeat(30_000);
    body.extend_from_slice(MARKER);
    std::fs::write(&bad, body).unwrap();
    assert_eq!(client.scan(&clean).unwrap(), Verdict::Clean);
    assert_eq!(client.scan(&bad).unwrap(), Verdict::Found(NAME.into()));

    // Signatures that do not know the marker call the same file clean.
    clamd.knows.store(false, Ordering::SeqCst);
    assert_eq!(client.scan(&bad).unwrap(), Verdict::Clean);

    clamd.limit.store(1000, Ordering::SeqCst);
    assert!(matches!(client.scan(&clean), Err(ScanError::TooLarge)));
}

#[test]
fn old_signatures_are_stale_and_no_socket_is_absent() {
    let clamd = fake_clamd();
    clamd
        .signatures
        .store(now() - 9 * 24 * 3600, Ordering::SeqCst);
    let client = ClamAv::new(Some(clamd.socket.clone()), None);
    assert_eq!(client.info().state, ScannerState::Stale);

    let nowhere = ClamAv::new(Some("/nonexistent/clamd.sock".into()), None);
    let info = nowhere.info();
    assert_eq!(info.state, ScannerState::Absent);
    assert_eq!(info.signatures_at, None);
}

/// A scanner the test drives: what it knows, how old, how often asked.
struct Scripted {
    signatures: AtomicI64,
    knows: AtomicBool,
    asked: AtomicUsize,
    skipped: AtomicBool,
    fails: AtomicBool,
}

impl Scripted {
    fn new(knows: bool, signatures: i64) -> Arc<Self> {
        Arc::new(Self {
            signatures: AtomicI64::new(signatures),
            knows: AtomicBool::new(knows),
            asked: AtomicUsize::new(0),
            skipped: AtomicBool::new(false),
            fails: AtomicBool::new(false),
        })
    }
}

impl Scanner for Scripted {
    fn name(&self) -> &str {
        "Scripted"
    }
    fn info(&self) -> ScannerInfo {
        ScannerInfo {
            name: "Scripted".into(),
            state: ScannerState::Ready,
            signatures_at: Some(self.signatures.load(Ordering::SeqCst)),
        }
    }
    fn scan(&self, path: &Path) -> Result<Verdict, ScanError> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        if self.fails.load(Ordering::SeqCst) {
            return Err(ScanError::Failed("the scanner stopped".into()));
        }
        if self.skipped.load(Ordering::SeqCst) {
            return Err(ScanError::TooLarge);
        }
        let bytes = std::fs::read(path).map_err(|e| ScanError::Failed(e.to_string()))?;
        if self.knows.load(Ordering::SeqCst) && bytes.windows(MARKER.len()).any(|w| w == MARKER) {
            Ok(Verdict::Found(NAME.into()))
        } else {
            Ok(Verdict::Clean)
        }
    }
}

struct Hub {
    server: MockServer,
}

async fn hub(files: &[(&str, Vec<u8>)]) -> Hub {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/revision/main")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT, "id": REPO})))
        .mount(&server)
        .await;
    let tree: Vec<_> = files
        .iter()
        .map(|(name, bytes)| {
            json!({"type": "file", "path": name, "size": bytes.len(), "oid": git_oid(bytes),
                   "lfs": {"oid": sha256(bytes), "size": bytes.len(), "pointerSize": 134}})
        })
        .collect();
    Mock::given(method("GET"))
        .and(path(format!("/api/models/{REPO}/tree/{COMMIT}")))
        .respond_with(ResponseTemplate::new(200).set_body_json(tree))
        .mount(&server)
        .await;
    for (name, bytes) in files {
        Mock::given(method("GET"))
            .and(path(format!("/{REPO}/resolve/{COMMIT}/{name}")))
            .respond_with(Ranged(bytes.clone()))
            .mount(&server)
            .await;
    }
    Hub { server }
}

fn request() -> PullRequest {
    PullRequest {
        repo: REPO.into(),
        revision: "main".into(),
        selection: Selection {
            quant: None,
            include: vec!["*".into()],
        },
        apps: vec![],
        offline: false,
        jobs: 2,
    }
}

fn scratch(
    hub: &Hub,
    scanner: Arc<dyn Scanner>,
) -> (tempfile::TempDir, Arc<dedupd_core::engine::Engine>) {
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let e = engine_with_scanner(&home, &hub.server.uri(), &dir.path().join("apps"), scanner);
    (dir, e)
}

fn marked() -> Vec<u8> {
    let mut b = b"import os\n".repeat(500);
    b.extend_from_slice(MARKER);
    b
}

fn refusal(e: anyhow::Error) -> Forbidden {
    e.downcast::<Forbidden>()
        .unwrap_or_else(|e| panic!("not a refusal: {e:#}"))
}

#[tokio::test]
async fn a_file_the_scanner_knows_stops_the_model_after_the_download_and_before_any_app() {
    let hub = hub(&[("run.py", marked()), ("config.json", b"{}".to_vec())]).await;
    let clamd = fake_clamd();
    let (dir, e) = scratch(
        &hub,
        Arc::new(ClamAv::new(Some(clamd.socket.clone()), None)),
    );
    let stopped = refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    let found = stopped
        .findings
        .iter()
        .find(|f| f.kind == Kind::KnownMalware)
        .unwrap();
    assert_eq!(found.level, Level::Forbidden);
    assert_eq!(found.file, "run.py");
    assert_eq!(found.name, NAME);
    let words = stopped.to_string();
    assert!(words.starts_with("Not activated:"), "{words}");
    assert!(words.contains(NAME), "{words}");
    // It was stored (that is how it was scanned) and put in no app.
    assert!(e.store.find(&sha256(&marked())).is_some());
    assert!(!dir.path().join("apps").exists());
    assert_eq!(clamd.streams.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_clean_file_is_scanned_once_and_remembered_with_the_date_of_the_signatures() {
    let code = b"print('hi')\n".repeat(100);
    let hub = hub(&[("run.py", code.clone())]).await;
    let scanner = Scripted::new(true, 1_000);
    let (_dir, e) = scratch(&hub, scanner.clone());
    let done = pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(done.files, 1);
    // The pull looks twice (before the download, and after it), and the
    // scanner is asked once.
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);
    let kept = scan::Records::load(e.store.home());
    let record = kept.find(&sha256(&code)).unwrap();
    assert_eq!(record.outcome, scan::Outcome::Clean);
    assert_eq!(record.signatures_at, 1_000);
    // A second pull asks nobody: the result is good for these signatures.
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn no_scanner_means_no_word_about_scanning() {
    let hub = hub(&[("run.py", marked())]).await;
    let (_dir, e) = scratch(&hub, Arc::new(scan::Off));
    let done = pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(done.files, 1);
    assert!(!e.store.home().scans_path().exists());
}

#[tokio::test]
async fn newer_signatures_find_what_older_ones_called_clean() {
    let hub = hub(&[("run.py", marked()), ("tokenizer.json", b"{}".to_vec())]).await;
    // Signatures that do not know the marker yet.
    let scanner = Scripted::new(false, 1_000);
    let (_dir, e) = scratch(&hub, scanner.clone());
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);

    // Nothing to do while the signatures are the same.
    let pass = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!((pass.scanned, pass.found.len()), (0, 0));

    // The scanner updates: the marker is known and the date is newer.
    scanner.knows.store(true, Ordering::SeqCst);
    scanner.signatures.store(2_000, Ordering::SeqCst);
    let pass = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!(pass.scanned, 1);
    assert_eq!(pass.found.len(), 1);
    assert_eq!(pass.found[0].file, "run.py");
    assert_eq!(pass.found[0].name, NAME);
    assert_eq!(pass.found[0].repos, [REPO]);

    // Told once: the next pass has nothing new, and the result stays.
    let again = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!((again.scanned, again.found.len()), (0, 0));

    // And the model is stopped from now on, also when only stored.
    let stopped = refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    assert!(
        stopped
            .findings
            .iter()
            .any(|f| f.kind == Kind::KnownMalware)
    );
}

#[tokio::test]
async fn the_front_ends_do_not_hand_out_a_file_the_scanner_found() {
    let hub = hub(&[("run.py", marked())]).await;
    let (_dir, e) = scratch(&hub, Scripted::new(true, 1_000));
    pull::pull(&e, &request(), &Arc::default())
        .await
        .unwrap_err();
    let sha = sha256(&marked());
    let found = dedupd_core::pull::preflight::judge_file(
        &e,
        "run.py",
        Some(marked().len() as u64),
        Some(&sha),
        dedupd_core::pull::preflight::Source::url(""),
        false,
    )
    .await
    .unwrap();
    assert!(
        found.iter().any(|f| f.kind == Kind::KnownMalware),
        "{found:?}"
    );
}

#[tokio::test]
async fn a_file_too_large_for_the_scanner_is_a_caution_and_does_not_stop_the_pull() {
    let hub = hub(&[("run.py", b"x = 1\n".repeat(100))]).await;
    let scanner = Scripted::new(true, 1_000);
    scanner.skipped.store(true, Ordering::SeqCst);
    let (_dir, e) = scratch(&hub, scanner.clone());
    let done = pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(done.files, 1);
    let kept = scan::Records::load(e.store.home());
    assert_eq!(
        kept.find(&sha256(&b"x = 1\n".repeat(100))).unwrap().outcome,
        scan::Outcome::Skipped
    );
    // Not asked again for the same signatures.
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_file_found_stays_found_when_the_scanner_is_gone() {
    let hub = hub(&[("run.py", marked())]).await;
    let dir = tempfile::tempdir().unwrap();
    let home = Home::new(dir.path().join("home"));
    let apps = dir.path().join("apps");
    let with = engine_with_scanner(&home, &hub.server.uri(), &apps, Scripted::new(true, 1_000));
    refusal(
        pull::pull(&with, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    drop(with);
    // The same home, and no scanner: the result is still held against the file.
    let without = engine_with_scanner(&home, &hub.server.uri(), &apps, Arc::new(scan::Off));
    let stopped = refusal(
        pull::pull(&without, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    assert!(
        stopped
            .findings
            .iter()
            .any(|f| f.kind == Kind::KnownMalware)
    );
}

#[tokio::test]
async fn a_signature_that_is_withdrawn_lets_the_file_go() {
    let hub = hub(&[("run.py", marked())]).await;
    let scanner = Scripted::new(true, 1_000);
    let (_dir, e) = scratch(&hub, scanner.clone());
    refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    // Held while the signatures are the same, however often it is asked.
    refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    // Newer signatures no longer know it (a false positive withdrawn): the
    // pass scans it again, finds nothing new to tell, and the model goes on.
    scanner.knows.store(false, Ordering::SeqCst);
    scanner.signatures.store(2_000, Ordering::SeqCst);
    let pass = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!((pass.scanned, pass.found.len()), (1, 0));
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
}

#[tokio::test]
async fn a_scan_that_fails_claims_nothing_and_is_left_alone_for_a_while() {
    let hub = hub(&[("run.py", b"x = 1\n".repeat(100))]).await;
    let scanner = Scripted::new(true, 1_000);
    scanner.fails.store(true, Ordering::SeqCst);
    let (_dir, e) = scratch(&hub, scanner.clone());
    // The pull goes on, and says the file was not scanned.
    let done = pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(done.files, 1);
    let plan = pull::plan(&e, &request(), None).await.unwrap();
    let looked = pull::preflight::check_with(&e, &request(), &plan, None)
        .await
        .unwrap();
    assert_eq!((looked.check.scan_files, looked.check.scan_missed), (0, 1));
    assert!(looked.findings.iter().any(|f| f.kind == Kind::ScanFailed));
    let asked = scanner.asked.load(Ordering::SeqCst);
    assert_eq!(asked, 1);
    // Not asked again at once, by a pull or by a pass.
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    let pass = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!(pass.scanned, 0);
    assert_eq!(scanner.asked.load(Ordering::SeqCst), asked);
}

#[tokio::test]
async fn a_file_too_large_for_the_scanner_is_not_offered_again_when_signatures_change() {
    let hub = hub(&[("run.py", b"x = 1\n".repeat(100))]).await;
    let scanner = Scripted::new(true, 1_000);
    scanner.skipped.store(true, Ordering::SeqCst);
    let (_dir, e) = scratch(&hub, scanner.clone());
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    scanner.signatures.store(2_000, Ordering::SeqCst);
    let pass = scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!(pass.scanned, 0);
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn the_results_of_files_no_longer_stored_are_forgotten_but_a_find_is_kept() {
    let hub = hub(&[("run.py", b"x = 1\n".repeat(100))]).await;
    let (_dir, e) = scratch(&hub, Scripted::new(true, 1_000));
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    let home = e.store.home();
    let record = |sha: &str, outcome| scan::Record {
        sha256: sha.into(),
        scanner: "Scripted".into(),
        signatures_at: 1_000,
        scanned_at: 1,
        limits: 1,
        outcome,
    };
    // Two files that no model names any more: one called clean, one found.
    scan::Records::record(home, record("gone-clean", scan::Outcome::Clean)).unwrap();
    scan::Records::record(
        home,
        record("gone-found", scan::Outcome::Found(NAME.into())),
    )
    .unwrap();
    scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    let kept = scan::Records::load(home);
    assert!(kept.find("gone-clean").is_none());
    assert!(kept.find("gone-found").is_some());
    // And the file that is still named keeps its result.
    assert!(kept.find(&sha256(&b"x = 1\n".repeat(100))).is_some());
}

#[test]
fn a_clamd_that_does_not_answer_is_not_waited_for_long() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("silent.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    // Accepts and says nothing, as a `clamd` busy reloading its signatures.
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for stream in listener.incoming().flatten() {
            held.push(stream);
        }
    });
    let started = std::time::Instant::now();
    let info = ClamAv::new(Some(socket), None).info();
    assert_eq!(info.state, ScannerState::Absent);
    assert!(started.elapsed() < std::time::Duration::from_secs(30));
}

/// A `clamd` that closes part of the way and calls what it has
/// clean: the file was not scanned.
#[test]
fn a_file_sent_in_part_is_not_clean() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("c.sock");
    let listener = UnixListener::bind(&socket).unwrap();
    let answering = std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut some = vec![0u8; 70_000];
        stream.read_exact(&mut some).unwrap();
        stream.write_all(b"stream: OK\0").unwrap();
    });
    let file = dir.path().join("a.bin");
    std::fs::write(&file, vec![b'x'; 8 << 20]).unwrap();
    let said = ClamAv::new(Some(socket), None).scan(&file);
    assert!(matches!(said, Err(ScanError::Failed(_))), "{said:?}");
    answering.join().unwrap();
}

#[tokio::test]
async fn a_clean_result_made_without_the_scanners_limits_is_made_again() {
    let hub = hub(&[("run.py", b"x = 1\n".repeat(100))]).await;
    let scanner = Scripted::new(true, 1_000);
    let (_dir, e) = scratch(&hub, scanner.clone());
    pull::pull(&e, &request(), &Arc::default()).await.unwrap();
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 1);
    // As an older build kept it: with no word about limits.
    let path = e.store.home().root().join("scans.json");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("\"limits\": 1", "\"limits\": 0")).unwrap();
    scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    scan::rescan(&*e.scanner, &e.db, &e.store).unwrap();
    assert_eq!(scanner.asked.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_file_found_is_not_let_go_by_a_scan_that_hits_a_limit() {
    let hub = hub(&[("run.py", marked())]).await;
    let scanner = Scripted::new(true, 1_000);
    let (_dir, e) = scratch(&hub, scanner.clone());
    refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
    scanner.skipped.store(true, Ordering::SeqCst);
    scanner.signatures.store(2_000, Ordering::SeqCst);
    refusal(
        pull::pull(&e, &request(), &Arc::default())
            .await
            .unwrap_err(),
    );
}
