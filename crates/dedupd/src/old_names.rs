//! The command names and options of versions up to 0.9.0. Scripts and
//! installed skills use them, so they keep working until 1.0: the arguments
//! are written anew with today's names before they are read, and a line on
//! standard error says what the new name is.

use std::ffi::{OsStr, OsString};

/// The arguments with today's names, and what to tell the owner.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Translated {
    pub arguments: Vec<OsString>,
    pub notices: Vec<String>,
}

/// What an old command is called now; `None` for a name that is no old one.
pub fn now(old: &str) -> Option<&'static [&'static str]> {
    Some(match old {
        "models" => &["list"],
        "place" => &["activate"],
        "reclaim" => &["dedupe"],
        "gc" => &["cleanup"],
        "install" => &["daemon", "install"],
        "uninstall" => &["daemon", "uninstall"],
        "start" => &["daemon", "start"],
        "stop" => &["daemon", "stop"],
        "agent" => &["daemon", "status"],
        "env" => &["daemon", "env"],
        "docs" => &["skill", "show"],
        _ => return None,
    })
}

/// The commands that took `--apply`.
const APPLIED: [&str; 5] = ["deactivate", "archive", "delete", "gc", "forget"];
/// Of those, the ones whose name is an old one: without `--apply` they only
/// listed, and as an old name they still do.
const LISTED: [&str; 2] = ["gc", "forget"];

/// Whether `arg` is the option `name`, alone or as `name=value`.
fn is_option(arg: &OsStr, name: &str) -> bool {
    arg.to_str()
        .and_then(|a| a.strip_prefix(name))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('='))
}

fn is_an_option(arg: &OsStr) -> bool {
    arg.to_string_lossy().starts_with('-')
}

/// `arg` with the option `old` called `new`.
fn renamed(arg: &OsStr, old: &str, new: &str) -> Option<OsString> {
    if !is_option(arg, old) {
        return None;
    }
    let rest = arg.to_str()?.strip_prefix(old)?;
    Some(format!("{new}{rest}").into())
}

/// Where the command stands: after the program's name and the options every
/// command takes.
fn command_at(arguments: &[OsString]) -> Option<usize> {
    let mut at = 1;
    while let Some(arg) = arguments.get(at) {
        let text = arg.to_string_lossy();
        if !is_an_option(arg) {
            return Some(at);
        }
        let takes_the_next = matches!(&*text, "--home" | "--endpoint" | "--hf-endpoint");
        at += if takes_the_next { 2 } else { 1 };
    }
    None
}

/// Write the arguments with today's names. Arguments that hold no old name
/// come back as they are.
pub fn translate(mut arguments: Vec<OsString>) -> Translated {
    let mut notices = Vec::new();
    let mut told = |old: &str, new: &str| {
        notices.push(format!(
            "dedupd: `{old}` is now `{new}`; the old name works until 1.0."
        ));
    };
    if let Some(at) = arguments.iter().position(|a| is_option(a, "--endpoint"))
        && let Some(new) = renamed(&arguments[at], "--endpoint", "--hf-endpoint")
    {
        arguments[at] = new;
        told("--endpoint", "--hf-endpoint");
    }
    let Some(at) = command_at(&arguments) else {
        return Translated { arguments, notices };
    };
    let command = arguments[at].to_string_lossy().into_owned();
    let mut rest = arguments.split_off(at + 1);

    // `dedupd help gc`.
    if command == "help" {
        if let Some(new) = rest.first().and_then(|a| now(a.to_str()?)) {
            told(&rest[0].to_string_lossy(), &new.join(" "));
            rest.splice(..1, new.iter().map(OsString::from));
        }
        arguments.extend(rest);
        return Translated { arguments, notices };
    }

    if APPLIED.contains(&command.as_str()) {
        let has =
            |names: &[&str], rest: &[OsString]| rest.iter().any(|a| names.iter().any(|n| a == *n));
        if let Some(apply) = rest.iter().position(|a| a == "--apply") {
            rest[apply] = "--yes".into();
            told("--apply", "--yes");
        } else if LISTED.contains(&command.as_str())
            && !has(&["-n", "--dry-run", "-y", "--yes", "-h", "--help"], &rest)
        {
            rest.push("--dry-run".into());
        }
    }
    if command == "adopt" {
        for arg in &mut rest {
            if let Some(new) = renamed(arg, "--app", "--from") {
                *arg = new;
                told("adopt --app", "adopt --from");
            }
        }
    }
    if command == "shell-command" && rest.first().is_some_and(|a| a == "remove") {
        rest[0] = "uninstall".into();
        told("shell-command remove", "shell-command uninstall");
    }

    match now(&command) {
        // `docs --install` was an option; it is a command now.
        Some(_) if command == "docs" && rest.iter().any(|a| a == "--install") => {
            rest.retain(|a| a != "--install");
            arguments.truncate(at);
            arguments.extend(["skill".into(), "install".into()]);
            told("docs --install", "skill install");
        }
        Some(new) => {
            // Other tools install and remove models with these words.
            if let (Some(verb), Some(model)) = (
                match command.as_str() {
                    "install" => Some("pull"),
                    "uninstall" => Some("delete"),
                    _ => None,
                },
                rest.first().filter(|a| !is_an_option(a)),
            ) {
                notices.push(format!(
                    "dedupd: `{command}` is about the daemon. For a model: `dedupd {verb} {}`.",
                    model.to_string_lossy()
                ));
                arguments.extend(rest);
                return Translated { arguments, notices };
            }
            arguments.truncate(at);
            arguments.extend(new.iter().map(OsString::from));
            told(&command, &new.join(" "));
        }
        None => {}
    }
    arguments.extend(rest);
    Translated { arguments, notices }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::error::ErrorKind;

    fn translated(line: &str) -> (String, usize) {
        let given = std::iter::once("dedupd").chain(line.split(' '));
        let out = translate(given.map(OsString::from).collect());
        let words: Vec<_> = out.arguments[1..]
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        (words.join(" "), out.notices.len())
    }

    #[test]
    fn an_old_command_line_is_written_with_todays_names() {
        for (old, new) in [
            ("models --json", "list --json"),
            ("place o/r --for hf", "activate o/r --for hf"),
            ("reclaim --dry-run", "dedupe --dry-run"),
            ("gc", "cleanup --dry-run"),
            ("gc --offload", "cleanup --offload --dry-run"),
            ("gc --help", "cleanup --help"),
            ("--home /x install --env", "--home /x daemon install --env"),
            ("--home=/x stop", "--home=/x daemon stop"),
            ("uninstall", "daemon uninstall"),
            ("start", "daemon start"),
            ("agent --json --label a", "daemon status --json --label a"),
            ("env", "daemon env"),
            ("docs", "skill show"),
            ("docs archive", "skill show archive"),
            ("docs --all", "skill show --all"),
            ("docs --install --dir /x", "skill install --dir /x"),
            ("shell-command remove", "shell-command uninstall"),
            ("adopt --app ollama", "adopt --from ollama"),
            ("adopt --app=ollama", "adopt --from=ollama"),
            ("delete o/r --apply", "delete o/r --yes"),
            ("deactivate o/r --apply", "deactivate o/r --yes"),
            ("archive o/r --to a --apply", "archive o/r --to a --yes"),
            ("--endpoint http://a list", "--hf-endpoint http://a list"),
            (
                "pull o/r --endpoint=http://a",
                "pull o/r --hf-endpoint=http://a",
            ),
            ("help gc", "help cleanup"),
            ("help agent", "help daemon status"),
        ] {
            assert_eq!(translated(old), (new.to_string(), 1), "{old}");
        }
        assert_eq!(translated("gc --apply"), ("cleanup --yes".into(), 2));
        // `forget` keeps its name and says by itself what does its work now.
        assert_eq!(translated("forget o/r"), ("forget o/r --dry-run".into(), 0));
    }

    /// Every line above, read by today's definitions.
    #[test]
    fn what_comes_out_is_a_command_of_today() {
        for old in [
            "models --json",
            "place o/r --for hf",
            "reclaim --dry-run",
            "gc",
            "gc --offload --apply",
            "install --env",
            "uninstall",
            "start",
            "stop",
            "agent --json",
            "env",
            "docs",
            "docs archive",
            "docs --all",
            "docs --install --dir /x",
            "shell-command remove --json",
            "adopt --app ollama --dry-run",
            "delete o/r --apply",
            "forget o/r",
            "forget o/r --apply",
            "apps o/r --json",
            "--endpoint http://a status",
        ] {
            let given = std::iter::once("dedupd").chain(old.split(' '));
            let out = translate(given.map(OsString::from).collect());
            if let Err(e) = crate::cli::command().try_get_matches_from(out.arguments) {
                assert_eq!(e.kind(), ErrorKind::DisplayHelp, "{old}: {e}");
            }
        }
    }

    #[test]
    fn installing_a_model_is_told_to_be_a_pull() {
        let given = ["dedupd", "install", "org/repo"].map(OsString::from);
        let out = translate(given.to_vec());
        assert!(out.notices[0].contains("`dedupd pull org/repo`"));
        assert!(
            crate::cli::command()
                .try_get_matches_from(out.arguments)
                .is_err()
        );
    }

    #[test]
    fn todays_names_are_left_alone() {
        for line in [
            "list",
            "cleanup --offload",
            "daemon install",
            "delete o/r --yes",
            "archive o/r",
            "pull o/models --for ollama",
            // A folder or a model that is called like an old command.
            "--home models status",
            "show o/gc",
            "skill install",
            "--version",
        ] {
            assert_eq!(translated(line), (line.to_string(), 0));
        }
        assert_eq!(translate(vec!["dedupd".into()]).arguments, ["dedupd"]);
        assert_eq!(translate(Vec::new()), Translated::default());
    }
}
