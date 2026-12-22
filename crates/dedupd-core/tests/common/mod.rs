//! Support shared by the integration tests of this crate and of the server
//! crate, which includes this file by path.
#![allow(dead_code)]

use dedupd_core::Home;
use dedupd_core::db::Db;
use dedupd_core::engine::Engine;
use dedupd_core::fetch::Fetcher;
use dedupd_core::place::AppDirs;
use dedupd_core::store::Store;
use dedupd_provider::governor::Governor;
use dedupd_provider::{Provider, Providers};
use dedupd_provider_huggingface::HuggingFace;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use wiremock::{Request, Respond, ResponseTemplate};

pub const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
pub const REPO: &str = "org/Repo-GGUF";
/// The part size test engines download with.
pub const PART_SIZE: u64 = 100_000;

pub fn sha256(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// A valid GGUF file of exactly `len` bytes (a multiple of 4): one F32
/// tensor that fills it, with a pattern for data. The audit refuses a file
/// named `.gguf` that is not one.
pub fn gguf(len: usize) -> Vec<u8> {
    assert!(len.is_multiple_of(4), "a GGUF test file is whole floats");
    let mut head = b"GGUF".to_vec();
    head.extend(3u32.to_le_bytes());
    head.extend(1u64.to_le_bytes());
    head.extend(0u64.to_le_bytes());
    head.extend(1u64.to_le_bytes());
    head.extend(b"w");
    head.extend(1u32.to_le_bytes());
    let dims_at = head.len();
    head.extend(0u64.to_le_bytes());
    head.extend(0u32.to_le_bytes());
    head.extend(0u64.to_le_bytes());
    let start = head.len().next_multiple_of(32);
    let floats = (len - start) / 4;
    head[dims_at..dims_at + 8].copy_from_slice(&(floats as u64).to_le_bytes());
    head.resize(start, 0);
    head.extend((0..floats * 4).map(|i| (i % 251) as u8));
    assert_eq!(head.len(), len);
    head
}

/// The id git gives `bytes` as a blob.
pub fn git_oid(bytes: &[u8]) -> String {
    use sha1::Sha1;
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", bytes.len()).as_bytes());
    h.update(bytes);
    hex::encode(h.finalize())
}

/// Serves a body and honours `Range` (`bytes=N-` and `bytes=N-M`), as the
/// Hub's CDN does.
pub struct Ranged(pub Vec<u8>);

impl Respond for Ranged {
    fn respond(&self, req: &Request) -> ResponseTemplate {
        let spec = req
            .headers
            .get("range")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("bytes="))
            .and_then(|v| v.split_once('-'));
        match spec {
            Some((a, b)) => {
                let start: usize = a.parse().unwrap();
                // A range past the end is cut to it, as the Hub's CDN does.
                let end: usize = b.parse().unwrap_or(self.0.len() - 1).min(self.0.len() - 1);
                ResponseTemplate::new(206)
                    .insert_header(
                        "content-range",
                        format!("bytes {start}-{end}/{}", self.0.len()).as_str(),
                    )
                    .set_body_bytes(self.0[start..=end].to_vec())
            }
            None => ResponseTemplate::new(200).set_body_bytes(self.0.clone()),
        }
    }
}

/// An engine on `home` that asks `endpoint`, with scratch app folders under
/// `apps`.
pub fn engine(home: &Home, endpoint: &str, apps: &Path, archive: Option<Home>) -> Arc<Engine> {
    engine_with_token(home, endpoint, apps, archive, None)
}

/// A Mac that is no one's: what a test's models are judged against.
pub fn test_machine() -> dedupd_api::app::Machine {
    dedupd_core::machine::machine("Apple M4".into(), 34_359_738_368, 22_906_503_168)
}

/// The same engine, holding a Hugging Face token of its own.
pub fn engine_with_token(
    home: &Home,
    endpoint: &str,
    apps: &Path,
    archive: Option<Home>,
    token: Option<&str>,
) -> Arc<Engine> {
    engine_built(
        home,
        endpoint,
        apps,
        archive,
        token,
        Arc::new(dedupd_core::scan::Off),
    )
}

/// The same engine, with a virus scanner.
pub fn engine_with_scanner(
    home: &Home,
    endpoint: &str,
    apps: &Path,
    scanner: Arc<dyn dedupd_core::scan::Scanner>,
) -> Arc<Engine> {
    engine_built(home, endpoint, apps, None, None, scanner)
}

fn engine_built(
    home: &Home,
    endpoint: &str,
    apps: &Path,
    archive: Option<Home>,
    token: Option<&str>,
    scanner: Arc<dyn dedupd_core::scan::Scanner>,
) -> Arc<Engine> {
    let token = token.map(str::to_string);
    // Small parts and short waits, so a test file of a few hundred kilobytes
    // goes through the same paths as a model of many gigabytes.
    let governor = Governor::new(8, 0);
    let hub = HuggingFace::new(endpoint, token).unwrap();
    let mut providers = Providers::default();
    providers.push(hub.with_governor(governor.clone()));
    Arc::new(Engine {
        db: Mutex::new(Db::open(&home.db_path()).unwrap()),
        store: Store::open(home).unwrap().with_archive(archive),
        fetcher: Fetcher::new(providers.clone())
            .unwrap()
            .with_governor(governor.clone())
            .with_tuning(PART_SIZE, Duration::from_millis(20)),
        providers,
        dirs: AppDirs::under(apps),
        machines: vec![test_machine()],
        fit_limits: Mutex::new(Default::default()),
        governor,
        scanner,
        engines: Arc::new(dedupd_core::scan::engine::Engines::searching(
            home.root().join("scanners"),
            Vec::new(),
        )),
    })
}

/// Hugging Face at `endpoint` as the only source, asked without a token.
pub fn hugging_face(endpoint: String) -> Providers {
    let mut providers = Providers::default();
    providers.push(HuggingFace::new(endpoint, None).unwrap());
    providers
}

/// The same engine, which also downloads from `provider`'s site. Its fetcher
/// is not told of it, so this is for a site that takes no token. The cache
/// of the site's tools is beside the apps' folders.
pub fn with_provider(engine: Arc<Engine>, provider: impl Provider + 'static) -> Arc<Engine> {
    let mut engine = Arc::into_inner(engine).expect("an engine that is not in use yet");
    engine.providers.push(provider);
    let apps = engine.dirs.apps.parent().expect("a folder").to_path_buf();
    engine.dirs = engine
        .dirs
        .with_cache_under(&apps, &engine.providers.sources());
    Arc::new(engine)
}

/// The manifest Hugging Face's registry would generate for a model with
/// this config layer, weights and template.
pub fn ollama_manifest(config: &[u8], weights: &[u8], template: &[u8]) -> String {
    let layer = |media_type: &str, body: &[u8]| {
        json!({
            "mediaType": media_type,
            "digest": format!("sha256:{}", sha256(body)),
            "size": body.len(),
        })
    };
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
        "config": layer("application/vnd.docker.container.image.v1+json", config),
        "layers": [
            layer("application/vnd.ollama.image.model", weights),
            layer("application/vnd.ollama.image.template", template),
        ]
    })
    .to_string()
}
