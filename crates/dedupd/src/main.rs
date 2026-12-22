use anyhow::{Context, Result, bail};
use clap::{CommandFactory, Parser, Subcommand};
use dedupd_api::app::App;
use dedupd_api::jobs::JobKind;
use dedupd_api::library::VerifyState;
use dedupd_core::adopt::{self, Action, Event, Upstream};
use dedupd_core::config::Config;
use dedupd_core::db::Db;
use dedupd_core::engine::Engine;
use dedupd_core::fetch::{Fetcher, Progress};
use dedupd_core::hub::HubClient;
use dedupd_core::place::AppDirs;
use dedupd_core::pull::{self, PullRequest};
use dedupd_core::store::Store;
use dedupd_core::token::Token;
use dedupd_core::{Home, archive, status};
use dedupd_provider::governor::Governor;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

mod apps;
mod docs;
mod launchd;
mod lifecycle;
mod maintenance;
mod models;
mod providers;
mod scanner;
mod serve;
mod shell_command;

#[derive(Parser)]
#[command(
    name = "dedupd",
    version = dedupd_api::VERSION,
    about = "One shared local store for AI models"
)]
struct Cli {
    /// Where dedupd keeps its store and database [default: ~/.dedupd]
    #[arg(long, global = true, env = "DEDUPD_HOME", value_name = "DIR")]
    home: Option<PathBuf>,

    /// Hugging Face endpoint [default: https://huggingface.co]
    #[arg(long, global = true, env = "DEDUPD_HF_ENDPOINT", value_name = "URL")]
    endpoint: Option<String>,

    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Args)]
struct ModelArgs {
    /// The model: org/repo, org/repo:Q4_K_M or org/repo@revision
    model: String,
    /// Apps to activate the model in: bionic, ollama, hf (also: mlx, llama.cpp)
    #[arg(long = "for", value_delimiter = ',', value_name = "APPS")]
    apps: Vec<App>,
    /// Only files matching these patterns, for example '*Q8_0*.gguf'
    #[arg(long, value_delimiter = ',', value_name = "PATTERNS")]
    include: Vec<String>,
}

#[derive(Subcommand)]
enum Command {
    /// Fetch a model into the store once and activate it in apps, as clones
    Pull {
        #[command(flatten)]
        model: ModelArgs,
        /// Downloads to run at once
        #[arg(long, default_value_t = pull::DEFAULT_JOBS)]
        jobs: usize,
    },
    /// Activate a stored model in apps, as clones, without contacting Hugging Face
    #[command(alias = "place")]
    Activate {
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Take a model out of apps; the stored copy stays. Lists what it would remove
    Deactivate {
        /// The repository, as org/repo
        repo: String,
        /// Apps to take it out of: bionic, ollama, hf [default: every app that has it]
        #[arg(long = "from", value_delimiter = ',', value_name = "APPS")]
        apps: Vec<App>,
        /// Remove what is listed. Without this, nothing is removed
        #[arg(long)]
        apply: bool,
    },
    /// The virus scanner dedupd uses: your own ClamAV with settings of dedupd's own (dedupd installs no scanner)
    Scanner {
        #[command(subcommand)]
        action: scanner::Action,
    },
    /// Move a model to the archive disk only: out of every app and off the internal disk
    Archive {
        /// The repository, as org/repo
        repo: String,
        /// The archive to move it to, by its name [default: the backup archive, or the only one]
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
        /// Do it. Without this, it only lists what would happen
        #[arg(long)]
        apply: bool,
    },
    /// Delete a model for good: from every app, store and archive; lists what would go
    Delete {
        /// The repository, as org/repo
        repo: String,
        /// Delete it. Without this, it only lists what would be removed
        #[arg(long)]
        apply: bool,
    },
    /// Copy an archived model back from the archive disk
    Restore {
        /// The repository, as org/repo
        repo: String,
        /// The store to copy it into, by its name [default: the store in dedupd's home]
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
    },
    /// Bring models the apps already hold into the store, without changing the apps' files
    Adopt {
        /// Apps to read: bionic, ollama, hf [default: all]
        #[arg(long = "app", value_delimiter = ',', value_name = "APPS")]
        apps: Vec<App>,
        /// Read this folder as a Bionic models folder instead of the apps' own folders
        #[arg(long, value_name = "DIR")]
        models_dir: Option<PathBuf>,
        /// Do not ask Hugging Face what each repository contains
        #[arg(long)]
        offline: bool,
        /// Hash and verify, but write nothing
        #[arg(long)]
        dry_run: bool,
        /// Hash every file again, including ones already recorded
        #[arg(long)]
        rehash: bool,
        /// Files to hash at once
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Show what the store holds and which app files it covers
    Status {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// List the models in the library, each with its editions and the apps that have them
    Models {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Show how each app can be given a model, or how one stored model can be given to each app
    Apps {
        /// A repository in the store, as org/repo
        repo: Option<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Copy the store and database to the archive disk (the backup)
    Backup {
        /// The archive folder [default: `archive` in config.toml]
        dir: Option<PathBuf>,
    },
    /// Run the daemon: the Hugging Face and Ollama front ends and the background work
    Serve {
        /// Address to listen on [default: `listen` in config.toml, else 127.0.0.1:8642]
        #[arg(long, value_name = "ADDR")]
        listen: Option<String>,
    },
    /// Swap app files that duplicate stored content for clones, freeing their space
    Reclaim {
        /// Show what would be swapped, without changing anything
        #[arg(long)]
        dry_run: bool,
    },
    /// Hash every stored file and compare it with its name
    Verify {
        /// Check the copies on the archive disk instead of the local ones
        #[arg(long)]
        archive: bool,
        /// Files to hash at once
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Show stored files nothing refers to; remove them with --apply
    Gc {
        /// Also remove local copies of files that are on the archive disk and in no app
        #[arg(long)]
        offload: bool,
        /// Remove what is listed. Without this, nothing is removed
        #[arg(long)]
        apply: bool,
    },
    /// Drop a model's records from the library, so gc can remove its files; drops them with --apply
    Forget {
        /// The repository, as org/repo
        repo: String,
        /// Drop it. Without this, it only says what would be dropped
        #[arg(long)]
        apply: bool,
    },
    /// Start the daemon at login, as a launchd agent
    Install {
        /// Also point apps started from the Dock or Finder at the daemon (HF_ENDPOINT)
        #[arg(long)]
        env: bool,
        #[arg(long, hide = true, default_value = launchd::LABEL)]
        label: String,
    },
    /// Stop the daemon and remove the launchd agent
    Uninstall {
        #[arg(long, hide = true, default_value = launchd::LABEL)]
        label: String,
    },
    /// Start the installed daemon again after `stop`
    Start {
        #[arg(long, hide = true, default_value = launchd::LABEL)]
        label: String,
    },
    /// Stop the daemon until the next login or `start`; the agent stays installed
    Stop {
        #[arg(long, hide = true, default_value = launchd::LABEL)]
        label: String,
    },
    /// Show whether the launchd agent is installed and running
    Agent {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
        #[arg(long, hide = true, default_value = launchd::LABEL)]
        label: String,
    },
    /// Print the settings that point Hugging Face tools and Ollama at the daemon
    Env,
    /// Describe every command and option as a skill for a language model (or print one command's reference)
    Docs(docs::Request),
    /// Put `dedupd` on your search path as a link to the program inside the app
    // Named for what it makes, a link: a variant called `ShellCommand` would end with the enum's name.
    #[command(name = "shell-command")]
    Link {
        #[command(subcommand)]
        action: shell_command::Action,
    },
}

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
    let endpoint = endpoint.unwrap_or_else(|| config.hf_endpoint().to_string());
    let token = Token::from_environment();
    let governor = Governor::new(config.max_connections(), config.speed_limit());
    let engines = Arc::new(dedupd_core::scan::engine::Engines::new(
        home.root().join("scanners"),
        config.clamav_dirs(),
    ));
    let engine = Engine {
        store: {
            let store = Store::open(&home)?;
            store.set_archives(config.archive_list());
            store.set_stores(config.store_list());
            store
        },
        db: Mutex::new(Db::open(&home.db_path())?),
        hub: HubClient::new(endpoint.clone(), None)?
            .with_token(token.clone())
            .with_governor(governor.clone()),
        others: providers::others(&config)?,
        fetcher: Fetcher::new(endpoint, None)?
            .with_token(token)
            .with_governor(governor.clone()),
        dirs: AppDirs::resolve(&config)?,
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
pub(crate) fn daemon_at(o: &Opened) -> dedupd_client::Daemon {
    dedupd_client::Daemon {
        address: o.config.listen().to_string(),
        home: o.home.root().to_string_lossy().into_owned(),
    }
}

/// The daemon that runs on this home, when one answers there and takes
/// this caller. Such a daemon does the downloading and the removing: it
/// keeps its queue and a move apart, and tells whoever follows it.
pub(crate) fn daemon_here(o: &Opened) -> Option<dedupd_client::Daemon> {
    let daemon = daemon_at(o);
    dedupd_client::status(daemon.clone())
        .is_ok_and(|s| same_folder(Path::new(&s.home), o.home.root()))
        .then_some(daemon)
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
    let daemon = daemon_at(o);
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
            " (from the kept copy; Hugging Face was not used)"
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
            placed.app, placed.cloned, placed.present
        );
    }
    for skipped in &out.skipped {
        println!("  {:<7} not activated: {}", skipped.app, skipped.reason);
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
        App::ALL.to_vec()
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
                Upstream::Commit(c) => format!("upstream is at {}", short(c)),
                Upstream::NotAvailable(_) => "not available on Hugging Face".to_string(),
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
    let hub = (!offline).then_some(&o.engine.hub);
    let outcomes = adopt::adopt(
        &o.engine.db,
        &o.engine.store,
        hub,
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
        "Verified against Hugging Face: {}. Different from upstream: {}. Not listed upstream: {}. Not checked: {}.",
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

fn cmd_status(o: &Opened, json: bool) -> Result<()> {
    let s = status::status(&o.engine.db(), &o.engine.store)?;
    if json {
        println!("{}", serde_json::to_string_pretty(&s)?);
        return Ok(());
    }
    println!("Store: {}", o.home.store_dir().display());
    println!("  {} files, {}", s.store_files, human(s.store_bytes));
    println!(
        "  {} of app files share these blocks instead of being copies",
        human(s.shared_bytes)
    );
    for st in o.engine.store.stores().into_iter().filter(|s| !s.primary) {
        let apps: Vec<&str> = App::ALL
            .into_iter()
            .filter(|app| {
                o.engine
                    .store
                    .for_folder(o.engine.dirs.models(*app))
                    .is_ok_and(|v| v.root().home.root() == st.home.root())
            })
            .map(App::as_str)
            .collect();
        println!(
            "Store {}: {}{}{}",
            st.name,
            st.home.store_dir().display(),
            if st.home.store_dir().is_dir() {
                ""
            } else {
                " (disk not attached)"
            },
            if apps.is_empty() {
                String::new()
            } else {
                format!(", serves {}", apps.join(", "))
            }
        );
    }
    for a in o.engine.store.archives() {
        println!(
            "Archive {}{}: {}{}",
            a.name,
            if a.backup { " (backup)" } else { "" },
            a.home.root().display(),
            if a.home.attached() {
                ""
            } else {
                " (disk not attached)"
            }
        );
    }
    println!();
    println!("App files covered by the store:");
    for a in &s.apps {
        println!("  {:<10} {} files, {}", a.app, a.files, human(a.bytes));
    }
    println!();
    println!("Repositories:");
    for r in &s.repos {
        let commit = r.commit.as_deref().map(short).unwrap_or("unknown");
        let mut notes = vec![format!("{} verified", r.verified)];
        if r.archived {
            notes.insert(0, "archived".to_string());
        }
        for (n, label) in [
            (r.mismatch, "different from upstream"),
            (r.not_upstream, "not listed upstream"),
            (r.unchecked, "not checked"),
        ] {
            if n > 0 {
                notes.push(format!("{n} {label}"));
            }
        }
        println!(
            "  {:<58} {:>10}  {} stored, {} in apps  main@{commit}  {}",
            r.name,
            human(r.stored_bytes),
            r.stored_files,
            r.files,
            notes.join(", ")
        );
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
    let cli = Cli::parse();
    // A link in a folder of the owner's: no home, no store.
    if let Command::Link { action } = &cli.command {
        return shell_command::cmd_shell_command(action);
    }
    // The command's own description: no home, no store.
    if let Command::Docs(request) = &cli.command {
        return docs::cmd_docs(&Cli::command(), request);
    }
    // The agent is looked at and stopped without opening the store, so
    // asking about a daemon that was never installed creates nothing.
    if let Command::Uninstall { label }
    | Command::Start { label }
    | Command::Stop { label }
    | Command::Agent { label, .. } = &cli.command
    {
        let root = cli
            .home
            .or_else(Home::default_root)
            .context("HOME is not set; pass --home")?;
        return match &cli.command {
            Command::Uninstall { .. } => launchd::cmd_uninstall(&root, label),
            Command::Start { .. } => launchd::cmd_start(label),
            Command::Stop { .. } => launchd::cmd_stop(&root, label),
            Command::Agent { json, .. } => launchd::cmd_agent(&root, label, *json),
            _ => unreachable!("matched above"),
        };
    }
    let endpoint_given = cli.endpoint.is_some();
    let o = open(cli.home, cli.endpoint)?;
    // A scanning engine that this command started (a pull that scanned by
    // itself, with no daemon) stops with it.
    let engines = o.engine.engines.clone();

    let result: Result<()> = match cli.command {
        Command::Pull { model, jobs } => {
            let own = Own {
                endpoint: endpoint_given,
                jobs: jobs != pull::DEFAULT_JOBS,
            };
            cmd_pull(&o, model, jobs, false, own).await
        }
        Command::Activate { model } => {
            let own = Own {
                endpoint: endpoint_given,
                jobs: false,
            };
            cmd_pull(&o, model, 1, true, own).await
        }
        Command::Deactivate { repo, apps, apply } => {
            lifecycle::cmd_deactivate(&o, &repo, apps, apply)
        }
        Command::Archive { repo, to, apply } => {
            lifecycle::cmd_archive(&o, &repo, to.as_deref(), apply)
        }
        Command::Scanner { action } => scanner::cmd_scanner(&o, action).await,
        Command::Delete { repo, apply } => lifecycle::cmd_delete(&o, &repo, apply),
        Command::Restore { repo, to } => lifecycle::cmd_restore(&o, &repo, to.as_deref()),
        Command::Adopt {
            apps,
            models_dir,
            offline,
            dry_run,
            rehash,
            jobs,
        } => cmd_adopt(&o, apps, models_dir, offline, dry_run, rehash, jobs).await,
        Command::Status { json } => cmd_status(&o, json),
        Command::Models { json } => models::cmd_models(&o, json),
        Command::Apps { repo, json } => apps::cmd_apps(&o, repo, json),
        Command::Backup { dir } => cmd_backup(&o, dir),
        Command::Serve { listen } => serve::cmd_serve(&o, listen).await,
        Command::Reclaim { dry_run } => maintenance::cmd_reclaim(&o, dry_run),
        Command::Verify { archive, jobs } => maintenance::cmd_verify(&o, archive, jobs),
        Command::Gc { offload, apply } => maintenance::cmd_gc(&o, offload, apply),
        Command::Forget { repo, apply } => maintenance::cmd_forget(&o, &repo, apply),
        Command::Install { env, label } => launchd::cmd_install(&o, env, &label),
        Command::Uninstall { .. }
        | Command::Start { .. }
        | Command::Stop { .. }
        | Command::Agent { .. } => unreachable!("handled before the store was opened"),
        Command::Env => serve::cmd_env(&o),
        Command::Link { .. } | Command::Docs(_) => {
            unreachable!("handled before the store was opened")
        }
    };
    let stopping = tokio::task::spawn_blocking(move || engines.stop_all());
    let _ = stopping.await;
    result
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
