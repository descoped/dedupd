//! ClamAV, through the socket of its `clamd` daemon.
//!
//! `clamd` keeps ClamAV's signatures in memory and answers on a Unix
//! socket; `freshclam`, which the owner runs, keeps the signatures new.
//! dedupd only talks to the socket: `PING` to see that it answers, `VERSION`
//! for the date of the signatures, and `INSTREAM` to send one file in
//! chunks. Every command is null-terminated (`z`), and a reply is read to
//! its end or to a small limit, whatever the other side sends.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use dedupd_api::audit::{ScannerInfo, ScannerState};

use super::{ScanError, Scanner, Verdict};

/// Signatures older than this are shown as stale.
const STALE_AFTER: i64 = 7 * 24 * 3600;
/// How long an answer of `info` is reused.
const INFO_FOR: Duration = Duration::from_secs(30);
const CHUNK: usize = 64 * 1024;
/// How long `PING` and `VERSION` wait for an answer.
const ASK_WITHIN: Duration = Duration::from_secs(5);
/// How long the scanner has to answer after a whole file was sent.
const SCAN_WITHIN: Duration = Duration::from_secs(600);
/// The longest reply that is read.
const REPLY_MAX: u64 = 64 * 1024;
const NAME: &str = "ClamAV";

pub struct ClamAv {
    socket: Option<PathBuf>,
    last: Mutex<Option<(Instant, ScannerInfo)>>,
}

impl ClamAv {
    /// `socket` is the one the owner named; without it the usual places
    /// are tried.
    pub fn new(socket: Option<PathBuf>) -> Self {
        Self {
            socket,
            last: Mutex::new(None),
        }
    }

    fn connect(&self, reply_within: Duration) -> io::Result<UnixStream> {
        let mut last = io::Error::new(io::ErrorKind::NotFound, "no clamd socket");
        for path in candidates(self.socket.as_deref()) {
            match UnixStream::connect(&path) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(reply_within))?;
                    stream.set_write_timeout(Some(Duration::from_secs(60)))?;
                    return Ok(stream);
                }
                Err(e) => last = e,
            }
        }
        Err(last)
    }

    fn ask(&self, command: &str) -> io::Result<String> {
        // A `clamd` that is reloading its signatures may not answer for a
        // while: the status and every preflight wait only a few seconds.
        let mut stream = self.connect(ASK_WITHIN)?;
        stream.write_all(format!("z{command}\0").as_bytes())?;
        read_reply(&mut stream)
    }

    fn look_now(&self) -> ScannerInfo {
        let absent = ScannerInfo {
            name: NAME.to_string(),
            state: ScannerState::Absent,
            signatures_at: None,
        };
        match self.ask("PING") {
            Ok(pong) if pong == "PONG" => {}
            _ => return absent,
        }
        let at = self.ask("VERSION").ok().as_deref().and_then(signatures_at);
        let stale = at.is_some_and(|at| now() - at > STALE_AFTER);
        ScannerInfo {
            name: NAME.to_string(),
            state: if stale {
                ScannerState::Stale
            } else {
                ScannerState::Ready
            },
            signatures_at: at,
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// The sockets to try: the owner's alone when one is named, otherwise the
/// ones `clamd.conf` names and the places the usual installs use.
fn candidates(configured: Option<&Path>) -> Vec<PathBuf> {
    // A socket the owner named is the only one tried.
    if let Some(path) = configured {
        return vec![path.to_path_buf()];
    }
    let mut list: Vec<PathBuf> = Vec::new();
    for conf in [
        "/opt/homebrew/etc/clamav/clamd.conf",
        "/usr/local/etc/clamav/clamd.conf",
        "/etc/clamav/clamd.conf",
    ] {
        if let Ok(text) = std::fs::read_to_string(conf)
            && let Some(socket) = local_socket(&text)
        {
            list.push(socket);
        }
    }
    for path in [
        "/opt/homebrew/var/run/clamav/clamd.sock",
        "/usr/local/var/run/clamav/clamd.sock",
        "/var/run/clamav/clamd.ctl",
        "/run/clamav/clamd.ctl",
        "/tmp/clamd.socket",
    ] {
        list.push(PathBuf::from(path));
    }
    list
}

/// The `LocalSocket` line of a `clamd.conf`.
fn local_socket(conf: &str) -> Option<PathBuf> {
    conf.lines().find_map(|line| {
        let line = line.trim();
        let rest = line.strip_prefix("LocalSocket")?;
        let path = rest.strip_prefix(char::is_whitespace)?.trim();
        (!path.is_empty() && !line.starts_with('#')).then(|| PathBuf::from(path))
    })
}

/// A reply, without its end mark, read to at most [`REPLY_MAX`] bytes.
fn read_reply(stream: &mut impl Read) -> io::Result<String> {
    let mut bytes = Vec::new();
    stream.take(REPLY_MAX).read_to_end(&mut bytes)?;
    if let Some(end) = bytes.iter().position(|b| *b == 0) {
        bytes.truncate(end);
    }
    Ok(String::from_utf8_lossy(&bytes).trim().to_string())
}

/// The date of the signatures in a `VERSION` reply:
/// `ClamAV 1.4.1/27490/Wed Dec 18 08:25:10 2026`.
fn signatures_at(version: &str) -> Option<i64> {
    let date = version.rsplit('/').next()?;
    let mut parts = date.split_whitespace();
    let (_weekday, month, day, time, year) = (
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
        parts.next()?,
    );
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == month)? as i64
        + 1;
    let (day, year): (i64, i64) = (day.parse().ok()?, year.parse().ok()?);
    let mut clock = time.split(':');
    let (h, m, s): (i64, i64, i64) = (
        clock.next()?.parse().ok()?,
        clock.next()?.parse().ok()?,
        clock.next()?.parse().ok()?,
    );
    if !(1..=31).contains(&day) || !(1970..=9999).contains(&year) || h > 23 || m > 59 || s > 60 {
        return None;
    }
    Some(days_from_civil(year, month, day) * 86_400 + h * 3600 + m * 60 + s)
}

/// Days since 1970-01-01 of a date in the proleptic Gregorian calendar.
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// What a reply to `INSTREAM` says.
fn verdict(reply: &str) -> Result<Verdict, ScanError> {
    let reply = reply.trim();
    if reply.to_lowercase().contains("size limit exceeded") {
        return Err(ScanError::TooLarge);
    }
    if let Some(found) = reply.strip_suffix(" FOUND") {
        let name = found.strip_prefix("stream:").unwrap_or(found).trim();
        return Ok(Verdict::Found(if name.is_empty() {
            "unnamed".to_string()
        } else {
            name.to_string()
        }));
    }
    if reply.ends_with(" OK") || reply == "OK" {
        return Ok(Verdict::Clean);
    }
    Err(ScanError::Failed(format!("the scanner said: {reply}")))
}

impl Scanner for ClamAv {
    fn name(&self) -> &str {
        NAME
    }

    fn info(&self) -> ScannerInfo {
        let mut last = self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((at, info)) = last.as_ref()
            && at.elapsed() < INFO_FOR
        {
            return info.clone();
        }
        let info = self.look_now();
        *last = Some((Instant::now(), info.clone()));
        info
    }

    fn scan(&self, path: &Path) -> Result<Verdict, ScanError> {
        let failed = |e: io::Error| ScanError::Failed(e.to_string());
        let mut file = std::fs::File::open(path).map_err(failed)?;
        let mut stream = self.connect(SCAN_WITHIN).map_err(failed)?;
        stream.write_all(b"zINSTREAM\0").map_err(failed)?;
        let mut buf = vec![0u8; CHUNK];
        loop {
            let n = file.read(&mut buf).map_err(failed)?;
            if n == 0 {
                break;
            }
            let sent = stream
                .write_all(&u32::try_from(n).unwrap_or(0).to_be_bytes())
                .and_then(|()| stream.write_all(&buf[..n]));
            if sent.is_err() {
                // The scanner may have answered and closed (a size limit):
                // what it said is the reason.
                break;
            }
        }
        let _ = stream.write_all(&0u32.to_be_bytes());
        let reply = read_reply(&mut stream).map_err(failed)?;
        verdict(&reply)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_date_of_the_signatures_is_read_from_the_version() {
        // 2026-12-18 08:25:10 UTC.
        assert_eq!(
            signatures_at("ClamAV 1.4.1/27490/Fri Dec 18 08:25:10 2026"),
            Some(1_797_582_310)
        );
        assert_eq!(
            signatures_at("ClamAV 0.103.8/26885/Thu Jan  1 00:00:00 1970"),
            Some(0)
        );
        for bad in [
            "ClamAV 1.4.1",
            "ClamAV/1/Fri Foo 18 08:25:10 2026",
            "ClamAV/1/Fri Dec 99 08:25:10 2026",
            "ClamAV/1/Fri Dec 18 25:25:10 2026",
            "",
        ] {
            assert_eq!(signatures_at(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_reply_is_read_as_clean_found_too_large_or_failed() {
        assert_eq!(verdict("stream: OK"), Ok(Verdict::Clean));
        assert_eq!(
            verdict("stream: Win.Test.EICAR_HDB-1 FOUND"),
            Ok(Verdict::Found("Win.Test.EICAR_HDB-1".into()))
        );
        assert!(matches!(
            verdict("INSTREAM size limit exceeded. ERROR"),
            Err(ScanError::TooLarge)
        ));
        assert!(matches!(
            verdict("some other error ERROR"),
            Err(ScanError::Failed(_))
        ));
        assert!(matches!(verdict(""), Err(ScanError::Failed(_))));
    }

    impl PartialEq for ScanError {
        fn eq(&self, other: &Self) -> bool {
            self.to_string() == other.to_string()
        }
    }
    impl Eq for ScanError {}
    #[test]
    fn the_socket_is_read_from_a_clamd_conf() {
        let conf =
            "# LocalSocket /no\nUser clamav\nLocalSocket /opt/x/clamd.sock\nTCPSocket 3310\n";
        assert_eq!(local_socket(conf), Some(PathBuf::from("/opt/x/clamd.sock")));
        assert_eq!(local_socket("LocalSocketGroup staff"), None);
        assert_eq!(local_socket("#LocalSocket /a"), None);
    }

    #[test]
    fn a_reply_is_cut_at_its_end_mark_and_at_a_limit() {
        let mut r = &b"PONG\0junk"[..];
        assert_eq!(read_reply(&mut r).unwrap(), "PONG");
        let long = vec![b'a'; (REPLY_MAX as usize) * 2];
        assert_eq!(
            read_reply(&mut &long[..]).unwrap().len(),
            REPLY_MAX as usize
        );
    }
}
