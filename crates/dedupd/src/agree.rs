//! The owner's agreement to a change. A command that removes something
//! lists it first and then asks here; nothing else decides it.

use anyhow::{Context, Result, bail};
use std::io::{BufRead, IsTerminal, Write};

/// The options of a command that removes something.
#[derive(clap::Args, Debug, Default, Clone, Copy)]
pub struct Change {
    /// Show what would change, and change nothing
    #[arg(short = 'n', long)]
    pub dry_run: bool,
    /// Do it without asking
    #[arg(short = 'y', long, conflicts_with = "dry_run")]
    pub yes: bool,
    /// Print the list as JSON
    #[arg(long, requires = "dry_run")]
    pub json: bool,
}

impl Change {
    /// Whether to go on, after the list was shown. Asks `question` in a
    /// terminal. Where nobody can answer it is an error, so a script that
    /// forgot `--yes` does not take a list for a removal.
    pub fn agreed(self, question: &str) -> Result<bool> {
        let terminal = std::io::stdin().is_terminal() && std::io::stderr().is_terminal();
        let agreed = self.decide(terminal, || {
            eprint!("{question} [y/N] ");
            std::io::stderr().flush()?;
            let mut answer = String::new();
            std::io::stdin().lock().read_line(&mut answer)?;
            Ok(answer)
        })?;
        if !agreed {
            println!("Nothing was changed.");
        }
        Ok(agreed)
    }

    fn decide(self, terminal: bool, ask: impl FnOnce() -> std::io::Result<String>) -> Result<bool> {
        if self.dry_run {
            return Ok(false);
        }
        if self.yes {
            return Ok(true);
        }
        if !terminal {
            bail!("nothing was changed: add --yes to do it, or --dry-run to only see the list");
        }
        let answer = ask().context("reading the answer")?;
        Ok(matches!(
            answer.trim().to_ascii_lowercase().as_str(),
            "y" | "yes"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ASKED: Change = Change {
        dry_run: false,
        yes: false,
        json: false,
    };

    fn never() -> std::io::Result<String> {
        panic!("the owner was asked")
    }

    #[test]
    fn a_dry_run_changes_nothing_and_yes_is_not_asked() {
        for terminal in [true, false] {
            let dry = Change {
                dry_run: true,
                ..ASKED
            };
            assert!(!dry.decide(terminal, never).unwrap());
            let yes = Change { yes: true, ..ASKED };
            assert!(yes.decide(terminal, never).unwrap());
        }
    }

    #[test]
    fn only_a_yes_in_a_terminal_is_agreement() {
        for yes in ["y\n", "Y\n", " yes \n", "YES"] {
            assert!(ASKED.decide(true, || Ok(yes.into())).unwrap(), "{yes:?}");
        }
        // The end of the input (Ctrl-D) reads as an empty answer.
        for no in ["", "\n", "n\n", "no\n", "yess\n", "sure\n"] {
            assert!(!ASKED.decide(true, || Ok(no.into())).unwrap(), "{no:?}");
        }
    }

    #[test]
    fn where_nobody_can_answer_it_is_an_error() {
        let e = ASKED.decide(false, never).unwrap_err().to_string();
        assert!(e.contains("--yes") && e.contains("--dry-run"), "{e}");
    }
}
