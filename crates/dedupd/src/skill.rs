//! `dedupd skill`: the command line described to a language model (or a
//! person), as a skill in the format Claude Code reads.
//!
//! Nothing here is written by hand about a command: the text is made by
//! walking the command tree that `clap` builds the program from, so a new
//! command, option, default, environment variable or value shows up the
//! moment it is added, and one that is removed goes. The tests walk the same
//! tree and fail when a command or option has no help text of its own, or is
//! missing from the output, so the page cannot fall behind the program.
//!
//! What is written by hand is short and about how to use the program
//! (the first section of the skill); everything else is derived.
use anyhow::{Context, Result, bail};
use clap::{Arg, Command};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The skill's name, which is also the folder it is installed into.
const SKILL: &str = "dedupd";

/// In every file `skill install` writes. It writes over a file only when it
/// holds this line, so a skill the owner wrote or changed by hand is never
/// replaced.
const MARKER: &str = "<!-- Made by `dedupd skill install`; it is written over by the next run, so keep changes elsewhere. -->";
/// How that line began up to 0.9.0.
const OLD_MARKER: &str = "<!-- Made by `dedupd docs --install`;";

#[derive(clap::Subcommand)]
pub enum Action {
    /// Print the skill, or the reference for one command
    Show {
        /// A command, for example `archive` or `daemon install`; none prints the skill
        #[arg(value_name = "COMMAND")]
        path: Vec<String>,
        /// Print the reference for every command
        #[arg(long, conflicts_with = "path")]
        all: bool,
    },
    /// Write the skill into a skills folder, where Claude Code finds it
    Install {
        /// The skills folder [default: ~/.claude/skills]
        #[arg(long, value_name = "DIR")]
        dir: Option<PathBuf>,
    },
}

/// Run `dedupd skill`. It needs no home and opens no store.
pub fn cmd_skill(root: &Command, action: &Action) -> Result<()> {
    let tree = built(root);
    match action {
        Action::Install { dir } => {
            let folder = match dir {
                Some(dir) => dir.clone(),
                None => dirs_home()?.join(".claude").join("skills"),
            };
            for path in install(&tree, &folder)? {
                println!("wrote {}", path.display());
            }
        }
        Action::Show { all: true, .. } => print!("{}", reference(&tree)),
        Action::Show { path, .. } if path.is_empty() => print!("{}", skill(&tree)),
        Action::Show { path, .. } => print!("{}", one(&tree, path)?),
    }
    Ok(())
}

fn dirs_home() -> Result<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .context("HOME is not set; pass --dir")
}

/// The command tree with what `clap` fills in when it runs: the program
/// name on every subcommand, the options that apply to all of them.
fn built(root: &Command) -> Command {
    let mut tree = root.clone();
    tree.build();
    tree
}

/// The commands under `parent`, in the order the program lists them,
/// without `help` and what is hidden.
fn children(parent: &Command) -> impl Iterator<Item = &Command> {
    parent
        .get_subcommands()
        .filter(|c| c.get_name() != "help" && !c.is_hide_set())
}

/// Every command of the tree with its path (`["shell-command", "install"]`),
/// parents before their children.
fn walk(tree: &Command) -> Vec<(Vec<String>, &Command)> {
    fn go<'a>(cmd: &'a Command, path: &mut Vec<String>, out: &mut Vec<(Vec<String>, &'a Command)>) {
        for child in children(cmd) {
            path.push(child.get_name().to_string());
            out.push((path.clone(), child));
            go(child, path, out);
            path.pop();
        }
    }
    let mut out = Vec::new();
    go(tree, &mut Vec::new(), &mut out);
    out
}

/// The options and arguments to show for `cmd`: not the ones that are
/// hidden, nor the ones every command shares (`globals` lists those once).
fn shown(cmd: &Command) -> impl Iterator<Item = &Arg> {
    cmd.get_arguments().filter(|a| {
        !a.is_hide_set() && !a.is_global_set() && !matches!(a.get_id().as_str(), "help" | "version")
    })
}

fn globals(tree: &Command) -> Vec<&Arg> {
    tree.get_arguments()
        .filter(|a| {
            !a.is_hide_set()
                && a.is_global_set()
                && !matches!(a.get_id().as_str(), "help" | "version")
        })
        .collect()
}

fn about(cmd: &Command) -> String {
    cmd.get_long_about()
        .or_else(|| cmd.get_about())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

/// How an argument is written on the command line: `--for <APPS>`, `-v`,
/// `<MODEL>`.
fn spelled(arg: &Arg) -> String {
    let value = arg
        .get_value_names()
        .and_then(|names| names.first())
        .map(|n| n.to_string())
        .unwrap_or_else(|| arg.get_id().as_str().to_uppercase());
    let takes = arg.get_action().takes_values();
    if arg.is_positional() {
        return format!("<{value}>");
    }
    let mut names = Vec::new();
    if let Some(short) = arg.get_short() {
        names.push(format!("-{short}"));
    }
    if let Some(long) = arg.get_long() {
        names.push(format!("--{long}"));
    }
    let names = names.join(", ");
    if takes {
        format!("{names} <{value}>")
    } else {
        names
    }
}

fn argument(arg: &Arg) -> String {
    let mut line = format!("- `{}`", spelled(arg));
    if arg.is_required_set() {
        line.push_str(" (required)");
    }
    if let Some(help) = arg.get_long_help().or_else(|| arg.get_help()) {
        let help = help.to_string();
        let help = help.trim();
        let _ = write!(line, ": {help}");
        if !help.ends_with(['.', '!', '?', ']']) {
            line.push('.');
        }
    }
    let defaults: Vec<_> = arg
        .get_default_values()
        .iter()
        .map(|d| d.to_string_lossy().into_owned())
        .filter(|d| !d.is_empty())
        .collect();
    if arg.get_action().takes_values() && !defaults.is_empty() {
        let _ = write!(line, " Default: `{}`.", defaults.join(","));
    }
    let values: Vec<_> = arg
        .get_possible_values()
        .iter()
        .filter(|v| !v.is_hide_set())
        .map(|v| format!("`{}`", v.get_name()))
        .collect();
    if !values.is_empty() {
        let _ = write!(line, " One of: {}.", values.join(", "));
    }
    if let Some(env) = arg.get_env() {
        let _ = write!(line, " Environment: `{}`.", env.to_string_lossy());
    }
    line
}

/// The reference for one command, as a section.
fn section(cmd: &Command, path: &[String]) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "## dedupd {}\n", path.join(" "));
    let text = about(cmd);
    if !text.trim().is_empty() {
        let _ = writeln!(out, "{}\n", text.trim());
    }
    let usage = cmd.clone().render_usage().to_string();
    let _ = writeln!(
        out,
        "Usage: `{}`\n",
        usage.trim().trim_start_matches("Usage:").trim()
    );
    let aliases: Vec<_> = cmd.get_all_aliases().collect();
    if !aliases.is_empty() {
        let _ = writeln!(
            out,
            "Also called: {}.\n",
            aliases
                .iter()
                .map(|a| format!("`{a}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    let (positional, options): (Vec<_>, Vec<_>) = shown(cmd).partition(|a| a.is_positional());
    if cmd.get_arguments().any(|a| a.get_id() == "yes") {
        let _ = writeln!(
            out,
            "This command lists what it would change and asks before it does it. `--dry-run` only shows the list; `--yes` does it without asking. Outside a terminal it changes nothing without `--yes`.\n"
        );
    }
    if !positional.is_empty() {
        let _ = writeln!(out, "Arguments:\n");
        for arg in positional {
            let _ = writeln!(out, "{}", argument(arg));
        }
        out.push('\n');
    }
    if !options.is_empty() {
        let _ = writeln!(out, "Options:\n");
        for arg in options {
            let _ = writeln!(out, "{}", argument(arg));
        }
        out.push('\n');
    }
    let subs: Vec<_> = children(cmd).collect();
    if !subs.is_empty() {
        let _ = writeln!(out, "Subcommands:\n");
        for sub in subs {
            let _ = writeln!(
                out,
                "- `dedupd {} {}`: {}",
                path.join(" "),
                sub.get_name(),
                sub.get_about().map(|a| a.to_string()).unwrap_or_default()
            );
        }
        out.push('\n');
    }
    out
}

/// The options every command takes, once.
fn shared(tree: &Command) -> String {
    let mut out = String::from("## Options every command takes\n\n");
    for arg in globals(tree) {
        let _ = writeln!(out, "{}", argument(arg));
    }
    out.push('\n');
    out
}

/// The reference for every command: `references/commands.md` of the skill.
pub fn reference(tree: &Command) -> String {
    let mut out = format!(
        "# dedupd {}: every command and option\n\n{MARKER}\n\nMade from the program's own command definitions by `dedupd skill show --all`, so it matches this version.\n\n",
        dedupd_api::VERSION
    );
    out.push_str(&shared(tree));
    for (path, cmd) in walk(tree) {
        out.push_str(&section(cmd, &path));
    }
    out
}

/// The reference for one command (`archive`, `shell-command install`).
fn one(tree: &Command, path: &[String]) -> Result<String> {
    let mut cmd = tree;
    // The commands' own names, not the aliases they were asked for by.
    let mut names = Vec::new();
    // A command asked for by its name in an earlier version.
    let path: Vec<String> = match path.split_first() {
        Some((first, rest)) => match crate::old_names::now(first) {
            Some(new) => new
                .iter()
                .map(ToString::to_string)
                .chain(rest.iter().cloned())
                .collect(),
            None => path.to_vec(),
        },
        None => Vec::new(),
    };
    for name in &path {
        let found =
            children(cmd).find(|c| c.get_name() == name || c.get_all_aliases().any(|a| a == name));
        cmd = found.with_context(|| {
            let known: Vec<_> = children(cmd).map(|c| c.get_name()).collect();
            format!(
                "no command `{name}`; the commands here are: {}",
                known.join(", ")
            )
        })?;
        names.push(cmd.get_name().to_string());
    }
    let mut out = shared(tree);
    out.push_str(&section(cmd, &names));
    Ok(out)
}

/// The skill itself: `SKILL.md`.
pub fn skill(tree: &Command) -> String {
    let has = |c: &Command, id: &str| c.get_arguments().any(|a| a.get_id() == id);
    let names = |wanted: &dyn Fn(&Command) -> bool| -> String {
        let found: Vec<String> = walk(tree)
            .into_iter()
            .filter(|(_, c)| wanted(c))
            .map(|(p, _)| format!("`{}`", p.join(" ")))
            .collect();
        if found.is_empty() {
            "none".to_string()
        } else {
            found.join(", ")
        }
    };
    let asks = names(&|c| has(c, "yes"));
    let at_once = names(&|c| has(c, "dry_run") && !has(c, "yes"));
    let mut index = String::new();
    for (path, cmd) in walk(tree) {
        let _ = writeln!(
            index,
            "- `dedupd {}`: {}",
            path.join(" "),
            cmd.get_about().map(|a| a.to_string()).unwrap_or_default()
        );
    }
    format!(
        r#"---
name: {SKILL}
description: Use the dedupd command line, which keeps one shared copy of each AI model from Hugging Face on this Mac for Ollama, Bionic and LM Studio, MLX tools and llama.cpp. Use it to download, activate, deactivate, archive, restore or delete a model, to see what is stored and how much disk it takes, to check the daemon, backups and the safety check, and to set up the virus scanner. Use it whenever the user mentions dedupd, models taking disk space, sharing models between apps, or putting a model into an app.
---
{marker}

# dedupd

dedupd is a daemon and a command for one Mac. It downloads each model once into a store and puts clones of the files where each app looks, so Ollama, Bionic and the Hugging Face cache share the same bytes. This is version {version}; this page is made from the program's own command definitions, so what it lists exists in this version.

## How to use it

- Find the command in the index below, then run `dedupd skill show <command>` (for example `dedupd skill show archive`) for its arguments, options, defaults and values. `dedupd skill show --all` prints every command.
- Words: **activate** puts a stored model into an app, **deactivate** takes it out of an app, **archive** moves a model off the internal disk to an archive disk, **restore** brings it back, **delete** removes it for good.
- `dedupd list` shows the models, `dedupd show <model>` one of them, `dedupd status` the daemon and the disks.
- These commands remove something, and need `--yes` when no person answers their question: {asks}. Run them with `--dry-run` first and show the list to the owner; use `--yes` only when the owner agrees. Nothing is removed automatically.
- These act at once unless `--dry-run` is given: {at_once}. Every other command that is not read-only (for example `pull`, `activate`, `backup`, `scanner update`) acts when it is run, so read its page with `dedupd skill show <command>` first.
- `--home <dir>` points a command at another home. For trying something, use a scratch folder; the default home belongs to the daemon the owner runs.
- A model that fails dedupd's safety check is not downloaded, and the command line has no way around it. Do not look for one: tell the owner what the check said. Only the app can override it, with the owner's own authentication.
- Where a command takes `--json`, use it when you will read the answer; the sentences are for people.

## Commands

{index}
Every option that all commands take: {globals}.

For the full text of a command, run `dedupd skill show <command>`. The same reference is in `references/commands.md` when this skill was installed with `dedupd skill install`.
"#,
        version = dedupd_api::VERSION,
        marker = MARKER,
        globals = globals(tree)
            .iter()
            .map(|a| format!("`{}`", spelled(a)))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

/// Write the skill into `folder/dedupd/`: `SKILL.md` and
/// `references/commands.md`. Each file is written whole or not at all.
/// Returns the paths written.
fn install(tree: &Command, folder: &Path) -> Result<Vec<PathBuf>> {
    let base = folder.join(SKILL);
    let files = [
        (base.join("SKILL.md"), skill(tree)),
        (base.join("references").join("commands.md"), reference(tree)),
    ];
    // Nothing is written unless every file is absent or ours.
    for (path, _) in &files {
        if let Ok(existing) = std::fs::read_to_string(path)
            && !existing.contains(MARKER)
            && !existing.contains(OLD_MARKER)
        {
            bail!(
                "{} is not a file that `dedupd skill install` made; it is left as it is. Move it, or name another folder with --dir.",
                path.display()
            );
        }
    }
    let mut written = Vec::new();
    for (path, text) in files {
        let parent = path.parent().context("a skill file has a folder")?;
        std::fs::create_dir_all(parent).with_context(|| format!("making {}", parent.display()))?;
        dedupd_core::paths::write_in_one_step(&path, text.as_bytes())
            .with_context(|| format!("writing {}", path.display()))?;
        written.push(path);
    }
    Ok(written)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tree() -> Command {
        built(&crate::cli::command())
    }

    #[test]
    fn every_command_and_option_has_help_of_its_own() {
        let tree = tree();
        let mut missing = Vec::new();
        for (path, cmd) in walk(&tree) {
            if cmd.get_about().is_none() && cmd.get_long_about().is_none() {
                missing.push(format!("command `{}`", path.join(" ")));
            }
            for arg in shown(cmd) {
                if arg.get_help().is_none() && arg.get_long_help().is_none() {
                    missing.push(format!("`{}` of `{}`", spelled(arg), path.join(" ")));
                }
            }
        }
        for arg in globals(&tree) {
            if arg.get_help().is_none() {
                missing.push(format!("global `{}`", spelled(arg)));
            }
        }
        assert!(
            missing.is_empty(),
            "no help text (add a doc comment): {missing:#?}"
        );
    }

    #[test]
    fn the_reference_holds_every_command_and_option() {
        let tree = tree();
        let text = reference(&tree);
        let commands = walk(&tree);
        assert!(
            commands.len() >= 20,
            "the walk found only {} commands",
            commands.len()
        );
        for (path, cmd) in &commands {
            assert!(
                text.contains(&format!("## dedupd {}\n", path.join(" "))),
                "{path:?}"
            );
            for arg in shown(cmd) {
                assert!(
                    text.contains(&format!("`{}`", spelled(arg))),
                    "{} of {path:?}",
                    spelled(arg)
                );
            }
        }
        for arg in globals(&tree) {
            assert!(
                text.contains(&format!("`{}`", spelled(arg))),
                "{}",
                spelled(arg)
            );
        }
        // What is nested is found too, and what is hidden is not shown.
        assert!(text.contains("## dedupd shell-command install"));
        assert!(!text.contains("## dedupd help"));
        assert!(!text.contains("--label"), "a hidden option is not listed");
        assert!(!text.contains("## dedupd forget"));
    }

    #[test]
    fn the_skill_has_what_claude_code_needs_and_names_every_command() {
        let tree = tree();
        let text = skill(&tree);
        assert!(text.starts_with("---\nname: dedupd\ndescription: "));
        assert!(text.contains(dedupd_api::VERSION));
        for (path, _) in walk(&tree) {
            assert!(
                text.contains(&format!("`dedupd {}`", path.join(" "))),
                "{path:?}"
            );
        }
        // The commands that ask are found from their options, not listed by hand.
        assert!(
            text.contains("answers their question: `deactivate`, `archive`, `delete`, `cleanup`."),
            "{text}"
        );
        assert!(
            text.contains("is given: `restore`, `adopt`, `dedupe`."),
            "{text}"
        );
        assert!(text.lines().count() < 500, "a skill's page stays short");
    }

    #[test]
    fn one_command_is_found_by_its_name_or_an_alias_and_an_unknown_one_says_what_exists() {
        let tree = tree();
        let activate = one(&tree, &["activate".into()]).unwrap();
        let place = one(&tree, &["place".into()]).unwrap();
        assert_eq!(
            activate, place,
            "an old name describes the command of today"
        );
        let delete = one(&tree, &["delete".into()]).unwrap();
        assert_eq!(delete, one(&tree, &["rm".into()]).unwrap());
        assert_eq!(
            one(&tree, &["agent".into()]).unwrap(),
            one(&tree, &["daemon".into(), "status".into()]).unwrap()
        );
        assert!(
            one(&tree, &["shell-command".into(), "status".into()])
                .unwrap()
                .contains("## dedupd shell-command status")
        );
        let err = one(&tree, &["nope".into()]).unwrap_err().to_string();
        assert!(
            err.contains("no command `nope`") && err.contains("pull"),
            "{err}"
        );
    }

    #[test]
    fn a_skill_the_owner_wrote_is_not_written_over() {
        let tree = tree();
        let tmp = tempfile::tempdir().unwrap();
        let mine = tmp.path().join("dedupd/SKILL.md");
        fs::create_dir_all(mine.parent().unwrap()).unwrap();
        fs::write(&mine, "my own skill").unwrap();
        let err = install(&tree, tmp.path()).unwrap_err().to_string();
        assert!(
            err.contains("not a file that `dedupd skill install` made"),
            "{err}"
        );
        assert_eq!(fs::read_to_string(&mine).unwrap(), "my own skill");
        assert!(
            !tmp.path().join("dedupd/references").exists(),
            "nothing else was written"
        );
    }

    #[test]
    fn installing_writes_the_skill_and_its_reference_and_changes_nothing_else() {
        let tree = tree();
        let tmp = tempfile::tempdir().unwrap();
        let written = install(&tree, tmp.path()).unwrap();
        assert_eq!(written.len(), 2);
        let skill_md = std::fs::read_to_string(tmp.path().join("dedupd/SKILL.md")).unwrap();
        let commands =
            std::fs::read_to_string(tmp.path().join("dedupd/references/commands.md")).unwrap();
        assert_eq!(skill_md, skill(&tree));
        assert_eq!(commands, reference(&tree));
        // One that an earlier version installed is replaced.
        fs::write(
            tmp.path().join("dedupd/SKILL.md"),
            format!("old\n{OLD_MARKER} it is written over by the next run -->\n"),
        )
        .unwrap();
        // Again: the same files, written over.
        install(&tree, tmp.path()).unwrap();
        assert_eq!(
            fs::read_to_string(tmp.path().join("dedupd/SKILL.md")).unwrap(),
            skill(&tree)
        );
        let names: Vec<_> = std::fs::read_dir(tmp.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, ["dedupd"]);
    }
}
