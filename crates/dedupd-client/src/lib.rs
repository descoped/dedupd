//! A thin client for the dedupd daemon's control API.
//!
//! This is what the macOS app links, through UniFFI, and what the command
//! line uses when the daemon is running. It holds no state and never touches
//! the store: the daemon owns everything.

pub mod events;

use dedupd_api::activity::{ActivityEntry, ActivityList};
use dedupd_api::app::{App, AppList};
use dedupd_api::consent::{ConsentGiven, ConsentRequest, EnrollKey, OverrideKey};
use dedupd_api::daemon::{
    ArchiveEntry, ArchivesBody, DEFAULT_ADDRESS, DaemonSettings, DaemonStatus, Failure, LogTail,
    ScanResult, SettingChange, Started, StoreCheck, StoresBody,
};
use dedupd_api::family::FamilyDetail;
use dedupd_api::favorites::{FavoriteBody, Favorites};
use dedupd_api::hub::{HubModel, SearchPage, SearchQuery};
use dedupd_api::jobs::{
    Cleared, Downloads, Enqueued, JobAction, JobDetail, JobKind, JobRef, PullBody, PullResult,
};
use dedupd_api::library::{
    LibraryModel, Locations, ModelDetail, ModelList, RepoBody, UpstreamCheck,
};
use dedupd_api::moves::{
    ArchivePlan, DeleteBody, DeletePlan, GcBody, GcPlan, ModelMove, MoveBody, RestorePlan,
    UnplaceBody, UnplacePlan,
};
use dedupd_api::scanner::{EngineBody, ScannerEngines};
use dedupd_api::url::{encode_component, encode_path};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::collections::BTreeMap;
use std::time::Duration;

uniffi::setup_scaffolding!();

/// How long a call that only reads or changes records may take.
const QUICK: Duration = Duration::from_secs(20);
/// How long a call that asks the provider may take.
const PATIENT: Duration = Duration::from_secs(90);

/// The version of the build this client is part of, which is the app's: a
/// release's number, or `0.8.0-dev+0ec5b24` for any other build.
#[uniffi::export]
pub fn build_version() -> String {
    dedupd_api::VERSION.to_string()
}

/// The address to try when the user has not chosen one.
#[uniffi::export]
pub fn default_address() -> String {
    DEFAULT_ADDRESS.to_string()
}

/// A daemon to call: the address it listens on and the home folder it runs
/// on. The control API asks for the token the daemon keeps in its home
/// (`dedupd_api::access`), so a call needs both. Plain data: the token is
/// read from the file for each call, never held, so a daemon that starts
/// again with a new token is followed without a new `Daemon`.
#[derive(Debug, Clone, uniffi::Record)]
pub struct Daemon {
    /// `host:port` on this Mac itself.
    pub address: String,
    /// The folder the daemon runs on (`~/.dedupd`, or another with `--home`).
    pub home: String,
}

impl Daemon {
    /// The token in the home's token file, if there is a well-formed one.
    /// A home with none is not an error here: a daemon of an older build
    /// asks for no token, and one that does says so (`NotTrusted`).
    pub(crate) fn token(&self) -> Option<String> {
        let text = std::fs::read_to_string(
            std::path::Path::new(&self.home).join(dedupd_api::access::FILE),
        )
        .ok()?;
        dedupd_api::access::is_token(&text).then_some(text)
    }

    /// `request` with the token, when there is one.
    pub(crate) fn sign<B>(&self, request: ureq::RequestBuilder<B>) -> ureq::RequestBuilder<B> {
        match self.token() {
            Some(token) => request.header(dedupd_api::access::HEADER, token),
            None => request,
        }
    }
}

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum ClientError {
    /// Nothing answered at the address: the daemon is not running.
    #[error("the dedupd daemon is not running at {address}")]
    NotRunning { address: String },
    /// The daemon answered, and does not take this caller: the token in its
    /// home folder was not sent (the folder could not be read, or holds none)
    /// or is not the one this daemon made.
    #[error(
        "the dedupd daemon at {address} did not accept this caller: it asks for the token in its home folder"
    )]
    NotTrusted { address: String },
    /// The daemon answered that the request failed.
    #[error("{message}")]
    Failed { message: String },
    /// The answer was not what this client understands.
    #[error("unexpected answer from the daemon: {message}")]
    Protocol { message: String },
    /// The daemon did not answer within the time a call may take.
    #[error("the daemon did not answer in time")]
    TimedOut,
    /// The address is not `host:port`, so nothing was asked.
    #[error(
        "{address} is not an address of this Mac of the form host:port, such as 127.0.0.1:8642"
    )]
    BadAddress { address: String },
}

/// The sentence for an error, as the command line prints it. The app shows
/// the same words, so they are written once.
#[uniffi::export]
pub fn error_message(error: ClientError) -> String {
    error.to_string()
}

/// Whether `address` is where a daemon can be: `host:port` on this Mac
/// itself (`127.0.0.1`, `[::1]` or `localhost`), with no scheme, no path
/// and no name before the host. The daemon listens nowhere else. The one check for an
/// address a person typed; every call makes it before it asks.
#[uniffi::export]
pub fn address_is_valid(address: String) -> bool {
    checked(&address).is_ok()
}

fn checked(address: &str) -> Result<&str, ClientError> {
    // Port 0 is one a daemon can ask to listen on, never one to ask at.
    // It is read as a number, because `:00` is port 0 too.
    let port = address
        .rsplit_once(':')
        .and_then(|(_, p)| p.parse::<u16>().ok());
    if dedupd_api::url::is_loopback(address) && port.is_some_and(|p| p != 0) {
        Ok(address)
    } else {
        Err(ClientError::BadAddress {
            address: address.to_string(),
        })
    }
}

fn failed(address: &str, e: ureq::Error) -> ClientError {
    match e {
        ureq::Error::Timeout(_) => ClientError::TimedOut,
        ureq::Error::Io(_) | ureq::Error::ConnectionFailed | ureq::Error::HostNotFound => {
            ClientError::NotRunning {
                address: address.to_string(),
            }
        }
        other => ClientError::Protocol {
            message: other.to_string(),
        },
    }
}

pub(crate) fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(2)))
        .timeout_global(timeout)
        .http_status_as_error(false)
        // The daemon is on this Mac. A proxy named in the environment
        // (`HTTP_PROXY`, `ALL_PROXY`), which ureq would use by itself, has
        // no business with these calls and would hide a running daemon.
        .proxy(None)
        .build()
        .into()
}

fn finish<T: DeserializeOwned>(
    daemon: &Daemon,
    sent: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<T, ClientError> {
    let address = daemon.address.as_str();
    let mut resp = sent.map_err(|e| failed(address, e))?;
    let status = resp.status().as_u16();
    let text = resp
        .body_mut()
        .read_to_string()
        .map_err(|e| failed(address, e))?;
    if status == 401 {
        return Err(ClientError::NotTrusted {
            address: address.to_string(),
        });
    }
    if !(200..300).contains(&status) {
        let message = serde_json::from_str::<Failure>(&text)
            .map(|e| e.error)
            .unwrap_or(text);
        return Err(ClientError::Failed { message });
    }
    parse(&text)
}

fn parse<T: DeserializeOwned>(text: &str) -> Result<T, ClientError> {
    serde_json::from_str(text).map_err(|e| ClientError::Protocol {
        message: e.to_string(),
    })
}

/// The address of a control API call, for an address that is one.
pub(crate) fn url(daemon: &Daemon, path: &str) -> Result<String, ClientError> {
    Ok(format!(
        "http://{}/dedupd/v1/{path}",
        dedupd_api::url::socket_address(checked(&daemon.address)?)
    ))
}

fn get<T: DeserializeOwned>(
    daemon: &Daemon,
    path: &str,
    timeout: Duration,
) -> Result<T, ClientError> {
    let request = daemon.sign(agent(Some(timeout)).get(url(daemon, path)?));
    finish(daemon, request.call())
}

fn post<T: DeserializeOwned>(
    daemon: &Daemon,
    path: &str,
    body: &impl Serialize,
    timeout: Duration,
) -> Result<T, ClientError> {
    let request = daemon.sign(agent(Some(timeout)).post(url(daemon, path)?));
    finish(daemon, request.send_json(body))
}

/// What the daemon holds and what it is doing. Fails with `NotRunning` when
/// no daemon answers, which is also how to find out whether one is there.
#[uniffi::export]
pub fn status(daemon: Daemon) -> Result<DaemonStatus, ClientError> {
    get(&daemon, "status", Duration::from_secs(10))
}

fn pull_body(
    model: String,
    apps: Vec<App>,
    include: Vec<String>,
    offline: bool,
    kind: JobKind,
) -> PullBody {
    PullBody {
        model,
        apps,
        include,
        offline,
        kind,
    }
}

/// Fetch a model into the store and activate it in `apps`. Returns when the
/// daemon has finished, which for a large model takes as long as the
/// download; `status` reports progress meanwhile. With `offline`, only what
/// dedupd has kept is used. `kind` says whether the job is shown as a
/// download or as an activation of a stored model.
#[uniffi::export]
pub fn pull(
    daemon: Daemon,
    model: String,
    apps: Vec<App>,
    include: Vec<String>,
    offline: bool,
    kind: JobKind,
) -> Result<PullResult, ClientError> {
    let body = pull_body(model, apps, include, offline, kind);
    let request = daemon.sign(agent(None).post(url(&daemon, "pull")?));
    finish(&daemon, request.send_json(&body))
}

/// Have the daemon look at the app folders now instead of waiting for its
/// next pass.
#[uniffi::export]
pub fn scan(daemon: Daemon) -> Result<ScanResult, ClientError> {
    let request = daemon.sign(agent(None).post(url(&daemon, "scan")?));
    finish(&daemon, request.send_empty())
}

/// Every model the daemon knows.
#[uniffi::export]
pub fn models(daemon: Daemon) -> Result<Vec<LibraryModel>, ClientError> {
    get::<ModelList>(&daemon, "models", QUICK).map(|list| list.models)
}

/// Every app with its installed version and the formats dedupd can put
/// into it, in the daemon's order, and the Mac they are on.
#[uniffi::export]
pub fn apps(daemon: Daemon) -> Result<AppList, ClientError> {
    get(&daemon, "apps", QUICK)
}

/// Everything about one model in the library: its revisions and files,
/// where each app has them, and how it can be used.
#[uniffi::export]
pub fn model(daemon: Daemon, repo: String) -> Result<ModelDetail, ClientError> {
    get(&daemon, &format!("models/{}", encode_path(&repo)), QUICK)
}

/// The model a repository of the library is an edition of, with every
/// edition dedupd holds.
#[uniffi::export]
pub fn family(daemon: Daemon, repo: String) -> Result<FamilyDetail, ClientError> {
    get(&daemon, &format!("families/{}", encode_path(&repo)), QUICK)
}

/// The store, the archive and each app's folder, with what is in them.
#[uniffi::export]
pub fn locations(daemon: Daemon) -> Result<Locations, ClientError> {
    get(&daemon, "locations", QUICK)
}

/// Search the provider. The daemon asks, with its token and within the
/// provider's limits, and marks what is already here.
#[uniffi::export]
pub fn search(daemon: Daemon, query: SearchQuery) -> Result<SearchPage, ClientError> {
    let mut parts = Vec::new();
    for (name, value) in [
        ("source", query.source.as_str()),
        ("q", query.text.as_str()),
        ("format", query.format.as_str()),
        ("task", query.task.as_str()),
        ("license", query.license.as_str()),
        ("author", query.author.as_str()),
        ("sort", query.sort.word()),
        ("cursor", query.cursor.as_deref().unwrap_or("")),
    ] {
        if !value.is_empty() {
            parts.push(format!("{name}={}", encode_component(value)));
        }
    }
    get(&daemon, &format!("hub/search?{}", parts.join("&")), PATIENT)
}

/// Everything the provider says about one model, before anything is
/// downloaded: its files, the ways it can be used, and related models.
#[uniffi::export]
pub fn hub_model(daemon: Daemon, repo: String) -> Result<HubModel, ClientError> {
    get(
        &daemon,
        &format!("hub/models/{}", encode_path(&repo)),
        PATIENT,
    )
}

/// The download queue. The event stream delivers the same thing whenever
/// it changes; this is for asking once.
#[uniffi::export]
pub fn downloads(daemon: Daemon) -> Result<Downloads, ClientError> {
    get(&daemon, "downloads", QUICK)
}

/// What happened to the models in the apps, newest first: activations,
/// deactivations, archives and restores, each with its result.
#[uniffi::export]
pub fn activity(daemon: Daemon) -> Result<Vec<ActivityEntry>, ClientError> {
    get::<ActivityList>(&daemon, "activity", QUICK).map(|list| list.entries)
}

/// The favorite models, newest first, and how the likes on Hugging Face
/// are brought in.
#[uniffi::export]
pub fn favorites(daemon: Daemon) -> Result<Favorites, ClientError> {
    get(&daemon, "favorites", QUICK)
}

/// Mark `repo` (`org/repo`) as a favorite, or no longer.
#[uniffi::export]
pub fn set_favorite(
    daemon: Daemon,
    repo: String,
    favorite: bool,
) -> Result<Favorites, ClientError> {
    post(
        &daemon,
        "favorites",
        &FavoriteBody { repo, favorite },
        QUICK,
    )
}

/// Read the likes on Hugging Face now, and bring them in.
#[uniffi::export]
pub fn sync_favorites(daemon: Daemon) -> Result<Favorites, ClientError> {
    post(&daemon, "favorites/sync", &serde_json::json!({}), PATIENT)
}

/// One job with its files and its history.
#[uniffi::export]
pub fn download(daemon: Daemon, id: i64) -> Result<JobDetail, ClientError> {
    get(&daemon, &format!("downloads/{id}"), QUICK)
}

/// Queue `model` (`org/repo`, `org/repo:Q4_K_M` or `org/repo@revision`) to
/// be activated in `apps`. Returns at once; the event stream tells how it
/// goes. With `offline`, only what dedupd has kept is used, which activates
/// a stored model without asking the provider. `kind` says whether the job
/// is shown as a download or as an activation.
#[uniffi::export]
pub fn enqueue(
    daemon: Daemon,
    model: String,
    apps: Vec<App>,
    include: Vec<String>,
    offline: bool,
    kind: JobKind,
) -> Result<Enqueued, ClientError> {
    let body = pull_body(model, apps, include, offline, kind);
    post(&daemon, "downloads", &body, QUICK)
}

/// Act on a job. The job's `actions` say which ones its state allows; the
/// daemon refuses the others.
#[uniffi::export]
pub fn download_action(daemon: Daemon, id: i64, action: JobAction) -> Result<(), ClientError> {
    let path = format!("downloads/{id}/{}", action.as_str());
    post::<JobRef>(&daemon, &path, &serde_json::json!({}), QUICK).map(|_| ())
}

/// Drop the finished and cancelled jobs from the list. Returns how many
/// there were.
#[uniffi::export]
pub fn clear_downloads(daemon: Daemon) -> Result<u64, ClientError> {
    post::<Cleared>(&daemon, "downloads/clear", &serde_json::json!({}), QUICK).map(|c| c.removed)
}

/// Ask the provider whether it still has `repo` and whether `main` moved.
#[uniffi::export]
pub fn check_upstream(daemon: Daemon, repo: String) -> Result<UpstreamCheck, ClientError> {
    post(&daemon, "check", &RepoBody { repo }, PATIENT)
}

/// Drop `repo` from the library, so its files can be cleaned up.
/// Refused while an app still has files of it.
#[uniffi::export]
pub fn forget(daemon: Daemon, repo: String) -> Result<(), ClientError> {
    post::<RepoBody>(&daemon, "forget", &RepoBody { repo }, QUICK).map(|_| ())
}

/// What taking `repo` out of `app` would delete; with `apply`, delete it.
/// `paths` limits the removal to the files the owner saw and agreed to.
/// The store keeps everything, so the model can be activated again.
#[uniffi::export]
pub fn unplace(
    daemon: Daemon,
    repo: String,
    app: App,
    apply: bool,
    paths: Option<Vec<String>>,
) -> Result<UnplacePlan, ClientError> {
    let body = UnplaceBody {
        repo,
        app,
        apply,
        paths,
    };
    post(&daemon, "unplace", &body, PATIENT)
}

/// What archiving `repo` would do: which apps it is taken out of, and how
/// much leaves the internal disk. Nothing is changed. Refused when the
/// archive disk is not attached.
#[uniffi::export]
pub fn archive_plan(
    daemon: Daemon,
    repo: String,
    to: Option<String>,
) -> Result<ArchivePlan, ClientError> {
    let body = MoveBody {
        repo,
        to,
        apply: false,
    };
    post(&daemon, "archive", &body, PATIENT)
}

/// Archive `repo` to the archive named `to` (without it, the backup
/// archive or the only one): out of every app and off the internal disk,
/// once the archive holds a good copy of every file. Returns at once; the
/// event stream tells how it goes (`moving`).
#[uniffi::export]
pub fn archive_model(daemon: Daemon, repo: String, to: Option<String>) -> Result<(), ClientError> {
    let body = MoveBody {
        repo,
        to,
        apply: true,
    };
    post::<Started>(&daemon, "archive", &body, PATIENT).map(|_| ())
}

/// What restoring `repo` into the store named `into` (without it, the
/// primary store) would copy, and from where.
#[uniffi::export]
pub fn restore_plan(
    daemon: Daemon,
    repo: String,
    into: Option<String>,
) -> Result<RestorePlan, ClientError> {
    let body = MoveBody {
        repo,
        to: into,
        apply: false,
    };
    post(&daemon, "restore", &body, PATIENT)
}

/// Copy `repo` into the store named `into` (without it, the primary
/// store), from another store or an archive. Returns at once; the event
/// stream tells how it goes (`moving`). The model is put into no app.
#[uniffi::export]
pub fn restore_model(
    daemon: Daemon,
    repo: String,
    into: Option<String>,
) -> Result<(), ClientError> {
    let body = MoveBody {
        repo,
        to: into,
        apply: true,
    };
    post::<Started>(&daemon, "restore", &body, PATIENT).map(|_| ())
}

/// What deleting `repo` for good would remove: from the apps, the stores
/// and the archives. Nothing is changed.
#[uniffi::export]
pub fn delete_plan(daemon: Daemon, repo: String) -> Result<DeletePlan, ClientError> {
    let body = DeleteBody { repo, apply: false };
    post(&daemon, "delete", &body, PATIENT)
}

/// Delete `repo` for good. Returns at once; the event stream tells how it
/// goes (`moving`).
#[uniffi::export]
pub fn delete_model(daemon: Daemon, repo: String) -> Result<(), ClientError> {
    let body = DeleteBody { repo, apply: true };
    post::<Started>(&daemon, "delete", &body, PATIENT).map(|_| ())
}

/// The archive or restore that is running, or the last one; `None` when
/// there has been none since the daemon started.
#[uniffi::export]
pub fn model_move(daemon: Daemon) -> Result<Option<ModelMove>, ClientError> {
    get(&daemon, "move", QUICK)
}

/// The stored files that could be removed. With `offload`, also the local
/// copies of files that are on the archive disk and in no app.
#[uniffi::export]
pub fn gc_plan(daemon: Daemon, offload: bool) -> Result<GcPlan, ClientError> {
    get(&daemon, &format!("gc?offload={offload}"), PATIENT)
}

/// Remove exactly the files named, by sha256, as far as they are still
/// removable. `orphans` are deleted for good; `offload` loses only its
/// local copy.
#[uniffi::export]
pub fn gc_apply(
    daemon: Daemon,
    orphans: Vec<String>,
    offload: Vec<String>,
) -> Result<GcPlan, ClientError> {
    post(&daemon, "gc", &GcBody { orphans, offload }, PATIENT)
}

/// Start a check of the whole store. It runs in the daemon, for as long
/// as hashing everything takes.
#[uniffi::export]
pub fn start_store_check(daemon: Daemon) -> Result<(), ClientError> {
    post::<Started>(&daemon, "verify", &serde_json::json!({}), QUICK).map(|_| ())
}

/// The running check, or what the last one found.
#[uniffi::export]
pub fn store_check(daemon: Daemon) -> Result<StoreCheck, ClientError> {
    get(&daemon, "verify", QUICK)
}

/// The daemon's settings.
#[uniffi::export]
pub fn settings(daemon: Daemon) -> Result<DaemonSettings, ClientError> {
    get(&daemon, "config", QUICK)
}

/// Change settings in the daemon's config file. The download limits apply
/// at once; the answer says whether the rest needs a restart.
#[uniffi::export]
pub fn update_settings(
    daemon: Daemon,
    changes: Vec<SettingChange>,
) -> Result<DaemonSettings, ClientError> {
    let body: BTreeMap<_, _> = changes.into_iter().map(|c| (c.key, c.value)).collect();
    let request = daemon.sign(agent(Some(QUICK)).put(url(&daemon, "config")?));
    finish(&daemon, request.send_json(&body))
}

/// Set the list of archives: every one, and the folder of the backup
/// archive (or none). It takes effect at once. Refused, with nothing
/// changed, when two have one name or one folder.
#[uniffi::export]
pub fn set_archives(
    daemon: Daemon,
    archives: Vec<ArchiveEntry>,
    backup: Option<String>,
) -> Result<DaemonSettings, ClientError> {
    let body = ArchivesBody { archives, backup };
    let request = daemon.sign(agent(Some(QUICK)).put(url(&daemon, "config/archives")?));
    finish(&daemon, request.send_json(&body))
}

/// Set the stores besides the one in dedupd's home. It takes effect at
/// once. Refused, with nothing changed, when a store would not be on an
/// attached APFS disk of its own, or two have one name or one folder.
#[uniffi::export]
pub fn set_stores(
    daemon: Daemon,
    stores: Vec<ArchiveEntry>,
) -> Result<DaemonSettings, ClientError> {
    let body = StoresBody { stores };
    let request = daemon.sign(agent(Some(QUICK)).put(url(&daemon, "config/stores")?));
    finish(&daemon, request.send_json(&body))
}

/// The last `lines` lines of the daemon's log.
#[uniffi::export]
pub fn log_tail(daemon: Daemon, lines: u32) -> Result<LogTail, ClientError> {
    get(&daemon, &format!("log?lines={lines}"), QUICK)
}

/// The key the daemon holds for checking the owner's agreement to a model
/// the safety check forbids, if one is enrolled.
#[uniffi::export]
pub fn override_key(daemon: Daemon) -> Result<OverrideKey, ClientError> {
    get(&daemon, "override/key", QUICK)
}

/// Enroll the owner's public key, or replace the enrolled one with a key
/// that the old one signed for (`EnrollKey::signature`).
#[uniffi::export]
pub fn enroll_override_key(daemon: Daemon, key: EnrollKey) -> Result<OverrideKey, ClientError> {
    let request = daemon.sign(agent(Some(QUICK)).put(url(&daemon, "override/key")?));
    finish(&daemon, request.send_json(&key))
}

/// What the owner must sign to let download `id`, which the safety check
/// stopped, go on. Fails with `Failed` when no key is enrolled or the job
/// is not waiting on the check.
#[uniffi::export]
pub fn consent_request(daemon: Daemon, id: i64) -> Result<ConsentRequest, ClientError> {
    post(
        &daemon,
        &format!("downloads/{id}/override/request"),
        &serde_json::json!({}),
        QUICK,
    )
}

/// Give the owner's signature of a [`ConsentRequest`]'s message. The
/// daemon checks it against the enrolled key before the job goes on.
#[uniffi::export]
pub fn consent_give(daemon: Daemon, id: i64, given: ConsentGiven) -> Result<(), ClientError> {
    post::<JobRef>(&daemon, &format!("downloads/{id}/override"), &given, QUICK).map(|_| ())
}

/// The virus scanner: whether ClamAV is on this Mac, whether dedupd has set
/// it up, and whether signatures are being fetched. Looks for the programs
/// again, so what the owner just installed shows.
#[uniffi::export]
pub fn scanner_engines(daemon: Daemon) -> Result<ScannerEngines, ClientError> {
    get(&daemon, "scanner", QUICK)
}

/// Start fetching signatures for the scanner (`clamav`) with the owner's
/// `freshclam`. The first time this sets it up. It runs in the background;
/// the event stream and `scanner_engines` tell when it ends.
#[uniffi::export]
pub fn scanner_update(daemon: Daemon, engine: String) -> Result<(), ClientError> {
    post::<Started>(&daemon, "scanner/update", &EngineBody { engine }, QUICK).map(|_| ())
}

/// Have the daemon stop and start again, which makes it read its settings.
#[uniffi::export]
pub fn restart(daemon: Daemon) -> Result<(), ClientError> {
    post::<Started>(&daemon, "restart", &serde_json::json!({}), QUICK).map(|_| ())
}
