//! What happened to the models in the apps: each activation, deactivation,
//! archive and restore, with its result in a sentence. The app shows it as
//! the Activity list.
//!
//! Kept in `<home>/activity.jsonl`, one entry per line, so the database
//! schema stays as it is. The daemon and the command line both add to it,
//! one at a time: `<home>/activity.lock` is held while an entry is added,
//! which also keeps the ids unique. A line that cannot be read is skipped,
//! and one cut short by a crash does not take the next entry with it; a
//! missing file means nothing has happened yet. The file is cut back to the
//! newest entries when it grows long.
//!
//! The sentences are written here and nowhere else, and the operations that
//! change an app or the store add their own entries (`pull::place`,
//! `maintain::deactivate`, `archive::archive_apply`, `archive::restore`), so
//! every caller leaves the same history.
use std::fs::OpenOptions;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::paths::Home;
use dedupd_api::activity::{ActivityAction, ActivityEntry};
use dedupd_api::app::App;
use dedupd_api::jobs::{NotActivated, PlacedApp};

/// Entries kept when the file is cut back, and the length that starts it.
const KEEP: usize = 500;
const CUT_AT: usize = 1000;

/// An entry before it has an id and a time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Happened {
    pub action: ActivityAction,
    pub repo: String,
    pub app: Option<App>,
    /// What happened, or why it did not.
    pub result: std::result::Result<String, String>,
}

/// The sentences of the list. An app is named as `AppDirs::title` does.
pub fn activated(app: &str) -> String {
    format!("Activated in {app}")
}

/// The sentence for files removed from `app` when nothing says how many
/// of the model's files it still has.
pub fn removed_from(app: &str, removed: usize) -> String {
    format!(
        "Removed {} from {app}; how much of the model is left there could not be read",
        count(removed as u64, "file"),
    )
}

/// The sentence for a stored file that the virus scanner now knows as
/// malware: told once, in the history, and not acted on by itself.
pub fn malware_found(scanner: &str, file: &str, name: &str) -> String {
    format!(
        "{scanner} found {file} to be malware ({name}), with signatures that are newer than the download. Nothing was removed; deactivate or delete the model"
    )
}

/// The owner's key for agreeing to what the safety check forbids was
/// enrolled (or replaced), in the history of no model.
pub fn override_key(replaced: bool) -> String {
    if replaced {
        "The key for agreeing to what the safety check forbids was replaced".to_string()
    } else {
        "A key for agreeing to what the safety check forbids was enrolled".to_string()
    }
}

/// The owner agreed, with the key and the system's authentication, that a
/// job goes on despite what the safety check found.
pub fn consented(action: &str, findings: &str) -> String {
    match action {
        "activation" => format!("Agreed to activate it despite the safety check: {findings}"),
        _ => format!(
            "Agreed to download it despite the safety check, to be stored and put into no app: {findings}"
        ),
    }
}

/// The sentence for a model taken out of `app`.
pub fn deactivated(app: &str) -> String {
    format!("Deactivated in {app}")
}

pub fn partly_deactivated(app: &str, removed: usize, left: usize) -> String {
    format!("Partly deactivated in {app}: {removed} files removed, {left} left there")
}

pub const ARCHIVED: &str = "Moved to the archive disk";
pub const RESTORED: &str = "Restored";

/// What an archive did: the archive it went to, the files that left the
/// internal disk, the space that freed, and the stored files that stayed
/// because something else uses them.
pub fn archived(archive: &str, files: u64, freed: u64, kept: usize) -> String {
    let mut text = format!(
        "Archived to {archive}: {}, {} freed on this Mac",
        count(files, "file"),
        crate::human(freed)
    );
    if kept > 0 {
        text.push_str(&format!(
            "; {} stayed, because another model or an app uses {}",
            count(kept as u64, "file"),
            if kept == 1 { "it" } else { "them" }
        ));
    }
    text
}

/// What a delete removed: the stored files, the ones that stayed for another
/// model, and the archives that still hold copies because they were away.
pub fn deleted(files: u64, bytes: u64, kept: u64, away: &[String]) -> String {
    let mut text = format!("Deleted: {}, {}", count(files, "file"), crate::human(bytes));
    if kept > 0 {
        text.push_str(&format!(
            "; {} stayed, because another model uses {}",
            count(kept, "file"),
            if kept == 1 { "it" } else { "them" }
        ));
    }
    if !away.is_empty() {
        text.push_str(&format!(
            "; copies on {} go at the next clean-up with its disk attached",
            away.join(" and ")
        ));
    }
    text
}

/// What a restore copied back.
pub fn restored(files: u64, bytes: u64) -> String {
    format!(
        "{RESTORED}: {}, {}",
        count(files, "file"),
        crate::human(bytes)
    )
}

fn count(n: u64, what: &str) -> String {
    if n == 1 {
        format!("1 {what}")
    } else {
        format!("{n} {what}s")
    }
}

fn path(home: &Home) -> PathBuf {
    home.activity_path()
}

fn lock_path(home: &Home) -> PathBuf {
    home.activity_lock_path()
}

fn parse(text: &str) -> Vec<ActivityEntry> {
    text.lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect()
}

/// The newest entries first, at most `limit` of them.
pub fn recent(home: &Home, limit: usize) -> Vec<ActivityEntry> {
    // Read as bytes: a line cut in the middle of a character must not
    // make the whole file unreadable. It fails to parse and is skipped.
    let bytes = std::fs::read(path(home)).unwrap_or_default();
    let mut entries = parse(&String::from_utf8_lossy(&bytes));
    entries.reverse();
    entries.truncate(limit);
    entries
}

/// Add one entry. A failure to write is reported, not passed on: the
/// history must not stop the work it describes.
pub fn record(home: &Home, happened: Happened) {
    record_all(home, vec![happened]);
}

/// Add entries, in this order, in one go.
pub fn record_all(home: &Home, happened: Vec<Happened>) {
    if happened.is_empty() {
        return;
    }
    if let Err(e) = append(home, happened) {
        eprintln!("dedupd: could not add to the activity list: {e:#}");
    }
}

/// Add the outcome of an operation: `ok` words a success, an error is its
/// own reason.
pub fn record_result<T>(
    home: &Home,
    action: ActivityAction,
    repo: &str,
    app: Option<App>,
    result: &Result<T>,
    ok: impl FnOnce(&T) -> Option<String>,
) {
    let result = match result {
        Ok(value) => match ok(value) {
            Some(text) => Ok(text),
            // Nothing happened, so there is nothing to tell.
            None => return,
        },
        Err(e) => Err(format!("{e:#}")),
    };
    record(
        home,
        Happened {
            action,
            repo: repo.to_string(),
            app,
            result,
        },
    );
}

fn append(home: &Home, happened: Vec<Happened>) -> Result<()> {
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(lock_path(home))
        .context("opening the activity lock")?;
    lock.lock().context("waiting for the activity lock")?;

    let target = path(home);
    let mut file = OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&target)
        .with_context(|| format!("opening {}", target.display()))?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .with_context(|| format!("reading {}", target.display()))?;
    let text = String::from_utf8_lossy(&bytes);
    let known = parse(&text);

    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    // One more than the last entry, or the time now when that is later.
    let first = known
        .last()
        .map_or(0, |last| last.id)
        .max(now.as_millis() as i64 - 1)
        + 1;
    let mut lines = String::new();
    for (id, h) in (first..).zip(happened) {
        let (ok, text) = match h.result {
            Ok(text) => (true, text),
            Err(text) => (false, text),
        };
        let entry = ActivityEntry {
            id,
            at: now.as_secs() as i64,
            action: h.action,
            repo: h.repo,
            app: h.app,
            ok,
            text,
        };
        lines.push_str(&serde_json::to_string(&entry)?);
        lines.push('\n');
    }

    if known.len() + lines.lines().count() >= CUT_AT {
        // Keep the newest entries and the new ones; the file is replaced in
        // one step, under the lock.
        let mut kept = String::new();
        for e in known.iter().skip(known.len().saturating_sub(KEEP)) {
            kept.push_str(&serde_json::to_string(e)?);
            kept.push('\n');
        }
        kept.push_str(&lines);
        crate::paths::write_in_one_step(&target, kept.as_bytes())
            .with_context(|| format!("writing {}", target.display()))?;
        return Ok(());
    }
    // A line cut short by a crash gets its end, so the new entries start on
    // a line of their own.
    if !text.is_empty() && !text.ends_with('\n') {
        lines.insert(0, '\n');
    }
    file.seek(SeekFrom::End(0))?;
    file.write_all(lines.as_bytes())
        .with_context(|| format!("writing {}", target.display()))?;
    // The lock is let go when `lock` is closed, after the write.
    drop(file);
    drop(lock);
    Ok(())
}

/// Add one entry per app a pull was asked to put the model into: activated,
/// or why not.
pub fn record_activations(
    home: &Home,
    repo: &str,
    apps: &[App],
    placed: &[PlacedApp],
    skipped: &[NotActivated],
    title: &dyn Fn(App) -> String,
) {
    let happened = apps
        .iter()
        .map(|app| {
            let result = match skipped.iter().find(|s| s.app == *app) {
                Some(s) => Err(s.reason.clone()),
                None if placed.iter().any(|p| p.app == *app) => Ok(activated(&title(*app))),
                None => Err("no reason was given".to_string()),
            };
            Happened {
                action: ActivityAction::Activate,
                repo: repo.to_string(),
                app: Some(*app),
                result,
            }
        })
        .collect();
    record_all(home, happened);
}

/// An activation that stopped before anything was placed: one entry per
/// app, with why.
pub fn record_stopped_activation(home: &Home, repo: &str, apps: &[App], why: &str) {
    let happened = apps
        .iter()
        .map(|app| Happened {
            action: ActivityAction::Activate,
            repo: repo.to_string(),
            app: Some(*app),
            result: Err(why.to_string()),
        })
        .collect();
    record_all(home, happened);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn happened(
        action: ActivityAction,
        app: Option<App>,
        result: std::result::Result<&str, &str>,
    ) -> Happened {
        Happened {
            action,
            repo: "org/a".into(),
            app,
            result: result.map(str::to_string).map_err(str::to_string),
        }
    }

    #[test]
    fn keeps_the_newest_entries_first_with_growing_ids() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        assert!(recent(&home, 10).is_empty());

        record(
            &home,
            happened(
                ActivityAction::Activate,
                Some(App::Bionic),
                Ok("Activated in Bionic"),
            ),
        );
        record(
            &home,
            happened(
                ActivityAction::Activate,
                Some(App::Ollama),
                Err("Ollama can't run it"),
            ),
        );
        record(&home, happened(ActivityAction::Archive, None, Ok(ARCHIVED)));

        let entries = recent(&home, 10);
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0].action, ActivityAction::Archive);
        assert_eq!(entries[0].app, None);
        assert_eq!(entries[1].app, Some(App::Ollama));
        assert!(!entries[1].ok);
        assert_eq!(entries[1].text, "Ollama can't run it");
        assert!(entries[0].id > entries[1].id && entries[1].id > entries[2].id);
        assert_eq!(recent(&home, 1).len(), 1);
    }

    #[test]
    fn writers_at_the_same_time_lose_nothing_and_share_no_id() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..25 {
                        record(
                            &home,
                            happened(ActivityAction::Deactivate, Some(App::Hf), Ok("Deactivated")),
                        );
                    }
                });
            }
        });
        let entries = recent(&home, usize::MAX);
        assert_eq!(entries.len(), 200);
        let mut ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        ids.dedup();
        assert_eq!(ids.len(), 200);
    }

    #[test]
    fn a_line_cut_in_the_middle_of_a_character_does_not_stop_the_list() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        record(&home, happened(ActivityAction::Restore, None, Ok(RESTORED)));
        // A write cut after the first byte of "ø".
        let mut bytes = std::fs::read(path(&home)).unwrap();
        bytes.extend_from_slice(b"{\"id\":17,\"text\":\"bl\xc3");
        std::fs::write(path(&home), bytes).unwrap();

        assert_eq!(recent(&home, 10).len(), 1);
        record(&home, happened(ActivityAction::Restore, None, Ok(RESTORED)));
        assert_eq!(recent(&home, 10).len(), 2);
    }

    #[test]
    fn a_damaged_line_is_skipped_and_does_not_take_the_next_entry() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        // A write cut short: no end of line.
        std::fs::write(path(&home), "not json\n{\"id\":17,\"at\"").unwrap();
        record(&home, happened(ActivityAction::Restore, None, Ok(RESTORED)));
        let entries = recent(&home, 10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, RESTORED);
    }

    #[test]
    fn an_archive_and_a_restore_say_what_they_moved() {
        assert_eq!(
            archived("Drawer", 12, 6_860_000_000, 0),
            "Archived to Drawer: 12 files, 6.86 GB freed on this Mac"
        );
        assert_eq!(
            archived("Drawer", 1, 2_000, 1),
            "Archived to Drawer: 1 file, 2.00 KB freed on this Mac; \
             1 file stayed, because another model or an app uses it"
        );
        assert_eq!(restored(3, 1_500_000), "Restored: 3 files, 1.50 MB");
    }

    #[test]
    fn a_long_file_is_cut_back_to_the_newest_entries() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        for _ in 0..CUT_AT {
            record(
                &home,
                happened(ActivityAction::Deactivate, Some(App::Hf), Ok("Deactivated")),
            );
        }
        let entries = recent(&home, usize::MAX);
        assert!(
            entries.len() < CUT_AT && entries.len() > KEEP,
            "{}",
            entries.len()
        );
        let ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
        assert!(ids.windows(2).all(|w| w[0] > w[1]));
    }

    #[test]
    fn an_activation_says_which_apps_took_the_model_and_why_not() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let placed = vec![
            PlacedApp {
                app: App::Bionic,
                cloned: 2,
                present: 0,
                conflicts: vec![],
            },
            PlacedApp {
                app: App::Hf,
                cloned: 0,
                present: 0,
                conflicts: vec!["x".into()],
            },
        ];
        let skipped = vec![
            NotActivated {
                app: App::Ollama,
                reason: "Ollama 0.40.16 can't run this model: no.".into(),
                temporary: false,
            },
            NotActivated {
                app: App::Hf,
                reason: "files in its folder with other content were left alone (1)".into(),
                temporary: false,
            },
        ];
        record_activations(
            &home,
            "org/a",
            &[App::Bionic, App::Ollama, App::Hf],
            &placed,
            &skipped,
            &|app| app.title().to_string(),
        );

        let entries = recent(&home, 10);
        let texts: Vec<(bool, &str)> = entries
            .iter()
            .rev()
            .map(|e| (e.ok, e.text.as_str()))
            .collect();
        assert_eq!(
            texts,
            [
                (true, "Activated in Bionic"),
                (false, "Ollama 0.40.16 can't run this model: no."),
                (
                    false,
                    "files in its folder with other content were left alone (1)"
                ),
            ]
        );
    }

    #[test]
    fn a_result_without_anything_done_is_not_told() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path());
        let nothing: Result<usize> = Ok(0);
        record_result(
            &home,
            ActivityAction::Deactivate,
            "org/a",
            Some(App::Bionic),
            &nothing,
            |n| (*n > 0).then(|| deactivated("Bionic")),
        );
        let failed: Result<usize> = Err(anyhow::anyhow!("removing x: permission denied"));
        record_result(
            &home,
            ActivityAction::Deactivate,
            "org/a",
            Some(App::Bionic),
            &failed,
            |_| None,
        );
        let entries = recent(&home, 10);
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].text, "removing x: permission denied");
    }
}
