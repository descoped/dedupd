//! Installing an engine: fetch the package, check it, unpack it, carry the
//! needed files into the engine's own folder, sign the programs for this
//! Mac and try them once.
//!
//! Only tools every Mac has are used (`pkgutil`, `codesign`), by their
//! absolute paths with a cleared environment, and their arguments are a
//! list, never a shell line. The package's installer scripts are never run:
//! `pkgutil --expand-full` only unpacks it.

use std::ffi::OsStr;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result, anyhow, bail};
use dedupd_api::scanner::{Stage, WorkKind};
use sha2::{Digest, Sha256};

use super::spec::{Artifact, Spec};
use super::{Engines, Marker};

const PKGUTIL: &str = "/usr/sbin/pkgutil";
const CODESIGN: &str = "/usr/bin/codesign";
/// How long a chunk of the package may take to arrive.
const STALL: Duration = Duration::from_secs(60);

impl Engines {
    /// Install the engine: download, check, unpack, prepare, fetch its
    /// signatures. Runs for minutes; the state is [`Engines::work`].
    ///
    /// If the signatures cannot be fetched the engine stays installed and
    /// the error says so; the daemon tries again.
    pub async fn install(self: &Arc<Self>, id: &str) -> Result<()> {
        let spec = self.spec(id)?.clone();
        let artifact = spec
            .artifact_here()
            .ok_or_else(|| anyhow!("{} has no build for this Mac", spec.name))?
            .clone();
        self.begin(id, WorkKind::Install, Stage::Downloading)?;
        let result = self.install_files(&spec, &artifact).await;
        let result = match result {
            Ok(()) => self.fetch_signatures(id).await.with_context(|| {
                format!(
                    "{} is installed, but its signatures could not be fetched; dedupd tries again",
                    spec.name
                )
            }),
            Err(e) => Err(e),
        };
        self.end(&result);
        result
    }

    async fn install_files(self: &Arc<Self>, spec: &Spec, artifact: &Artifact) -> Result<()> {
        let work = self.root.join(format!(".work-{}", spec.id));
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(&work).with_context(|| format!("making {}", work.display()))?;
        let result = self.install_in(spec, artifact, &work).await;
        // What was left of the package and of the unpacking is not wanted.
        let _ = std::fs::remove_dir_all(&work);
        result
    }

    async fn install_in(
        self: &Arc<Self>,
        spec: &Spec,
        artifact: &Artifact,
        work: &Path,
    ) -> Result<()> {
        let package = work.join("package.pkg");
        let got = self.download(artifact, &package).await?;
        if got != artifact.sha256 {
            bail!(
                "The package for {} is not the one dedupd expects (it has the hash {got}, not {}). \
                 It was not installed.",
                spec.name,
                artifact.sha256
            );
        }
        self.stage(Stage::Checking, 0, 0);
        let (id, signer) = (spec.id.clone(), artifact.signer.clone());
        let pkg = package.clone();
        blocking(move || check_signature(&pkg, signer.as_deref()))
            .await
            .with_context(|| format!("checking the signature of the package of {id}"))?;
        self.stage(Stage::Unpacking, 0, 0);
        let expanded = work.join("expanded");
        let (pkg, dest) = (package.clone(), expanded.clone());
        blocking(move || unpack(&pkg, &dest)).await?;
        let _ = std::fs::remove_file(&package);
        self.stage(Stage::Preparing, 0, 0);
        let built = work.join("engine");
        let (artifact, version, sha) = (artifact.clone(), spec.version.clone(), got);
        let target = built.clone();
        blocking(move || {
            assemble(&artifact, &expanded, &target)?;
            prepare(&artifact, &target)?;
            let marker = Marker {
                version,
                sha256: sha,
                installed_at: crate::now(),
            };
            std::fs::write(
                target.join("engine.json"),
                serde_json::to_vec_pretty(&marker)?,
            )?;
            Ok(())
        })
        .await?;
        let (me, id) = (self.clone(), spec.id.clone());
        blocking(move || me.swap_in(&id, &built)).await
    }

    /// Put the prepared folder where the engine lives. Signatures already
    /// fetched stay, so a reinstall does not fetch them again.
    fn swap_in(&self, id: &str, built: &Path) -> Result<()> {
        self.stop(id);
        let layout = self.layout(id);
        let old = layout.dir().to_path_buf();
        let keep = old.join("db");
        if keep.is_dir() {
            let _ = std::fs::remove_dir_all(built.join("db"));
            std::fs::rename(&keep, built.join("db")).context("keeping the signatures")?;
        }
        if old.exists() {
            std::fs::remove_dir_all(&old).with_context(|| format!("removing {}", old.display()))?;
        }
        std::fs::rename(built, &old).with_context(|| format!("moving into {}", old.display()))?;
        Ok(())
    }

    /// Fetch the package to `to`, hashing it as it arrives; returns its
    /// sha256. Nothing is read from it before the hash has been compared.
    async fn download(&self, artifact: &Artifact, to: &Path) -> Result<String> {
        use tokio::io::AsyncWriteExt;
        let client = reqwest::Client::builder()
            .user_agent(concat!("dedupd/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(30))
            .build()?;
        let mut response = client
            .get(&artifact.url)
            .send()
            .await
            .with_context(|| format!("asking {}", artifact.url))?;
        if !response.status().is_success() {
            bail!("{} answered {}", artifact.url, response.status());
        }
        let total = artifact.size;
        let mut file = tokio::fs::File::create(to).await?;
        let mut hash = Sha256::new();
        let (mut done, mut shown) = (0u64, Instant::now());
        loop {
            let chunk = tokio::time::timeout(STALL, response.chunk())
                .await
                .map_err(|_| anyhow!("the download stopped coming in"))??;
            let Some(chunk) = chunk else { break };
            done += chunk.len() as u64;
            // A package larger than it was said to be is not read on.
            if done > artifact.size {
                bail!("The package is larger than expected; it was not installed.");
            }
            hash.update(&chunk);
            file.write_all(&chunk).await?;
            if shown.elapsed() > Duration::from_millis(250) {
                self.stage(Stage::Downloading, done, total);
                shown = Instant::now();
            }
        }
        file.flush().await?;
        self.stage(Stage::Downloading, done, total);
        Ok(hex::encode(hash.finalize()))
    }
}

/// Run blocking work off the async runtime.
async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|e| anyhow!("the work stopped: {e}"))?
}

/// A tool of the system, with nothing of the caller's environment.
pub(super) fn tool<S: AsRef<OsStr>>(program: &str, args: &[S]) -> Result<std::process::Output> {
    Command::new(program)
        .args(args)
        .env_clear()
        .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
        .stdin(std::process::Stdio::null())
        .output()
        .with_context(|| format!("running {program}"))
}

/// The package must be signed by its maker, as `pkgutil` reports it.
/// `signer` is unset only in tests.
fn check_signature(package: &Path, signer: Option<&str>) -> Result<()> {
    let Some(signer) = signer else {
        return Ok(());
    };
    let out = tool(
        PKGUTIL,
        &[OsStr::new("--check-signature"), package.as_os_str()],
    )?;
    let text = String::from_utf8_lossy(&out.stdout);
    let signed = text.contains("signed by a developer certificate issued by Apple");
    if !out.status.success() || !signed || !text.contains(signer) {
        bail!("The package is not signed by {signer}. It was not installed.");
    }
    Ok(())
}

fn unpack(package: &Path, dest: &Path) -> Result<()> {
    let out = tool(
        PKGUTIL,
        &[
            OsStr::new("--expand-full"),
            package.as_os_str(),
            dest.as_os_str(),
        ],
    )?;
    if !out.status.success() {
        bail!(
            "unpacking the package failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(())
}

/// The folders of the unpacked package that hold the payload.
fn payload_roots(expanded: &Path, payload: &str) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(expanded) else {
        return Vec::new();
    };
    // A package of several components holds each in a folder of its own; a
    // single component holds its payload at the top.
    let mut roots: Vec<PathBuf> = read
        .flatten()
        .map(|e| e.path().join("Payload").join(payload))
        .chain([expanded.join("Payload").join(payload)])
        .filter(|p| p.is_dir())
        .collect();
    roots.sort();
    roots
}

fn find_in(roots: &[PathBuf], relative: &str) -> Result<PathBuf> {
    roots
        .iter()
        .map(|r| r.join(relative))
        .find(|p| p.exists())
        .ok_or_else(|| anyhow!("the package does not hold {relative}"))
}

/// Carry the programs, libraries and data into `target`.
fn assemble(artifact: &Artifact, expanded: &Path, target: &Path) -> Result<()> {
    let roots = payload_roots(expanded, &artifact.payload);
    if roots.is_empty() {
        bail!("the package does not hold {}", artifact.payload);
    }
    for program in &artifact.programs {
        let from = find_in(&roots, program)?;
        let to = target.join(program);
        std::fs::create_dir_all(to.parent().unwrap_or(target))?;
        std::fs::copy(&from, &to).with_context(|| format!("copying {program}"))?;
    }
    let libs = find_in(&roots, &artifact.libraries)?;
    let to_libs = target.join(&artifact.libraries);
    std::fs::create_dir_all(&to_libs)?;
    for entry in std::fs::read_dir(&libs)?.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.ends_with(".dylib") {
            continue;
        }
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            // A library's own versioned name, never a way out of the folder.
            let link = std::fs::read_link(entry.path())?;
            let plain = link.components().count() == 1 && link.file_name().is_some();
            if !plain {
                bail!("the library {name} links outside its folder");
            }
            std::os::unix::fs::symlink(&link, to_libs.join(&*name))?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), to_libs.join(&*name))
                .with_context(|| format!("copying {name}"))?;
        }
    }
    for data in &artifact.data {
        let from = find_in(&roots, data)?;
        let to = target.join(
            Path::new(data)
                .file_name()
                .ok_or_else(|| anyhow!("{data} has no name"))?,
        );
        copy_tree(&from, &to)?;
    }
    for dir in ["db", "run", "tmp"] {
        std::fs::create_dir_all(target.join(dir))?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)?.flatten() {
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
    } else {
        std::fs::copy(from, to)?;
    }
    Ok(())
}

/// The environment an engine's programs run in: the engine's own
/// libraries and certificates, and no more.
pub(super) fn environment(dir: &Path) -> Vec<(&'static str, PathBuf)> {
    vec![
        ("DYLD_LIBRARY_PATH", dir.join("lib")),
        ("CVD_CERTS_DIR", dir.join("certs")),
        ("HOME", dir.to_path_buf()),
        ("TMPDIR", dir.join("tmp")),
    ]
}

/// Sign the programs for this Mac and run each once.
///
/// The maker's own signature has the hardened runtime on, under which macOS
/// ignores the library path; signing again without it (ad hoc, for this
/// Mac only) lets the programs find the libraries beside them. The package
/// itself was checked against its maker's signature and its hash before.
fn prepare(artifact: &Artifact, target: &Path) -> Result<()> {
    // Even `--version` reads a settings file.
    super::clamd::write_configs(&super::Layout::at(target.to_path_buf()))?;
    for program in &artifact.programs {
        let path = target.join(program);
        let out = tool(
            CODESIGN,
            &[
                OsStr::new("--force"),
                OsStr::new("-s"),
                OsStr::new("-"),
                path.as_os_str(),
            ],
        )?;
        if !out.status.success() {
            bail!(
                "signing {program} for this Mac failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        let mut command = Command::new(&path);
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        command
            .current_dir(target)
            .args(["--config-file", &format!("{name}.conf"), "--version"])
            .env_clear()
            .env("PATH", "/usr/bin:/bin")
            .stdin(std::process::Stdio::null());
        for (key, value) in environment(target) {
            command.env(key, value);
        }
        let out = command
            .output()
            .with_context(|| format!("running {program}"))?;
        if !out.status.success() {
            let mut why = String::from_utf8_lossy(&out.stderr).trim().to_string();
            if why.is_empty() {
                why = String::from_utf8_lossy(&out.stdout).trim().to_string();
            }
            let _ = std::io::stderr().flush();
            bail!("{program} does not run on this Mac: {why}");
        }
    }
    Ok(())
}
