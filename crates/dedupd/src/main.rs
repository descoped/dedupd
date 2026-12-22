use anyhow::{Context, Result, bail};
use cli::{Command, ModelArgs};
use dedupd_api::app::App;
use dedupd_api::jobs::JobKind;
use dedupd_api::library::VerifyState;
use dedupd_core::adopt::{self, Action, Event, Upstream};
use dedupd_core::config::Config;
use dedupd_core::db::Db;
use dedupd_core::engine::Engine;
use dedupd_core::fetch::{Fetcher, Progress};
use dedupd_core::place::AppDirs;
use dedupd_core::pull::{self, PullRequest};
use dedupd_core::store::Store;
use dedupd_core::{Home, archive};
use dedupd_provider::governor::Governor;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod agree;
mod apps;
mod cli;
mod launchd;
mod lifecycle;
mod list;
mod maintenance;
mod named;
mod old_names;
mod providers;
mod scanner;
mod serve;
mod shell_command;
mod show;
mod skill;
mod status;

/// The first twelve characters of a commit id, as people quote it.
fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
}

pub use dedupd_core::human;

/// The opened store, database and clients, plus the settings they came from.
pub struct Opened {
    pub home: Home,
    pub config: Config,
    pub engine: Arc<Engine>,
}

pub fn open(home: Option<PathBuf>, endpoint: Option<String>) -> Result<Opened> {
    let root = home
        .or_else(Home::default_root)
        .context("HOME is not set; pass --home")?;
    let home = Home::new(root);
    let config = Config::load(&home)?;
    let governor = Governor::new(config.max_connections(), config.speed_limit());
    let providers = providers::built_in(&config, endpoint.as_deref(), &governor)?;
    let engines = Arc::new(dedupd_core::scan::engine::Engines::new(
        home.root().join("scanners"),
        config.clamav_dirs(),
    ));
    let dirs = AppDirs::resolve(&config, &providers.sources())?;
    let engine = Engine {
        store: {
            let store = Store::open(&home)?;
            store.set_archives(config.archive_list());
            store.set_stores(config.store_list());
            store
        },
        db: Mutex::new(Db::open(&home.db_path())?),
        fetcher: Fetcher::new(providers.clone())?.with_governor(governor.clone()),
        providers,
        dirs,
        machines: dedupd_core::machine::probe().into_iter().collect(),
        fit_limits: Mutex::new(config.fit_limits()),
        governor,
        scanner: dedupd_core::scan::from_config(&config, &engines),
        engines,
    };
    Ok(Opened {
        home,
        config,
        engine: Arc::new(engine),
    })
}

/// Copy new store files to the archive disk when one is configured and
/// attached. Quiet when there is nothing to do.
pub fn backup_if_attached(o: &Opened) {
    let Some(archive_home) = o.config.archive_home() else {
        return;
    };
    if !archive_home.attached() {
        eprintln!(
            "The archive disk is not attached; {} will be updated by the next `dedupd backup`.",
            archive_home.root().display()
        );
        return;
    }
    match archive::sync(&o.engine.db, &o.engine.store, &archive_home, &mut |_, _| {}) {
        Ok(r) if r.copied > 0 => eprintln!(
            "Backed up {} files ({}) to {}.",
            r.copied,
            human(r.copied_bytes),
            archive_home.root().display()
        ),
        Ok(_) => {}
        Err(e) => eprintln!("Could not update the backup: {e:#}"),
    }
}

/// Whether two names are of one folder: `~/.dedupd` and the same folder
/// reached through a link, or written with a trailing slash, are one.
pub(crate) fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// The settings of this command that a running daemon does not take over:
/// it downloads with its own.
struct Own {
    endpoint: bool,
    jobs: bool,
}

/// The daemon this command line would talk to: the address in the config,
/// and this home, whose token file the calls send the token from.
pub(crate) fn daemon_at(home: &Home, config: &Config) -> dedupd_client::Daemon {
    dedupd_client::Daemon {
        address: config.listen().to_string(),
        home: home.root().to_string_lossy().into_owned(),
    }
}

/// The daemon that runs on this home, when one answers there and takes
/// this caller. Such a daemon does the downloading and the removing: it
/// keeps its queue and a move apart, and tells whoever follows it.
pub(crate) fn daemon_here(o: &Opened) -> Option<dedupd_client::Daemon> {
    daemon_on(&o.home, &o.config).map(|(daemon, _)| daemon)
}

/// The same with what it says of itself, and without an open store.
pub(crate) fn daemon_on(
    home: &Home,
    config: &Config,
) -> Option<(dedupd_client::Daemon, dedupd_api::daemon::DaemonStatus)> {
    let daemon = daemon_at(home, config);
    let status = dedupd_client::status(daemon.clone()).ok()?;
    same_folder(Path::new(&status.home), home.root()).then_some((daemon, status))
}

async fn cmd_pull(
    o: &Opened,
    model: ModelArgs,
    jobs: usize,
    offline: bool,
    own: Own,
) -> Result<()> {
    let model_spec = model.model.clone();
    let req = PullRequest::from_spec(
        &o.engine.sources(),
        &model.model,
        model.include,
        model.apps,
        offline,
        jobs,
    )?;
    // When the daemon is running on this store it does the work, so one
    // process downloads and the daemon's own requests share the result.
    let daemon = daemon_at(&o.home, &o.config);
    let home = o.home.root().to_path_buf();
    let via_daemon = {
        let daemon = daemon.clone();
        tokio::task::spawn_blocking(move || dedupd_client::status(daemon))
            .await?
            .is_ok_and(|s| same_folder(Path::new(&s.home), &home))
    };

    let progress = Arc::new(Progress::default());
    let ticker = {
        let (progress, daemon) = (progress.clone(), daemon.clone());
        tokio::spawn(async move {
            let started = Instant::now();
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                let (done, total) = if via_daemon {
                    let daemon = daemon.clone();
                    match tokio::task::spawn_blocking(move || dedupd_client::status(daemon)).await {
                        Ok(Ok(s)) => (s.downloading_done, s.downloading_total),
                        _ => continue,
                    }
                } else {
                    (
                        progress.done.load(Ordering::Relaxed),
                        progress.total.load(Ordering::Relaxed),
                    )
                };
                if total > 0 && done < total {
                    eprintln!(
                        "  {} of {} ({:.0}%), {:.0?}",
                        human(done),
                        human(total),
                        done as f64 * 100.0 / total as f64,
                        started.elapsed()
                    );
                }
            }
        })
    };
    let result = if via_daemon {
        eprintln!("The dedupd daemon is running; it does the work.");
        if own.endpoint {
            eprintln!("It asks its own endpoint, not the one given here.");
        }
        if own.jobs {
            eprintln!("It downloads with its own limits; --jobs has no effect.");
        }
        let (model, apps, include) = (model_spec, req.apps.clone(), req.selection.include.clone());
        // `activate` is a pull from the kept copy: an activation.
        let kind = if offline {
            JobKind::Activation
        } else {
            JobKind::Download
        };
        tokio::task::spawn_blocking(move || {
            dedupd_client::pull(daemon, model, apps, include, offline, kind)
        })
        .await?
        .map_err(anyhow::Error::from)
    } else {
        // `pull` tells the activity list what it placed; an activation that
        // stops before placing is told here, as the daemon's queue would.
        pull::pull(&o.engine, &req, &progress)
            .await
            .inspect_err(|e| {
                if offline {
                    dedupd_core::activity::record_stopped_activation(
                        &o.home,
                        &req.repo,
                        &req.apps,
                        &format!("{e:#}"),
                    );
                }
            })
    };
    ticker.abort();
    let out = result?;

    println!(
        "{}@{}: {} files, {}{}",
        out.repo,
        short(&out.commit),
        out.files,
        human(out.bytes),
        if out.from_archive {
            " (from the kept copy; nothing was asked online)"
        } else {
            ""
        }
    );
    println!(
        "Downloaded {} files; {} were already in the store.",
        out.downloaded,
        out.files - out.downloaded
    );
    for placed in &out.placed {
        println!(
            "  {:<7} activated: {} files cloned, {} already there",
            o.engine.dirs.word(placed.app),
            placed.cloned,
            placed.present
        );
    }
    for skipped in &out.skipped {
        let app = o.engine.dirs.word(skipped.app);
        println!("  {app:<7} not activated: {}", skipped.reason);
    }
    for note in &out.notes {
        println!("  note: {note}");
    }
    if !via_daemon {
        backup_if_attached(o);
    }
    if out.placed.iter().any(|p| !p.conflicts.is_empty()) {
        bail!("some files exist in an app folder with different content and were left alone");
    }
    Ok(())
}

async fn cmd_adopt(
    o: &Opened,
    apps: Vec<App>,
    models_dir: Option<PathBuf>,
    offline: bool,
    dry_run: bool,
    rehash: bool,
    jobs: usize,
) -> Result<()> {
    let mut dirs = o.engine.dirs.clone();
    let mut apps = if apps.is_empty() {
        dirs.there().collect()
    } else {
        apps
    };
    if let Some(dir) = models_dir {
        if !dir.is_dir() {
            bail!("{} is not a folder", dir.display());
        }
        dirs.bionic = dir;
        apps = vec![App::Bionic];
    }
    let repos = adopt::scan_apps(&o.engine.db, &o.engine.sources(), &dirs, &apps)?;
    let total_files: usize = repos.iter().map(|r| r.files.len()).sum();
    let total_bytes: u64 = repos
        .iter()
        .flat_map(|r| &r.files)
        .map(|f| f.fingerprint.size)
        .sum();
    eprintln!(
        "Found {} repositories, {total_files} files, {}",
        repos.len(),
        human(total_bytes),
    );

    let opts = adopt::Options {
        jobs,
        dry_run,
        rehash,
    };
    let started = Instant::now();
    let mut on_event = |event: Event<'_>| match event {
        Event::Repo {
            name,
            upstream,
            files,
        } => {
            let note = match upstream {
                Upstream::Commit(c) => format!("the source is at {}", short(c)),
                Upstream::NotAvailable(_) => "not available at its source".to_string(),
                Upstream::Failed(e) => format!("could not check: {e}"),
                Upstream::NotAsked => "not checked (offline)".to_string(),
            };
            eprintln!("{name}: {files} files, {note}");
        }
        Event::File(f) if f.action != Action::Unchanged => {
            eprintln!(
                "  {:<12} {:>10}  {}/{}",
                f.verify.as_str(),
                human(f.size),
                f.repo,
                f.rel_path
            );
        }
        Event::File(_) => {}
        Event::Error { path, reason } => eprintln!("  FAILED {path}: {reason}"),
    };
    let providers = (!offline).then_some(&o.engine.providers);
    let outcomes = adopt::adopt(
        &o.engine.db,
        &o.engine.store,
        providers,
        repos,
        &opts,
        &mut on_event,
    )
    .await?;

    let files = || outcomes.iter().flat_map(|o| &o.files);
    let count = |a: Action| files().filter(|f| f.action == a).count();
    let state = |v: VerifyState| files().filter(|f| f.verify == v).count();
    let hashed: u64 = files()
        .filter(|f| f.action != Action::Unchanged)
        .map(|f| f.size)
        .sum();
    let errors: usize = outcomes.iter().map(|o| o.errors.len()).sum();

    println!();
    if dry_run {
        println!("Dry run: nothing was written.");
    }
    println!(
        "Hashed {} in {:.0?}. Cloned into store: {}. Already in store: {}. Unchanged since last run: {}.",
        human(hashed),
        started.elapsed(),
        count(Action::Cloned),
        count(Action::AlreadyInStore),
        count(Action::Unchanged),
    );
    println!(
        "Match the source: {}. Differ from it: {}. Not listed by it: {}. Not checked: {}.",
        state(VerifyState::Verified),
        state(VerifyState::Mismatch),
        state(VerifyState::NotUpstream),
        state(VerifyState::Unchecked),
    );
    for f in
        files().filter(|f| matches!(f.verify, VerifyState::Mismatch | VerifyState::NotUpstream))
    {
        println!("  {}: {}/{}", f.verify.as_str(), f.repo, f.rel_path);
    }
    if !dry_run {
        // The files the store holds that no app folder has, such as a
        // model's README, after the database was removed.
        let found =
            adopt::recognise_stored(&o.engine.db, &o.engine.store, &mut Default::default())?;
        if found.files > 0 {
            println!(
                "Recorded {} files that were already in the store ({}).",
                found.files,
                human(found.bytes)
            );
        }
        if found.damaged > 0 {
            println!(
                "{} files in the store do not match their names; run `dedupd verify`.",
                found.damaged
            );
        }
        backup_if_attached(o);
    }
    if errors > 0 {
        bail!("{errors} files could not be adopted; see the FAILED lines above");
    }
    Ok(())
}

fn cmd_backup(o: &Opened, dir: Option<PathBuf>) -> Result<()> {
    let archive_home = dir
        .map(Home::new)
        .or_else(|| o.config.archive_home())
        .context("no archive folder: pass one, or set `archive` in config.toml")?;
    let started = Instant::now();
    let report = archive::sync(
        &o.engine.db,
        &o.engine.store,
        &archive_home,
        &mut |sha, size| eprintln!("  copied {:>10}  {}", human(size), &sha[..16]),
    )?;
    println!(
        "Archive at {}: copied {} files ({}) in {:.0?}, {} were already there.",
        archive_home.root().display(),
        report.copied,
        human(report.copied_bytes),
        started.elapsed(),
        report.present
    );
    if report.only_in_archive > 0 {
        println!(
            "{} files are only on the archive disk; they are copied back when needed.",
            report.only_in_archive
        );
    }
    for (sha, reason) in &report.failed {
        println!("  FAILED {sha}: {reason}");
    }
    if !report.failed.is_empty() {
        bail!("{} files could not be archived", report.failed.len());
    }
    Ok(())
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = cli::read(std::env::args_os());
    let root = || {
        cli.home
            .clone()
            .or_else(Home::default_root)
            .context("HOME is not set; pass --home")
    };
    // What needs no store is done without one, so asking about a daemon
    // that was never installed, or for the reference, creates nothing.
    match &cli.command {
        Command::Link { action } => return shell_command::cmd_shell_command(action),
        Command::Skill { action } => return skill::cmd_skill(&cli::command(), action),
        Command::Daemon { action } if !action.needs_store() => {
            return launchd::cmd_daemon(&root()?, action);
        }
        _ => {}
    }
    let endpoint_given = cli.hf_endpoint.is_some();
    let o = open(cli.home, cli.hf_endpoint)?;
    // A scanning engine that this command started (a pull that scanned by
    // itself, with no daemon) stops with it.
    let engines = o.engine.engines.clone();
    let result = run(&o, cli.command, endpoint_given).await;
    let stopping = tokio::task::spawn_blocking(move || engines.stop_all());
    let _ = stopping.await;
    result
}

/// Run a command that works on the opened store.
async fn run(o: &Opened, command: Command, endpoint_given: bool) -> Result<()> {
    match command {
        Command::List {
            apps,
            archived,
            json,
        } => list::cmd_list(
            o,
            &list::Asked {
                apps,
                archived,
                json,
            },
        ),
        Command::Show { model, all, json } => show::cmd_show(o, &model, all, json),
        Command::Pull { model, jobs } => {
            let own = Own {
                endpoint: endpoint_given,
                jobs: jobs != pull::DEFAULT_JOBS,
            };
            cmd_pull(o, model, jobs, false, own).await
        }
        Command::Activate { model } => {
            let own = Own {
                endpoint: endpoint_given,
                jobs: false,
            };
            cmd_pull(o, model, 1, true, own).await
        }
        Command::Deactivate {
            model,
            apps,
            change,
        } => lifecycle::cmd_deactivate(o, &model, apps, change),
        Command::Archive { model, to, change } => {
            lifecycle::cmd_archive(o, &model, to.as_deref(), change)
        }
        Command::Restore {
            model,
            to,
            dry_run,
            json,
        } => lifecycle::cmd_restore(o, &model, to.as_deref(), dry_run, json),
        Command::Delete { model, change } => lifecycle::cmd_delete(o, &model, change),
        Command::Status { json } => status::cmd_status(o, json),
        Command::Adopt {
            apps,
            models_dir,
            offline,
            dry_run,
            rehash,
            jobs,
        } => cmd_adopt(o, apps, models_dir, offline, dry_run, rehash, jobs).await,
        Command::Dedupe { dry_run, json } => maintenance::cmd_dedupe(o, dry_run, json),
        Command::Cleanup { offload, change } => maintenance::cmd_cleanup(o, offload, change),
        Command::Backup { dir } => cmd_backup(o, dir),
        Command::Verify {
            archive,
            jobs,
            json,
        } => maintenance::cmd_verify(o, archive, jobs, json),
        Command::Forget { model, change } => maintenance::cmd_forget(o, &model, change),
        Command::Apps { model, json } => apps::cmd_apps(o, model, json),
        Command::Scanner { action } => scanner::cmd_scanner(o, action).await,
        Command::Serve { listen } => serve::cmd_serve(o, listen).await,
        Command::Daemon {
            action: launchd::Action::Install { env, label },
        } => launchd::cmd_install(o, env, &label),
        Command::Daemon {
            action: launchd::Action::Env,
        } => {
            serve::cmd_env(o);
            Ok(())
        }
        Command::Daemon { .. } | Command::Link { .. } | Command::Skill { .. } => {
            unreachable!("handled before the store was opened")
        }
    }
}

#[cfg(test)]
mod tests {
    /// The app asks the client where the daemon is when the owner has not
    /// said; that must be where the daemon listens unless told otherwise.
    #[test]
    fn the_client_and_the_daemon_agree_on_the_default_address() {
        assert_eq!(
            dedupd_client::default_address(),
            dedupd_core::config::DEFAULT_LISTEN
        );
    }
    #[test]
    fn one_folder_by_two_names_is_one_home() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join("home");
        std::fs::create_dir(&home).unwrap();
        std::os::unix::fs::symlink(&home, dir.path().join("link")).unwrap();
        assert!(super::same_folder(&dir.path().join("link"), &home));
        assert!(super::same_folder(&dir.path().join("home/"), &home));
        assert!(!super::same_folder(dir.path(), &home));
    }
}
