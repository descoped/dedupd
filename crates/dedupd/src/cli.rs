//! What can be typed: every command and option, and the program's help.
//!
//! A verb at the top acts on models. The daemon and the tools beside it are
//! nouns with verbs of their own (`dedupd daemon start`). The names of
//! earlier versions are in `old_names`, not here.

use crate::agree::Change;
use crate::providers::app_words;
use crate::{launchd, scanner, shell_command, skill};
use clap::{CommandFactory, FromArgMatches, Parser, Subcommand};
use dedupd_api::app::App;
use dedupd_core::pull;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::path::PathBuf;

/// The heading of the options every command takes.
const EVERYWHERE: &str = "Options of every command";

#[derive(Parser)]
#[command(
    name = "dedupd",
    version = dedupd_api::VERSION,
    about = "One shared local store for AI models"
)]
pub struct Cli {
    /// Where dedupd keeps its store and database [default: ~/.dedupd]
    #[arg(long, global = true, help_heading = EVERYWHERE, env = "DEDUPD_HOME", value_name = "DIR")]
    pub home: Option<PathBuf>,

    /// Hugging Face endpoint [default: https://huggingface.co]
    #[arg(long, global = true, help_heading = EVERYWHERE, env = "DEDUPD_HF_ENDPOINT", value_name = "URL")]
    pub hf_endpoint: Option<String>,

    #[command(subcommand)]
    pub command: Command,
}

/// The model a command downloads or activates, and where it goes.
#[derive(clap::Args)]
pub struct ModelArgs {
    /// The model: org/repo, org/repo:Q4_K_M or org/repo@revision
    pub model: String,
    #[arg(long = "for", value_delimiter = ',', value_name = "APPS", value_parser = crate::providers::app, help = format!("Apps to activate the model in: {} (also: mlx, llama.cpp)", app_words()))]
    pub apps: Vec<App>,
    /// Only files matching these patterns, for example '*Q8_0*.gguf'
    #[arg(long, value_delimiter = ',', value_name = "PATTERNS")]
    pub include: Vec<String>,
}

#[derive(Subcommand)]
pub enum Command {
    /// List the models in the library
    #[command(visible_alias = "ls")]
    List {
        #[arg(long = "app", value_delimiter = ',', value_name = "APPS", value_parser = crate::providers::app, help = format!("Only models in these apps: {}", app_words()))]
        apps: Vec<App>,
        /// Only archived models
        #[arg(long, conflicts_with = "apps")]
        archived: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Show one model: its versions, its apps, its memory fit and its checks
    Show {
        /// The model: org/repo or org/repo:Q4_K_M
        model: String,
        /// Also show the quantizations that are not stored
        #[arg(long)]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Download a model into the store and activate it in apps
    Pull {
        #[command(flatten)]
        model: ModelArgs,
        /// Downloads to run at once
        #[arg(long, default_value_t = pull::DEFAULT_JOBS)]
        jobs: usize,
    },
    /// Activate a stored model in apps, without downloading it
    Activate {
        #[command(flatten)]
        model: ModelArgs,
    },
    /// Remove a model from apps; the stored copy stays
    Deactivate {
        /// The model, as org/repo
        model: String,
        #[arg(long = "from", value_delimiter = ',', value_name = "APPS", value_parser = crate::providers::app, help = format!("Apps to remove it from: {} [default: every app that has it]", app_words()))]
        apps: Vec<App>,
        #[command(flatten)]
        change: Change,
    },
    /// Move a model to an archive: out of every app and off the internal disk
    Archive {
        /// The model, as org/repo
        model: String,
        /// The archive to move it to, by its name [default: the backup archive, or the only one]
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
        #[command(flatten)]
        change: Change,
    },
    /// Copy an archived model back into the store
    Restore {
        /// The model, as org/repo
        model: String,
        /// The store to copy it into, by its name [default: the store in dedupd's home]
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
        /// Show what would be copied, and change nothing
        #[arg(short = 'n', long)]
        dry_run: bool,
        /// Print the list as JSON
        #[arg(long, requires = "dry_run")]
        json: bool,
    },
    /// Delete a model from every app, store and archive
    #[command(visible_alias = "rm")]
    Delete {
        /// The model, as org/repo
        model: String,
        #[command(flatten)]
        change: Change,
    },

    /// Show the daemon, the stores, the archives and the disk space shared
    Status {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Add the models your apps already hold to the store
    Adopt {
        #[arg(long = "from", value_delimiter = ',', value_name = "APPS", value_parser = crate::providers::app, help = format!("Apps to read: {} [default: all]", app_words()))]
        apps: Vec<App>,
        /// Read this folder as a Bionic models folder instead of the apps' own folders
        #[arg(long, value_name = "DIR")]
        models_dir: Option<PathBuf>,
        /// Do not ask the model's source what each repository contains
        #[arg(long)]
        offline: bool,
        /// Hash and verify, but write nothing
        #[arg(short = 'n', long)]
        dry_run: bool,
        /// Hash every file again, including ones already recorded
        #[arg(long)]
        rehash: bool,
        /// Files to hash at once
        #[arg(long, default_value_t = 4)]
        jobs: usize,
    },
    /// Replace duplicate files in the apps with clones of the stored file
    Dedupe {
        /// Show what would be replaced, and change nothing
        #[arg(short = 'n', long)]
        dry_run: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Remove stored files that no model uses
    Cleanup {
        /// Also remove local copies of files that are in the backup archive and in no app
        #[arg(long)]
        offload: bool,
        #[command(flatten)]
        change: Change,
    },
    /// Copy the store and the database to the backup archive
    Backup {
        /// The archive folder [default: `archive` in config.toml]
        dir: Option<PathBuf>,
    },
    /// Check every stored file against its checksum
    Verify {
        /// Check the copies in the backup archive instead of the local ones
        #[arg(long)]
        archive: bool,
        /// Files to hash at once
        #[arg(long, default_value_t = 4)]
        jobs: usize,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Drop a model's records and keep its files: a part of what `delete` does
    #[command(hide = true)]
    Forget {
        /// The model, as org/repo
        model: String,
        #[command(flatten)]
        change: Change,
    },

    /// Show the formats each app takes, and the versions found on this Mac
    Apps {
        /// The earlier way to ask for one model; `show` does it now
        #[arg(hide = true)]
        model: Option<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Manage the virus scanner: your own ClamAV, with settings of dedupd's own
    Scanner {
        #[command(subcommand)]
        action: scanner::Action,
    },
    /// Print or install this command line's reference as a skill for AI assistants
    Skill {
        #[command(subcommand)]
        action: skill::Action,
    },
    /// Add `dedupd` to your search path, as a link to the program inside the app
    // Named for what it makes, a link: a variant called `ShellCommand` would end with the enum's name.
    #[command(name = "shell-command")]
    Link {
        #[command(subcommand)]
        action: shell_command::Action,
    },

    /// Manage the background daemon: install, start, stop, status
    Daemon {
        #[command(subcommand)]
        action: launchd::Action,
    },
    /// Run the daemon in this terminal
    Serve {
        /// Address to listen on [default: `listen` in config.toml, else 127.0.0.1:8642]
        #[arg(long, value_name = "ADDR")]
        listen: Option<String>,
    },
}

/// The commands as the help lists them. `every_command_is_in_one_group`
/// fails when a command is missing here.
const GROUPS: [(&str, &[&str]); 4] = [
    (
        "Models",
        &[
            "list",
            "show",
            "pull",
            "activate",
            "deactivate",
            "archive",
            "restore",
            "delete",
        ],
    ),
    (
        "Storage",
        &["status", "adopt", "dedupe", "cleanup", "backup", "verify"],
    ),
    ("Tools", &["apps", "scanner", "skill", "shell-command"]),
    ("Daemon", &["daemon", "serve"]),
];

/// The command tree, with a help page that groups the commands.
pub fn command() -> clap::Command {
    let tree = Cli::command();
    let mut page = String::from("{about-with-newline}\n{usage-heading} {usage}\n");
    for (title, names) in GROUPS {
        let _ = writeln!(page, "\n{title}:");
        for name in names {
            let Some(c) = tree.find_subcommand(name) else {
                continue;
            };
            let also: Vec<&str> = c.get_visible_aliases().collect();
            let shown = match also.is_empty() {
                true => (*name).to_string(),
                false => format!("{name}, {}", also.join(", ")),
            };
            let about = c.get_about().map(ToString::to_string).unwrap_or_default();
            let _ = writeln!(page, "  {shown:<14} {about}");
        }
    }
    page.push_str(
        "\nOptions:\n{options}\n\nRun `dedupd <command> --help` for a command's options.\n",
    );
    tree.help_template(page)
}

/// Read the arguments, those of earlier versions included. Ends the program
/// with the reason, or with the help, when they are no command.
pub fn read(arguments: impl IntoIterator<Item = OsString>) -> Cli {
    let given = crate::old_names::translate(arguments.into_iter().collect());
    for notice in &given.notices {
        eprintln!("{notice}");
    }
    let found = command().get_matches_from(given.arguments);
    Cli::from_arg_matches(&found).unwrap_or_else(|e| e.exit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_command_is_in_one_group() {
        let tree = Cli::command();
        let listed: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, names)| *names)
            .copied()
            .collect();
        let shown: Vec<&str> = tree
            .get_subcommands()
            .filter(|c| !c.is_hide_set())
            .map(clap::Command::get_name)
            .collect();
        assert_eq!(listed, shown, "the groups, in the order of the enum");
    }

    #[test]
    fn the_help_fits_a_terminal_and_names_no_old_command() {
        let help = command().render_help().to_string();
        assert!(help.contains("Models:\n  list, ls"), "{help}");
        for line in help.lines() {
            assert!(line.chars().count() <= 110, "too long: {line}");
        }
        for old in ["\n  gc", "\n  forget", "\n  install", "\n  models"] {
            assert!(!help.contains(old), "{old}: {help}");
        }
    }

    #[test]
    fn the_definitions_hold_together() {
        command().debug_assert();
    }
}
