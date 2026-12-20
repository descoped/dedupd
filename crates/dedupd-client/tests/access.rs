//! The caller token: sent when the daemon's home holds one, never made up,
//! and a refusal is told as one.

use dedupd_client::{ClientError, Daemon};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn home_with(file: Option<&str>) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "dedupd-client-access-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    if let Some(text) = file {
        std::fs::write(dir.join("control-token"), text).unwrap();
    }
    dir
}

/// A stand-in that answers one request with `answer` and returns what it
/// was asked.
fn stand_in(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = server.local_addr().unwrap().to_string();
    let seen = std::thread::spawn(move || {
        let (mut stream, _) = server.accept().unwrap();
        let mut request = [0u8; 4096];
        let n = stream.read(&mut request).unwrap();
        stream.write_all(answer.as_bytes()).unwrap();
        String::from_utf8_lossy(&request[..n]).to_ascii_lowercase()
    });
    (address, seen)
}

const EMPTY: &str = "HTTP/1.1 200 OK\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}";

fn ask(home: &Path, answer: &'static str) -> (Result<(), ClientError>, String) {
    let (address, seen) = stand_in(answer);
    let daemon = Daemon {
        address,
        home: home.to_string_lossy().into_owned(),
    };
    let result = dedupd_client::status(daemon).map(|_| ());
    (result, seen.join().unwrap())
}

#[test]
fn the_token_in_the_home_is_sent_in_its_header() {
    let (_, request) = ask(&home_with(Some(TOKEN)), EMPTY);
    assert!(
        request.contains(&format!("x-dedupd-token: {TOKEN}")),
        "{request}"
    );
}

#[test]
fn a_home_with_no_token_sends_none() {
    let (_, request) = ask(&home_with(None), EMPTY);
    assert!(!request.contains("x-dedupd-token"), "{request}");
}

#[test]
fn a_file_that_is_not_a_token_is_not_sent() {
    for text in [
        "",
        "not a token",
        &format!("{TOKEN}\n"),
        &TOKEN.to_uppercase(),
    ] {
        let (_, request) = ask(&home_with(Some(text)), EMPTY);
        assert!(!request.contains("x-dedupd-token"), "{text:?}: {request}");
    }
}

#[test]
fn a_refusal_is_told_as_one_and_does_not_carry_the_token() {
    let (result, _) = ask(
        &home_with(Some(TOKEN)),
        "HTTP/1.1 401 Unauthorized\r\ncontent-length: 2\r\nconnection: close\r\n\r\nno",
    );
    let said = result.unwrap_err();
    assert!(matches!(said, ClientError::NotTrusted { .. }), "{said:?}");
    let words = dedupd_client::error_message(said);
    assert!(!words.contains(TOKEN), "{words}");
}
