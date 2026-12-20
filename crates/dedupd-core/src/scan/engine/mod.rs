//! The virus scanner dedupd uses: the owner's ClamAV, run with settings and
//! signatures of dedupd's own.
//!
//! dedupd installs nothing and carries no scanner. When ClamAV is on the Mac
//! (`brew install clamav`), dedupd finds its programs ([`find`]), and the
//! owner can set it up for dedupd with one action: dedupd then writes its own
//! `clamd.conf` and `freshclam.conf` into `<home>/scanners/clamav`, and
//! fetches signatures into that folder with the owner's `freshclam`. The
//! owner's own ClamAV settings, signatures and services are never read,
//! changed or used. `clamd` is run from there as a sidecar of the daemon: it
//! starts when a file is to be scanned, listens on a Unix socket inside that
//! folder, stops after a while without work, and has its signatures fetched
//! about once a day.

mod clamd;
pub mod find;

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Result, bail};
use dedupd_api::scanner::{EngineWork, ScannerEngine};
use tokio::sync::watch;

pub use find::Found;

/// The one scanner there is.
pub const ENGINE: &str = "clamav";
const NAME: &str = "ClamAV";
const ABOUT: &str = "An open source virus scanner that you install yourself. It looks at files that can hold code (scripts, pickled weights, archives, programs) and never at GGUF or safetensors weights.";
/// What the full signature set holds in memory while `clamd` runs.
const MEMORY_BYTES: u64 = 1_700_000_000;
/// About what the first fetch of signatures downloads.
const SIGNATURES_BYTES: u64 = 115_000_000;
/// How long what was found is kept before the programs are looked for again.
const FOUND_FOR: Duration = Duration::from_secs(60);

/// Where dedupd's own files for the scanner are.
#[derive(Debug, Clone)]
pub struct Layout {
    dir: PathBuf,
}

impl Layout {
    fn new(root: &Path) -> Self {
        Self {
            dir: root.join(ENGINE),
        }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn db_dir(&self) -> PathBuf {
        self.dir.join("db")
    }
    fn run_dir(&self) -> PathBuf {
        self.dir.join("run")
    }
    fn tmp_dir(&self) -> PathBuf {
        self.dir.join("tmp")
    }
    pub fn socket(&self) -> PathBuf {
        self.run_dir().join("clamd.sock")
    }
    fn pid_file(&self) -> PathBuf {
        self.run_dir().join("clamd.pid")
    }
}

/// What runs of the scanner.
#[derive(Default)]
struct Run {
    child: Option<Child>,
    last_used: Option<Instant>,
    update_tried: Option<Instant>,
}

/// The scanner of one home. Shared by the daemon, its scan and the command
/// line.
pub struct Engines {
    layout: Layout,
    /// Where to look for the programs, the first folder first.
    search: Vec<PathBuf>,
    found: Mutex<Option<(Instant, Result<Found, String>)>>,
    work: watch::Sender<Option<EngineWork>>,
    run: Mutex<Run>,
    /// One start of the process at a time.
    starting: Mutex<()>,
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Engines {
    /// The scanner of the home whose scanner folder is `root`
    /// (`<home>/scanners`); `owner_dirs` are looked in first for ClamAV's
    /// programs.
    pub fn new(root: impl Into<PathBuf>, owner_dirs: Vec<PathBuf>) -> Self {
        Self::searching(root, find::search_list(&owner_dirs))
    }

    /// Looking only in `search`: for tests, which must not find a ClamAV
    /// that is on the machine.
    pub fn searching(root: impl Into<PathBuf>, search: Vec<PathBuf>) -> Self {
        Self {
            layout: Layout::new(&root.into()),
            search,
            found: Mutex::new(None),
            work: watch::Sender::new(None),
            run: Mutex::default(),
            starting: Mutex::new(()),
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Whether `id` names the scanner dedupd uses. Reads nothing.
    pub fn knows(&self, id: &str) -> bool {
        id == ENGINE
    }

    /// The owner's ClamAV, as found a moment ago or looked for now. The
    /// error is a sentence for the owner. Blocking when it looks: it runs
    /// `clamd --version` once.
    pub fn found(&self) -> Result<Found, String> {
        if let Some((at, answer)) = held(&self.found).as_ref()
            && at.elapsed() < FOUND_FOR
        {
            return answer.clone();
        }
        self.look_again()
    }

    /// Look for the programs now, not trusting what was found a moment ago.
    pub fn look_again(&self) -> Result<Found, String> {
        let answer = find::find(&self.search, |clamd| clamd::version_of(&self.layout, clamd))
            .map_err(|e| format!("{e:#}"));
        *held(&self.found) = Some((Instant::now(), answer.clone()));
        answer
    }

    /// Whether the scanner can be started: its programs are found and
    /// dedupd has fetched signatures for it.
    pub fn usable(&self) -> bool {
        self.has_signatures() && self.found().is_ok()
    }

    /// The signature fetch that runs, or the last one.
    pub fn work(&self) -> Option<EngineWork> {
        self.work.borrow().clone()
    }

    /// Changes of [`Engines::work`], for the daemon's event stream.
    pub fn subscribe(&self) -> watch::Receiver<Option<EngineWork>> {
        self.work.subscribe()
    }

    /// The scanner, as the control API shows it. Looks for the programs
    /// again, so what the owner just installed is seen.
    pub fn list(&self) -> Vec<ScannerEngine> {
        let found = self.look_again();
        let (version, location, problem) = match &found {
            Ok(f) => (
                Some(f.version.clone()),
                f.clamd.parent().map(|p| p.display().to_string()),
                None,
            ),
            Err(why) => (None, None, Some(why.clone())),
        };
        vec![ScannerEngine {
            id: ENGINE.to_string(),
            name: NAME.to_string(),
            about: ABOUT.to_string(),
            found: found.is_ok(),
            version,
            location,
            problem,
            set_up: self.has_signatures(),
            signatures_bytes: SIGNATURES_BYTES,
            running: self.answers(),
            signatures_at: self.signatures_at(),
            memory_bytes: MEMORY_BYTES,
        }]
    }

    /// Start a fetch of signatures, refused while another runs.
    fn begin(&self) -> Result<()> {
        let mut started = false;
        self.work.send_if_modified(|w| {
            if w.as_ref().is_some_and(|w| w.running) {
                return false;
            }
            *w = Some(EngineWork {
                engine: ENGINE.to_string(),
                running: true,
                failed: None,
            });
            started = true;
            true
        });
        if started {
            Ok(())
        } else {
            bail!("dedupd is already fetching signatures; try again when that has finished")
        }
    }

    fn end(&self, result: &Result<()>) {
        self.work.send_modify(|w| {
            if let Some(w) = w {
                w.running = false;
                w.failed = result.as_ref().err().map(|e| format!("{e:#}"));
            }
        });
    }
}
