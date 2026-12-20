//! The scanning engines: a package made on the spot is installed into the
//! engine's own folder, checked against its hash, run and removed; and,
//! where the real ClamAV package is at hand, the real engine scans a file.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use dedupd_api::scanner::{Stage, WorkKind};
use dedupd_core::scan::engine::Engines;
use dedupd_core::scan::engine::spec::{Artifact, Spec};
use sha2::{Digest, Sha256};
use wiremock::matchers::method;
use wiremock::{Mock, MockServer, ResponseTemplate};

const PAYLOAD: &str = "usr/local/clamav";

/// A package with the layout of the real one, made with the system's own
/// `pkgbuild`: the programs are copies of `/usr/bin/true`, which run and
/// say nothing.
fn make_package(dir: &Path) -> PathBuf {
    let root = dir.join("root").join(PAYLOAD);
    for sub in ["sbin", "bin", "lib", "etc/certs"] {
        std::fs::create_dir_all(root.join(sub)).unwrap();
    }
    for program in ["sbin/clamd", "bin/freshclam"] {
        std::fs::copy("/usr/bin/true", root.join(program)).unwrap();
    }
    std::fs::write(root.join("lib/libx.1.0.dylib"), b"not a real library").unwrap();
    std::os::unix::fs::symlink("libx.1.0.dylib", root.join("lib/libx.1.dylib")).unwrap();
    std::fs::write(root.join("lib/libx.a"), b"a static library is not carried").unwrap();
    std::fs::write(root.join("etc/certs/clamav.crt"), b"a certificate").unwrap();
    let package = dir.join("engine.pkg");
    let out = Command::new("/usr/bin/pkgbuild")
        .args(["--root"])
        .arg(dir.join("root"))
        .args(["--identifier", "test.engine", "--install-location", "/"])
        .arg(&package)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    package
}

fn spec(url: String, sha256: String, size: u64, signer: Option<String>) -> Spec {
    Spec {
        id: "clamav".into(),
        name: "ClamAV".into(),
        version: "9.9.9".into(),
        about: "a test engine".into(),
        memory_bytes: 1,
        artifacts: vec![Artifact {
            os: std::env::consts::OS.into(),
            arch: std::env::consts::ARCH.into(),
            url,
            sha256,
            size,
            signer,
            payload: PAYLOAD.into(),
            programs: vec!["sbin/clamd".into(), "bin/freshclam".into()],
            libraries: "lib".into(),
            data: vec!["etc/certs".into()],
        }],
    }
}

fn sha(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

async fn serve(bytes: Vec<u8>) -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes))
        .mount(&server)
        .await;
    server
}

#[tokio::test]
async fn an_engine_is_installed_into_its_own_folder_and_nowhere_else() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = serve(bytes.clone()).await;
    let home = tmp.path().join("home");
    std::fs::create_dir_all(&home).unwrap();
    let before: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    let engines = Arc::new(Engines::with_specs(
        home.join("scanners"),
        vec![spec(server.uri(), sha(&bytes), bytes.len() as u64, None)],
    ));
    assert!(!engines.list()[0].installed);

    engines.install("clamav").await.unwrap();

    let listed = &engines.list()[0];
    assert!(listed.installed && listed.available);
    assert_eq!(listed.installed_version.as_deref(), Some("9.9.9"));
    let dir = home.join("scanners/clamav");
    for file in [
        "sbin/clamd",
        "bin/freshclam",
        "lib/libx.1.0.dylib",
        "lib/libx.1.dylib",
        "certs/clamav.crt",
        "engine.json",
        "clamd.conf",
        "freshclam.conf",
    ] {
        assert!(dir.join(file).exists(), "{file}");
    }
    assert!(
        !dir.join("lib/libx.a").exists(),
        "only the dynamic libraries are carried"
    );
    assert_eq!(
        std::fs::read_link(dir.join("lib/libx.1.dylib")).unwrap(),
        PathBuf::from("libx.1.0.dylib")
    );
    // The configuration keeps the engine inside its folder.
    let conf = std::fs::read_to_string(dir.join("clamd.conf")).unwrap();
    assert!(conf.contains(&format!(
        "LocalSocket {}",
        dir.join("run/clamd.sock").display()
    )));
    assert!(!conf.contains("TCPSocket"));
    // The work is told, and what was unpacked is gone.
    let work = engines.work().unwrap();
    assert_eq!(
        (work.kind, work.running, work.failed),
        (WorkKind::Install, false, None)
    );
    assert!(!home.join("scanners/.work-clamav").exists());
    // Nothing outside the home was created.
    let after: Vec<_> = std::fs::read_dir(tmp.path())
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(after, before, "nothing was made beside the home");
}

#[tokio::test]
async fn a_package_with_another_hash_is_refused_and_nothing_is_installed() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = serve(bytes.clone()).await;
    let engines = Arc::new(Engines::with_specs(
        tmp.path().join("scanners"),
        vec![spec(
            server.uri(),
            sha(b"another package"),
            bytes.len() as u64,
            None,
        )],
    ));
    let error = engines.install("clamav").await.unwrap_err().to_string();
    assert!(error.contains("not the one dedupd expects"), "{error}");
    assert!(!engines.list()[0].installed);
    assert!(!tmp.path().join("scanners/clamav").exists());
    let work = engines.work().unwrap();
    assert!(!work.running && work.failed.is_some());
    assert_eq!(work.stage, Stage::Downloading);
}

#[tokio::test]
async fn a_package_not_signed_by_its_maker_is_refused() {
    // The package is the right one by hash, and has no signature at all.
    let tmp = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = serve(bytes.clone()).await;
    let engines = Arc::new(Engines::with_specs(
        tmp.path().join("scanners"),
        vec![spec(
            server.uri(),
            sha(&bytes),
            bytes.len() as u64,
            Some("Developer ID Installer: Cisco (DE8Y96K9QP)".into()),
        )],
    ));
    let error = format!("{:#}", engines.install("clamav").await.unwrap_err());
    assert!(error.contains("is not signed by"), "{error}");
    assert!(!tmp.path().join("scanners/clamav").exists());
}

#[tokio::test]
async fn a_package_larger_than_said_is_not_read_on() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = serve(bytes.clone()).await;
    let engines = Arc::new(Engines::with_specs(
        tmp.path().join("scanners"),
        vec![spec(server.uri(), sha(&bytes), 10, None)],
    ));
    // The server says how long it is; the spec says 10 bytes.
    let error = engines.install("clamav").await.unwrap_err().to_string();
    assert!(error.contains("larger than expected"), "{error}");
}

#[tokio::test]
async fn an_installed_engine_is_removed_with_its_folder_and_a_second_job_is_refused_while_one_runs()
{
    let tmp = tempfile::tempdir().unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_bytes(bytes.clone())
                .set_delay(std::time::Duration::from_millis(600)),
        )
        .mount(&server)
        .await;
    let engines = Arc::new(Engines::with_specs(
        tmp.path().join("scanners"),
        vec![spec(server.uri(), sha(&bytes), bytes.len() as u64, None)],
    ));
    let first = {
        let engines = engines.clone();
        tokio::spawn(async move { engines.install("clamav").await })
    };
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let refused = engines.remove("clamav").unwrap_err().to_string();
    assert!(refused.contains("already working"), "{refused}");
    assert!(engines.work().unwrap().running);
    first.await.unwrap().unwrap();

    engines.remove("clamav").unwrap();
    assert!(!engines.list()[0].installed);
    assert!(!tmp.path().join("scanners/clamav").exists());
    assert_eq!(engines.work().unwrap().kind, WorkKind::Remove);
}

#[tokio::test]
async fn an_unknown_engine_is_an_error_and_not_a_panic() {
    let tmp = tempfile::tempdir().unwrap();
    let engines = Arc::new(Engines::new(tmp.path().join("scanners")));
    assert!(engines.install("nothing").await.is_err());
    assert!(engines.remove("nothing").is_err());
    assert!(engines.update("nothing").await.is_err());
}

/// With `DEDUPD_TEST_CLAMAV_PKG` set to Cisco's macOS package, the real
/// engine is installed from it (its hash and signature are checked as in
/// a real install), fetches its signatures from the maker's mirror, starts,
/// finds the standard test string and passes a clean one, and stops. Not
/// run without the package: it is 150 MB and needs the network.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_engine_installs_starts_scans_and_stops() {
    use dedupd_core::scan::{Scanner, Verdict, clamav::ClamAv};
    let Some(package) = std::env::var_os("DEDUPD_TEST_CLAMAV_PKG") else {
        eprintln!("skipped: DEDUPD_TEST_CLAMAV_PKG is not set");
        return;
    };
    let bytes = std::fs::read(package).unwrap();
    let real = dedupd_core::scan::engine::spec::find("clamav")
        .unwrap()
        .clone();
    let artifact = real.artifact_here().unwrap();
    let server = serve(bytes.clone()).await;
    let mut test = real.clone();
    test.artifacts[0].url = server.uri();
    test.artifacts[0].size = bytes.len() as u64;
    assert_eq!(
        sha(&bytes),
        artifact.sha256,
        "the package is not the one dedupd pins"
    );

    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let engines = Arc::new(Engines::with_specs(tmp.path().join("scanners"), vec![test]));
    engines.install("clamav").await.unwrap();
    let listed = &engines.list()[0];
    assert!(listed.installed && listed.signatures_at.is_some());

    let scanner = ClamAv::new(None, Some(engines.clone()));
    assert_eq!(scanner.info().state, dedupd_api::audit::ScannerState::Idle);
    let info = tokio::task::spawn_blocking({
        let engines = engines.clone();
        move || {
            let scanner = ClamAv::new(None, Some(engines.clone()));
            let info = scanner.prepare(std::time::Duration::from_secs(180));
            assert_eq!(info.state, dedupd_api::audit::ScannerState::Ready);
            // The standard antivirus test string, made here and never kept
            // anywhere else: it is not a virus.
            let eicar = [
                r"X5O!P%@AP[4\PZX54(P^)7CC)7}$",
                "EICAR-STANDARD-ANTIVIRUS-TEST-FILE!",
                "$H+H*",
            ]
            .concat();
            let dir = tempfile::tempdir().unwrap();
            let bad = dir.path().join("test.txt");
            std::fs::write(&bad, eicar).unwrap();
            let good = dir.path().join("clean.txt");
            std::fs::write(&good, "hello").unwrap();
            assert!(matches!(scanner.scan(&bad), Ok(Verdict::Found(n)) if n.contains("Eicar")));
            assert!(matches!(scanner.scan(&good), Ok(Verdict::Clean)));
            engines.stop_all();
            info
        }
    })
    .await
    .unwrap();
    assert!(info.signatures_at.is_some());
    assert!(!engines.list()[0].running);
    engines.remove("clamav").unwrap();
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
async fn an_engine_left_running_by_a_process_that_is_gone_is_taken_over_and_stopped_when_idle() {
    let tmp = tempfile::tempdir_in("/tmp").unwrap();
    let bytes = std::fs::read(make_package(tmp.path())).unwrap();
    let server = serve(bytes.clone()).await;
    let engines = Arc::new(Engines::with_specs(
        tmp.path().join("s"),
        vec![spec(server.uri(), sha(&bytes), bytes.len() as u64, None)],
    ));
    engines.install("clamav").await.unwrap();
    let socket = engines.layout("clamav").socket();
    fake_clamd(&socket);
    assert!(engines.answers("clamav"));
    assert!(engines.list()[0].running);

    // Not idle for long enough: left alone, and now counted from here.
    let after = std::time::Duration::from_secs(3600);
    let me = engines.clone();
    tokio::task::spawn_blocking(move || me.stop_if_idle(after))
        .await
        .unwrap();
    assert!(socket.exists(), "an engine in use is not stopped");

    // Idle for longer than allowed: stopped (its socket removed).
    let me = engines.clone();
    tokio::task::spawn_blocking(move || me.stop_if_idle(std::time::Duration::ZERO))
        .await
        .unwrap();
    assert!(!socket.exists(), "an idle engine is stopped");
    assert!(engines.knows("clamav") && !engines.knows("nothing"));
}
