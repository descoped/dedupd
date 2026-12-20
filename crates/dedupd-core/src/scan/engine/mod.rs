//! The scanning engines dedupd carries for itself.
//!
//! An engine is installed by the owner's action (a button in the app, or
//! `dedupd scanner install`) into a folder of dedupd's own home,
//! `<home>/scanners/<engine>`, and nowhere else: nothing is put on the Mac
//! outside it, and an engine already installed by other means is not
//! touched or used. dedupd fetches the engine's package from its maker,
//! compares it with the hash this build expects and with the maker's
//! signature, unpacks the files it needs, signs the programs for this Mac
//! and tries them once. The engine then runs as a sidecar of the daemon: it
//! starts when a file is to be scanned, stops after a while without work,
//! and has its signatures fetched about once a day. Removing the engine
//! deletes the folder.
//!
//! Which engines there are, and where their packages are, is data
//! (`engines/*.toml`, see [`spec`]). The way an engine is run and asked is
//! code, one module for each engine; ClamAV is the only one so far.

mod clamd;
mod install;
pub mod spec;

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{Result, anyhow, bail};
use dedupd_api::scanner::{EngineWork, ScannerEngine, Stage, WorkKind};
use serde::{Deserialize, Serialize};
use tokio::sync::watch;

pub use spec::Spec;

/// Where one engine's files are.
#[derive(Debug, Clone)]
pub struct Layout {
    dir: PathBuf,
}

impl Layout {
    fn new(root: &Path, id: &str) -> Self {
        Self::at(root.join(id))
    }
    fn at(dir: PathBuf) -> Self {
        Self { dir }
    }
    pub fn dir(&self) -> &Path {
        &self.dir
    }
    fn marker(&self) -> PathBuf {
        self.dir.join("engine.json")
    }
    fn program(&self, relative: &str) -> PathBuf {
        self.dir.join(relative)
    }
    fn certs_dir(&self) -> PathBuf {
        self.dir.join("certs")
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

/// What is kept in the folder to say it was installed whole.
#[derive(Debug, Serialize, Deserialize)]
struct Marker {
    version: String,
    sha256: String,
    installed_at: i64,
}

/// What runs of an engine.
#[derive(Default)]
struct Run {
    child: Option<Child>,
    last_used: Option<Instant>,
    update_tried: Option<Instant>,
}

/// The engines of one home. Shared by the daemon, its scanner and the
/// command line.
pub struct Engines {
    root: PathBuf,
    specs: Vec<Spec>,
    work: watch::Sender<Option<EngineWork>>,
    run: Mutex<std::collections::HashMap<String, Run>>,
    /// One start of an engine's process at a time.
    starting: Mutex<()>,
}

fn held<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

impl Engines {
    /// The engines of the home whose scanner folder is `root`
    /// (`<home>/scanners`).
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self::with_specs(root, spec::all().to_vec())
    }

    /// With other specs than the compiled ones: for tests, whose packages
    /// are made on the spot.
    pub fn with_specs(root: impl Into<PathBuf>, specs: Vec<Spec>) -> Self {
        Self {
            root: root.into(),
            specs,
            work: watch::Sender::new(None),
            run: Mutex::default(),
            starting: Mutex::new(()),
        }
    }

    fn spec(&self, id: &str) -> Result<&Spec> {
        self.specs
            .iter()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("there is no scanning engine called {id}"))
    }

    pub fn layout(&self, id: &str) -> Layout {
        Layout::new(&self.root, id)
    }

    fn marker(&self, id: &str) -> Option<Marker> {
        let text = std::fs::read_to_string(self.layout(id).marker()).ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Whether the engine is installed whole.
    pub fn is_installed(&self, id: &str) -> bool {
        self.marker(id).is_some()
    }

    /// The install, update or removal that runs, or the last one.
    pub fn work(&self) -> Option<EngineWork> {
        self.work.borrow().clone()
    }

    /// Changes of [`Engines::work`], for the daemon's event stream.
    pub fn subscribe(&self) -> watch::Receiver<Option<EngineWork>> {
        self.work.subscribe()
    }

    /// Every engine, as the control API shows it.
    pub fn list(&self) -> Vec<ScannerEngine> {
        self.specs
            .iter()
            .map(|spec| {
                let marker = self.marker(&spec.id);
                let artifact = spec.artifact_here();
                ScannerEngine {
                    id: spec.id.clone(),
                    name: spec.name.clone(),
                    version: spec.version.clone(),
                    about: spec.about.clone(),
                    available: artifact.is_some(),
                    download_bytes: artifact.map_or(0, |a| a.size),
                    running: marker.is_some() && self.answers(&spec.id),
                    installed: marker.is_some(),
                    installed_version: marker.map(|m| m.version),
                    signatures_at: self.signatures_at(&spec.id),
                    memory_bytes: spec.memory_bytes,
                }
            })
            .collect()
    }

    /// Start a piece of work, refused while another runs.
    fn begin(&self, id: &str, kind: WorkKind, stage: Stage) -> Result<()> {
        let mut started = false;
        self.work.send_if_modified(|w| {
            if w.as_ref().is_some_and(|w| w.running) {
                return false;
            }
            *w = Some(EngineWork {
                engine: id.to_string(),
                kind,
                stage,
                done: 0,
                total: 0,
                running: true,
                failed: None,
            });
            started = true;
            true
        });
        if started {
            Ok(())
        } else {
            bail!(
                "dedupd is already working on a scanning engine; try again when that has finished"
            )
        }
    }

    fn stage(&self, stage: Stage, done: u64, total: u64) {
        self.work.send_modify(|w| {
            if let Some(w) = w {
                (w.stage, w.done, w.total) = (stage, done, total);
            }
        });
    }

    fn end(&self, result: &Result<()>) {
        self.work.send_modify(|w| {
            if let Some(w) = w {
                w.running = false;
                w.failed = result.as_ref().err().map(|e| format!("{e:#}"));
            }
        });
    }

    /// Remove the engine's folder, stopping its process first. What the
    /// engine was given to work on is not touched: it lives in the store.
    pub fn remove(&self, id: &str) -> Result<()> {
        self.spec(id)?;
        self.begin(id, WorkKind::Remove, Stage::Preparing)?;
        let result = self.remove_inner(id);
        self.end(&result);
        result
    }

    fn remove_inner(&self, id: &str) -> Result<()> {
        self.stop(id);
        let dir = self.layout(id).dir;
        if dir.exists() {
            std::fs::remove_dir_all(&dir)
                .map_err(|e| anyhow!("removing {}: {e}", dir.display()))?;
        }
        Ok(())
    }
}
