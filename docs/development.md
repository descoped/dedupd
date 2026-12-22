---
title: "Development"
description: "Building and testing dedupd: requirements, commands and code layout."
---

# Development

## Requirements

- macOS 26 on Apple silicon, with the working folder on APFS. The tests create real clones in a temp folder.
- A current Rust toolchain (the workspace uses the 2024 edition).
- For the app: Xcode, and `brew install xcodegen swiftlint just`.

## Checks

```sh
just check        # Rust: formatting, clippy with warnings as errors, every test
just app-check    # the app: SwiftLint strict, build, unit tests
```

`just` alone lists every recipe. Single tests:

```sh
cargo test -p dedupd-core --test pull          # adopt, pull, maintain
cargo test -p dedupd-server --test frontends   # what clients ask the front ends
cargo test -p dedupd-core --test audit         # the safety check
cargo test -p dedupd-provider-huggingface tests::parses_link_header
```

The tests use a mock Hugging Face and scratch app folders. They never touch `~/.dedupd` or your apps' folders.

The parsers of GGUF headers, safetensors headers and chat templates handle untrusted input. They bound every count and
length before allocation, use checked arithmetic and read a header up to a fixed limit. The tests run them on thousands
of corrupted copies of valid files. They were also run on 583 files from 204 popular repositories: 569 had no finding, 9
had a caution, and 5 could not be read because the models are gated. Coverage-guided fuzzing is planned.

`just app-uitest` drives the app's window on canned daemons and takes the pictures used in these pages. It takes
over the screen while it runs. `just app-screenshots` exports the pictures to `macos-app/build/screenshots`.

The same tests can be run on GitHub's machines instead, started by hand with
`gh workflow run uitest.yml --ref <branch>`; the pictures are the run's artifact.
The workflow first gives that machine a screen the app's window fits on (`macos-app/scripts/runner-screen.swift`).

## Running a build with a scratch home

Never run a development build against your real home. Use a scratch home with a `config.toml` that sets
`bionic_models`, `ollama_models`, `hf_cache`, `modelscope` under `[caches]`, `listen` and `archive` to scratch folders:

```sh
target/release/dedupd --home <scratch> status
target/release/dedupd --home <scratch> serve
```

`--hf-endpoint` (or `DEDUPD_HF_ENDPOINT`) sends upstream calls somewhere else. `dedupd daemon install --label <other>`
installs the agent under another label for a trial. A small model for testing:
`bartowski/SmolLM2-135M-Instruct-GGUF` (105 MB).

## Layout

A Cargo workspace and a SwiftUI app.

| Path | Contents |
|---|---|
| `crates/dedupd-provider` | The interface of a model source (`Provider`) and the types it answers in, with the checks on names and the pacing of requests. |
| `crates/dedupd-provider-huggingface` | Hugging Face behind that interface, with its token and account. |
| `crates/dedupd-provider-modelscope` | ModelScope behind that interface. |
| `crates/dedupd-core` | The library: the store, the database, downloads and the queue, the three placers, app profiles, the archive disk, maintenance. No HTTP server. |
| `crates/dedupd-server` | The daemon's HTTP side: the Hugging Face Hub API, the Ollama registry API, the control API under `/dedupd/v1`, and the background pass. |
| `crates/dedupd-api` | The control API's types: what each request sends and each answer holds, shared by the daemon, the command and the client. |
| `crates/dedupd-client` | A small blocking client for the control API, exported to Swift through UniFFI with the types of `dedupd-api`. |
| `crates/dedupd` | The `dedupd` command. It picks the model sources that are built in (`src/providers.rs`). |
| `macos-app` | The menu bar app. `project.yml` (XcodeGen) is the source of truth; the Xcode project is generated. |
| `spikes` | Standalone Python scripts that proved the protocol behaviour before the Rust code existed. Evidence, not product code. |

The app talks to the daemon only through `crates/dedupd-client`. It never opens the store or the database.

`.claude/CLAUDE.md` is the long form: the invariants, the protocol rules that are easy to get wrong, and what
each module does.

## Invariants

- A weights file in the store is never changed. Its sha256 is the Hub's `lfs.oid`, the Ollama layer digest and the
  Hugging Face cache's blob name, so one store can serve every app.
- Placement is by clones. No symlinks, no hard links, no copies.
- Nothing is deleted without the owner's explicit confirmation (`--yes` in a script).
- A Hugging Face token goes to Hugging Face only, never to a download server.
- User input is untrusted. The app parses it in one place (`ModelSpec`), and the daemon checks
  a model's name again before it asks Hugging Face.
- The database has one flat schema and no migrations. When the schema changes, the number is raised and the old
  database is removed; the next scan adopts the models again from the app folders.

## Releases

A build that is not a release says so in its version, with the commit it was made from: `0.8.0-dev+0ec5b24`. The
app, the daemon and `dedupd --version` show it.

One version number, `version` in the workspace `Cargo.toml`, is the daemon's and the app's; the app's version and
build number are synced from it.

A release is built on GitHub's machines by `.github/workflows/release.yml`, from a pushed tag `v<version>`. The
workflow runs `macos-app/scripts/release.sh`: a Release build signed with Developer ID, notarised by Apple, in a
disk image, and the signed update feed (`appcast.xml`) that installed copies read. The certificate, the notary key
and the update key are secrets of the GitHub organisation.

Each release:

1. Raise `version` in `Cargo.toml` and write `macos-app/release-notes/<version>.md`. Merge both to `main`.
2. Optionally, a dry run: Actions > Release > Run workflow builds and signs without publishing anything (tick
   "notarise" to send it to Apple too); what it built is kept as the run's artifacts.
3. On `main`, run `just release-tag`: the last version check, then it tags `v<version>` and pushes the tag.
4. Publish the draft release the workflow makes. From then on, installed copies offer the new version.

The last version check, which `just app-release-check` runs alone, refuses a release when:

- the version is not three numbers;
- the version is not greater than the latest published release;
- the tag already exists (for the workflow: the tag does not name the version and the commit being built);
- the working tree has changes, or the commit is not on `main`;
- `macos-app/release-notes/<version>.md` is missing;
- the notes of an earlier tagged version differ from what its tag holds;
- the app does not contain the update key.

Each file of a release carries a build attestation, which says that the release workflow built it:

```sh
gh attestation verify <file> -R descoped/dedupd --signer-workflow descoped/dedupd/.github/workflows/release.yml
```

The same release can be made on a Mac that holds the certificate, the notary credential and the update key:
`just app-release` builds and notarises, `just app-publish` tags and makes the GitHub release.
`just app-package` does everything short of sending it to Apple, for checking.

## Packaging without ModelScope

An organisation that does not allow ModelScope can package the app with Hugging Face as its only model source:

```sh
just app-package huggingface
```

This makes `macos-app/build/release/dedupd-<version>-without-modelscope-not-notarised.dmg`. Notarise the image before
anyone uses it (below): macOS blocks an app that is not notarised on other Macs. The app, the `dedupd`
command and the daemon in it are compiled without ModelScope's client, addresses and name. The script searches every
file of the app for the name and fails if it finds one.

- Discover has no Source menu, and `modelscope.cn` is an unknown host in the app, the command and the control API.
- The app does not check for updates. The public update feed holds the build with every source, so an update from it
  would add ModelScope. New versions are packaged the same way.
- Models that another build of dedupd downloaded from ModelScope stay in the library and in the apps. This build
  cannot download or activate them.

To sign with another team's Developer ID, set `DEVELOPMENT_TEAM` in `macos-app/Local.xcconfig` (copy
`Local.xcconfig.example`). Notarise the disk image with that team's account:

```sh
xcrun notarytool submit <disk image> --keychain-profile <profile> --wait
xcrun stapler staple <disk image>
```

Signing with another team's certificate has not been tested.

The command alone is built with `cargo build --release -p dedupd --no-default-features`. Each optional source is a
cargo feature of the crate `dedupd`; `DEDUPD_SOURCES` selects them for the app's build scripts
(`macos-app/scripts/sources.sh`).

## Adding a model source

A model source is a crate that implements `Provider` of `crates/dedupd-provider`: it resolves a branch to a commit, lists
the files with their hashes, gives the address of each file, describes a model and searches. The core and the daemon
depend on the interface and not on a source's crate. The Hub API and the Ollama registry that dedupd serves to other
programs are in `crates/dedupd-server` and pass on to Hugging Face.

1. Write the crate `dedupd-provider-<name>`. Its `Source` states the name, the host, the addresses of its API and its
   pages, and the orders a search can have. `crates/dedupd-provider-modelscope` is an example. If the source's own tools
   keep a cache that is not the Hugging Face cache, `Source::cache` describes it: its name, the tools, the folder and
   its layout (`CacheLayout`). It then appears as an app. One source in a build can have such a cache.
2. Add it to `crates/dedupd` as an optional dependency with a cargo feature, and to the list in `src/providers.rs`.

The app needs no change: the daemon gives it the list of sources with the list of apps (`GET apps`), and the name of a
source's cache with it. A model from the
source is named `host/org/name`.

## Continuous integration

`.github/workflows/ci.yml` runs `just check` on macOS for pull requests and pushes to `main`. The app is checked
on the developer's Mac, because its debug build is signed with a development certificate. Releases are built by
`release.yml` (above).

## Website

[dedupd.com](https://dedupd.com) is built from `site/` and published to GitHub Pages by `.github/workflows/pages.yml`.
Its pages are in `site/content`, written for the users of the app. The files in `docs/` are the technical reference and
are read on GitHub; the site links to them. `site/README.md` describes how to write a page and build the site.
