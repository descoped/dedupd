//! `dedupd shell-command`: a `dedupd` on the owner's search path, as a
//! symbolic link to the program inside the app (`Contents/Helpers/dedupd`).
//!
//! A link and not a copy or a script: nothing of ours runs in between, the
//! program keeps its signature and its version, and when the app updates
//! itself in place the link still leads to the new program. dedupd makes it
//! only on the owner's word (this command, or the app's Settings), in a
//! folder of the owner's own (`~/.local/bin` unless told otherwise, so no
//! administrator's password is asked), and never writes over or removes
//! anything it did not make.
use anyhow::{Context, Result, bail};
use clap::Subcommand;
use dedupd_api::daemon::{ShellCommandLink, ShellCommandState};
use std::path::{Component, Path, PathBuf};

/// The name of the command on the search path.
const NAME: &str = "dedupd";

#[derive(Subcommand)]
pub enum Action {
    /// Put `dedupd` on your search path, as a link to the program inside the app
    Install(Where),
    /// Remove the link, when dedupd made it
    Uninstall(Where),
    /// Say whether the link is there and where it leads
    Status(Where),
}

#[derive(clap::Args)]
pub struct Where {
    /// The folder for the link [default: ~/.local/bin]
    #[arg(long, value_name = "DIR")]
    dir: Option<PathBuf>,
    /// Print machine-readable JSON
    #[arg(long)]
    json: bool,
}

pub fn cmd_shell_command(action: &Action) -> Result<()> {
    let program = std::env::current_exe()
        .and_then(|exe| exe.canonicalize())
        .context("finding the dedupd program")?;
    match action {
        Action::Install(w) => {
            let dir = folder(w.dir.as_deref())?;
            let made = install(&program, &dir, w.dir.is_none())?;
            let state = state(&program, &made, &dir);
            report(&state, w.json, "Put `dedupd` on your search path.")
        }
        Action::Uninstall(w) => {
            let dir = folder(w.dir.as_deref())?;
            let said = if remove(&dir.join(NAME))? {
                "Removed the link."
            } else {
                "There was no link to remove."
            };
            let state = state(&program, &dir.join(NAME), &dir);
            report(&state, w.json, said)
        }
        Action::Status(w) => {
            let dir = folder(w.dir.as_deref())?;
            let state = state(&program, &dir.join(NAME), &dir);
            report(&state, w.json, "")
        }
    }
}

/// The folder asked for, or the owner's `~/.local/bin`. Written absolute,
/// so a link never depends on where the command was run.
fn folder(asked: Option<&Path>) -> Result<PathBuf> {
    match asked {
        Some(dir) if dir.is_absolute() => Ok(dir.to_path_buf()),
        Some(dir) => bail!("--dir must be an absolute path, not {}", dir.display()),
        None => {
            let home = std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|home| home.is_absolute())
                .context("HOME is not set; pass --dir")?;
            Ok(home.join(".local/bin"))
        }
    }
}

fn report(state: &ShellCommandState, json: bool, said: &str) -> Result<()> {
    if json {
        println!("{}", serde_json::to_string_pretty(state)?);
        return Ok(());
    }
    if !said.is_empty() {
        println!("{said}");
    }
    match (state.link, &state.target) {
        (ShellCommandLink::Linked, _) => println!("  {} leads to {}", state.path, state.program),
        (ShellCommandLink::Elsewhere, Some(t)) => {
            println!(
                "  {} leads to {t}, another copy of the app; `install` points it here",
                state.path
            );
        }
        (ShellCommandLink::Broken, Some(t)) => {
            println!(
                "  {} leads to {t}, which is gone; `install` points it here",
                state.path
            );
        }
        (ShellCommandLink::Occupied, _) => {
            println!(
                "  {} is something dedupd did not make; left alone",
                state.path
            );
        }
        _ => println!("  No link at {}", state.path),
    }
    if state.link == ShellCommandLink::Linked && !state.on_path {
        let dir = Path::new(&state.path).parent().unwrap_or(Path::new("/"));
        println!(
            "The folder {} is not on your search path. Add it, for example:\n  echo 'export PATH=\"{}:$PATH\"' >> ~/.zshrc",
            dir.display(),
            dir.display()
        );
    }
    Ok(())
}

/// The program is the one an app carries: `<name>.app/Contents/Helpers/dedupd`.
/// A build folder's program is replaced by the next build and a copy would
/// not follow the app's updates, so only this kind is linked.
pub fn is_in_app(program: &Path) -> bool {
    let parts: Vec<_> = program.components().collect();
    let [.., app, contents, helpers, name] = parts.as_slice() else {
        return false;
    };
    let text = |c: &Component| c.as_os_str().to_str().map(str::to_owned);
    text(app).is_some_and(|a| a.len() > ".app".len() && a.ends_with(".app"))
        && text(contents).as_deref() == Some("Contents")
        && text(helpers).as_deref() == Some("Helpers")
        && text(name).as_deref() == Some(NAME)
}

/// A link dedupd made: a symbolic link whose target is the program of an app,
/// written as the absolute path `install` always writes (a relative link of
/// someone else's that happens to end the same way is not ours).
fn ours(path: &Path) -> Option<PathBuf> {
    let target = std::fs::read_link(path).ok()?;
    (target.is_absolute() && is_in_app(&target)).then_some(target)
}

fn state(program: &Path, path: &Path, dir: &Path) -> ShellCommandState {
    let (link, target) = match std::fs::symlink_metadata(path) {
        Err(_) => (ShellCommandLink::Absent, None),
        Ok(_) => match ours(path) {
            None => (ShellCommandLink::Occupied, None),
            Some(target) => {
                let kind = match target.canonicalize() {
                    Err(_) => ShellCommandLink::Broken,
                    Ok(real) if real == program => ShellCommandLink::Linked,
                    Ok(_) => ShellCommandLink::Elsewhere,
                };
                (kind, Some(target.to_string_lossy().into_owned()))
            }
        },
    };
    let want = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
    let on_path = std::env::var_os("PATH").is_some_and(|search| {
        std::env::split_paths(&search)
            .any(|d| d == dir || d.canonicalize().is_ok_and(|real| real == want))
    });
    ShellCommandState {
        path: path.to_string_lossy().into_owned(),
        link,
        target,
        program: program.to_string_lossy().into_owned(),
        in_app: is_in_app(program),
        on_path,
    }
}

/// Make `dir/dedupd` a link to `program`. A link dedupd made earlier is
/// replaced in one step; anything else at the path is refused. `make_dir`
/// creates the folder (only for the default, never for one the owner named).
/// Returns the path of the link.
fn install(program: &Path, dir: &Path, make_dir: bool) -> Result<PathBuf> {
    if !is_in_app(program) {
        bail!(
            "This dedupd, {}, is not the one inside an app, so a link to it would not follow the app's updates. \
             Run it from the app: /Applications/Dedupd.app/Contents/Helpers/dedupd shell-command install",
            program.display()
        );
    }
    if make_dir {
        std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    } else if !dir.is_dir() {
        bail!("{} is not a folder", dir.display());
    }
    let path = dir.join(NAME);
    if std::fs::symlink_metadata(&path).is_ok() && ours(&path).is_none() {
        bail!(
            "{} is there and dedupd did not make it, so it is left alone. Remove it yourself, or pass --dir with another folder.",
            path.display()
        );
    }
    // Made beside the destination under a name of its own and renamed over
    // it, so a command that is run at that moment finds a whole link.
    let temporary = dir.join(format!(".{NAME}.{}.tmp", std::process::id()));
    // What a stopped run of this command left under this name, and only a
    // link: a file of anyone's is never removed.
    if std::fs::symlink_metadata(&temporary).is_ok_and(|m| m.is_symlink()) {
        let _ = std::fs::remove_file(&temporary);
    }
    std::os::unix::fs::symlink(program, &temporary)
        .with_context(|| format!("making a link in {}", dir.display()))?;
    if let Err(e) = std::fs::rename(&temporary, &path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(e).with_context(|| format!("putting the link at {}", path.display()));
    }
    Ok(path)
}

/// Remove the link at `path` when dedupd made it. `false`: there was none.
fn remove(path: &Path) -> Result<bool> {
    if std::fs::symlink_metadata(path).is_err() {
        return Ok(false);
    }
    if ours(path).is_none() {
        bail!(
            "{} is there and dedupd did not make it, so it is left alone.",
            path.display()
        );
    }
    std::fs::remove_file(path).with_context(|| format!("removing {}", path.display()))?;
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scratch folder with a program in an app's layout, and a folder for links.
    fn scratch(app: &str) -> (tempfile::TempDir, PathBuf, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let helpers = root.path().join(format!("{app}/Contents/Helpers"));
        std::fs::create_dir_all(&helpers).unwrap();
        let program = helpers.join(NAME);
        std::fs::write(&program, b"program").unwrap();
        let program = program.canonicalize().unwrap();
        let links = root.path().join("bin");
        std::fs::create_dir(&links).unwrap();
        let links = links.canonicalize().unwrap();
        (root, program, links)
    }

    #[test]
    fn only_a_program_inside_an_app_counts() {
        assert!(is_in_app(Path::new(
            "/Applications/Dedupd.app/Contents/Helpers/dedupd"
        )));
        assert!(!is_in_app(Path::new("/repo/target/release/dedupd")));
        assert!(!is_in_app(Path::new(
            "/Applications/.app/Contents/Helpers/dedupd"
        )));
        assert!(!is_in_app(Path::new(
            "/Applications/Dedupd.app/Contents/MacOS/dedupd"
        )));
        assert!(!is_in_app(Path::new(
            "/Applications/Dedupd.app/Contents/Helpers/other"
        )));
        assert!(!is_in_app(Path::new("dedupd")));
    }

    #[test]
    fn a_build_folders_program_is_refused_and_nothing_is_made() {
        let root = tempfile::tempdir().unwrap();
        let program = root.path().join("target/release/dedupd");
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"x").unwrap();
        let dir = root.path().join("bin");
        std::fs::create_dir(&dir).unwrap();
        let error = install(&program, &dir, false).unwrap_err().to_string();
        assert!(error.contains("not the one inside an app"), "{error}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    }

    #[test]
    fn installing_makes_a_link_and_installing_again_changes_nothing() {
        let (_root, program, dir) = scratch("Dedupd.app");
        let path = install(&program, &dir, false).unwrap();
        assert_eq!(std::fs::read_link(&path).unwrap(), program);
        assert_eq!(state(&program, &path, &dir).link, ShellCommandLink::Linked);
        install(&program, &dir, false).unwrap();
        assert_eq!(std::fs::read_link(&path).unwrap(), program);
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            1,
            "no temporary link is left"
        );
    }

    #[test]
    fn a_link_to_another_copy_of_the_app_is_replaced_and_a_missing_one_is_called_broken() {
        let (root, program, dir) = scratch("Dedupd.app");
        let (other_root, other, _) = scratch("Dedupd 2.app");
        let path = install(&other, &dir, false).unwrap();
        assert_eq!(
            state(&program, &path, &dir).link,
            ShellCommandLink::Elsewhere
        );
        install(&program, &dir, false).unwrap();
        assert_eq!(std::fs::read_link(&path).unwrap(), program);

        // The app the link led to is removed: the link is broken, not "ours or not".
        install(&other, &dir, false).unwrap();
        drop(other_root);
        let s = state(&program, &path, &dir);
        assert_eq!(s.link, ShellCommandLink::Broken);
        assert_eq!(s.target.as_deref(), Some(other.to_str().unwrap()));
        install(&program, &dir, false).unwrap();
        assert_eq!(state(&program, &path, &dir).link, ShellCommandLink::Linked);
        drop(root);
    }

    #[test]
    fn what_dedupd_did_not_make_is_never_written_over_or_removed() {
        let (_root, program, dir) = scratch("Dedupd.app");
        let path = dir.join(NAME);

        // A file of the owner's.
        std::fs::write(&path, b"#!/bin/sh\necho mine\n").unwrap();
        assert!(
            install(&program, &dir, false)
                .unwrap_err()
                .to_string()
                .contains("did not make it")
        );
        assert!(remove(&path).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"#!/bin/sh\necho mine\n");
        assert_eq!(
            state(&program, &path, &dir).link,
            ShellCommandLink::Occupied
        );

        // A relative link of someone else's that ends like an app's program.
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("Foo.app/Contents/Helpers/dedupd", &path).unwrap();
        assert!(install(&program, &dir, false).is_err());
        assert!(remove(&path).is_err());
        assert_eq!(
            state(&program, &path, &dir).link,
            ShellCommandLink::Occupied
        );

        // A link of someone else's, to a program that is not an app's.
        std::fs::remove_file(&path).unwrap();
        std::os::unix::fs::symlink("/usr/bin/true", &path).unwrap();
        assert!(install(&program, &dir, false).is_err());
        assert!(remove(&path).is_err());
        assert_eq!(
            std::fs::read_link(&path).unwrap(),
            Path::new("/usr/bin/true")
        );
        assert_eq!(
            state(&program, &path, &dir).link,
            ShellCommandLink::Occupied
        );
    }

    #[test]
    fn removing_takes_away_our_link_and_says_when_there_is_none() {
        let (_root, program, dir) = scratch("Dedupd.app");
        let path = install(&program, &dir, false).unwrap();
        assert!(remove(&path).unwrap());
        assert!(std::fs::symlink_metadata(&path).is_err());
        assert!(!remove(&path).unwrap());
        assert_eq!(state(&program, &path, &dir).link, ShellCommandLink::Absent);
    }

    #[test]
    fn a_folder_the_owner_named_must_be_there_and_the_default_is_made() {
        let (root, program, _) = scratch("Dedupd.app");
        let missing = root.path().join("nope");
        assert!(
            install(&program, &missing, false)
                .unwrap_err()
                .to_string()
                .contains("not a folder")
        );
        assert!(!missing.exists());
        let made = root.path().join("home/.local/bin");
        install(&program, &made, true).unwrap();
        assert!(made.join(NAME).is_symlink());
        assert!(folder(Some(Path::new("relative"))).is_err());
    }
}
