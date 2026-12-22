//! The commands as a person runs them: the built program, a scratch home
//! and scratch app folders. What removes lists first and removes only with
//! the owner's yes; what a flag must not reach is refused before anything
//! is touched; the names of earlier versions still work.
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
        let (ok, out, err) = self.parts(args);
        (ok, out + &err)
    }

    /// The same with standard output and standard error apart. Nobody can
    /// answer a question: standard input is empty.
    fn parts(&self, args: &[&str]) -> (bool, String, String) {
        let out = Command::new(env!("CARGO_BIN_EXE_dedupd"))
            .arg("--home")
            .arg(self.home())
            .args(["--hf-endpoint", "http://127.0.0.1:1"])
            .args(args)
            .stdin(std::process::Stdio::null())
            .env_remove("HF_TOKEN")
            .env_remove("DEDUPD_HOME")
            .output()
            .unwrap();
        (
            out.status.success(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    }

    /// Put a model of one file into the scratch Bionic folder and adopt it.
    fn adopted(&self, repo: &str, byte: u8) -> PathBuf {
        let folder = self.dir.path().join("apps/bionic").join(repo);
        let model = folder.join("model-Q4_K_M.gguf");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(&model, vec![byte; 70_000]).unwrap();
        self.ok(&["adopt", "--offline"]);
        model
    }

    /// Standard output as JSON.
    fn json(&self, args: &[&str]) -> serde_json::Value {
        let (ok, out, err) = self.parts(args);
        assert!(ok, "dedupd {args:?} failed: {err}");
        serde_json::from_str(&out).unwrap_or_else(|e| panic!("dedupd {args:?}: {e}: {out}"))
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
fn what_removes_lists_first_and_removes_only_with_a_yes() {
    let s = Scratch::new();
    let model = s.adopted(REPO, 5);
    assert_eq!(stored_files(&s.home()), 1);

    // Deactivate: the list, then the removal. Nobody is there to answer,
    // which is no yes.
    let said = s.ok(&["deactivate", REPO, "--dry-run"]);
    assert!(said.contains("Nothing was changed"), "{said}");
    let (ok, said) = s.run(&["deactivate", REPO]);
    assert!(!ok && said.contains("add --yes"), "{said}");
    assert!(
        said.contains("model-Q4_K_M.gguf"),
        "the list comes first: {said}"
    );
    assert!(model.exists());
    let said = s.ok(&["deactivate", REPO, "--yes"]);
    assert!(said.contains("removed 1 files"), "{said}");
    assert!(!model.exists());
    assert_eq!(stored_files(&s.home()), 1, "the stored copy stays");
    let said = s.ok(&["deactivate", REPO]);
    assert!(said.contains("is in no app"), "{said}");

    // Still in the library, so there is nothing to clean up.
    let said = s.ok(&["cleanup"]);
    assert!(said.contains("Nothing to remove"), "{said}");

    // Delete: the list, then the removal.
    let (ok, said) = s.run(&["delete", REPO]);
    assert!(!ok && said.contains("1 stored files"), "{said}");
    assert_eq!(stored_files(&s.home()), 1);
    s.ok(&["rm", REPO, "-y"]);
    assert_eq!(stored_files(&s.home()), 0);
    assert!(s.ok(&["list"]).contains("No models yet"));
}

#[test]
fn cleanup_removes_what_no_model_uses() {
    let s = Scratch::new();
    let model = s.adopted(REPO, 6);
    // The owner removed the file by hand; no pass has noticed yet.
    std::fs::remove_file(&model).unwrap();
    s.ok(&["forget", REPO, "--yes"]);
    let said = s.ok(&["cleanup", "-n"]);
    assert!(
        said.contains(": 1 files") && said.contains("Nothing was changed"),
        "{said}"
    );
    assert_eq!(stored_files(&s.home()), 1);
    let plan = s.json(&["cleanup", "--dry-run", "--json"]);
    assert_eq!(plan["orphans"].as_array().unwrap().len(), 1);
    let (ok, _) = s.run(&["cleanup"]);
    assert!(!ok);
    assert_eq!(stored_files(&s.home()), 1);
    s.ok(&["cleanup", "--yes"]);
    assert_eq!(stored_files(&s.home()), 0);
}

/// Up to 0.9.0 `deactivate` of a model the library does not have, or of one
/// quantization, said "Nothing to do" and succeeded.
#[test]
fn a_model_that_is_not_there_is_an_error_and_a_part_of_one_is_refused() {
    let s = Scratch::new();
    let model = s.adopted(REPO, 7);
    for command in ["deactivate", "archive", "delete", "restore", "show"] {
        let (ok, said) = s.run(&[command, "no/such"]);
        assert!(
            !ok && said.contains("not in the library"),
            "{command}: {said}"
        );
        // Other capitals: the name it has here is told.
        let (ok, said) = s.run(&[command, "org/repo-gguf"]);
        assert!(!ok && said.contains(REPO), "{command}: {said}");
    }
    for part in [":Q4_K_M", "@v1.0"] {
        for command in ["deactivate", "archive", "delete", "restore"] {
            let (ok, said) = s.run(&[command, &format!("{REPO}{part}")]);
            assert!(
                !ok && said.contains("the whole model") && said.contains(part),
                "{command} {part}: {said}"
            );
        }
    }
    assert!(model.exists());
    // The address of its page is its name.
    let said = s.ok(&["show", &format!("https://huggingface.co/{REPO}")]);
    assert!(said.contains(REPO), "{said}");
}

#[test]
fn list_shows_the_models_and_show_one_of_them() {
    let s = Scratch::new();
    assert!(s.ok(&["list"]).contains("dedupd pull"));
    assert_eq!(s.json(&["list", "--json"]), serde_json::json!([]));
    s.adopted(REPO, 8);
    s.adopted("org/Other", 9);

    let (_, table, _) = s.parts(&["list"]);
    let lines: Vec<&str> = table.lines().collect();
    assert_eq!(lines.len(), 3, "{table}");
    assert!(lines[0].starts_with("NAME"), "{table}");
    let row = lines.iter().find(|l| l.starts_with(REPO)).unwrap();
    assert!(row.contains("bionic") && row.ends_with("active"), "{row}");
    assert_eq!(s.json(&["ls", "--json"]).as_array().unwrap().len(), 2);
    assert!(
        s.ok(&["list", "--app", "ollama"])
            .contains("No model matches")
    );
    assert!(s.ok(&["list", "--archived"]).contains("No model matches"));

    s.ok(&["deactivate", REPO, "--yes"]);
    let (_, table, _) = s.parts(&["list"]);
    let row = table.lines().find(|l| l.starts_with(REPO)).unwrap();
    assert!(row.ends_with("stored"), "{row}");

    let detail = s.json(&["show", REPO, "--json"]);
    assert_eq!(detail["model"]["repo"], REPO);
    let said = s.ok(&["show", REPO]);
    assert!(said.contains("stored     1 files"), "{said}");
}

#[test]
fn status_tells_of_the_daemon_and_the_disks_and_leaves_the_models_to_list() {
    let s = Scratch::new();
    s.adopted(REPO, 10);
    let said = s.ok(&["status"]);
    assert!(!said.contains(REPO), "{said}");
    for part in [
        dedupd_api::VERSION,
        "not running",
        "`dedupd list`",
        "store     Internal",
    ] {
        assert!(said.contains(part), "{part}: {said}");
    }
    let answer = s.json(&["status", "--json"]);
    assert_eq!(answer["daemon"]["running"], false);
    assert_eq!(answer["version"], dedupd_api::VERSION);
    assert_eq!(answer["stores"][0]["name"], "Internal");
    // What it held up to 0.9.0 is still there.
    for field in [
        "store_files",
        "store_bytes",
        "shared_bytes",
        "apps",
        "repos",
    ] {
        assert!(!answer[field].is_null(), "{field}: {answer}");
    }
}

/// A script that parses the output is not disturbed by a notice, and one
/// that relied on `gc` only listing removes nothing.
#[test]
fn the_names_of_earlier_versions_still_work() {
    let s = Scratch::new();
    let model = s.adopted(REPO, 11);
    let (ok, out, err) = s.parts(&["models", "--json"]);
    assert!(ok && err.contains("`models` is now `list`"), "{err}");
    let old: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(old, s.json(&["list", "--json"]));

    let (ok, said) = s.run(&["apps", REPO, "--json"]);
    assert!(ok && said.contains("show"), "{said}");
    s.ok(&["reclaim", "--dry-run"]);
    let said = s.ok(&["deactivate", REPO, "--apply"]);
    assert!(said.contains("`--apply` is now `--yes`"), "{said}");
    assert!(!model.exists());
    let said = s.ok(&["forget", REPO]);
    assert!(
        said.contains("Nothing was changed") && said.contains("dedupd delete"),
        "{said}"
    );
    s.ok(&["forget", REPO, "--apply"]);
    let said = s.ok(&["gc"]);
    assert!(said.contains(": 1 files"), "{said}");
    assert_eq!(stored_files(&s.home()), 1, "`gc` alone only lists");
    s.ok(&["gc", "--apply"]);
    assert_eq!(stored_files(&s.home()), 0);
}

#[test]
fn an_address_off_this_mac_and_a_label_that_is_none_are_refused() {
    let s = Scratch::new();
    let (ok, said) = s.run(&["serve", "--listen", "0.0.0.0:1"]);
    assert!(!ok && said.contains("listens on this Mac only"), "{said}");
    // Refused before launchd is asked or a file is looked at.
    for label in ["../x", "a/b", ""] {
        for command in ["uninstall", "start", "stop", "status"] {
            let (ok, said) = s.run(&["daemon", command, "--label", label]);
            assert!(
                !ok && said.contains("is not a launchd label"),
                "{command} {label}: {said}"
            );
        }
    }
}

/// The app reads `daemon status --json` with a decoder of its own. An example of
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
        "daemon",
        "status",
        "--json",
        "--label",
        "io.descoped.dedupd.test-not-installed",
    ]);
    let state: dedupd_api::daemon::AgentState = serde_json::from_str(&said).unwrap();
    assert!(!state.installed && !state.running && !state.same_build);
    assert_eq!(state.installed_version, None);
    assert_eq!(state.version, dedupd_api::VERSION);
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
    assert!(String::from_utf8_lossy(&version.stdout).contains(dedupd_api::VERSION));

    let (_, said) = run(&["shell-command", "status", "--json", "--dir", &dir]);
    let state: dedupd_api::daemon::ShellCommandState = serde_json::from_str(&said).unwrap();
    assert_eq!(state.link, dedupd_api::daemon::ShellCommandLink::Linked);
    assert!(state.in_app);

    // Through the link, the command still finds the app's program.
    let again = Command::new(&link)
        .args(["shell-command", "uninstall", "--dir", &dir])
        .output()
        .unwrap();
    assert!(again.status.success());
    assert!(!link.exists() && link.symlink_metadata().is_err());

    // A file of the owner's is left as it is.
    std::fs::write(&link, b"mine").unwrap();
    let (ok, said) = run(&["shell-command", "install", "--dir", &dir]);
    assert!(!ok && said.contains("did not make it"), "{said}");
    let (ok, _) = run(&["shell-command", "uninstall", "--dir", &dir]);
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
        ("activate", "--yes"),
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
fn skill_describes_the_commands_without_a_home_and_installs_only_where_asked() {
    let t = Scratch::new();
    // No home is made or opened by describing the program.
    let fresh = t.home().join("never-made");
    let out = Command::new(env!("CARGO_BIN_EXE_dedupd"))
        .arg("--home")
        .arg(&fresh)
        .args(["skill", "show", "archive"])
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{said}");
    assert!(
        said.contains("## dedupd archive") && said.contains("`--yes`"),
        "{said}"
    );
    assert!(!fresh.exists(), "describing a command made a home");

    let skills = t.home().join("skills");
    let said = t.ok(&["skill", "install", "--dir", skills.to_str().unwrap()]);
    assert!(said.contains("SKILL.md"), "{said}");
    let skill = std::fs::read_to_string(skills.join("dedupd/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: dedupd\n"), "{skill}");
    assert!(skills.join("dedupd/references/commands.md").is_file());
}

/// Asking about the daemon of a home that was never made makes none.
#[test]
fn asking_about_the_daemon_makes_no_home() {
    let t = Scratch::new();
    let fresh = t.dir.path().join("never-made");
    for args in [
        [
            "daemon",
            "status",
            "--label",
            "io.descoped.dedupd.test-none",
        ]
        .as_slice(),
        ["daemon", "restart"].as_slice(),
    ] {
        let _ = Command::new(env!("CARGO_BIN_EXE_dedupd"))
            .arg("--home")
            .arg(&fresh)
            .args(args)
            .output()
            .unwrap();
        assert!(!fresh.exists(), "{args:?} made a home");
    }
}
