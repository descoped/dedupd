//! The commands as a person runs them: the built program, a scratch home
//! and scratch app folders. What removes lists first and removes only with
//! `--apply`; what a flag must not reach is refused before anything is
//! touched.
#![cfg(target_os = "macos")]

use std::path::{Path, PathBuf};
use std::process::Command;

const REPO: &str = "org/Repo-GGUF";

struct Scratch {
    dir: tempfile::TempDir,
}

impl Scratch {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let at = |name: &str| dir.path().join(name).to_string_lossy().into_owned();
        // An address nothing listens on: the commands work by themselves.
        let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let listen = free.local_addr().unwrap();
        drop(free);
        std::fs::create_dir_all(dir.path().join("home")).unwrap();
        std::fs::write(
            dir.path().join("home/config.toml"),
            format!(
                "bionic_models = {:?}\nollama_models = {:?}\nhf_cache = {:?}\nlisten = \"{listen}\"\n",
                at("apps/bionic"),
                at("apps/ollama"),
                at("apps/hf"),
            ),
        )
        .unwrap();
        Self { dir }
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// Run the program on the scratch home. Returns whether it succeeded
    /// and everything it printed.
    fn run(&self, args: &[&str]) -> (bool, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_dedupd"))
            .arg("--home")
            .arg(self.home())
            .args(["--endpoint", "http://127.0.0.1:1"])
            .args(args)
            .env_remove("HF_TOKEN")
            .env_remove("DEDUPD_HOME")
            .output()
            .unwrap();
        let said = format!(
            "{}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        (out.status.success(), said)
    }

    fn ok(&self, args: &[&str]) -> String {
        let (ok, said) = self.run(args);
        assert!(ok, "dedupd {args:?} failed: {said}");
        said
    }
}

fn stored_files(home: &Path) -> usize {
    walk(&home.join("store/sha256"))
}

fn walk(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .map(|e| match e.path().is_dir() {
            true => walk(&e.path()),
            false => 1,
        })
        .sum()
}

#[test]
fn what_removes_lists_first_and_removes_only_with_apply() {
    let s = Scratch::new();
    let model = s
        .dir
        .path()
        .join("apps/bionic")
        .join(REPO)
        .join("model.gguf");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    std::fs::write(&model, vec![5u8; 70_000]).unwrap();
    s.ok(&["adopt", "--offline"]);
    assert_eq!(stored_files(&s.home()), 1);

    // Deactivate: the list, then the removal.
    let said = s.ok(&["deactivate", REPO]);
    assert!(said.contains("Nothing was removed"), "{said}");
    assert!(model.exists());
    // Still in an app: not to be forgotten.
    let (ok, said) = s.run(&["forget", REPO, "--apply"]);
    assert!(
        !ok && said.contains("still has 1 files in app folders"),
        "{said}"
    );
    let said = s.ok(&["deactivate", REPO, "--apply"]);
    assert!(said.contains("removed 1 files"), "{said}");
    assert!(!model.exists());
    assert_eq!(stored_files(&s.home()), 1, "the stored copy stays");

    // Forget: what it would drop, then the drop.
    let said = s.ok(&["forget", REPO]);
    assert!(said.contains("Nothing was changed"), "{said}");
    let said = s.ok(&["gc"]);
    assert!(said.contains(": 0 files"), "still in the library: {said}");
    s.ok(&["forget", REPO, "--apply"]);
    let (ok, said) = s.run(&["forget", REPO]);
    assert!(!ok, "forgotten already: {said}");

    // Gc: the list, then the removal.
    let said = s.ok(&["gc"]);
    assert!(
        said.contains(": 1 files") && said.contains("Nothing was removed"),
        "{said}"
    );
    assert_eq!(stored_files(&s.home()), 1);
    let said = s.ok(&["gc", "--apply"]);
    assert!(said.contains("Removed."), "{said}");
    assert_eq!(stored_files(&s.home()), 0);
}

#[test]
fn asking_what_forget_would_drop_passes_over_an_app_file_that_is_gone() {
    let s = Scratch::new();
    let model = s
        .dir
        .path()
        .join("apps/bionic")
        .join(REPO)
        .join("model.gguf");
    std::fs::create_dir_all(model.parent().unwrap()).unwrap();
    std::fs::write(&model, vec![6u8; 70_000]).unwrap();
    s.ok(&["adopt", "--offline"]);
    // The owner removed the file by hand; no pass has noticed yet.
    std::fs::remove_file(&model).unwrap();
    let said = s.ok(&["forget", REPO]);
    assert!(said.contains("Nothing was changed"), "{said}");
    s.ok(&["forget", REPO, "--apply"]);
}

#[test]
fn an_address_off_this_mac_and_a_label_that_is_none_are_refused() {
    let s = Scratch::new();
    let (ok, said) = s.run(&["serve", "--listen", "0.0.0.0:1"]);
    assert!(!ok && said.contains("listens on this Mac only"), "{said}");
    // Refused before launchd is asked or a file is looked at.
    for label in ["../x", "a/b", ""] {
        for command in ["uninstall", "start", "stop", "agent"] {
            let (ok, said) = s.run(&[command, "--label", label]);
            assert!(
                !ok && said.contains("is not a launchd label"),
                "{command} {label}: {said}"
            );
        }
    }
}

/// The app reads `agent --json` with a decoder of its own. An example of
/// what the command prints is kept beside the control API's recorded
/// answers (`just fixtures` writes it), and the app's tests decode it, so
/// a field that changes here fails there.
#[test]
fn the_recorded_example_of_the_agents_state_is_what_the_type_writes() {
    let example = dedupd_api::daemon::AgentState {
        label: "io.descoped.dedupd.daemon".into(),
        plist: "/Users/example/Library/LaunchAgents/io.descoped.dedupd.daemon.plist".into(),
        installed: true,
        running: true,
        home: "/Users/example/.dedupd".into(),
        program: "/Users/example/.dedupd/bin/dedupd".into(),
        installed_version: Some("0.2.0".into()),
        same_build: false,
        version: "0.2.0".into(),
        log: "/Users/example/.dedupd/daemon.log".into(),
    };
    let written = serde_json::to_string_pretty(&example).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../dedupd-server/tests/fixtures/control/agent.json");
    if std::env::var_os("DEDUPD_UPDATE_FIXTURES").is_some() {
        std::fs::write(&path, &written).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_default(),
        written,
        "run `just fixtures`"
    );
}

#[test]
fn the_agents_state_is_printed_as_the_type_the_app_reads() {
    let s = Scratch::new();
    // A label no agent has: nothing is installed, and nothing is changed.
    let said = s.ok(&[
        "agent",
        "--json",
        "--label",
        "io.descoped.dedupd.test-not-installed",
    ]);
    let state: dedupd_api::daemon::AgentState = serde_json::from_str(&said).unwrap();
    assert!(!state.installed && !state.running && !state.same_build);
    assert_eq!(state.installed_version, None);
    assert_eq!(state.version, env!("CARGO_PKG_VERSION"));
    assert!(
        state.program.ends_with("home/bin/dedupd"),
        "{}",
        state.program
    );
}

/// `shell-command` makes a link to the program inside an app, in a folder
/// the owner names, and the link runs the same program. A program that is
/// not inside an app is refused, and a file of the owner's is never touched.
#[test]
fn the_shell_command_is_a_link_to_the_program_inside_the_app() {
    let s = Scratch::new();
    let links = s.dir.path().join("bin");
    std::fs::create_dir(&links).unwrap();
    let dir = links.to_string_lossy().into_owned();

    // The built program is not inside an app: refused, nothing made.
    let (ok, said) = s.run(&["shell-command", "install", "--dir", &dir]);
    assert!(!ok && said.contains("not the one inside an app"), "{said}");
    assert_eq!(std::fs::read_dir(&links).unwrap().count(), 0);

    // The same program in an app's layout.
    let helpers = s.dir.path().join("Dedupd.app/Contents/Helpers");
    std::fs::create_dir_all(&helpers).unwrap();
    let inside = helpers.join("dedupd");
    std::fs::copy(env!("CARGO_BIN_EXE_dedupd"), &inside).unwrap();
    let run = |args: &[&str]| {
        let out = Command::new(&inside).args(args).output().unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned()
                + &String::from_utf8_lossy(&out.stderr),
        )
    };
    let (ok, said) = run(&["shell-command", "install", "--dir", &dir]);
    assert!(ok, "{said}");
    let link = links.join("dedupd");
    assert_eq!(
        std::fs::read_link(&link).unwrap(),
        inside.canonicalize().unwrap()
    );
    let version = Command::new(&link).arg("--version").output().unwrap();
    assert!(version.status.success());
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));

    let (_, said) = run(&["shell-command", "status", "--json", "--dir", &dir]);
    let state: dedupd_api::daemon::ShellCommandState = serde_json::from_str(&said).unwrap();
    assert_eq!(state.link, dedupd_api::daemon::ShellCommandLink::Linked);
    assert!(state.in_app);

    // Through the link, the command still finds the app's program.
    let again = Command::new(&link)
        .args(["shell-command", "remove", "--dir", &dir])
        .output()
        .unwrap();
    assert!(again.status.success());
    assert!(!link.exists() && link.symlink_metadata().is_err());

    // A file of the owner's is left as it is.
    std::fs::write(&link, b"mine").unwrap();
    let (ok, said) = run(&["shell-command", "install", "--dir", &dir]);
    assert!(!ok && said.contains("did not make it"), "{said}");
    let (ok, _) = run(&["shell-command", "remove", "--dir", &dir]);
    assert!(!ok);
    assert_eq!(std::fs::read(&link).unwrap(), b"mine");
}

/// The app reads `shell-command status --json` with a decoder of its own;
/// an example is kept beside the other recorded answers, like the agent's.
#[test]
fn the_recorded_example_of_the_shell_commands_state_is_what_the_type_writes() {
    let example = dedupd_api::daemon::ShellCommandState {
        path: "/Users/example/.local/bin/dedupd".into(),
        link: dedupd_api::daemon::ShellCommandLink::Linked,
        target: Some("/Applications/Dedupd.app/Contents/Helpers/dedupd".into()),
        program: "/Applications/Dedupd.app/Contents/Helpers/dedupd".into(),
        in_app: true,
        on_path: false,
    };
    let written = serde_json::to_string_pretty(&example).unwrap() + "\n";
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../dedupd-server/tests/fixtures/control/shell-command.json");
    if std::env::var_os("DEDUPD_UPDATE_FIXTURES").is_some() {
        std::fs::write(&path, &written).unwrap();
    }
    assert_eq!(
        std::fs::read_to_string(&path).unwrap_or_default(),
        written,
        "run `just fixtures`"
    );
}

/// A model the safety check forbids can be agreed to in the app only: the
/// command line has no flag, in any spelling, that downloads or activates
/// one, so a script or an agent cannot do it either.
#[test]
fn no_flag_of_the_command_line_overrides_the_safety_check() {
    let scratch = Scratch::new();
    for (command, flag) in [
        ("pull", "--force"),
        ("pull", "--override"),
        ("pull", "--anyway"),
        ("pull", "--yes"),
        ("pull", "--no-audit"),
        ("activate", "--force"),
        ("activate", "--override"),
        ("activate", "--anyway"),
    ] {
        let (ok, said) = scratch.run(&[command, REPO, flag]);
        assert!(!ok, "{command} {flag} was accepted: {said}");
        assert!(
            said.contains("unexpected argument"),
            "{command} {flag}: {said}"
        );
    }
    for command in ["pull", "activate"] {
        let (_, help) = scratch.run(&[command, "--help"]);
        let help = help.to_lowercase();
        assert!(
            !help.contains("override") && !help.contains("anyway") && !help.contains("danger"),
            "{command} --help: {help}"
        );
    }
}

#[test]
fn docs_describes_the_commands_without_a_home_and_installs_only_where_asked() {
    let t = Scratch::new();
    // No home is made or opened by describing the program.
    let fresh = t.home().join("never-made");
    let out = Command::new(env!("CARGO_BIN_EXE_dedupd"))
        .arg("--home")
        .arg(&fresh)
        .args(["docs", "archive"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains("## dedupd archive") && said.contains("`--apply`"),
        "{said}"
    );
    assert!(!fresh.exists(), "describing a command made a home");

    let skills = t.home().join("skills");
    let said = t.ok(&["docs", "--install", "--dir", skills.to_str().unwrap()]);
    assert!(said.contains("SKILL.md"), "{said}");
    let skill = std::fs::read_to_string(skills.join("dedupd/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: dedupd\n"), "{skill}");
    assert!(skills.join("dedupd/references/commands.md").is_file());
}
