//! Running ClamAV from its own folder: its settings, its process, and its
//! signatures.
//!
//! `clamd` is started when a file is to be scanned and listens on a Unix
//! socket inside the engine's folder, so nothing else on the Mac can reach
//! it by a name or a port. It keeps every signature in memory (about 1.7 GB
//! for the full set), so it is stopped again after a while without work.
//! `freshclam` fetches the signatures into the engine's `db` folder; the
//! date of the newest one is read from the file's header, which needs no
//! running process.

use std::fs::File;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};

use super::{Engines, Layout, NAME, held};
use crate::scan::clamav;

/// How long a scanner may be without work before its process is stopped.
pub const IDLE_AFTER: Duration = Duration::from_secs(10 * 60);
/// Signatures older than this are fetched again.
const REFRESH_AFTER: i64 = 24 * 3600;
/// Between two tries to fetch signatures that did not work.
const RETRY_AFTER: Duration = Duration::from_secs(6 * 3600);
/// How long `freshclam` may take.
const FRESHCLAM_WITHIN: Duration = Duration::from_secs(30 * 60);
/// The longest path of a Unix socket on this system is 104 bytes.
const SOCKET_MAX: usize = 100;

/// The settings of `clamd` and `freshclam`: dedupd's own, in its folder,
/// written before each start so a folder that was moved still works. The
/// owner's `clamd.conf` is never read. `AlertExceedsMax` has ClamAV say when
/// a file goes past one of its limits; without it the answer is "OK". The
/// time (milliseconds) is under the ten minutes dedupd waits for an answer.
pub(super) fn write_configs(layout: &Layout) -> Result<()> {
    let dir = layout.dir().display();
    let common = format!("DatabaseDirectory {}\n", layout.db_dir().display());
    let clamd = format!(
        "{common}LocalSocket {}\nLocalSocketMode 600\nFixStaleSocket yes\nPidFile {}\n\
         TemporaryDirectory {}\nForeground yes\nLogTime yes\n\
         StreamMaxLength 2000M\nMaxFileSize 2000M\nMaxScanSize 4000M\n\
         MaxScanTime 540000\nAlertExceedsMax yes\n\
         MaxThreads 4\nConcurrentDatabaseReload no\nSelfCheck 3600\n",
        layout.socket().display(),
        layout.pid_file().display(),
        layout.tmp_dir().display(),
    );
    let fresh = format!(
        "{common}DatabaseMirror database.clamav.net\nUpdateLogFile {dir}/freshclam.log\n\
         PidFile {dir}/run/freshclam.pid\nLogTime yes\n"
    );
    for sub in [layout.run_dir(), layout.tmp_dir(), layout.db_dir()] {
        std::fs::create_dir_all(sub)?;
    }
    for (name, text) in [("clamd.conf", clamd), ("freshclam.conf", fresh)] {
        crate::paths::write_in_one_step(&layout.dir().join(name), text.as_bytes())
            .with_context(|| format!("writing {name}"))?;
    }
    Ok(())
}

/// What the program prints for `--version`; even that reads a settings
/// file, so dedupd's own is written first.
pub(super) fn version_of(layout: &Layout, clamd: &Path) -> Result<String> {
    write_configs(layout)?;
    let out = Command::new(clamd)
        .args(["--config-file", "clamd.conf", "--version"])
        .current_dir(layout.dir())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(environment(layout.dir()))
        .stdin(Stdio::null())
        .output()
        .with_context(|| format!("running {}", clamd.display()))?;
    if !out.status.success() {
        bail!(
            "{} would not run ({}): {}",
            clamd.display(),
            out.status,
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The environment the programs run with, besides a plain `PATH`: their
/// home and temporary folder are dedupd's own. The time zone is UTC, because
/// `clamd` tells the date of its signatures in local time and names no zone,
/// and that date is compared with the one in the signatures' file.
fn environment(dir: &Path) -> Vec<(&'static str, std::path::PathBuf)> {
    vec![
        ("HOME", dir.to_path_buf()),
        ("TMPDIR", dir.join("tmp")),
        ("TZ", "UTC".into()),
    ]
}

/// The date in the header of a signature file (`ClamAV-VDB:19 Dec 2026
/// 06-27 +0000:28216:...`), seconds since 1970.
pub(super) fn cvd_date(header: &str) -> Option<i64> {
    let rest = header.strip_prefix("ClamAV-VDB:")?;
    let when = rest.split(':').next()?;
    let mut p = when.split_whitespace();
    let (day, month, year, clock, zone) = (p.next()?, p.next()?, p.next()?, p.next()?, p.next()?);
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|m| *m == month)? as i64
        + 1;
    let (day, year): (i64, i64) = (day.parse().ok()?, year.parse().ok()?);
    let (h, m) = clock.split_once('-')?;
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let digits = zone.get(1..5)?;
    let offset = sign
        * (digits.get(..2)?.parse::<i64>().ok()? * 3600
            + digits.get(2..)?.parse::<i64>().ok()? * 60);
    if !(1..=31).contains(&day) || !(1970..=9999).contains(&year) || h > 23 || m > 59 {
        return None;
    }
    Some(clamav::days_from_civil(year, month, day) * 86_400 + h * 3600 + m * 60 - offset)
}

fn header(path: &Path) -> Option<String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    File::open(path)
        .ok()?
        .take(512)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

fn terminate(child: &mut Child) {
    // SAFETY: `kill` takes a process id and a signal number and touches no
    // memory; the id is that of a child this process started and has not yet
    // waited for, so it cannot name another process.
    unsafe {
        libc::kill(child.id() as libc::pid_t, libc::SIGTERM);
    }
    let until = Instant::now() + Duration::from_secs(5);
    while Instant::now() < until {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    let _ = child.kill();
    let _ = child.wait();
}

fn last_lines(path: &Path, wanted: &str) -> String {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().filter(|l| l.contains(wanted)).collect();
    let tail = lines
        .iter()
        .rev()
        .take(2)
        .rev()
        .copied()
        .collect::<Vec<_>>()
        .join(" ");
    if tail.is_empty() {
        text.lines()
            .last()
            .unwrap_or("it gave no reason")
            .to_string()
    } else {
        tail
    }
}

impl Engines {
    /// Whether the scanner's `clamd` answers on its socket now.
    pub fn answers(&self) -> bool {
        let socket = self.layout.socket();
        socket.exists()
            && clamav::command(&socket, "PING", Duration::from_secs(1)).is_ok_and(|r| r == "PONG")
    }

    /// The date of the newest signatures dedupd has fetched, read from the
    /// files; `None` before any were fetched.
    pub fn signatures_at(&self) -> Option<i64> {
        let db = self.layout.db_dir();
        ["daily.cvd", "daily.cld"]
            .iter()
            .filter_map(|name| header(&db.join(name)).as_deref().and_then(cvd_date))
            .max()
    }

    /// Whether dedupd has fetched signatures (the main and the daily set).
    pub fn has_signatures(&self) -> bool {
        let db = self.layout.db_dir();
        ["main", "daily"]
            .iter()
            .all(|n| db.join(format!("{n}.cvd")).exists() || db.join(format!("{n}.cld")).exists())
    }

    /// Note that the scanner was used, so it is not stopped as idle.
    pub fn touch(&self) {
        held(&self.run).last_used = Some(Instant::now());
    }

    /// The scanner's `clamd`, started if it is not up, waiting at most
    /// `wait` for it to answer (loading the signatures takes a few seconds
    /// to a minute). Blocking.
    pub fn ensure_running(&self, wait: Duration) -> Result<()> {
        let layout = &self.layout;
        let found = self.found().map_err(|why| anyhow!("{why}"))?;
        if layout.socket().as_os_str().len() > SOCKET_MAX {
            bail!(
                "{NAME} cannot listen: the path to its socket is longer than a socket's path may be"
            );
        }
        if !self.has_signatures() {
            bail!("dedupd has not fetched signatures for {NAME} yet");
        }
        let _one_start = held(&self.starting);
        if self.answers() {
            self.touch();
            return Ok(());
        }
        {
            let mut run = held(&self.run);
            let alive = match run.child.as_mut() {
                Some(child) => child.try_wait()?.is_none(),
                None => false,
            };
            if !alive {
                run.child = None;
                write_configs(layout)?;
                run.child = Some(spawn(layout, &found.clamd)?);
            }
        }
        let until = Instant::now() + wait;
        loop {
            if self.answers() {
                self.touch();
                return Ok(());
            }
            let exited = {
                let mut run = held(&self.run);
                let status = match run.child.as_mut() {
                    Some(child) => child.try_wait()?,
                    None => None,
                };
                if status.is_some() {
                    run.child = None;
                }
                status
            };
            if let Some(status) = exited {
                bail!(
                    "{NAME} stopped ({status}): {}",
                    last_lines(&layout.dir().join("clamd.log"), "ERROR")
                );
            }
            if Instant::now() >= until {
                bail!("{NAME} did not answer within {} seconds", wait.as_secs());
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Stop the scanner's process: the one this process started, or one a
    /// daemon that was killed left behind. Blocking, up to a few seconds.
    pub fn stop(&self) {
        let child = held(&self.run).child.take();
        match child {
            Some(mut child) => terminate(&mut child),
            None => self.stop_left_behind(),
        }
        let _ = std::fs::remove_file(self.layout.socket());
    }

    /// A `clamd` that a daemon which was killed left running: found by the
    /// pid file in dedupd's own folder, and stopped only when the program at
    /// that pid is a `clamd`.
    fn stop_left_behind(&self) {
        let Some(pid) = std::fs::read_to_string(self.layout.pid_file())
            .ok()
            .and_then(|t| t.trim().parse::<i32>().ok())
            .filter(|p| *p > 1)
        else {
            return;
        };
        let Ok(out) = Command::new("/bin/ps")
            .args(["-o", "comm=", "-p", &pid.to_string()])
            .env_clear()
            .output()
        else {
            return;
        };
        let comm = String::from_utf8_lossy(&out.stdout);
        if Path::new(comm.trim())
            .file_name()
            .and_then(std::ffi::OsStr::to_str)
            != Some("clamd")
        {
            return;
        }
        // SAFETY: `kill` takes a process id and a signal number and touches
        // no memory; the process was just seen to run a `clamd`.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }

    /// Stop the scanner if this process started or used it: the daemon is
    /// stopping, or a command that scanned by itself is ending. One this
    /// process never touched, which a daemon of this home may be using, is
    /// left running.
    pub fn stop_all(&self) {
        let ours = {
            let run = held(&self.run);
            run.child.is_some() || run.last_used.is_some()
        };
        if ours {
            self.stop();
        }
    }

    /// Stop the scanner when it has had no work for `after`. One that answers
    /// and was started by no one here (a daemon that was killed left it) is
    /// taken over, and counts as unused from the moment it is first seen.
    /// Blocking.
    pub fn stop_if_idle(&self, after: Duration) {
        let answering = self.answers();
        let idle = {
            let mut run = held(&self.run);
            if !answering && run.child.is_none() {
                false
            } else {
                run.last_used.get_or_insert_with(Instant::now).elapsed() > after
            }
        };
        if idle {
            self.stop();
        }
    }

    /// Fetch signatures now, with the owner's `freshclam`: the first time
    /// is the set-up. Runs for seconds to minutes.
    pub async fn update(self: &Arc<Self>) -> Result<()> {
        self.begin()?;
        let result = self.fetch_signatures().await;
        self.end(&result);
        result
    }

    async fn fetch_signatures(self: &Arc<Self>) -> Result<()> {
        held(&self.run).update_tried = Some(Instant::now());
        let me = self.clone();
        tokio::task::spawn_blocking(move || {
            me.freshclam()?;
            // A running `clamd` takes the new signatures without stopping.
            if me.answers() {
                let _ = clamav::command(&me.layout.socket(), "RELOAD", Duration::from_secs(5));
            }
            Ok(())
        })
        .await
        .map_err(|e| anyhow!("the update stopped: {e}"))?
    }

    fn freshclam(&self) -> Result<()> {
        let layout = &self.layout;
        let found = self.look_again().map_err(|why| anyhow!("{why}"))?;
        write_configs(layout)?;
        let log = layout.dir().join("freshclam.out");
        let out = File::create(&log)?;
        let mut child = Command::new(&found.freshclam)
            .args(["--config-file", "freshclam.conf"])
            .current_dir(layout.dir())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .envs(environment(layout.dir()))
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out)
            .spawn()
            .context("starting freshclam")?;
        let until = Instant::now() + FRESHCLAM_WITHIN;
        let status = loop {
            if let Some(status) = child.try_wait()? {
                break status;
            }
            if Instant::now() >= until {
                let _ = child.kill();
                let _ = child.wait();
                bail!(
                    "fetching the signatures took more than {} minutes",
                    FRESHCLAM_WITHIN.as_secs() / 60
                );
            }
            std::thread::sleep(Duration::from_millis(500));
        };
        if !status.success() {
            bail!(
                "fetching the signatures failed: {}",
                last_lines(&log, "ERROR")
            );
        }
        Ok(())
    }

    /// Stop the scanner if it is idle. Quiet when there is nothing to stop.
    pub async fn upkeep(self: &Arc<Self>) {
        let me = self.clone();
        let _ = tokio::task::spawn_blocking(move || me.stop_if_idle(IDLE_AFTER)).await;
    }

    /// Fetch newer signatures when dedupd's are a day old, unless a fetch
    /// runs or one failed lately. Only after the owner has set the scanner
    /// up: the first fetch is theirs to start. Runs for as long as the fetch
    /// takes: the daemon starts it in the background.
    pub async fn refresh_if_due(self: &Arc<Self>) {
        // Looks at files and runs `clamd --version`: off the runtime.
        let me = self.clone();
        let due = tokio::task::spawn_blocking(move || {
            me.usable() && !me.work().is_some_and(|w| w.running) && me.refresh_due()
        })
        .await
        .unwrap_or(false);
        if due && let Err(e) = self.update().await {
            eprintln!("dedupd: updating the signatures of {NAME}: {e:#}");
        }
    }

    /// Signatures a day old (or of no known date), and no try that failed
    /// lately.
    fn refresh_due(&self) -> bool {
        let old = self
            .signatures_at()
            .is_none_or(|at| crate::now() - at > REFRESH_AFTER);
        let tried_lately = held(&self.run)
            .update_tried
            .is_some_and(|t| t.elapsed() < RETRY_AFTER);
        old && !tried_lately
    }

    /// Before a stored file is scanned: when the signatures are a day old,
    /// have newer ones fetched and wait for them, at most `wait`, so a file
    /// is judged by today's definitions and not yesterday's. A fetch that is
    /// already running is waited for the same way. When the fetch fails or is
    /// slower, the scan goes on with what there is and the look records the
    /// signatures' date, which it says when they are old. The fetch runs on
    /// a task of its own, so a scan that stops waiting, or is dropped, leaves
    /// it to finish. Nothing is done before the owner has set the scanner up.
    pub async fn refresh_before_scan(self: &Arc<Self>, wait: Duration) {
        // Looks at files and runs `clamd --version`: off the runtime.
        let me = self.clone();
        let Ok((usable, due)) = tokio::task::spawn_blocking(move || {
            let usable = me.usable();
            (usable, usable && me.refresh_due())
        })
        .await
        else {
            return;
        };
        if !usable {
            return;
        }
        if due && self.begin().is_ok() {
            let me = self.clone();
            tokio::spawn(async move {
                let result = me.fetch_signatures().await;
                me.end(&result);
                if let Err(e) = result {
                    eprintln!("dedupd: updating the signatures of {NAME}: {e:#}");
                }
            });
        }
        let mut changes = self.subscribe();
        let _ = tokio::time::timeout(
            wait,
            changes.wait_for(|w| !w.as_ref().is_some_and(|w| w.running)),
        )
        .await;
    }
}

fn spawn(layout: &Layout, clamd: &Path) -> Result<Child> {
    let log = File::create(layout.dir().join("clamd.log"))?;
    Command::new(clamd)
        .args(["--config-file", "clamd.conf"])
        .current_dir(layout.dir())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .envs(environment(layout.dir()))
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Its own process group: a signal meant for the daemon's terminal
        // does not reach it; the daemon stops it itself.
        .process_group(0)
        .spawn()
        .with_context(|| format!("starting {}", clamd.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_date_of_a_signature_file_is_read_from_its_header() {
        // 2026-12-19 06:27 UTC.
        assert_eq!(
            cvd_date("ClamAV-VDB:19 Dec 2026 06-27 +0000:28216:355844:90:7ca47"),
            Some(1_797_661_620)
        );
        // A zone is taken off: 08:27 at +0200 is 06:27 UTC.
        assert_eq!(
            cvd_date("ClamAV-VDB:19 Dec 2026 08-27 +0200:28216:1:90:x"),
            Some(1_797_661_620)
        );
        for bad in [
            "",
            "ClamAV-VDB:",
            "ClamAV-VDB:19 Foo 2026 06-27 +0000:1",
            "x:19 Dec 2026 06-27 +0000:1",
        ] {
            assert_eq!(cvd_date(bad), None, "{bad}");
        }
    }
}
