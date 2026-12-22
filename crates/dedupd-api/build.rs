//! Names the build. A release (`DEDUPD_RELEASE=1`, which only the release
//! script sets) is the version of `Cargo.toml`, such as `0.8.0`. Any other
//! build says that it is one, and which commit it was made from:
//! `0.8.0-dev+0ec5b24`, or `0.8.0-dev` where there is no git.

use std::path::Path;
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_string();
    (out.status.success() && !text.is_empty()).then_some(text)
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-env-changed=DEDUPD_RELEASE");
    let mut version = std::env::var("CARGO_PKG_VERSION").expect("cargo sets it");
    if std::env::var("DEDUPD_RELEASE").as_deref() != Ok("1") {
        version.push_str("-dev");
        if let Some(commit) = git(&["rev-parse", "--short=7", "HEAD"]) {
            version.push('+');
            version.push_str(&commit);
        }
        // Both change when another commit is checked out or one is made. A
        // path that is not there would have this run at every build.
        for file in ["HEAD", "logs/HEAD"] {
            if let Some(path) = git(&["rev-parse", "--git-path", file])
                && Path::new(&path).exists()
            {
                println!("cargo::rerun-if-changed={path}");
            }
        }
    }
    println!("cargo::rustc-env=DEDUPD_VERSION={version}");
}
