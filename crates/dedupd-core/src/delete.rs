//! Delete one model for good: out of every app, out of the library, and its
//! files out of every store and archive. A file another model uses stays.
//! The one operation that removes the last copy of a model, so it says first
//! what it would delete, and does nothing at all when a file of an app
//! cannot safely go.

use crate::activity;
use crate::db::{BlobRow, Db, lock};
use crate::maintain::{self, GcPlan, UnplacePlan};
use crate::place::AppDirs;
use crate::store::Store;
use anyhow::{Result, bail};
use dedupd_api::activity::ActivityAction;
use dedupd_api::app::App;
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::sync::Mutex;

/// What deleting a model would do.
#[derive(Debug, Clone)]
pub struct DeletePlan {
    pub repo: String,
    /// What the model is taken out of first.
    pub deactivate: Vec<UnplacePlan>,
    /// Stored files that are deleted from every store and archive.
    pub remove: Vec<BlobRow>,
    /// Stored files that stay, because another model uses them.
    pub keep: Vec<BlobRow>,
    /// The attached archives holding copies, each with its files and bytes.
    pub archives: Vec<ArchiveCopies>,
    /// Stores and archives whose disk is away: what they hold goes at the next
    /// clean-up with the disk attached.
    pub away: Vec<String>,
    /// Why the model cannot be deleted now; nothing is touched while set.
    pub blocked: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArchiveCopies {
    pub name: String,
    pub files: u64,
    pub bytes: u64,
}

impl DeletePlan {
    /// The size of the stored files that go, each counted once.
    pub fn bytes(&self) -> u64 {
        self.remove.iter().map(|b| b.size).sum()
    }

    /// The plan as the control API shows it.
    pub fn answer(&self) -> dedupd_api::moves::DeletePlan {
        dedupd_api::moves::DeletePlan {
            repo: self.repo.clone(),
            deactivate: self
                .deactivate
                .iter()
                .map(|d| d.clone().answer(None))
                .collect(),
            files: self.remove.len() as u64,
            bytes: self.bytes(),
            kept: self.keep.len() as u64,
            kept_bytes: self.keep.iter().map(|b| b.size).sum(),
            archives: self
                .archives
                .iter()
                .map(|a| dedupd_api::moves::ArchiveCopies {
                    name: a.name.clone(),
                    files: a.files,
                    bytes: a.bytes,
                })
                .collect(),
            away: self.away.clone(),
            blocked: self.blocked.clone(),
        }
    }
}

/// What `delete_apply` did.
#[derive(Debug, Clone)]
pub struct DeleteReport {
    pub repo: String,
    pub files: u64,
    pub bytes: u64,
    pub kept: u64,
    pub away: Vec<String>,
}

/// Work out what deleting `repo` would do. Changes no file; the database
/// forgets only the records of app files that are gone already.
pub fn delete_plan(
    db: &Mutex<Db>,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
) -> Result<DeletePlan> {
    Ok(plan_noting(db, store, dirs, repo)?.0)
}

/// [`delete_plan`], and the paths of app files that stay for another model
/// or are gone, which a delete can leave as they are.
fn plan_noting(
    db: &Mutex<Db>,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
) -> Result<(DeletePlan, HashSet<String>)> {
    maintain::prune_placements(db)?;
    let id = lock(db).known_repo(repo)?;
    let placements = lock(db).placements()?;
    let mut deactivate = Vec::new();
    let mut blocked = None;
    let mut leaves = HashSet::new();
    for app in App::ALL {
        let recorded = placements
            .iter()
            .any(|p| p.repo == repo && p.app == app.as_str());
        if !recorded && !(app == App::Ollama && maintain::in_ollama(dirs, repo)?) {
            continue;
        }
        let (step, goes) = maintain::unplace_plan_noting(db, store, dirs, repo, app)?;
        // A file that stays for a reason of its own keeps the model: a
        // delete is all or nothing.
        if blocked.is_none()
            && let Some(first) = step.keep.iter().find(|k| !goes.contains(&k.path))
        {
            blocked = Some(format!(
                "{} cannot be taken out of {}: {}, {}",
                repo,
                dirs.title(app),
                first.path,
                first.why
            ));
        }
        leaves.extend(goes);
        deactivate.push(step);
    }
    let (blobs, elsewhere) = {
        let db = lock(db);
        (db.repo_blobs(id)?, db.repo_blobs_of_others(id)?)
    };
    let elsewhere: HashSet<&str> = elsewhere.iter().map(|b| b.sha256.as_str()).collect();
    let (keep, remove): (Vec<_>, Vec<_>) = blobs
        .into_iter()
        .partition(|b| elsewhere.contains(b.sha256.as_str()));
    let mut archives = Vec::new();
    let mut away = store.stores_away();
    for archive in store.archives() {
        if !archive.home.attached() {
            away.push(archive.name.clone());
            continue;
        }
        let held: Vec<&BlobRow> = remove
            .iter()
            .filter(|b| fs::metadata(archive.home.blob_path(&b.sha256)).is_ok())
            .collect();
        if !held.is_empty() {
            archives.push(ArchiveCopies {
                name: archive.name.clone(),
                files: held.len() as u64,
                bytes: held.iter().map(|b| b.size).sum(),
            });
        }
    }
    let plan = DeletePlan {
        repo: repo.to_string(),
        deactivate,
        remove,
        keep,
        archives,
        away,
        blocked,
    };
    Ok((plan, leaves))
}

/// Delete `repo`, and say so in the activity list.
pub fn delete_apply(
    db: &Mutex<Db>,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
) -> Result<DeleteReport> {
    let done = delete_quietly(db, store, dirs, repo);
    activity::record_result(
        store.home(),
        ActivityAction::Delete,
        repo,
        None,
        &done,
        |r| Some(activity::deleted(r.files, r.bytes, r.kept, &r.away)),
    );
    done
}

fn delete_quietly(
    db: &Mutex<Db>,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
) -> Result<DeleteReport> {
    if lock(db).has_unfinished_job(repo)? {
        bail!("{}", crate::archive::busy(repo));
    }
    let (plan, kept_for_others) = plan_noting(db, store, dirs, repo)?;
    if let Some(why) = &plan.blocked {
        bail!("{why}. Nothing was deleted.");
    }
    for step in &plan.deactivate {
        maintain::unplace_apply(db, dirs, step)?;
    }
    // A record that is left is of a file another model keeps in the app, or
    // of one that is gone; any other means the app still has the model.
    maintain::prune_placements(db)?;
    {
        let mut db = lock(db);
        let id = db.known_repo(repo)?;
        let left: Vec<String> = db
            .placements()?
            .into_iter()
            .filter(|p| p.repo == repo)
            .map(|p| p.path)
            .collect();
        if let Some(first) = left.iter().find(|p| !kept_for_others.contains(*p)) {
            bail!(
                "{first} could not be removed, so {repo} is still in the app; \
                 nothing was deleted from the store"
            );
        }
        // The app's file stays as it is: it is a clone of its own, and the
        // model that uses it has it from there.
        for path in &left {
            db.delete_placement(path)?;
        }
        db.delete_repo(id)?;
    }
    // Clean-up's own removal: each file is asked about again under the
    // database lock, and one an away archive holds stays recorded for later.
    let orphans = GcPlan {
        orphans: plan.remove.clone(),
        offload: Vec::new(),
        names: BTreeMap::new(),
    };
    maintain::gc_apply(db, store, &orphans)
        .map_err(|e| anyhow::anyhow!("{repo} is out of the library, but {e:#}"))?;
    Ok(DeleteReport {
        repo: plan.repo.clone(),
        files: plan.remove.len() as u64,
        bytes: plan.bytes(),
        kept: plan.keep.len() as u64,
        away: plan.away,
    })
}
