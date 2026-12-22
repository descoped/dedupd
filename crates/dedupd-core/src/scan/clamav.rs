//! ClamAV, through the socket of its `clamd` daemon.
//!
//! The `clamd` is the owner's ClamAV run with settings and signatures of
//! dedupd's own (`scan::engine`, in a folder of dedupd's home), which dedupd
//! starts, stops and keeps up to date once the owner has set it up; or, when
//! the owner names a socket in `config.toml` (`clamd_socket`), the `clamd`
//! on that socket, which dedupd only talks to. A `clamd` that happens to be
//! running on the Mac is not looked for and not used.
//!
//! dedupd talks to the socket: `PING` to see that it answers, `VERSION` for
//! the date of the signatures, and `INSTREAM` to send one file in chunks.
//! Every command is null-terminated (`z`), and a reply is read to its end
//! or to a small limit, whatever the other side sends.

use std::io::{self, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dedupd_api::audit::{ScannerInfo, ScannerState};

use super::engine::Engines;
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
    /// A socket the owner named.
    named: Option<PathBuf>,
    engines: Option<Arc<Engines>>,
    last: Mutex<Option<(Instant, ScannerInfo)>>,
    /// When the engine last failed to start; no start is tried again for a
    /// minute, so a pass over many files does not wait for each.
    start_failed: Mutex<Option<Instant>>,
}

impl ClamAv {
    /// `named` is the socket the owner named, if any; `engines` is where
    /// dedupd's own ClamAV lives. A named socket wins.
    pub fn new(named: Option<PathBuf>, engines: Option<Arc<Engines>>) -> Self {
        Self {
            named,
            engines,
            last: Mutex::new(None),
            start_failed: Mutex::new(None),
        }
    }

    /// The engine of dedupd's own, when it is installed and no socket is
    /// named.
    fn own(&self) -> Option<&Arc<Engines>> {
        self.engines
            .as_ref()
            .filter(|e| self.named.is_none() && e.usable())
    }

    /// The socket to ask, if there is one to ask.
    fn socket(&self) -> Option<PathBuf> {
        match (&self.named, self.own()) {
            (Some(path), _) => Some(path.clone()),
            (None, Some(engines)) => Some(engines.layout().socket()),
            (None, None) => None,
        }
    }

    fn connect(&self, reply_within: Duration) -> io::Result<UnixStream> {
        let path = self
            .socket()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no scanner is installed"))?;
        let stream = UnixStream::connect(&path)?;
        stream.set_read_timeout(Some(reply_within))?;
        stream.set_write_timeout(Some(Duration::from_secs(60)))?;
        Ok(stream)
    }

    fn ask(&self, command: &str) -> io::Result<String> {
        // A `clamd` that is reloading its signatures may not answer for a
        // while: the status and every preflight wait only a few seconds.
        let mut stream = self.connect(ASK_WITHIN)?;
        stream.write_all(format!("z{command}\0").as_bytes())?;
        read_reply(&mut stream)
    }

    fn look_now(&self) -> ScannerInfo {
        let info = |state, signatures_at| ScannerInfo {
            name: NAME.to_string(),
            state,
            signatures_at,
        };
        let answers = self.socket().is_some() && matches!(self.ask("PING").as_deref(), Ok("PONG"));
        if !answers {
            // Dedupd's own engine, installed and with signatures, starts
            // when a file is to be scanned.
            if let Some(engines) = self.own()
                && let Some(at) = engines.signatures_at()
            {
                return info(ScannerState::Idle, Some(at));
            }
            return info(ScannerState::Absent, None);
        }
        let at = self.ask("VERSION").ok().as_deref().and_then(signatures_at);
        let stale = at.is_some_and(|at| now() - at > STALE_AFTER);
        info(
            if stale {
                ScannerState::Stale
            } else {
                ScannerState::Ready
            },
            at,
        )
    }
}

/// One command to a `clamd` socket, and its reply. Blocking.
pub(super) fn command(socket: &Path, command: &str, within: Duration) -> io::Result<String> {
    let mut stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(within))?;
    stream.set_write_timeout(Some(within))?;
    stream.write_all(format!("z{command}\0").as_bytes())?;
    read_reply(&mut stream)
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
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
pub(super) fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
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
        // The time limit is about how busy the Mac was, not about the file:
        // worth another try, as a scan that failed is.
        if name == "Heuristics.Limits.Exceeded.MaxScanTime" {
            return Err(ScanError::Failed("the scan took too long".into()));
        }
        // Not malware: ClamAV gave up at one of its limits.
        if name.starts_with("Heuristics.Limits.Exceeded") {
            return Err(ScanError::TooLarge);
        }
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

    fn own_engines(&self) -> Option<Arc<Engines>> {
        self.engines.clone().filter(|_| self.named.is_none())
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

    fn prepare(&self, wait: Duration) -> ScannerInfo {
        // What the engine does now is asked of it, not of the cached status.
        if let Some(engines) = self.own()
            && !engines.answers()
        {
            let mut failed = self
                .start_failed
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if failed.is_none_or(|at| at.elapsed() > Duration::from_secs(60)) {
                *failed = match engines.ensure_running(wait) {
                    Ok(()) => None,
                    Err(e) => {
                        eprintln!("dedupd: starting {NAME}: {e:#}");
                        Some(Instant::now())
                    }
                };
            }
        }
        *self
            .last
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.info()
    }

    fn scan(&self, path: &Path) -> Result<Verdict, ScanError> {
        if let Some(engines) = self.own() {
            engines.touch();
        }
        let failed = |e: io::Error| ScanError::Failed(e.to_string());
        let mut file = std::fs::File::open(path).map_err(failed)?;
        let mut stream = self.connect(SCAN_WITHIN).map_err(failed)?;
        stream.write_all(b"zINSTREAM\0").map_err(failed)?;
        let mut buf = vec![0u8; CHUNK];
        let mut cut = None;
        loop {
            let n = file.read(&mut buf).map_err(failed)?;
            if n == 0 {
                break;
            }
            let sent = stream
                .write_all(&u32::try_from(n).unwrap_or(0).to_be_bytes())
                .and_then(|()| stream.write_all(&buf[..n]));
            if let Err(e) = sent {
                // The scanner may have answered and closed (a size limit):
                // what it said is the reason. No end mark is sent, or it
                // would take the part it has for the whole file.
                cut = Some(e);
                break;
            }
        }
        if cut.is_none() {
            cut = stream.write_all(&0u32.to_be_bytes()).err();
        }
        let _ = stream.shutdown(std::net::Shutdown::Write);
        let said = read_reply(&mut stream).map_err(failed);
        match (cut, said) {
            // "OK" for a part of the file says nothing about the file.
            (Some(e), Ok(reply)) => match verdict(&reply) {
                Ok(Verdict::Clean) | Err(ScanError::Failed(_)) => Err(failed(e)),
                other => other,
            },
            (Some(e), Err(_)) => Err(failed(e)),
            (None, said) => verdict(&said?),
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_a_scanner_without_a_named_socket_has_engines_of_dedupds_own() {
        let engines = Arc::new(Engines::searching(std::env::temp_dir().join("x"), vec![]));
        assert!(
            ClamAv::new(None, Some(engines.clone()))
                .own_engines()
                .is_some()
        );
        let named = ClamAv::new(Some("/tmp/owners.sock".into()), Some(engines));
        assert!(
            named.own_engines().is_none(),
            "the owner's clamd: nothing is set up"
        );
        assert!(crate::scan::Off.own_engines().is_none(), "switched off");
    }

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
        assert!(matches!(
            verdict("stream: Heuristics.Limits.Exceeded.MaxScanTime FOUND"),
            Err(ScanError::Failed(_))
        ));
        assert_eq!(
            verdict("stream: Heuristics.Limits.Exceeded.MaxFileSize FOUND"),
            Err(ScanError::TooLarge)
        );
    }

    impl PartialEq for ScanError {
        fn eq(&self, other: &Self) -> bool {
            self.to_string() == other.to_string()
        }
    }
    impl Eq for ScanError {}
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
