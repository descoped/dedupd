//! Downloads into the store: resumable, verified, and paced by the governor.
//!
//! A large file is fetched in parts with `Range`. Each finished part is
//! written down beside the partial file, so a download that is interrupted
//! (by a pause, a restart, a lost network) continues with the parts it does
//! not have yet. A small file, or one of unknown size, is one stream that
//! continues from the length of its partial file.

use crate::hash::hash_file;
use crate::store::Store;
use anyhow::{Result, anyhow};
use dedupd_provider::governor::{self, Class, Governor};
use dedupd_provider::{Expect, Providers};
use std::collections::{BTreeSet, HashMap};
use std::hash::{BuildHasher, Hasher};
use std::io::SeekFrom;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

/// The size of one part of a large download.
pub const PART_SIZE: u64 = 64 * 1024 * 1024;
/// Failures in a row after which a download gives up, unless it is patient.
const ATTEMPTS: u32 = 6;
/// The longest wait between two attempts.
const MAX_BACKOFF: Duration = Duration::from_secs(60);

/// The name of a download's partial file.
fn partial_key(expect: &Expect) -> String {
    match expect {
        Expect::Sha256(h) => h.clone(),
        Expect::GitOid(o) => format!("git-{o}"),
    }
}

/// A file that is in the store after a fetch: its sha256 and size, and
/// its git blob id when the file was asked for by that id.
#[derive(Debug, Clone)]
pub struct Fetched {
    pub sha256: String,
    pub size: u64,
    pub git_oid: Option<String>,
}

/// The server says the file is missing or not visible to this caller.
#[derive(Debug, thiserror::Error)]
#[error("{url} is not available (HTTP {status})")]
pub struct Unavailable {
    pub status: u16,
    pub url: String,
}

/// The volume the store is on cannot hold the download. `needed` is 0 when
/// the disk filled up while writing.
#[derive(Debug)]
pub struct NoSpace {
    pub needed: u64,
    pub free: u64,
}

impl std::error::Error for NoSpace {}

impl std::fmt::Display for NoSpace {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.needed == 0 {
            return write!(f, "the disk is full");
        }
        write!(
            f,
            "not enough free space: {} more bytes are needed and {} are free",
            self.needed, self.free
        )
    }
}

/// What was downloaded does not hash to what the provider lists.
#[derive(Debug, thiserror::Error)]
#[error("{url} did not have the expected content; the download was discarded")]
pub struct WrongContent {
    pub url: String,
}

/// Why a download is not moving right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wait {
    /// The server asked for a pause of this many seconds.
    Server { seconds: u64 },
    /// The server cannot be reached; trying again.
    Network,
}

/// Follows one file while it is downloaded.
pub trait Watch: Send + Sync {
    /// The bytes of the file that are on disk changed by `delta`.
    fn bytes(&self, delta: i64);
    /// This many bytes just came over the network.
    fn received(&self, _bytes: u64) {}
    /// Nothing moves for now, and why: the server asked for a pause, or
    /// it cannot be reached. `running` follows when bytes move again.
    fn waiting(&self, _why: Wait) {}
    /// Bytes are moving again.
    fn running(&self) {}
    /// Every byte is here and the file is being hashed.
    fn verifying(&self) {}
}

/// Running totals a caller can read while downloads are in flight.
#[derive(Debug, Default)]
pub struct Progress {
    pub total: AtomicU64,
    pub done: AtomicU64,
}

impl Watch for Progress {
    fn bytes(&self, delta: i64) {
        if delta >= 0 {
            self.done.fetch_add(delta as u64, Ordering::Relaxed);
        } else {
            self.done.fetch_sub(delta.unsigned_abs(), Ordering::Relaxed);
        }
    }
}

/// For a download nobody follows.
pub struct Unwatched;

impl Watch for Unwatched {
    fn bytes(&self, _delta: i64) {}
}

/// Remembers what one download reported, so a failed one can take it back
/// and leave the caller's count as it found it.
struct Counted<'a> {
    inner: &'a dyn Watch,
    sum: AtomicI64,
}

impl Counted<'_> {
    fn undo(&self) {
        let sum = self.sum.swap(0, Ordering::Relaxed);
        if sum != 0 {
            self.inner.bytes(-sum);
        }
    }
}

impl Watch for Counted<'_> {
    fn bytes(&self, delta: i64) {
        self.sum.fetch_add(delta, Ordering::Relaxed);
        self.inner.bytes(delta);
    }
    fn received(&self, bytes: u64) {
        self.inner.received(bytes);
    }
    fn waiting(&self, why: Wait) {
        self.inner.waiting(why);
    }
    fn running(&self) {
        self.inner.running();
    }
    fn verifying(&self) {
        self.inner.verifying();
    }
}

/// The size of the whole file an answer is about: the total of a
/// `Content-Range`, or the length of a full answer.
fn total_size(resp: &reqwest::Response) -> Option<u64> {
    if resp.status().as_u16() == 206 {
        let range = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)?
            .to_str()
            .ok()?;
        return range.rsplit_once('/')?.1.parse().ok();
    }
    resp.content_length()
}

/// One failed request, by what to do about it.
enum Failure {
    /// Trying again cannot help.
    Fatal(anyhow::Error),
    /// The server is busy (429, 503) and may have named a pause.
    Busy(Option<Duration>),
    /// The request did not get through, or broke off.
    Network(anyhow::Error),
    /// The server sent the whole file although a range was asked for.
    NoRanges,
}

/// Downloads files into the store: resumable, in parts for large files,
/// each verified against its hash before it is stored. One per process;
/// the daemon's queue and its front ends share it.
pub struct Fetcher {
    http: reqwest::Client,
    /// The same client, except that it hands redirects back to the caller.
    http_no_redirect: reqwest::Client,
    providers: Providers,
    governor: Arc<Governor>,
    /// One download at a time per file, so two requests for the same file
    /// never write the same partial file.
    in_flight: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    /// Keep trying for as long as it takes: the daemon's queue shows the
    /// wait and the owner can stop it. The command line gives up instead.
    patient: AtomicBool,
    part_size: u64,
    backoff: Duration,
}

impl Fetcher {
    /// A fetcher of files at these sites. What each request may carry, it
    /// asks them. Fails only when the HTTP client cannot be built.
    pub fn new(providers: Providers) -> Result<Self> {
        let builder = || {
            reqwest::Client::builder()
                .user_agent(dedupd_provider::USER_AGENT)
                .connect_timeout(Duration::from_secs(15))
                .read_timeout(Duration::from_secs(60))
        };
        let http = builder().build()?;
        let http_no_redirect = builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        Ok(Self {
            http,
            http_no_redirect,
            providers,
            governor: Governor::new(governor::DEFAULT_CONNECTIONS, 0),
            in_flight: Mutex::new(HashMap::new()),
            patient: AtomicBool::new(false),
            part_size: PART_SIZE,
            backoff: Duration::from_secs(1),
        })
    }

    /// Share `governor` with everything else that asks the provider.
    pub fn with_governor(mut self, governor: Arc<Governor>) -> Self {
        self.governor = governor;
        self
    }

    /// For tests: smaller parts and shorter waits between attempts.
    pub fn with_tuning(mut self, part_size: u64, backoff: Duration) -> Self {
        self.part_size = part_size.max(1);
        self.backoff = backoff;
        self
    }

    /// Never give up on a server that is busy or cannot be reached.
    pub fn set_patient(&self, patient: bool) {
        self.patient.store(patient, Ordering::Relaxed);
    }

    pub fn governor(&self) -> &Arc<Governor> {
        &self.governor
    }

    /// The HTTP client, for a request this fetcher has no method for.
    /// It follows redirects and attaches no token.
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    /// For relaying an answer as it is: a redirect comes back as a redirect.
    pub fn http_no_redirect(&self) -> &reqwest::Client {
        &self.http_no_redirect
    }

    /// A GET for `url`, with the token of the site it is at. On a redirect
    /// to another host the HTTP client drops it.
    pub fn get(&self, url: &str) -> reqwest::RequestBuilder {
        let mut req = self.http.get(url);
        let site = self.providers.trusting(url);
        if let Some(value) = site.and_then(|p| p.authorization()) {
            req = authorized(req, &value);
        }
        req
    }

    /// The first `n` bytes of the file at `url`, or all of it when it is
    /// shorter, and the size of the whole file when the server says it
    /// (`Content-Range`, or `Content-Length` of a full answer). Nothing is
    /// stored: this is for looking at a file's header before the file is
    /// downloaded. A server that ignores the range and sends the whole file
    /// is read only as far as `n` and then dropped. Tries a few times when
    /// the server is busy or the request breaks off. The errors are the
    /// download's own: [`Unavailable`] is found by downcast. A dropped
    /// future leaves nothing behind.
    ///
    /// `auth` is the `Authorization` of the client the look is made for, if
    /// it sent one; it goes to the provider only, in place of dedupd's own
    /// token, so the look sees what the client would get.
    pub async fn prefix_sized(
        &self,
        url: &str,
        n: u64,
        auth: Option<&str>,
    ) -> Result<(Vec<u8>, Option<u64>)> {
        let range = format!("bytes=0-{}", n.saturating_sub(1));
        let mut failures = 0u32;
        loop {
            let tried = match self.open_as(url, Some(&range), auth).await {
                Ok(resp) => {
                    let total = total_size(&resp);
                    self.read_up_to(resp, n).await.map(|bytes| (bytes, total))
                }
                Err(f) => Err(f),
            };
            let failure = match tried {
                Ok(done) => return Ok(done),
                Err(Failure::Fatal(e)) => return Err(e),
                Err(f) => f,
            };
            failures += 1;
            if failures >= 4 {
                return Err(match failure {
                    Failure::Network(e) => e,
                    Failure::Busy(_) => anyhow!("the server stayed busy"),
                    _ => anyhow!("the server did not give the start of the file"),
                });
            }
            let wait = match failure {
                Failure::Busy(Some(after)) => after.min(MAX_BACKOFF),
                _ => self.pause(failures),
            };
            tokio::time::sleep(wait).await;
        }
    }

    /// The first `n` bytes of the file at `url` (see [`Self::prefix_sized`]).
    pub async fn prefix(&self, url: &str, n: u64, auth: Option<&str>) -> Result<Vec<u8>> {
        Ok(self.prefix_sized(url, n, auth).await?.0)
    }

    async fn read_up_to(&self, mut resp: reqwest::Response, n: u64) -> Result<Vec<u8>, Failure> {
        let mut out = Vec::new();
        while (out.len() as u64) < n {
            let chunk = resp.chunk().await.map_err(|e| Failure::Network(e.into()))?;
            let Some(chunk) = chunk else { break };
            let room = usize::try_from(n - out.len() as u64).unwrap_or(usize::MAX);
            out.extend_from_slice(&chunk[..chunk.len().min(room)]);
            self.governor.throttle(chunk.len()).await;
        }
        Ok(out)
    }

    /// Remove what an unfinished download of this file left behind.
    pub fn discard(&self, store: &Store, expect: &Expect) {
        let part = store.tmp_path(&format!("{}.part", partial_key(expect)));
        let _ = std::fs::remove_file(parts_path(&part));
        let _ = std::fs::remove_file(part);
    }

    /// Download `url` into the store. An interrupted download continues from
    /// where it stopped, in this run or a later one. `watch` is told about
    /// every byte; when the download fails, what it was told is taken back.
    ///
    /// The errors a caller acts on are typed and found by downcast:
    /// [`Unavailable`] (the server will not hand the file over),
    /// [`NoSpace`] and [`WrongContent`] (it arrived damaged twice).
    /// A future that is dropped part of the way leaves the partial file for
    /// the next try, and what `watch` was told stays told.
    pub async fn fetch(
        &self,
        store: &Store,
        url: &str,
        size: Option<u64>,
        expect: &Expect,
        watch: &dyn Watch,
    ) -> Result<Fetched> {
        let key = partial_key(expect);
        let turn = InFlight::enter(&self.in_flight, key.clone());
        let _guard = turn.lock.lock().await;

        // Any store on this Mac will do: placing copies it into the store
        // the app needs, which is cheaper than another download.
        if let Expect::Sha256(h) = expect
            && let Some(path) = store.find(h)
        {
            let size = tokio::fs::metadata(path).await?.len();
            watch.bytes(size as i64);
            return Ok(Fetched {
                sha256: h.clone(),
                size,
                git_oid: None,
            });
        }

        let watch = Counted {
            inner: watch,
            sum: AtomicI64::new(0),
        };
        let part = store.tmp_path(&format!("{key}.part"));
        let want_git = matches!(expect, Expect::GitOid(_));
        // A file that arrives damaged is fetched once more before the
        // download is reported as wrong.
        for _round in 0..2 {
            let downloaded = match size {
                Some(size) if size > self.part_size => {
                    match self.in_parts(store, url, &part, size, &watch).await {
                        Err(Failure::NoRanges) => {
                            // Starting over: what the parts reported is
                            // taken back before it is counted again.
                            self.discard(store, expect);
                            watch.undo();
                            self.in_one(store, url, &part, Some(size), &watch).await
                        }
                        other => other,
                    }
                }
                _ => self.in_one(store, url, &part, size, &watch).await,
            };
            if let Err(failure) = downloaded {
                watch.undo();
                let e = match failure {
                    Failure::Fatal(e) | Failure::Network(e) => e,
                    Failure::Busy(_) => anyhow!("the server stayed busy"),
                    Failure::NoRanges => anyhow!("the server does not serve ranges"),
                };
                return Err(e.context(format!("downloading {url}")));
            }

            watch.verifying();
            let path = part.clone();
            // A failure from here on takes the count back too, as promised.
            let hashed = tokio::task::spawn_blocking(move || hash_file(&path, want_git)).await;
            let hashes = match hashed {
                Ok(Ok(hashes)) => hashes,
                Ok(Err(e)) => {
                    watch.undo();
                    return Err(
                        anyhow::Error::new(e).context(format!("reading {}", part.display()))
                    );
                }
                Err(e) => {
                    watch.undo();
                    return Err(e.into());
                }
            };
            let ok = match expect {
                Expect::Sha256(h) => &hashes.sha256 == h,
                Expect::GitOid(o) => hashes.git_oid.as_deref() == Some(o.as_str()),
            };
            if ok {
                // A rename within the store's volume: short.
                if let Err(e) = store.add_tmp(&part, &hashes.sha256) {
                    watch.undo();
                    return Err(e);
                }
                let _ = tokio::fs::remove_file(parts_path(&part)).await;
                return Ok(Fetched {
                    sha256: hashes.sha256,
                    size: hashes.size,
                    git_oid: hashes.git_oid,
                });
            }
            self.discard(store, expect);
            watch.undo();
        }
        Err(WrongContent {
            url: url.to_string(),
        }
        .into())
    }

    /// Refuse a download the store's volume cannot hold.
    fn room(&self, store: &Store, needed: u64) -> Result<(), Failure> {
        // One `statvfs`: short.
        let free = store.free_bytes().map_err(Failure::Fatal)?;
        if needed > free {
            return Err(Failure::Fatal(NoSpace { needed, free }.into()));
        }
        Ok(())
    }

    /// A large file, part by part.
    async fn in_parts(
        &self,
        store: &Store,
        url: &str,
        part: &Path,
        size: u64,
        watch: &dyn Watch,
    ) -> Result<(), Failure> {
        let map_path = parts_path(part);
        let count = size.div_ceil(self.part_size);
        let length = |index: u64| (size - index * self.part_size).min(self.part_size);

        // A few hundred bytes from the store's temp folder: short.
        let mut done = PartMap::load(&map_path, size, self.part_size);
        let on_disk = tokio::fs::metadata(part).await.map(|m| m.len()).ok();
        if on_disk != Some(size) {
            done.clear();
        }
        let have: u64 = done.iter().map(|i| length(*i)).sum();
        self.room(store, size - have)?;
        if on_disk != Some(size) {
            // The whole length is claimed at once; APFS does not allocate
            // blocks until they are written.
            let file = tokio::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(part)
                .await
                .map_err(|e| Failure::Fatal(io_error(e, part)))?;
            file.set_len(size)
                .await
                .map_err(|e| Failure::Fatal(io_error(e, part)))?;
        }
        watch.bytes(have as i64);

        let todo: Vec<u64> = (0..count).filter(|i| !done.contains(i)).collect();
        let workers = todo.len().min(self.governor.max_connections());
        let shared = Mutex::new((todo.into_iter(), done));
        let worker = || async {
            loop {
                let next = shared.lock().expect("lock").0.next();
                let Some(index) = next else {
                    return Ok::<(), Failure>(());
                };
                let start = index * self.part_size;
                self.range(url, part, start, start + length(index), false, watch)
                    .await?;
                let mut guard = shared.lock().expect("lock");
                guard.1.insert(index);
                // Written under the lock, so the map on disk never goes
                // back to an older set. It is short: a few hundred bytes
                // and a rename in the store's own temp folder, once per
                // finished part (tens of megabytes of download).
                PartMap::save(&map_path, size, self.part_size, &guard.1)
                    .map_err(|e| Failure::Fatal(io_error(e, &map_path)))?;
            }
        };
        let running: Vec<_> = (0..workers).map(|_| worker()).collect();
        futures_util::future::try_join_all(running).await?;
        Ok(())
    }

    /// A file as one stream, continuing from the length of its partial file.
    async fn in_one(
        &self,
        store: &Store,
        url: &str,
        part: &Path,
        size: Option<u64>,
        watch: &dyn Watch,
    ) -> Result<(), Failure> {
        let on_disk = tokio::fs::metadata(part)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let have = match size {
            Some(size) if on_disk > size => 0,
            _ => on_disk,
        };
        if have == 0 {
            let _ = tokio::fs::remove_file(part).await;
        }
        self.room(store, size.unwrap_or(0).saturating_sub(have))?;
        watch.bytes(have as i64);
        let end = size.unwrap_or(u64::MAX);
        match self.range(url, part, have, end, true, watch).await {
            // The server will not continue from there (it ignores `Range`,
            // or the partial file is stale): start over from the first byte.
            Err(Failure::NoRanges) if have > 0 => {
                watch.bytes(-(have as i64));
                let _ = tokio::fs::remove_file(part).await;
                self.range(url, part, 0, end, true, watch).await
            }
            other => other,
        }
    }

    /// Write the bytes from `start` up to `end` at their place in `part`,
    /// trying again until they are all there. With `to_eof` the range runs
    /// to the end of the file, whose length need not be known (`end` is then
    /// `u64::MAX`).
    async fn range(
        &self,
        url: &str,
        part: &Path,
        start: u64,
        end: u64,
        to_eof: bool,
        watch: &dyn Watch,
    ) -> Result<(), Failure> {
        let mut at = start;
        let mut failures = 0u32;
        loop {
            let permit = self.governor.permit(Class::Files).await;
            watch.running();
            let before = at;
            let failure = match self.attempt(url, part, &mut at, end, to_eof, watch).await {
                Ok(()) => {
                    self.governor.succeeded();
                    return Ok(());
                }
                Err(failure) => failure,
            };
            drop(permit);
            if at > before {
                // It got somewhere, so the server is not refusing us.
                failures = 0;
            }
            failures += 1;
            let patient = self.patient.load(Ordering::Relaxed);
            match failure {
                Failure::Fatal(_) | Failure::NoRanges => return Err(failure),
                _ if !patient && failures >= ATTEMPTS => return Err(failure),
                Failure::Busy(retry_after) => {
                    let pause = retry_after.unwrap_or_else(|| self.pause(failures));
                    let held = self.governor.congested(Some(pause));
                    watch.waiting(Wait::Server {
                        seconds: held.as_secs().max(1),
                    });
                }
                Failure::Network(_) => {
                    self.governor.congested(None);
                    watch.waiting(Wait::Network);
                    tokio::time::sleep(self.pause(failures)).await;
                }
            }
        }
    }

    /// One request for the bytes from `*at` on, written at their place.
    async fn attempt(
        &self,
        url: &str,
        part: &Path,
        at: &mut u64,
        end: u64,
        to_eof: bool,
        watch: &dyn Watch,
    ) -> Result<(), Failure> {
        let known_end = end != u64::MAX;
        let mut file = tokio::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(part)
            .await
            .map_err(|e| Failure::Fatal(io_error(e, part)))?;
        if known_end && *at >= end {
            return Ok(());
        }
        let range = match (*at, to_eof) {
            (0, true) => None,
            (from, true) => Some(format!("bytes={from}-")),
            (from, false) => Some(format!("bytes={from}-{}", end - 1)),
        };
        let resp = self.open(url, range.as_deref()).await?;
        // 200 is the whole file: right only when that is what was asked for.
        if resp.status().as_u16() == 200 && range.is_some() {
            return Err(Failure::NoRanges);
        }
        let mut resp = resp;

        file.seek(SeekFrom::Start(*at))
            .await
            .map_err(|e| Failure::Fatal(io_error(e, part)))?;
        loop {
            let chunk = match resp.chunk().await {
                Ok(Some(chunk)) => chunk,
                Ok(None) => break,
                Err(e) => {
                    let _ = file.flush().await;
                    return Err(Failure::Network(e.into()));
                }
            };
            if chunk.len() as u64 > end - *at {
                return Err(Failure::Fatal(anyhow!(
                    "the server sent more than the {} bytes that were left",
                    end - *at
                )));
            }
            file.write_all(&chunk)
                .await
                .map_err(|e| Failure::Fatal(io_error(e, part)))?;
            *at += chunk.len() as u64;
            watch.bytes(chunk.len() as i64);
            watch.received(chunk.len() as u64);
            self.governor.throttle(chunk.len()).await;
        }
        file.flush()
            .await
            .map_err(|e| Failure::Fatal(io_error(e, part)))?;
        if known_end && *at != end {
            return Err(Failure::Network(anyhow!(
                "the download ended {} bytes early",
                end - *at
            )));
        }
        Ok(())
    }

    /// Send the request, following redirects by hand: the provider's own
    /// answer carries its rate limits, and the token must not travel on to
    /// the download server it points at.
    async fn open(&self, url: &str, range: Option<&str>) -> Result<reqwest::Response, Failure> {
        self.open_as(url, range, None).await
    }

    async fn open_as(
        &self,
        url: &str,
        range: Option<&str>,
        auth: Option<&str>,
    ) -> Result<reqwest::Response, Failure> {
        // What was asked for, for the error: a redirect leads to the
        // download server's signed address, which is a credential for the
        // file and not what anyone asked for.
        let asked = url.to_string();
        // The site that was asked. No other one a redirect leads to gets
        // its token, or the caller's.
        let site = self.providers.trusting(url);
        let mut url = reqwest::Url::parse(url).map_err(|e| Failure::Fatal(e.into()))?;
        for _ in 0..8 {
            let there = site.filter(|p| p.takes_authorization(url.as_str()));
            let mut req = self.http_no_redirect.get(url.clone());
            if let Some(site) = there
                && let Some(value) = auth.map(str::to_string).or_else(|| site.authorization())
            {
                req = authorized(req, &value);
            }
            if let Some(range) = range {
                req = req.header(reqwest::header::RANGE, range);
            }
            let resp = req.send().await.map_err(|e| Failure::Network(e.into()))?;
            if there.is_some() {
                self.governor.observe(resp.headers());
            }
            let status = resp.status().as_u16();
            if resp.status().is_redirection() {
                let target = resp
                    .headers()
                    .get(reqwest::header::LOCATION)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|l| url.join(l).ok());
                match target {
                    Some(next) => url = next,
                    None => {
                        return Err(Failure::Fatal(anyhow!(
                            "HTTP {status} without a usable Location"
                        )));
                    }
                }
                continue;
            }
            return match status {
                200 | 206 => Ok(resp),
                401 | 403 | 404 | 410 => {
                    Err(Failure::Fatal(Unavailable { status, url: asked }.into()))
                }
                // The position asked for is not in the file: the partial
                // file is stale.
                416 => Err(Failure::NoRanges),
                429 | 503 => Err(Failure::Busy(governor::retry_after(resp.headers()))),
                408 | 500..=599 => Err(Failure::Network(anyhow!("HTTP {status}"))),
                _ => Err(Failure::Fatal(anyhow!("HTTP {status}"))),
            };
        }
        Err(Failure::Fatal(anyhow!("too many redirects")))
    }

    /// How long to wait after `failures` in a row: doubling up to a minute,
    /// with a random share taken off so many downloads do not retry at once.
    fn pause(&self, failures: u32) -> Duration {
        let doubled = self.backoff * 2u32.pow(failures.saturating_sub(1).min(6));
        let ceiling = doubled.min(MAX_BACKOFF.max(self.backoff));
        let random = std::collections::hash_map::RandomState::new()
            .build_hasher()
            .finish();
        let share = 0.5 + (random % 1000) as f64 / 2000.0;
        ceiling.mul_f64(share)
    }
}

/// A caller's turn at one file: the file's lock, and its place in the
/// map of files being fetched, which is given up when the last caller for
/// that file is done (also when its future is dropped), so the map holds
/// only the files in flight.
struct InFlight<'a> {
    map: &'a Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    key: String,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl<'a> InFlight<'a> {
    fn enter(map: &'a Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>, key: String) -> Self {
        let lock = map
            .lock()
            .expect("lock")
            .entry(key.clone())
            .or_default()
            .clone();
        Self { map, key, lock }
    }
}

impl Drop for InFlight<'_> {
    fn drop(&mut self) {
        let mut map = self.map.lock().expect("lock");
        // The map's reference and this one: nobody else waits for the file.
        // Counted under the map's lock, where every new reference is made.
        if Arc::strong_count(&self.lock) == 2 {
            map.remove(&self.key);
        }
    }
}

/// Which parts of a large download are complete, kept beside its partial file.
struct PartMap;

impl PartMap {
    fn load(path: &Path, size: u64, part_size: u64) -> BTreeSet<u64> {
        let read = || -> Option<BTreeSet<u64>> {
            let value: serde_json::Value =
                serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()?;
            if value["size"].as_u64()? != size || value["part"].as_u64()? != part_size {
                return None;
            }
            // A part past the end of the file is not one: a map that names
            // any (damaged, or edited by hand) is dropped whole.
            let parts = size.div_ceil(part_size.max(1));
            value["done"]
                .as_array()?
                .iter()
                .map(|v| v.as_u64().filter(|index| *index < parts))
                .collect()
        };
        read().unwrap_or_default()
    }

    fn save(path: &Path, size: u64, part_size: u64, done: &BTreeSet<u64>) -> std::io::Result<()> {
        let text = serde_json::json!({"size": size, "part": part_size, "done": done}).to_string();
        let tmp = path.with_extension("parts.new");
        std::fs::write(&tmp, text)?;
        std::fs::rename(tmp, path)
    }
}

fn parts_path(part: &Path) -> PathBuf {
    part.with_extension("parts")
}

fn io_error(e: std::io::Error, path: &Path) -> anyhow::Error {
    if e.kind() == std::io::ErrorKind::StorageFull {
        return NoSpace { needed: 0, free: 0 }.into();
    }
    anyhow::Error::new(e).context(format!("writing {}", path.display()))
}

/// `req` with this `Authorization` value, marked so that it is never shown
/// where a request is logged.
fn authorized(req: reqwest::RequestBuilder, value: &str) -> reqwest::RequestBuilder {
    let header = reqwest::header::HeaderValue::from_str(value).map(|mut v| {
        v.set_sensitive(true);
        v
    });
    match header {
        Ok(v) => req.header(reqwest::header::AUTHORIZATION, v),
        // Not a header's text: sending the request fails, and nothing goes
        // out without the value.
        Err(_) => req.header(reqwest::header::AUTHORIZATION, value),
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::hash::hash_file;
    use crate::paths::Home;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn fetcher(provider: &MockServer, token: Option<String>) -> Fetcher {
        let mut providers = Providers::default();
        let site = dedupd_provider_huggingface::HuggingFace::new(provider.uri(), token);
        providers.push(site.unwrap());
        Fetcher::new(providers).unwrap()
    }

    fn sha256_of(bytes: &[u8]) -> String {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("f");
        std::fs::write(&file, bytes).unwrap();
        hash_file(&file, false).unwrap().sha256
    }

    struct Scratch {
        _dir: tempfile::TempDir,
        store: Store,
    }

    fn scratch() -> Scratch {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&Home::new(dir.path().join("home"))).unwrap();
        Scratch { _dir: dir, store }
    }

    /// The provider, which sends every download on to `cdn` with a signed
    /// address.
    async fn redirecting(cdn: &MockServer) -> MockServer {
        let provider = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/org/repo/resolve/main/model.bin"))
            .respond_with(
                ResponseTemplate::new(302)
                    .insert_header("location", format!("{}/blob?sig=secret", cdn.uri())),
            )
            .mount(&provider)
            .await;
        provider
    }

    #[tokio::test]
    async fn a_redirect_is_followed_and_the_token_stays_behind() {
        let bytes = vec![5u8; 3000];
        let cdn = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/blob"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(bytes.clone()))
            .mount(&cdn)
            .await;
        let provider = redirecting(&cdn).await;
        let fetcher = fetcher(&provider, Some("secret-token".into()));
        let s = scratch();
        let sha = sha256_of(&bytes);
        let url = format!("{}/org/repo/resolve/main/model.bin", provider.uri());

        let got = fetcher
            .fetch(
                &s.store,
                &url,
                Some(3000),
                &Expect::Sha256(sha.clone()),
                &Unwatched,
            )
            .await
            .unwrap();
        assert_eq!((got.sha256.as_str(), got.size), (sha.as_str(), 3000));
        assert!(s.store.contains(&sha));

        let sent = |server_got: Vec<wiremock::Request>| -> Vec<bool> {
            server_got
                .iter()
                .map(|r| r.headers.contains_key("authorization"))
                .collect()
        };
        // The provider is shown the token; the server it points at is not.
        let at_provider = sent(provider.received_requests().await.unwrap());
        let at_cdn = sent(cdn.received_requests().await.unwrap());
        assert!(!at_provider.is_empty() && at_provider.iter().all(|with| *with));
        assert!(!at_cdn.is_empty() && at_cdn.iter().all(|with| !*with));
        // Nothing is kept for a file that is no longer being fetched.
        assert!(fetcher.in_flight.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn another_site_a_redirect_leads_to_is_shown_no_token() {
        let other = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_bytes(vec![1u8; 8]))
            .mount(&other)
            .await;
        let asked = redirecting(&other).await;
        // Both sites take a token, each its own.
        let mut providers = Providers::default();
        for (site, token) in [(&asked, "asked"), (&other, "other")] {
            let site =
                dedupd_provider_huggingface::HuggingFace::new(site.uri(), Some(token.into()));
            providers.push(site.unwrap());
        }
        let fetcher = Fetcher::new(providers).unwrap();
        let url = format!("{}/org/repo/resolve/main/model.bin", asked.uri());
        // With dedupd's own token, and with a client's.
        for auth in [None, Some("Bearer client")] {
            fetcher.prefix_sized(&url, 8, auth).await.unwrap();
        }
        let shown = |got: Vec<wiremock::Request>| -> Vec<Option<String>> {
            let value = |r: &wiremock::Request| r.headers.get("authorization").cloned();
            got.iter()
                .map(|r| value(r).map(|v| v.to_str().unwrap().to_string()))
                .collect()
        };
        assert_eq!(
            shown(asked.received_requests().await.unwrap()),
            [Some("Bearer asked".into()), Some("Bearer client".into())]
        );
        assert_eq!(
            shown(other.received_requests().await.unwrap()),
            [None, None]
        );
    }

    #[tokio::test]
    async fn a_refusal_names_the_address_asked_for_not_the_signed_one() {
        let cdn = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/blob"))
            .respond_with(ResponseTemplate::new(403))
            .mount(&cdn)
            .await;
        let provider = redirecting(&cdn).await;
        let fetcher = fetcher(&provider, None);
        let s = scratch();
        let url = format!("{}/org/repo/resolve/main/model.bin", provider.uri());

        let said = fetcher
            .fetch(
                &s.store,
                &url,
                Some(10),
                &Expect::Sha256("a".repeat(64)),
                &Unwatched,
            )
            .await
            .unwrap_err();
        let unavailable = said.downcast_ref::<Unavailable>().expect("typed");
        assert_eq!(
            (unavailable.status, unavailable.url.as_str()),
            (403, url.as_str())
        );
        assert!(!format!("{said:#}").contains("sig=secret"), "{said:#}");
        assert!(fetcher.in_flight.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn a_redirect_that_leads_nowhere_is_an_error_at_once() {
        let provider = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(302))
            .expect(1)
            .mount(&provider)
            .await;
        let fetcher = fetcher(&provider, None);
        let s = scratch();
        let said = fetcher
            .fetch(
                &s.store,
                &format!("{}/x", provider.uri()),
                Some(10),
                &Expect::Sha256("a".repeat(64)),
                &Unwatched,
            )
            .await
            .unwrap_err();
        assert!(
            format!("{said:#}").contains("without a usable Location"),
            "{said:#}"
        );
    }

    #[test]
    fn a_part_map_that_names_a_part_past_the_end_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let map = dir.path().join("f.parts");
        let write = |done: &str| {
            std::fs::write(&map, format!(r#"{{"size":250,"part":100,"done":{done}}}"#)).unwrap();
        };
        write("[0,2]");
        assert_eq!(PartMap::load(&map, 250, 100), BTreeSet::from([0, 2]));
        // Three parts: 0, 1 and 2.
        write("[0,3]");
        assert!(PartMap::load(&map, 250, 100).is_empty());
        write("[18446744073709551615]");
        assert!(PartMap::load(&map, 250, 100).is_empty());
        // Another size or part length is another download.
        write("[0]");
        assert!(PartMap::load(&map, 251, 100).is_empty());
    }
}
