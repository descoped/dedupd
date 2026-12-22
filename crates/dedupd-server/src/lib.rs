//! The local HTTP front ends: the Hugging Face Hub API and the Ollama
//! registry API on one port, answered from the store and the archive, with
//! everything else passed through to Hugging Face.

pub mod access;
mod answer;
mod consent;
mod control;
pub mod daemon;
mod discover;
mod favorites;
mod files;
mod hubapi;
mod moves;
mod proxy;
mod registry;

use anyhow::Context;
use axum::Router;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, Method, StatusCode, header};
use axum::response::Response;
use dedupd_core::Home;
use dedupd_core::config::Config;
use dedupd_core::engine::Engine;
use dedupd_core::pull::preflight::{self, Source};
use dedupd_core::queue::Queue;
use dedupd_provider::HubApi;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;

/// Seconds since the epoch, the one clock for what the daemon writes down.
pub(crate) fn epoch() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

/// Take a lock, also after a task panicked while it held it. Every lock of
/// this crate guards a value that is whole after each step taken under it
/// (a map that is added to or removed from, a flag, a report that is
/// replaced), so what is there is still good; a daemon that refused every
/// later request over one fault would be the worse answer.
pub(crate) fn held<T>(lock: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    lock.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

pub struct Server {
    pub engine: Arc<Engine>,
    pub config: Config,
    pub home: Home,
    /// Branch and tag names resolved recently, and the asking under way, so
    /// a burst of requests for one model asks upstream once.
    pub(crate) refs: hubapi::Refs,
    /// Large files being put together from what clients download through us.
    pub(crate) assemblies: files::Assemblies,
    /// The downloads the daemon is doing or has been asked to do.
    pub queue: Arc<Queue>,
    /// What the background pass remembers between rounds.
    pub(crate) passes: daemon::PassState,
    /// The store check the owner asked for, or the scheduled one.
    pub(crate) check: Mutex<dedupd_api::daemon::StoreCheck>,
    /// The archive or restore of one model that is running, or the last one.
    pub(crate) moving: watch::Sender<Option<dedupd_api::moves::ModelMove>>,
    /// Held while a job is added to the queue and while a move starts, so
    /// neither begins for a model the other has just begun with.
    pub(crate) starting: Mutex<()>,
    /// Counts up whenever what the store or the apps hold has changed.
    library: watch::Sender<u64>,
    /// Answers from the provider's search, kept for a few minutes.
    pub(crate) searches: Mutex<HashMap<String, (Instant, dedupd_provider::Page)>>,
    /// The favorites file, and the reading of the likes on Hugging Face.
    pub(crate) favorites: favorites::State,
    /// What the Hub said yes to lately, for layers that are not open to all.
    pub(crate) permits: registry::Permits,
    /// What the audit found in files the front ends are asked for, by the
    /// file's key, so a file is looked at once. Only findings that stop a
    /// model are kept; a clean file is an empty list.
    audits: Mutex<HashMap<String, Vec<dedupd_api::audit::Finding>>>,
    /// One look at a time for a key: the parts of a layer that Ollama asks
    /// for at once share the first look.
    looking: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// When a look at a key last failed, so a provider that cannot be
    /// reached is not asked again, and the failure not logged again, for a
    /// minute.
    unlooked: Mutex<HashMap<String, Instant>>,
    /// Seconds since the epoch when this daemon started.
    pub started_at: i64,
    /// What a caller of `/dedupd/v1` must send; made when the daemon starts.
    pub caller: access::CallerToken,
    /// Requests for the owner's signature that wait for it.
    pub(crate) consents: consent::Requests,
    /// Held while a key is enrolled, so two callers at once cannot both be
    /// the first.
    pub(crate) enrolling: Mutex<()>,
    /// Cancelled when the daemon is stopping; ends the long-lived answers.
    pub shutdown: CancellationToken,
    /// Set when the daemon was asked to start again after stopping.
    restart: AtomicBool,
}

impl Server {
    /// Open the daemon's state. Downloads that were going when the daemon
    /// last stopped continue from here, so this needs a running runtime.
    pub fn new(engine: Arc<Engine>, config: Config, home: Home) -> anyhow::Result<Arc<Self>> {
        // Partly assembled files from an earlier run cannot be continued:
        // which ranges they hold was only known in memory.
        if let Ok(dir) = std::fs::read_dir(home.tmp_dir()) {
            for entry in dir.flatten() {
                if entry.file_name().to_string_lossy().ends_with(".asm") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        // Copies cut short by a stop part of the way, here and on the
        // archive disk.
        engine.store.clear_leftovers();
        dedupd_core::ollama_mlx::clear_leftovers(&engine.dirs);
        let caller = access::CallerToken::issue(&home)
            .context("making the token that callers of the control API send")?;
        let queue = Queue::open(engine.clone())?;
        let server = Arc::new(Self {
            engine,
            config,
            home,
            caller,
            consents: Default::default(),
            enrolling: Mutex::default(),
            refs: Default::default(),
            assemblies: Default::default(),
            queue,
            passes: daemon::PassState::default(),
            check: Mutex::new(dedupd_api::daemon::StoreCheck::default()),
            moving: watch::Sender::new(None),
            starting: Mutex::new(()),
            library: watch::Sender::new(0),
            searches: Mutex::new(HashMap::new()),
            started_at: epoch(),
            favorites: Default::default(),
            permits: Default::default(),
            audits: Default::default(),
            looking: Default::default(),
            unlooked: Default::default(),
            shutdown: CancellationToken::new(),
            restart: AtomicBool::new(false),
        });
        // A finished job put files into apps, so whoever follows the daemon
        // is told at once: the pass below says so only when it finds
        // something to do itself, and after activating a model that is
        // already stored it finds nothing. The daemon also keeps the archive
        // disk current after its own downloads, as the command line does
        // after its.
        let weak = Arc::downgrade(&server);
        server.queue.on_placed(move || {
            if let Some(server) = weak.upgrade() {
                server.touch();
                tokio::spawn(async move {
                    match daemon::pass(&server).await {
                        Ok(done) => daemon::say(&server, &done.errors),
                        Err(e) => eprintln!("dedupd: the pass after a download failed: {e:#}"),
                    }
                });
            }
        });
        server.queue.start();
        Ok(server)
    }

    /// Say that what the store or the apps hold has changed, so whoever is
    /// watching looks again.
    pub fn touch(&self) {
        self.library.send_modify(|v| *v += 1);
    }

    pub(crate) fn library_changes(&self) -> watch::Receiver<u64> {
        self.library.subscribe()
    }

    /// Stop serving, and have the process start again afterwards.
    pub fn ask_restart(&self) {
        self.restart.store(true, Ordering::Relaxed);
        self.shutdown.cancel();
    }

    /// Whether `ask_restart` was called.
    pub fn restart_asked(&self) -> bool {
        self.restart.load(Ordering::Relaxed)
    }

    /// Forget which commits branch names were last seen at, and what the
    /// Hub said yes to lately, so the next request asks upstream again.
    pub fn forget_refs(&self) {
        self.permits.clear();
        self.refs.clear();
    }

    /// Drop the assemblies no part has written to for `idle`, with their
    /// files. Returns how many went.
    pub fn drop_idle_assemblies(&self, idle: std::time::Duration) -> usize {
        self.assemblies.drop_idle(idle)
    }

    /// How many files are being put together now.
    pub fn assemblies_open(&self) -> usize {
        self.assemblies.open()
    }

    /// Do work that waits for the database or reads files, off the threads
    /// that answer requests: the database is one connection behind a lock
    /// that a queue job, the background pass or a backup can hold for a
    /// while. A panic in the work is the caller's, as if it ran here.
    pub(crate) async fn off<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Engine) -> T + Send + 'static,
    ) -> T {
        let engine = self.engine.clone();
        match tokio::task::spawn_blocking(move || work(&engine)).await {
            Ok(done) => done,
            Err(e) => std::panic::resume_unwind(e.into_panic()),
        }
    }

    /// Start work nobody waits for. It ends with the daemon, and says in
    /// the log itself what it could not do.
    pub(crate) fn background(&self, work: impl Future<Output = ()> + Send + 'static) {
        let stopping = self.shutdown.clone();
        tokio::spawn(async move {
            tokio::select! {
                () = stopping.cancelled() => {}
                () = work => {}
            }
        });
    }
}

impl Server {
    /// The site behind the Hub's API and its Ollama registry. For the routes
    /// that serve those: `handle` answers them only when there is one.
    pub(crate) fn hub(&self) -> &dyn HubApi {
        let hub = self.engine.providers.hub();
        hub.expect("handle() refuses these routes in a build without a Hub")
    }

    /// Whether what is kept of `repo` may be answered without the Hub's
    /// yes: the Hub's info kept for its `main` says it is neither gated nor
    /// private. A model with no info kept, or info that cannot be read,
    /// counts as restricted, since nothing says this client may have it.
    /// The one rule for every front end.
    pub(crate) async fn known_open(&self, repo: &str) -> bool {
        self.archived(repo, "main")
            .await
            .is_some_and(|snap| !hubapi::restricted(&snap.info_json))
    }
}

pub fn router(server: Arc<Server>) -> Router {
    Router::new().fallback(handle).with_state(server)
}

/// How long answers under way get to finish once the daemon was told to
/// stop. A model being downloaded through the daemon can take an hour; the
/// client asks for the rest again, from the daemon that starts next.
const LAST_ANSWERS: std::time::Duration = std::time::Duration::from_secs(10);

/// Serve until the listener fails or `shutdown` resolves.
pub async fn serve(
    server: Arc<Server>,
    listener: tokio::net::TcpListener,
    shutdown: impl Future<Output = ()> + Send + 'static,
) -> anyhow::Result<()> {
    let stopping = server.shutdown.clone();
    let told = server.shutdown.clone();
    let engines = server.engine.engines.clone();
    let serving = axum::serve(listener, router(server)).with_graceful_shutdown(async move {
        tokio::select! {
            _ = shutdown => {}
            _ = stopping.cancelled() => {}
        }
        // The event streams end here; without that the server would
        // wait for them for ever.
        stopping.cancel();
    });
    tokio::select! {
        served = serving => served?,
        () = async {
            told.cancelled().await;
            tokio::time::sleep(LAST_ANSWERS).await;
        } => eprintln!("dedupd: stopping with answers still under way"),
    }
    // A scanning engine is the daemon's sidecar: it stops with it.
    let _ = tokio::task::spawn_blocking(move || engines.stop_all()).await;
    Ok(())
}

/// One request as the handlers see it.
#[derive(Clone)]
pub(crate) struct Call {
    pub method: Method,
    pub path: String,
    pub query: Option<String>,
    pub headers: HeaderMap,
    pub body: axum::body::Bytes,
    /// `http://host:port` as the client addressed us; links we hand out point here.
    pub origin: String,
}

impl Call {
    pub fn is_head(&self) -> bool {
        self.method == Method::HEAD
    }

    pub fn header(&self, name: header::HeaderName) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }

    pub fn path_and_query(&self) -> String {
        match &self.query {
            Some(q) => format!("{}?{q}", self.path),
            None => self.path.clone(),
        }
    }

    /// The first value given for `name` in the query string, decoded.
    pub fn param(&self, name: &str) -> Option<String> {
        self.query_params(name)
            .next()
            .map(dedupd_api::url::decode_query)
    }

    /// The values given for `name` in the query string, undecoded.
    pub fn query_params<'a>(&'a self, name: &'a str) -> impl Iterator<Item = &'a str> {
        let pairs = self.query.as_deref().unwrap_or("").split('&');
        pairs.filter_map(move |p| p.strip_prefix(name)?.strip_prefix('='))
    }

    /// `body`, or nothing when the client only asked for the headers.
    pub fn body_unless_head(&self, body: impl Into<Body>) -> Body {
        if self.is_head() {
            Body::empty()
        } else {
            body.into()
        }
    }
}

impl Server {
    /// Whether the audit stops this file from being handed out to an app:
    /// its name, then its header, from the store or by asking `url` for the
    /// first bytes. `Some` is the answer to give (403 with the reason).
    /// A file that cannot be looked at is not held back here: the same
    /// request upstream would fail too, and a refusal is for what was seen.
    pub(crate) async fn refuses(
        &self,
        key: String,
        file: &str,
        size: Option<u64>,
        sha: Option<&str>,
        from: Source<'_>,
        sniff: bool,
    ) -> Option<Response> {
        // A verdict on the bytes is kept; what the virus scanner knows of
        // them changes with its signatures, so that is asked each time.
        if let Some(sha) = sha
            && dedupd_core::scan::wants(file)
        {
            let (name, sha, bytes) = (file.to_string(), sha.to_string(), size.unwrap_or(0));
            let known = self
                .off(move |e| dedupd_core::scan::recorded(e.store.home(), &name, &sha, bytes))
                .await;
            if !known.is_empty() {
                return Some(stopped(&known));
            }
        }
        let look = preflight::judge_file(&self.engine, file, size, sha, from, sniff);
        self.refusal(key, file, sha, from, look).await
    }

    /// The same for the template or the system prompt of an Ollama manifest.
    pub(crate) async fn refuses_template(
        &self,
        key: String,
        label: &str,
        sha: &str,
        from: Source<'_>,
    ) -> Option<Response> {
        let look = preflight::judge_template_layer(&self.engine, label, sha, from);
        self.refusal(key, label, Some(sha), from, look).await
    }

    /// The answer for what a look found, kept by `key` so a file is looked
    /// at once. Only findings that stop a model count; a look that fails is
    /// said in the log (when `say`) and holds nothing back.
    async fn refusal(
        &self,
        key: String,
        file: &str,
        sha: Option<&str>,
        from: Source<'_>,
        look: impl std::future::Future<Output = anyhow::Result<Vec<dedupd_api::audit::Finding>>>,
    ) -> Option<Response> {
        let say = !from.url.is_empty();
        let known = held(&self.audits).get(&key).cloned();
        let findings = match known {
            Some(findings) => findings,
            None => {
                // A look that failed is left alone for that client and that
                // state of the store: another client's token may read the
                // file, and so may a copy that is kept by now.
                let sha = sha.map(str::to_string);
                let kept = self
                    .off(move |e| sha.is_some_and(|sha| e.store.find(&sha).is_some()))
                    .await;
                let who = from.auth.map(|a| hex::encode(Sha256::digest(a.as_bytes())));
                let tried = format!("{key}#{kept}#{}", who.unwrap_or_default());
                if held(&self.unlooked)
                    .get(&tried)
                    .is_some_and(|at| at.elapsed() < LOOK_AGAIN_AFTER)
                {
                    return None;
                }
                // Parts that ask at once wait for the first one's look.
                let gate = held(&self.looking).entry(key.clone()).or_default().clone();
                let turn = gate.lock().await;
                let findings = self.looked(&key, &tried, file, say, look).await;
                drop(turn);
                let mut gates = held(&self.looking);
                // The map's own copy and this one: nobody else is waiting.
                if Arc::strong_count(&gate) == 2 {
                    gates.remove(&key);
                }
                findings?
            }
        };
        (!findings.is_empty()).then(|| stopped(&findings))
    }
}

/// The answer for a file the audit stops.
fn stopped(findings: &[dedupd_api::audit::Finding]) -> Response {
    plain(
        StatusCode::FORBIDDEN,
        dedupd_core::audit::words::stopped(findings),
    )
}

/// How long a key is left alone after a look at it failed.
const LOOK_AGAIN_AFTER: std::time::Duration = std::time::Duration::from_secs(60);

impl Server {
    /// The findings that stop a model, from the kept verdict if another
    /// part made one while this waited, else from `look`. A failure is
    /// remembered for a minute and said in the log (when `say`) once.
    async fn looked(
        &self,
        key: &str,
        tried: &str,
        file: &str,
        say: bool,
        look: impl std::future::Future<Output = anyhow::Result<Vec<dedupd_api::audit::Finding>>>,
    ) -> Option<Vec<dedupd_api::audit::Finding>> {
        if let Some(findings) = held(&self.audits).get(key).cloned() {
            return Some(findings);
        }
        match look.await {
            Ok(all) => {
                let findings: Vec<_> = all
                    .into_iter()
                    .filter(|f| f.level == dedupd_api::audit::Level::Forbidden)
                    .collect();
                let mut audits = held(&self.audits);
                if audits.len() > 4096 {
                    audits.clear();
                }
                audits.insert(key.to_string(), findings.clone());
                Some(findings)
            }
            Err(e) => {
                if say {
                    eprintln!("dedupd: {file} could not be looked at: {e:#}");
                }
                let mut failed = held(&self.unlooked);
                if failed.len() > 4096 {
                    failed.clear();
                }
                failed.insert(tried.to_string(), Instant::now());
                None
            }
        }
    }
}

pub(crate) fn plain(status: StatusCode, text: impl Into<String>) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from(text.into()))
        .expect("valid response")
}

pub(crate) fn json(status: StatusCode, value: &serde_json::Value) -> Response {
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(value.to_string()))
        .expect("valid response")
}

async fn handle(State(server): State<Arc<Server>>, req: Request) -> Response {
    let (parts, body) = req.into_parts();
    let host = parts
        .headers
        .get(header::HOST)
        .and_then(|v| v.to_str().ok())
        .unwrap_or(server.config.listen())
        .to_string();

    // These checks come before the body is read, so a caller that is turned
    // away does not make the daemon buffer up to `BODY_LIMIT`.
    //
    // A web page must not be able to use the daemon, on any route. Browsers
    // send Origin on cross-site requests, and no real client does. A page
    // that points its own name at this Mac sends none, but it names itself
    // in Host; real clients address the daemon by a loopback name.
    if parts.headers.contains_key(header::ORIGIN) {
        return plain(StatusCode::FORBIDDEN, "dedupd is not for web pages");
    }
    if !addressed_to_us(&host, server.config.listen()) {
        return plain(
            StatusCode::MISDIRECTED_REQUEST,
            "dedupd answers only under its own address",
        );
    }
    // The control API changes settings, removes files and uses the owner's
    // token on the provider, so it is for callers that can read the token
    // file in dedupd's home. The Hub and registry routes are for the apps,
    // which cannot send one.
    let is_control = parts
        .uri
        .path()
        .split('/')
        .filter(|s| !s.is_empty())
        .take(2)
        .eq(["dedupd", "v1"]);
    let sent = parts
        .headers
        .get(CALLER_HEADER)
        .and_then(|v| v.to_str().ok());
    if is_control && !server.caller.accepts(sent) {
        return plain(
            StatusCode::UNAUTHORIZED,
            "the control API asks for the token in dedupd's home folder; none was sent, or it is not this daemon's",
        );
    }

    let body = match axum::body::to_bytes(body, BODY_LIMIT).await {
        Ok(b) => b,
        Err(e) => {
            // Too long, or cut off on the way: two different answers.
            let too_long = std::error::Error::source(&e)
                .is_some_and(|inner| inner.is::<http_body_util::LengthLimitError>());
            return if too_long {
                plain(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    format!(
                        "dedupd takes a request body of up to {} MiB",
                        BODY_LIMIT / (1024 * 1024)
                    ),
                )
            } else {
                plain(
                    StatusCode::BAD_REQUEST,
                    "the request body did not arrive whole",
                )
            };
        }
    };
    let call = Call {
        method: parts.method,
        path: parts.uri.path().to_string(),
        query: parts.uri.query().map(str::to_string),
        origin: format!("http://{host}"),
        headers: parts.headers,
        body,
    };

    let segments: Vec<&str> = call.path.split('/').filter(|s| !s.is_empty()).collect();
    // The path becomes an address on the provider, where `..` would climb
    // to another one, sent with dedupd's token. No client writes one.
    if segments.iter().any(|s| is_dot_segment(s)) {
        return plain(StatusCode::BAD_REQUEST, "a path with . or .. is not served");
    }
    match segments.as_slice() {
        ["dedupd", "v1", "hub", rest @ ..] => {
            return discover::handle(&server, &call, rest).await;
        }
        ["dedupd", "v1", rest @ ..] => return control::handle(&server, &call, rest).await,
        _ => {}
    }
    // The rest is the Hub's API and its Ollama registry, which need a site
    // to pass on to (`Server::hub`).
    if server.engine.providers.hub().is_none() {
        return plain(
            StatusCode::NOT_FOUND,
            "this dedupd was built without Hugging Face, so it serves no Hub API",
        );
    }
    // A name that is not a model's gets nothing of dedupd's: no kept copy,
    // no token.
    let model = dedupd_core::names::is_model_name;
    match segments.as_slice() {
        ["dedupd", "blob", digest] => registry::blob_direct(&server, &call, digest).await,
        ["v2"] => json(StatusCode::OK, &serde_json::json!({})),
        ["v2", rest @ ..] => registry::handle(&server, &call, rest).await,
        ["api", "models", rest @ ..] => hubapi::api(&server, &call, rest).await,
        ["datasets" | "spaces" | "api", ..] => proxy::pass_through_as_client(&server, &call).await,
        // `org/name` is tried first, as for the API's paths: a repository
        // can be named like the word (`org/resolve`).
        [a, b, "resolve", rev, file @ ..] if !file.is_empty() && model(&format!("{a}/{b}")) => {
            hubapi::resolve(&server, &call, &format!("{a}/{b}"), rev, &file.join("/")).await
        }
        [a, "resolve", rev, file @ ..] if !file.is_empty() && model(a) => {
            hubapi::resolve(&server, &call, a, rev, &file.join("/")).await
        }
        _ => proxy::pass_through_as_client(&server, &call).await,
    }
}

/// The header that carries a caller's token.
const CALLER_HEADER: header::HeaderName =
    header::HeaderName::from_static(dedupd_api::access::HEADER);

/// The longest request body that is read. Every body is read whole before
/// it is passed on, so an upload larger than this cannot go through dedupd.
const BODY_LIMIT: usize = 16 * 1024 * 1024;

/// Whether a path segment is `.` or `..`, also written with `%2e`: the
/// address parser the provider is asked through reads those the same.
fn is_dot_segment(segment: &str) -> bool {
    let plain = segment.to_ascii_lowercase().replace("%2e", ".");
    plain == "." || plain == ".."
}

/// Whether a request's `Host` names this daemon: a loopback name, or the
/// host it was told to listen on. The port is not compared; a page under
/// another name is refused whatever port it uses.
fn addressed_to_us(host: &str, listen: &str) -> bool {
    fn name(host: &str) -> &str {
        match host.strip_prefix('[') {
            Some(v6) => v6.split(']').next().unwrap_or(v6),
            None => host.rsplit_once(':').map_or(host, |(name, _)| name),
        }
    }
    let asked = name(host).to_ascii_lowercase();
    matches!(asked.as_str(), "127.0.0.1" | "localhost" | "::1")
        || asked == name(listen).to_ascii_lowercase()
}
