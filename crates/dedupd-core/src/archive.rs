//! The second copy of the store, on another disk. It has the same layout as
//! the home folder, so it can be read with `--home` on any Mac.
//!
//! Two things happen here. The backup: every stored file is copied to the
//! archive disk when it is downloaded or adopted (`sync`). And archiving one
//! model, which the owner asks for: the model is taken out of every app and
//! its files leave the internal disk, so only the archive disk has them
//! (`archive_plan`, `archive_apply`); `restore` brings them back.

use crate::activity;
use crate::db::{BlobRow, Db, lock};
use crate::hash::{copy_hashing, hash_file};
use crate::maintain::{self, UnplacePlan};
use crate::paths::{Archive, Home};
use crate::place::AppDirs;
use crate::store::Store;
use anyhow::{Context, Result, bail};
use dedupd_api::activity::ActivityAction;
use dedupd_api::app::App;
use dedupd_api::moves::KeptStored;
use dedupd_provider::Sources;
use std::collections::HashSet;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct SyncReport {
    pub copied: usize,
    pub copied_bytes: u64,
    /// Files the archive already had.
    pub present: usize,
    /// Files the database lists that are only in the archive now.
    pub only_in_archive: usize,
    /// Files that could not be copied, as `(sha256, reason)`.
    pub failed: Vec<(String, String)>,
}

/// `sync` to the store's own archive folder, when one is configured and its
/// disk is attached; `None` otherwise.
pub fn sync_if_attached(
    db: &std::sync::Mutex<Db>,
    store: &Store,
    on_copy: &mut dyn FnMut(&str, u64),
) -> Option<Result<SyncReport>> {
    let archive = store.archive().filter(Home::attached)?;
    Some(sync(db, store, &archive, on_copy))
}

/// Copy every stored file the archive lacks, then a consistent copy of the
/// database. Each file is hashed as it is written; a file that does not hash
/// to its name is not kept.
pub fn sync(
    db: &std::sync::Mutex<Db>,
    store: &Store,
    archive: &Home,
    on_copy: &mut dyn FnMut(&str, u64),
) -> Result<SyncReport> {
    if !archive.attached() {
        bail!(
            "the archive disk is not attached ({} not found)",
            archive.root().display()
        );
    }
    fs::create_dir_all(archive.tmp_dir())
        .with_context(|| format!("creating {}", archive.root().display()))?;

    let mut report = SyncReport::default();
    let blobs = lock(db).all_blobs()?;
    for blob in &blobs {
        let src = store
            .find(&blob.sha256)
            .unwrap_or_else(|| store.blob_path(&blob.sha256));
        let dst = archive.blob_path(&blob.sha256);
        let in_store = src.is_file();
        let in_archive = fs::metadata(&dst).ok();
        if !in_store && in_archive.as_ref().is_some_and(std::fs::Metadata::is_file) {
            report.only_in_archive += 1;
        }
        if in_archive.is_some_and(|m| m.len() == blob.size) {
            report.present += 1;
            continue;
        }
        if !in_store {
            // A record kept only for a copy on a disk that is away has
            // nothing to back up.
            if lock(db).is_wanted(&blob.sha256)? {
                report.failed.push((
                    blob.sha256.clone(),
                    "missing from the store and from the archive".into(),
                ));
            }
            continue;
        }
        let copied = copy_in(store, archive, &blob.sha256, false);
        if drop_deleted(db, store, &blob.sha256, &dst)? {
            continue;
        }
        match copied {
            Ok(()) => {
                report.copied += 1;
                report.copied_bytes += blob.size;
                on_copy(&blob.sha256, blob.size);
            }
            Err(e) => report.failed.push((blob.sha256.clone(), format!("{e:#}"))),
        }
    }

    // An idle pass leaves the archive's database copy alone.
    let newer = |a: &std::path::Path, b: &std::path::Path| {
        let m = |p: &std::path::Path| fs::metadata(p).and_then(|m| m.modified()).ok();
        match (m(a), m(b)) {
            (Some(x), Some(y)) => x > y,
            _ => true,
        }
    };
    let local_db = store.home().db_path();
    let wal = local_db.with_extension("sqlite-wal");
    if report.copied == 0
        && !newer(&local_db, &archive.db_path())
        && !(wal.is_file() && newer(&wal, &archive.db_path()))
    {
        return Ok(report);
    }
    copy_database(db, store, archive)?;
    Ok(report)
}

/// A model deleted while its file was being copied: the store's copy is gone
/// and nothing refers to it, so the copy just written goes too. True when it
/// did. Asked under the database lock, which the removal holds, so either
/// this sees the delete, or the delete comes later and removes the copy
/// itself.
fn drop_deleted(
    db: &Mutex<Db>,
    store: &Store,
    sha256: &str,
    copy: &std::path::Path,
) -> Result<bool> {
    let deleted = {
        let db = lock(db);
        store.find(sha256).is_none() && !db.is_wanted(sha256)?
    };
    if deleted {
        let _ = fs::remove_file(copy);
    }
    Ok(deleted)
}

/// Put a consistent copy of the database on the archive, so that
/// `dedupd --home <archive>` reads what it holds without the home.
fn copy_database(db: &Mutex<Db>, store: &Store, archive: &Home) -> Result<()> {
    // The database lock is held only while the copy is written to the
    // internal disk. Writing it to the archive disk, which may be slow or
    // go away part of the way, comes after, with the lock given back.
    // Both names carry the process id: the daemon and a `dedupd backup`
    // beside it each write their own, and `Store::clear_leftovers` removes
    // what a stopped process left.
    let made = store.tmp_path(&crate::store::db_copy_name(std::process::id()));
    let _ = fs::remove_file(&made);
    fs::create_dir_all(archive.tmp_dir())
        .with_context(|| format!("creating {}", archive.tmp_dir().display()))?;
    let tmp = archive
        .tmp_dir()
        .join(crate::store::db_copy_name(std::process::id()));
    let copied = (|| -> Result<()> {
        lock(db)
            .vacuum_into(&made)
            .context("copying the database for the archive")?;
        let _ = fs::remove_file(&tmp);
        fs::copy(&made, &tmp)
            .with_context(|| format!("copying the database to {}", tmp.display()))?;
        // On the disk before it takes the place of the copy that is there:
        // a disk pulled out a moment later still holds a whole database.
        fs::File::open(&tmp)?.sync_all()?;
        fs::rename(&tmp, archive.db_path())
            .with_context(|| format!("putting {} in place", archive.db_path().display()))?;
        fs::File::open(archive.root())?.sync_all()?;
        Ok(())
    })();
    let _ = fs::remove_file(&made);
    if copied.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    copied
}

/// Copy one stored file to the archive, hashing it as it is written. A copy
/// that does not hash to its name is not kept. A copy of the right size
/// that is already there is left alone, unless `replace` says it is bad.
fn copy_in(store: &Store, archive: &Home, sha256: &str, replace: bool) -> Result<()> {
    // From whichever store on this Mac has it.
    let src = store
        .find(sha256)
        .unwrap_or_else(|| store.blob_path(sha256));
    let dst = archive.blob_path(sha256);
    let _one = store.copying_to_archive();
    // Another caller may have written it while this one waited.
    let same_size = |a: &std::path::Path, b: &std::path::Path| matches!((fs::metadata(a), fs::metadata(b)), (Ok(x), Ok(y)) if x.len() == y.len());
    if !replace && same_size(&src, &dst) {
        return Ok(());
    }
    fs::create_dir_all(archive.tmp_dir())
        .with_context(|| format!("creating {}", archive.root().display()))?;
    let tmp = archive
        .tmp_dir()
        .join(format!("{sha256}.{}", std::process::id()));
    let _ = fs::remove_file(&tmp);
    let result = (|| -> Result<()> {
        let hashed = copy_hashing(&src, &tmp)?;
        if hashed != sha256 {
            bail!("the store file is damaged: it hashes to {hashed}");
        }
        fs::set_permissions(&tmp, fs::Permissions::from_mode(0o444))?;
        fs::create_dir_all(dst.parent().expect("blob path has a parent"))?;
        // The rename replaces a copy that is there, in one step.
        fs::rename(&tmp, &dst)?;
        // The name must be on the disk too before anything relies on it.
        fs::File::open(dst.parent().expect("blob path has a parent"))?.sync_all()?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

/// The archive a model goes to: the one named `to`, or with no name the
/// backup archive, or the only archive there is. Its disk must be attached.
pub fn archive_to(store: &Store, to: Option<&str>) -> Result<Archive> {
    let all = store.archives();
    let names = || {
        all.iter()
            .map(|a| a.name.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let chosen = match to {
        Some(name) => all
            .iter()
            .find(|a| a.name.eq_ignore_ascii_case(name))
            .cloned(),
        None => all
            .iter()
            .find(|a| a.backup)
            .or_else(|| all.first().filter(|_| all.len() == 1))
            .cloned(),
    };
    let Some(archive) = chosen else {
        match (to, all.is_empty()) {
            (_, true) => bail!("no archive is set; add one on the Storage screen of the app"),
            (Some(name), false) => bail!(
                "there is no archive named {name}; the archives are {}",
                names()
            ),
            (None, false) => bail!("say which archive to use: {}", names()),
        }
    };
    if !archive.home.attached() {
        bail!(
            "the disk of the archive {} is not attached ({} not found)",
            archive.name,
            archive.home.root().display()
        );
    }
    Ok(archive)
}

/// The names of the attached archives that hold every one of `blobs`.
pub fn archives_holding(store: &Store, blobs: &[BlobRow]) -> Vec<String> {
    store
        .attached_archives()
        .into_iter()
        .filter(|a| {
            !blobs.is_empty()
                && blobs.iter().all(|b| {
                    fs::metadata(a.home.blob_path(&b.sha256)).is_ok_and(|m| m.len() == b.size)
                })
        })
        .map(|a| a.name)
        .collect()
}

/// What archiving one model would do. Nothing happens until `archive_apply`.
#[derive(Debug, Clone, Default)]
pub struct ArchivePlan {
    pub repo: String,
    /// The archive's folder and name.
    pub archive: String,
    pub archive_name: String,
    /// What taking the model out of each app that has it would do.
    pub deactivate: Vec<UnplacePlan>,
    /// Stored files that would leave the internal disk.
    pub remove: Vec<BlobRow>,
    pub bytes: u64,
    /// Of those, the files the archive disk does not have yet. They are
    /// copied there first.
    pub copy_files: u64,
    pub copy_bytes: u64,
    /// Stored files that stay on the internal disk, and why.
    pub keep: Vec<KeptStored>,
}

impl ArchivePlan {
    /// The plan as the control API shows it.
    pub fn answer(&self) -> dedupd_api::moves::ArchivePlan {
        dedupd_api::moves::ArchivePlan {
            repo: self.repo.clone(),
            archive: self.archive.clone(),
            archive_name: self.archive_name.clone(),
            deactivate: self
                .deactivate
                .iter()
                .map(|d| dedupd_api::moves::DeactivateStep {
                    app: d.app,
                    files: d.remove.len() as u64,
                    bytes: d.bytes,
                    keep: d.keep.clone(),
                })
                .collect(),
            files: self.remove.len() as u64,
            bytes: self.bytes,
            copy_files: self.copy_files,
            copy_bytes: self.copy_bytes,
            keep: self.keep.clone(),
        }
    }
}

/// Work out what archiving `repo` to the archive `to` (see `archive_to`)
/// would do: take it out of every app, and remove its files from the
/// internal disk, except those another model or an app still uses. Changes
/// nothing.
pub fn archive_plan(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
    to: Option<&str>,
) -> Result<ArchivePlan> {
    let chosen = archive_to(store, to)?;
    let archive = &chosen.home;
    maintain::prune_placements(db)?;
    let id = lock(db).known_source_repo(sources, repo)?;
    let mut plan = ArchivePlan {
        repo: repo.to_string(),
        archive: archive.root().to_string_lossy().into_owned(),
        archive_name: chosen.name.clone(),
        ..Default::default()
    };
    let placements = lock(db).placements()?;
    for app in App::ALL {
        if placements
            .iter()
            .any(|p| p.repo == repo && p.app == app.as_str())
        {
            plan.deactivate
                .push(maintain::unplace_plan(db, store, dirs, repo, app)?);
        }
    }
    // What the apps would still hold once the model is out of them.
    let going: HashSet<&str> = plan
        .deactivate
        .iter()
        .flat_map(|d| d.remove.iter().map(|f| f.path.as_str()))
        .collect();
    let in_apps: HashSet<&str> = placements
        .iter()
        .filter(|p| !going.contains(p.path.as_str()))
        .map(|p| p.sha256.as_str())
        .collect();
    let (blobs, elsewhere) = {
        let db = lock(db);
        (db.repo_blobs(id)?, db.repo_blobs_used_elsewhere(id)?)
    };
    let elsewhere: HashSet<&str> = elsewhere.iter().map(|b| b.sha256.as_str()).collect();
    for blob in blobs {
        if !store.contains_anywhere(&blob.sha256) {
            continue;
        }
        let why = if elsewhere.contains(blob.sha256.as_str()) {
            Some("another model uses it")
        } else if in_apps.contains(blob.sha256.as_str()) {
            Some("an app still has it")
        } else {
            None
        };
        match why {
            Some(why) => plan.keep.push(KeptStored {
                sha256: blob.sha256,
                size: blob.size,
                why: why.to_string(),
            }),
            None => {
                let backed_up = fs::metadata(archive.blob_path(&blob.sha256))
                    .is_ok_and(|m| m.len() == blob.size);
                if !backed_up {
                    plan.copy_files += 1;
                    plan.copy_bytes += blob.size;
                }
                plan.bytes += blob.size;
                plan.remove.push(blob);
            }
        }
    }
    Ok(plan)
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ArchiveReport {
    pub repo: String,
    /// The archive's name.
    pub archive: String,
    /// Stored files removed from the internal disk, and their size.
    pub files: u64,
    pub freed: u64,
    /// Files copied to the archive disk first, because it lacked them.
    pub copied: u64,
    /// App files removed, as `(app, files)`.
    pub deactivated: Vec<(App, usize)>,
    /// Stored files left on the internal disk, and why.
    pub keep: Vec<KeptStored>,
    /// Why the database could not be copied to the archive, when it could
    /// not.
    pub database_copy_failed: Option<String>,
}

/// Make sure the archive holds a good copy of a stored file: hash the copy
/// that is there, and write a new one from the store if there is none or it
/// is damaged. Returns whether a copy was written.
fn secure(store: &Store, archive: &Home, blob: &BlobRow) -> Result<bool> {
    let dst = archive.blob_path(&blob.sha256);
    let there = fs::metadata(&dst).is_ok_and(|m| m.len() == blob.size);
    if there {
        let found = hash_file(&dst, false)
            .with_context(|| format!("reading {}", dst.display()))?
            .sha256;
        if found == blob.sha256 {
            return Ok(false);
        }
    }
    // A copy that is there and bad is written again; one that is not there
    // may be on its way from the daemon's backup.
    copy_in(store, archive, &blob.sha256, there)?;
    // The copy is the only one once the local file is removed, so it is
    // read back from the archive disk itself: what was hashed on the way
    // there is what the store held, not what the disk kept. The copy was
    // written past the system's cache and is read past it.
    let kept = crate::hash::hash_file_from_disk(&dst)
        .with_context(|| format!("reading back {}", dst.display()))?
        .sha256;
    if kept != blob.sha256 {
        bail!(
            "the archive disk did not keep {} as it was written (it reads back as {kept}); nothing was removed",
            blob.sha256
        );
    }
    Ok(true)
}

/// Why a model with a job in the download queue that is not finished is
/// not archived or restored: the job could fetch or place its files again.
pub fn busy(repo: &str) -> String {
    format!(
        "{repo} has a download or activation that is not finished (also when it is paused or \
         needs attention); let it finish or cancel it first"
    )
}

/// Archive one model: check that the archive disk holds every file that is
/// about to leave the internal disk (reading each copy in full), take the
/// model out of every app, remove those files from the store and mark the
/// model as archived. Nothing is removed unless every copy is good.
/// `on_file` is told the size of each file as its copy has been checked.
pub fn archive_apply(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
    to: Option<&str>,
    on_file: &mut dyn FnMut(u64),
) -> Result<ArchiveReport> {
    let done = archive_quietly(db, sources, store, dirs, repo, to, on_file);
    activity::record_result(
        store.home(),
        ActivityAction::Archive,
        repo,
        None,
        &done,
        |r| {
            Some(activity::archived(
                &r.archive,
                r.files,
                r.freed,
                r.keep.len(),
            ))
        },
    );
    done
}

fn archive_quietly(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
    to: Option<&str>,
    on_file: &mut dyn FnMut(u64),
) -> Result<ArchiveReport> {
    if lock(db).has_unfinished_job(repo)? {
        bail!("{}", busy(repo));
    }
    let plan = archive_plan(db, sources, store, dirs, repo, to)?;
    let chosen = archive_to(store, Some(&plan.archive_name))?;
    let archive = &chosen.home;
    let id = lock(db).known_source_repo(sources, repo)?;
    let mut report = ArchiveReport {
        repo: plan.repo.clone(),
        archive: chosen.name.clone(),
        ..Default::default()
    };
    let mut failed = Vec::new();
    for blob in &plan.remove {
        match secure(store, archive, blob) {
            Ok(copied) => report.copied += u64::from(copied),
            Err(e) => failed.push(format!(
                "{}: {e:#}",
                blob.sha256.get(..12).unwrap_or(&blob.sha256)
            )),
        }
        on_file(blob.size);
    }
    if let Some(first) = failed.first() {
        bail!(
            "{} of {} files have no good copy on the archive disk, so nothing was changed ({first})",
            failed.len(),
            plan.remove.len()
        );
    }

    for step in &plan.deactivate {
        let removed = maintain::unplace_apply(db, dirs, step)?;
        report.deactivated.push((step.app, removed));
    }
    // An app file that could not be removed keeps its stored file here.
    let in_apps: HashSet<String> = lock(db)
        .placements()?
        .into_iter()
        .map(|p| p.sha256)
        .collect();
    report.keep = plan.keep;
    let mut marked = false;
    for blob in plan.remove {
        if in_apps.contains(&blob.sha256) {
            report.keep.push(KeptStored {
                sha256: blob.sha256,
                size: blob.size,
                why: "an app still has it".to_string(),
            });
            continue;
        }
        // The model is marked before its first file leaves the store: a
        // stop from here on leaves a model that is marked archived with
        // some files still local, which a second archive and a restore
        // both finish, and never one that is unmarked and incomplete.
        if !marked {
            lock(db).set_archived(id, Some(crate::now()))?;
            marked = true;
        }
        // Out of every store on this Mac.
        store.remove_everywhere(&blob.sha256)?;
        report.files += 1;
        report.freed += blob.size;
    }
    if !marked {
        lock(db).set_archived(id, Some(crate::now()))?;
    }
    // The archive gets the database too, so it can be read on its own
    // (`dedupd --home <archive> status`). The model's files are safe
    // already; a failure here is only told.
    if let Err(e) = copy_database(db, store, archive) {
        report.database_copy_failed = Some(format!("{e:#}"));
    }
    Ok(report)
}

/// What restoring one model would do.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct RestorePlan {
    pub repo: String,
    /// The folder of the first archive files come from.
    pub archive: String,
    /// The names of the archives (or other stores) files come from.
    pub archives: Vec<String>,
    /// The store they are copied into.
    pub store: String,
    /// Files that would be copied back into that store.
    pub copy: Vec<BlobRow>,
    pub bytes: u64,
    /// Free space on that store's disk.
    pub free: u64,
    /// Files that are in no store and no attached archive.
    pub missing: Vec<BlobRow>,
}

impl RestorePlan {
    /// The plan as the control API shows it.
    pub fn answer(&self) -> dedupd_api::moves::RestorePlan {
        dedupd_api::moves::RestorePlan {
            repo: self.repo.clone(),
            archive: self.archive.clone(),
            archives: self.archives.clone(),
            store: self.store.clone(),
            files: self.copy.len() as u64,
            bytes: self.bytes,
            free: self.free,
            missing: self.missing.len() as u64,
        }
    }
}

/// Work out what restoring `repo` would copy back, each file from an
/// attached archive that holds it. Changes nothing. Refused when no archive
/// is set, or when none of them is attached.
pub fn restore_plan(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    repo: &str,
    into: Option<&str>,
) -> Result<RestorePlan> {
    let store = &match into {
        Some(name) => store.named(name)?,
        None => store.primary(),
    };
    // Where a file comes from: another store on this Mac first (a copy
    // between disks), then the attached archives.
    let here = store.root().home.root().to_path_buf();
    let mut places: Vec<(String, Home)> = store
        .attached_stores()
        .into_iter()
        .filter(|s| s.home.root() != here)
        .map(|s| (s.name, s.home))
        .collect();
    places.extend(
        store
            .attached_archives()
            .into_iter()
            .map(|a| (a.name, a.home)),
    );
    let blobs = {
        let db = lock(db);
        db.repo_blobs(db.known_source_repo(sources, repo)?)?
    };
    let mut plan = RestorePlan {
        repo: repo.to_string(),
        store: store.root().name.clone(),
        free: store.free_bytes()?,
        ..Default::default()
    };
    let mut used: Vec<&(String, Home)> = Vec::new();
    for blob in blobs {
        if store.contains(&blob.sha256) {
            continue;
        }
        match places
            .iter()
            .find(|(_, home)| home.blob_path(&blob.sha256).is_file())
        {
            Some(source) => {
                if !used.iter().any(|u| u.0 == source.0) {
                    used.push(source);
                }
                plan.bytes += blob.size;
                plan.copy.push(blob);
            }
            None => plan.missing.push(blob),
        }
    }
    // A model that is not archived, with every file in this store, has
    // nothing to restore. One that is marked archived is let through: an
    // archive that stopped part of the way is finished this way.
    let archived = lock(db)
        .repo_rows(Some(repo))?
        .first()
        .and_then(|r| r.archived_at)
        .is_some();
    if !archived && plan.copy.is_empty() && plan.missing.is_empty() {
        bail!(
            "{repo} is in the store {} already; there is nothing to restore",
            plan.store
        );
    }
    // Files that are nowhere in sight: say why, when it is an archive that
    // is not there.
    let all = store.archives();
    if !plan.missing.is_empty() {
        if all.is_empty() {
            bail!("no archive is set; add one on the Storage screen of the app");
        }
        if store.attached_archives().is_empty() {
            let names: Vec<_> = all.iter().map(|a| a.name.as_str()).collect();
            bail!(
                "none of the archives is attached ({}); attach the disk that holds {repo}",
                names.join(", ")
            );
        }
    }
    plan.archives = used.iter().map(|u| u.0.clone()).collect();
    plan.archive = used
        .first()
        .map(|u| u.1.root().to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(plan)
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct RestoreReport {
    pub repo: String,
    pub files: u64,
    pub bytes: u64,
    /// Files that are neither on the internal disk nor on the archive disk.
    pub missing: Vec<BlobRow>,
}

/// Restore one model: copy its files back from the archive disk, hashing
/// each as it is written, and mark the model as no longer archived. The
/// archive keeps its copies. The model is not put into any app.
pub fn restore(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    repo: &str,
    into: Option<&str>,
    on_file: &mut dyn FnMut(u64),
) -> Result<RestoreReport> {
    let done = restore_quietly(db, sources, store, repo, into, on_file).and_then(|report| {
        // Files that are nowhere are a failure of the restore, whoever asked.
        match report.missing.len() {
            0 => Ok(report),
            n => Err(Missing { report, files: n }.into()),
        }
    });
    activity::record_result(
        store.home(),
        ActivityAction::Restore,
        repo,
        None,
        &done,
        |r| (r.files > 0).then(|| activity::restored(r.files, r.bytes)),
    );
    done
}

/// A restore that copied what it could, while some files are neither on
/// the internal disk nor on the archive disk. The report says which.
#[derive(Debug, thiserror::Error)]
#[error("{files} files are neither on the internal disk nor on the archive disk")]
pub struct Missing {
    pub report: RestoreReport,
    pub files: usize,
}

fn restore_quietly(
    db: &Mutex<Db>,
    sources: &Sources,
    store: &Store,
    repo: &str,
    into: Option<&str>,
    on_file: &mut dyn FnMut(u64),
) -> Result<RestoreReport> {
    if lock(db).has_unfinished_job(repo)? {
        bail!("{}", busy(repo));
    }
    let plan = restore_plan(db, sources, store, repo, into)?;
    let store = &store.named(&plan.store)?;
    if plan.bytes > plan.free {
        bail!(
            "restoring {repo} needs {} bytes and the disk of the store {} has {} free",
            plan.bytes,
            plan.store,
            plan.free
        );
    }
    let mut report = RestoreReport {
        repo: plan.repo,
        missing: plan.missing,
        ..Default::default()
    };
    for blob in &plan.copy {
        if !store.ensure_local(&blob.sha256)? {
            bail!(
                "{} is gone from the archives",
                blob.sha256.get(..12).unwrap_or(&blob.sha256)
            );
        }
        report.files += 1;
        report.bytes += blob.size;
        on_file(blob.size);
    }
    let db = lock(db);
    db.set_archived(db.known_source_repo(sources, repo)?, None)?;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_that_finishes_after_a_delete_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path().join("home"));
        let store = Store::open(&home).unwrap();
        let db = Mutex::new(Db::open(&home.db_path()).unwrap());
        let sha = "a".repeat(64);
        // No record and no file in a store: deleted.
        let copy = dir.path().join("copy");
        fs::write(&copy, "x").unwrap();
        assert!(drop_deleted(&db, &store, &sha, &copy).unwrap());
        assert!(!copy.exists());
    }
}
