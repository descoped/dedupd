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
use dedupd_api::scanner::{Stage, WorkKind};

use super::install::{environment, tool};
use super::{Engines, Layout, held};
use crate::scan::clamav;

/// How long an engine may be without work before its process is stopped.
pub const IDLE_AFTER: Duration = Duration::from_secs(10 * 60);
/// Signatures older than this are fetched again.
const REFRESH_AFTER: i64 = 24 * 3600;
/// Between two tries to fetch signatures that did not work.
const RETRY_AFTER: Duration = Duration::from_secs(6 * 3600);
/// How long `freshclam` may take.
const FRESHCLAM_WITHIN: Duration = Duration::from_secs(30 * 60);
/// The longest path of a Unix socket on this system is 104 bytes.
const SOCKET_MAX: usize = 100;
const CLAMD: &str = "sbin/clamd";
const FRESHCLAM: &str = "bin/freshclam";

/// The settings of `clamd` and `freshclam`, written before each start so a
/// folder that was moved still works.
pub(super) fn write_configs(layout: &Layout) -> Result<()> {
    let dir = layout.dir().display();
    let db = layout.db_dir();
    let certs = layout.certs_dir();
    let common = format!(
        "DatabaseDirectory {}\nCVDCertsDirectory {}\n",
        db.display(),
        certs.display()
    );
    let clamd = format!(
        "{common}LocalSocket {}\nLocalSocketMode 600\nFixStaleSocket yes\nPidFile {}\n\
         TemporaryDirectory {}\nForeground yes\nLogTime yes\n\
         StreamMaxLength 4000M\nMaxFileSize 4000M\nMaxScanSize 4000M\n\
         MaxThreads 4\nConcurrentDatabaseReload no\nSelfCheck 3600\n",
        layout.socket().display(),
        layout.pid_file().display(),
        layout.tmp_dir().display(),
    );
    let fresh = format!(
        "{common}DatabaseMirror database.clamav.net\nUpdateLogFile {dir}/freshclam.log\n\
         PidFile {dir}/run/freshclam.pid\nLogTime yes\n"
    );
    for (name, text) in [("clamd.conf", clamd), ("freshclam.conf", fresh)] {
        crate::paths::write_in_one_step(&layout.dir().join(name), text.as_bytes())
            .with_context(|| format!("writing {name}"))?;
    }
    for sub in [layout.run_dir(), layout.tmp_dir(), layout.db_dir()] {
        std::fs::create_dir_all(sub)?;
    }
    Ok(())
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
    /// Whether the engine's `clamd` answers on its socket now.
    pub fn answers(&self, id: &str) -> bool {
        let socket = self.layout(id).socket();
        socket.exists()
            && clamav::command(&socket, "PING", Duration::from_secs(1)).is_ok_and(|r| r == "PONG")
    }

    /// The date of the newest signatures the engine has, read from the
    /// files; `None` before any were fetched.
    pub fn signatures_at(&self, id: &str) -> Option<i64> {
        let db = self.layout(id).db_dir();
        ["daily.cvd", "daily.cld"]
            .iter()
            .filter_map(|name| header(&db.join(name)).as_deref().and_then(cvd_date))
            .max()
    }

    fn has_signatures(&self, id: &str) -> bool {
        let db = self.layout(id).db_dir();
        ["main", "daily"]
            .iter()
            .all(|n| db.join(format!("{n}.cvd")).exists() || db.join(format!("{n}.cld")).exists())
    }

    /// Note that the engine was used, so it is not stopped as idle.
    pub fn touch(&self, id: &str) {
        held(&self.run).entry(id.to_string()).or_default().last_used = Some(Instant::now());
    }

    /// The engine's `clamd`, started if it is not up, waiting at most
    /// `wait` for it to answer (loading the signatures takes a few seconds
    /// to a minute). Blocking.
    pub fn ensure_running(&self, id: &str, wait: Duration) -> Result<()> {
        let layout = self.layout(id);
        let name = &self.spec(id)?.name;
        if !self.is_installed(id) {
            bail!("{name} is not installed");
        }
        if layout.socket().as_os_str().len() > SOCKET_MAX {
            bail!(
                "{name} cannot listen: the path to its socket is longer than a socket's path may be"
            );
        }
        if !self.has_signatures(id) {
            bail!("{name} has no signatures yet");
        }
        let _one_start = held(&self.starting);
        if self.answers(id) {
            self.touch(id);
            return Ok(());
        }
        {
            let mut run = held(&self.run);
            let entry = run.entry(id.to_string()).or_default();
            let alive = match entry.child.as_mut() {
                Some(child) => child.try_wait()?.is_none(),
                None => false,
            };
            if !alive {
                entry.child = None;
                write_configs(&layout)?;
                entry.child = Some(spawn(&layout, CLAMD, &["--config-file", "clamd.conf"])?);
            }
        }
        let until = Instant::now() + wait;
        loop {
            if self.answers(id) {
                self.touch(id);
                return Ok(());
            }
            let exited = {
                let mut run = held(&self.run);
                let entry = run.entry(id.to_string()).or_default();
                let status = match entry.child.as_mut() {
                    Some(child) => child.try_wait()?,
                    None => None,
                };
                if status.is_some() {
                    entry.child = None;
                }
                status
            };
            if let Some(status) = exited {
                bail!(
                    "{name} stopped ({status}): {}",
                    last_lines(&layout.dir().join("clamd.log"), "ERROR")
                );
            }
            if Instant::now() >= until {
                bail!("{name} did not answer within {} seconds", wait.as_secs());
            }
            std::thread::sleep(Duration::from_millis(400));
        }
    }

    /// Stop the engine's process: the one this process started, or one a
    /// daemon that was killed left behind. Blocking, up to a few seconds.
    pub fn stop(&self, id: &str) {
        let child = held(&self.run).get_mut(id).and_then(|r| r.child.take());
        match child {
            Some(mut child) => terminate(&mut child),
            None => self.stop_left_behind(id),
        }
        let _ = std::fs::remove_file(self.layout(id).socket());
    }

    /// A `clamd` of this engine that a daemon which was killed left
    /// running: found by its pid file, and stopped only when the program at
    /// that pid is this engine's own.
    fn stop_left_behind(&self, id: &str) {
        let layout = self.layout(id);
        let Some(pid) = std::fs::read_to_string(layout.pid_file())
            .ok()
            .and_then(|t| t.trim().parse::<i32>().ok())
            .filter(|p| *p > 1)
        else {
            return;
        };
        let Ok(out) = tool("/bin/ps", &["-o", "comm=", "-p", &pid.to_string()]) else {
            return;
        };
        let comm = String::from_utf8_lossy(&out.stdout);
        if Path::new(comm.trim()) != layout.program(CLAMD) {
            return;
        }
        // SAFETY: `kill` takes a process id and a signal number and touches
        // no memory; the process was just seen to run this engine's program.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }

    /// Stop the engines this process started or used: the daemon is
    /// stopping, or a command that scanned by itself is ending. An engine
    /// this process never touched, which a daemon of this home may be
    /// using, is left running.
    pub fn stop_all(&self) {
        let ours: Vec<String> = held(&self.run)
            .iter()
            .filter(|(_, r)| r.child.is_some() || r.last_used.is_some())
            .map(|(id, _)| id.clone())
            .collect();
        for id in ours {
            self.stop(&id);
        }
    }

    /// Stop an engine that has had no work for `after`. One that answers
    /// and was started by no one here (a daemon that was killed left it) is
    /// taken over, and counts as unused from the moment it is first seen.
    /// Blocking.
    pub fn stop_if_idle(&self, after: Duration) {
        for spec in &self.specs {
            if !self.is_installed(&spec.id) {
                continue;
            }
            let answering = self.answers(&spec.id);
            let idle = {
                let mut run = held(&self.run);
                let entry = run.entry(spec.id.clone()).or_default();
                if !answering && entry.child.is_none() {
                    false
                } else {
                    entry.last_used.get_or_insert_with(Instant::now).elapsed() > after
                }
            };
            if idle {
                self.stop(&spec.id);
            }
        }
    }

    /// Whether `id` is an engine dedupd knows. Reads nothing from disk.
    pub fn knows(&self, id: &str) -> bool {
        self.specs.iter().any(|s| s.id == id)
    }

    /// Fetch the engine's signatures now. Runs for seconds to minutes.
    pub async fn update(self: &Arc<Self>, id: &str) -> Result<()> {
        self.spec(id)?;
        if !self.is_installed(id) {
            bail!("{} is not installed", self.spec(id)?.name);
        }
        self.begin(id, WorkKind::Update, Stage::Signatures)?;
        let result = self.fetch_signatures(id).await;
        self.end(&result);
        result
    }

    pub(super) async fn fetch_signatures(self: &Arc<Self>, id: &str) -> Result<()> {
        self.stage(Stage::Signatures, 0, 0);
        held(&self.run)
            .entry(id.to_string())
            .or_default()
            .update_tried = Some(Instant::now());
        let (me, id) = (self.clone(), id.to_string());
        tokio::task::spawn_blocking(move || {
            me.freshclam(&id)?;
            // A running `clamd` takes the new signatures without stopping.
            if me.answers(&id) {
                let _ = clamav::command(&me.layout(&id).socket(), "RELOAD", Duration::from_secs(5));
            }
            Ok(())
        })
        .await
        .map_err(|e| anyhow!("the update stopped: {e}"))?
    }

    fn freshclam(&self, id: &str) -> Result<()> {
        let layout = self.layout(id);
        write_configs(&layout)?;
        let log = layout.dir().join("freshclam.out");
        let out = File::create(&log)?;
        let mut command = Command::new(layout.program(FRESHCLAM));
        command
            .args(["--config-file", "freshclam.conf"])
            .current_dir(layout.dir())
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out);
        for (key, value) in environment(layout.dir()) {
            command.env(key, value);
        }
        let mut child = command.spawn().context("starting freshclam")?;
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

    /// Stop an engine that is idle. Quiet when there is nothing to stop.
    pub async fn upkeep(self: &Arc<Self>) {
        let me = self.clone();
        let _ = tokio::task::spawn_blocking(move || me.stop_if_idle(IDLE_AFTER)).await;
    }

    /// Fetch newer signatures for an installed engine whose signatures are
    /// a day old, unless work is running or a try failed lately. Runs for
    /// as long as the fetch takes: the daemon starts it in the background.
    pub async fn refresh_if_due(self: &Arc<Self>) {
        for spec in self.specs.clone() {
            if !self.is_installed(&spec.id) || self.work().is_some_and(|w| w.running) {
                continue;
            }
            let old = self
                .signatures_at(&spec.id)
                .is_none_or(|at| crate::now() - at > REFRESH_AFTER);
            let tried_lately = held(&self.run)
                .get(&spec.id)
                .and_then(|r| r.update_tried)
                .is_some_and(|t| t.elapsed() < RETRY_AFTER);
            if old
                && !tried_lately
                && let Err(e) = self.update(&spec.id).await
            {
                eprintln!("dedupd: updating the signatures of {}: {e:#}", spec.name);
            }
        }
    }
}

fn spawn(layout: &Layout, program: &str, args: &[&str]) -> Result<Child> {
    let log = File::create(layout.dir().join("clamd.log"))?;
    let mut command = Command::new(layout.program(program));
    command
        .args(args)
        .current_dir(layout.dir())
        .env_clear()
        .env("PATH", "/usr/bin:/bin")
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        // Its own process group: a signal meant for the daemon's terminal
        // does not reach it; the daemon stops it itself.
        .process_group(0);
    for (key, value) in environment(layout.dir()) {
        command.env(key, value);
    }
    command
        .spawn()
        .with_context(|| format!("starting {program}"))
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
