//! The virus scanner dedupd uses: the owner's ClamAV is found, set up with
//! settings and signatures in dedupd's own folder, run and stopped. The
//! programs here are scripts that stand in for ClamAV's; where a real
//! ClamAV is at hand (`DEDUPD_TEST_CLAMAV_DIR`), the real one scans a file.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use dedupd_core::scan::engine::Engines;

/// `clamd` and `freshclam` as scripts in `dir`. `clamd --version` prints
/// `version`; `freshclam` writes signature files with a header, after
/// `fresh_steps`.
fn fake_programs(dir: &Path, version: &str, fresh_steps: &str) {
    std::fs::create_dir_all(dir).unwrap();
    let write = |name: &str, body: String| {
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    };
    write(
        "clamd",
        format!("case \"$*\" in *--version*) echo '{version}';; esac"),
    );
    write(
        "freshclam",
        format!(
            "{fresh_steps}\ndb=$(sed -n 's/^DatabaseDirectory //p' freshclam.conf)\n\
             printf 'ClamAV-VDB:19 Dec 2026 06-27 +0000:1:1:90:x' > \"$db/main.cvd\"\n\
             printf 'ClamAV-VDB:19 Dec 2026 06-27 +0000:1:1:90:x' > \"$db/daily.cvd\""
        ),
    );
}

const VERSION: &str = "ClamAV 1.5.5/27500/Fri Dec 19 06:27:00 2026";

fn scratch() -> tempfile::TempDir {
    // A short path: a socket's path may not be long.
    tempfile::tempdir_in("/tmp").unwrap()
}

fn engines(tmp: &Path, bin: &Path) -> Arc<Engines> {
    Arc::new(Engines::searching(
        tmp.join("scanners"),
        vec![bin.to_path_buf()],
    ))
}

#[tokio::test]
async fn the_owners_clamav_is_found_and_set_up_in_dedupds_own_folder_and_nowhere_else() {
    let tmp = scratch();
    let bin = tmp.path().join("owner/bin");
    fake_programs(&bin, VERSION, "true");
    let e = engines(tmp.path(), &bin);

    let before = &e.list()[0];
    assert!(before.found && !before.set_up, "{before:?}");
    assert_eq!(before.version.as_deref(), Some("1.5.5"));
    assert!(
        before
            .location
            .as_deref()
            .is_some_and(|l| l.ends_with("owner/bin"))
    );
    assert!(!e.usable(), "no signatures yet, so it cannot be started");
    assert!(
        e.ensure_running(Duration::from_secs(1))
            .unwrap_err()
            .to_string()
            .contains("has not fetched signatures"),
    );

    e.update().await.unwrap();
    let after = &e.list()[0];
    assert!(after.set_up && e.usable());
    assert_eq!(after.signatures_at, Some(1_797_661_620));
    let work = e.work().unwrap();
    assert!(!work.running && work.failed.is_none());

    // Everything dedupd wrote is in its own folder; the owner's folder holds
    // only what it held.
    let mut owner: Vec<_> = std::fs::read_dir(&bin)
        .unwrap()
        .map(|f| f.unwrap().file_name().into_string().unwrap())
        .collect();
    owner.sort();
    assert_eq!(owner, ["clamd", "freshclam"]);
    let own = tmp.path().join("scanners/clamav");
    for file in [
        "clamd.conf",
        "freshclam.conf",
        "db/main.cvd",
        "db/daily.cvd",
    ] {
        assert!(own.join(file).exists(), "{file}");
    }
    let conf = std::fs::read_to_string(own.join("clamd.conf")).unwrap();
    assert!(conf.contains(&format!(
        "LocalSocket {}",
        own.join("run/clamd.sock").display()
    )));
    assert!(
        conf.contains("StreamMaxLength 2000M")
            && conf.contains("AlertExceedsMax yes")
            && !conf.contains("TCPSocket")
    );
}

#[tokio::test]
async fn nothing_found_says_how_to_get_clamav() {
    let tmp = scratch();
    let e = engines(tmp.path(), &tmp.path().join("empty"));
    let listed = &e.list()[0];
    assert!(!listed.found);
    let why = listed.problem.as_deref().unwrap();
    assert!(
        why.contains("not installed") && why.contains("brew install clamav"),
        "{why}"
    );
    assert!(e.update().await.is_err());
    // Nothing was made for a scanner that is not there.
    assert!(!tmp.path().join("scanners/clamav/db/main.cvd").exists());
}

#[tokio::test]
async fn a_version_older_than_dedupd_runs_is_refused_with_what_to_do() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, "ClamAV 1.3.2/27000/Fri", "true");
    let why = engines(tmp.path(), &bin).list()[0].problem.clone().unwrap();
    assert!(
        why.contains("1.3.2") && why.contains("brew upgrade clamav"),
        "{why}"
    );
}

#[tokio::test]
async fn a_program_others_can_write_is_not_run() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "true");
    std::fs::set_permissions(bin.join("clamd"), std::fs::Permissions::from_mode(0o775)).unwrap();
    let why = engines(tmp.path(), &bin).list()[0].problem.clone().unwrap();
    assert!(why.contains("not safe to run"), "{why}");
}

#[tokio::test]
async fn a_failed_fetch_of_signatures_says_why_and_is_recorded() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(
        &bin,
        VERSION,
        "echo 'ERROR: Can not connect to the mirror'; exit 1",
    );
    let e = engines(tmp.path(), &bin);
    let err = e.update().await.unwrap_err().to_string();
    assert!(err.contains("Can not connect to the mirror"), "{err}");
    let work = e.work().unwrap();
    assert!(!work.running && work.failed.is_some());
    assert!(!e.list()[0].set_up);
}

#[tokio::test]
async fn a_second_fetch_is_refused_while_one_runs() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "sleep 2");
    let e = engines(tmp.path(), &bin);
    let first = tokio::spawn({
        let e = e.clone();
        async move { e.update().await }
    });
    for _ in 0..100 {
        if e.work().is_some_and(|w| w.running) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let err = e.update().await.unwrap_err().to_string();
    assert!(err.contains("already fetching"), "{err}");
    first.await.unwrap().unwrap();
}

/// How many times `freshclam` ran: it adds a line to `fetches` in its folder.
fn fetches(tmp: &Path) -> usize {
    std::fs::read_to_string(tmp.join("scanners/clamav/fetches"))
        .map(|t| t.lines().count())
        .unwrap_or(0)
}

#[tokio::test]
async fn a_scan_has_signatures_of_the_day_fetched_first_and_only_once() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "echo fetched >> fetches");
    // Set up by an earlier run: signatures there, dated 19 December, so
    // older than a day.
    engines(tmp.path(), &bin).update().await.unwrap();
    assert_eq!(fetches(tmp.path()), 1);

    // A later run of the daemon: a scan asks first and waits for the fetch.
    let e = engines(tmp.path(), &bin);
    e.refresh_before_scan(Duration::from_secs(30)).await;
    assert_eq!(fetches(tmp.path()), 2, "signatures a day old are fetched");
    assert!(!e.work().unwrap().running);
    // Asked again at once, it does not fetch again.
    e.refresh_before_scan(Duration::from_secs(30)).await;
    assert_eq!(fetches(tmp.path()), 2);
}

#[tokio::test]
async fn a_scan_does_not_set_the_scanner_up_by_itself() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "echo fetched >> fetches");
    let e = engines(tmp.path(), &bin);
    e.refresh_before_scan(Duration::from_secs(5)).await;
    assert_eq!(fetches(tmp.path()), 0, "the first fetch is the owner's");
    assert!(e.work().is_none());
}

#[tokio::test]
async fn a_scan_stops_waiting_for_a_slow_fetch_and_the_fetch_goes_on() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "sleep 2; echo fetched >> fetches");
    engines(tmp.path(), &bin).update().await.unwrap();

    let e = engines(tmp.path(), &bin);
    let began = std::time::Instant::now();
    e.refresh_before_scan(Duration::from_millis(300)).await;
    assert!(
        began.elapsed() < Duration::from_secs(2),
        "it did not wait for the end"
    );
    assert!(e.work().unwrap().running, "the fetch is still going");
    for _ in 0..200 {
        if !e.work().unwrap().running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(fetches(tmp.path()), 2, "it ran to its end on its own task");
}

#[tokio::test]
async fn a_failed_fetch_before_a_scan_leaves_the_old_signatures_to_scan_with() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "true");
    engines(tmp.path(), &bin).update().await.unwrap();
    fake_programs(&bin, VERSION, "echo 'ERROR: no mirror'; exit 1");

    let e = engines(tmp.path(), &bin);
    e.refresh_before_scan(Duration::from_secs(30)).await;
    let work = e.work().unwrap();
    assert!(!work.running && work.failed.is_some_and(|f| f.contains("no mirror")));
    assert!(e.usable(), "the signatures from before are still there");
    assert_eq!(e.signatures_at(), Some(1_797_661_620));
}

/// A `clamd` that answers `PING` and nothing else, on `socket`.
fn fake_clamd(socket: &Path) {
    use std::io::{Read, Write};
    let listener = std::os::unix::net::UnixListener::bind(socket).unwrap();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut stream = stream;
            let mut byte = [0u8; 1];
            while stream.read(&mut byte).is_ok_and(|n| n == 1) && byte[0] != 0 {}
            let _ = stream.write_all(b"PONG\0");
        }
    });
}

#[tokio::test]
async fn a_clamd_left_running_by_a_process_that_is_gone_is_taken_over_and_stopped_when_idle() {
    let tmp = scratch();
    let bin = tmp.path().join("bin");
    fake_programs(&bin, VERSION, "true");
    let e = engines(tmp.path(), &bin);
    e.update().await.unwrap();
    let socket = e.layout().socket();
    fake_clamd(&socket);
    assert!(e.answers() && e.list()[0].running);

    // Not idle for long enough: left alone, and counted from now.
    let me = e.clone();
    tokio::task::spawn_blocking(move || me.stop_if_idle(Duration::from_secs(3600)))
        .await
        .unwrap();
    assert!(socket.exists(), "a scanner in use is not stopped");

    // Idle for longer than allowed: stopped (its socket removed).
    let me = e.clone();
    tokio::task::spawn_blocking(move || me.stop_if_idle(Duration::ZERO))
        .await
        .unwrap();
    assert!(!socket.exists(), "an idle scanner is stopped");
}

#[tokio::test]
async fn only_the_scanner_dedupd_knows_is_named() {
    let tmp = scratch();
    let e = engines(tmp.path(), &tmp.path().join("bin"));
    assert!(e.knows("clamav") && !e.knows("nothing"));
}

/// With `DEDUPD_TEST_CLAMAV_DIR` set to a folder that holds a working
/// `clamd` and `freshclam`, the real ClamAV is set up from them (signatures
/// from the maker's mirror), started, finds the standard test string and
/// passes a clean file, and is stopped. Not run without it: it needs the
/// network and about 115 MB.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_clamav_is_set_up_started_scans_and_stops() {
    use dedupd_core::scan::{ScanError, Scanner, Verdict, clamav::ClamAv};
    let Some(dir) = std::env::var_os("DEDUPD_TEST_CLAMAV_DIR") else {
        eprintln!("skipped: DEDUPD_TEST_CLAMAV_DIR is not set");
        return;
    };
    let tmp = scratch();
    let e = engines(tmp.path(), &PathBuf::from(dir));
    assert!(e.list()[0].found, "{:?}", e.list()[0].problem);
    e.update().await.unwrap();
    assert!(e.list()[0].set_up && e.list()[0].signatures_at.is_some());

    let info = tokio::task::spawn_blocking({
        let e = e.clone();
        move || {
            let scanner = ClamAv::new(None, Some(e.clone()));
            assert_eq!(scanner.info().state, dedupd_api::audit::ScannerState::Idle);
            let info = scanner.prepare(Duration::from_secs(180));
            assert_eq!(info.state, dedupd_api::audit::ScannerState::Ready);
            // The standard antivirus test string, made here and never kept
            // anywhere else: it is not a virus.
            let eicar = [
                r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
                "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!",
                "$H+H*",
            ]
            .concat();
            let files = tempfile::tempdir().unwrap();
            let bad = files.path().join("test.txt");
            std::fs::write(&bad, eicar).unwrap();
            let good = files.path().join("clean.txt");
            std::fs::write(&good, "hello").unwrap();
            assert!(matches!(scanner.scan(&bad), Ok(Verdict::Found(n)) if n.contains("Eicar")));
            assert!(matches!(scanner.scan(&good), Ok(Verdict::Clean)));
            // An archive in an archive, deeper than it unpacks: not "clean".
            let mut inner = good.clone();
            for level in 0..30 {
                let outer = files.path().join(format!("{level}.zip"));
                let zipped = std::process::Command::new("/usr/bin/zip")
                    .args(["-q", "-j"])
                    .args([&outer, &inner])
                    .status()
                    .unwrap();
                assert!(zipped.success());
                inner = outer;
            }
            let deep = scanner.scan(&inner);
            assert!(matches!(deep, Err(ScanError::TooLarge)), "{deep:?}");
            e.stop_all();
            info
        }
    })
    .await
    .unwrap();
    assert!(info.signatures_at.is_some());
    assert!(!e.list()[0].running);
}
