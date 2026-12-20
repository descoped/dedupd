//! What an engine is, as data: which package carries it for which machine,
//! what to check about the package, and where its files are inside it.
//! Specs are `engines/*.toml`, compiled in; a new engine or a new version
//! is a new file or a new line, with the hash of its package.

use std::sync::LazyLock;

use serde::Deserialize;

const SOURCES: &[&str] = &[include_str!("../../../engines/clamav.toml")];

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub id: String,
    pub name: String,
    pub version: String,
    pub about: String,
    /// What the running engine takes of memory, in bytes.
    pub memory_bytes: u64,
    #[serde(rename = "artifact")]
    pub artifacts: Vec<Artifact>,
}

/// The package of one engine for one machine.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Artifact {
    pub os: String,
    pub arch: String,
    pub url: String,
    /// The hash the package must have; there is no install without it.
    pub sha256: String,
    pub size: u64,
    /// What the maker's signature on the package must say; unset only in
    /// tests, whose packages are made on the spot.
    pub signer: Option<String>,
    /// Where the files are inside the unpacked package.
    pub payload: String,
    /// The programs to carry over (relative to `payload`).
    pub programs: Vec<String>,
    /// The folder of libraries (relative to `payload`): its `.dylib` files.
    pub libraries: String,
    /// Other files and folders to carry over (relative to `payload`).
    pub data: Vec<String>,
}

static SPECS: LazyLock<Vec<Spec>> = LazyLock::new(|| {
    SOURCES
        .iter()
        .map(|text| toml::from_str(text).expect("an engine spec in engines/ is valid"))
        .collect()
});

/// Every engine dedupd knows.
pub fn all() -> &'static [Spec] {
    &SPECS
}

pub fn find(id: &str) -> Option<&'static Spec> {
    all().iter().find(|s| s.id == id)
}

impl Spec {
    /// The package for this machine, if there is one.
    pub fn artifact_here(&self) -> Option<&Artifact> {
        self.artifacts
            .iter()
            .find(|a| a.os == std::env::consts::OS && a.arch == std::env::consts::ARCH)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_spec_parses_and_pins_its_package() {
        assert!(!all().is_empty());
        for spec in all() {
            assert!(!spec.artifacts.is_empty(), "{}", spec.id);
            for a in &spec.artifacts {
                assert_eq!(a.sha256.len(), 64, "{}", spec.id);
                assert!(a.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
                assert!(a.url.starts_with("https://"), "{}", spec.id);
                assert!(a.signer.is_some(), "{} has no signer to check", spec.id);
                // What is carried over stays inside the payload.
                for p in a.programs.iter().chain(&a.data).chain([&a.libraries]) {
                    assert!(!p.starts_with('/') && !p.contains(".."), "{p}");
                }
            }
        }
    }
}
