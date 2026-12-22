//! The daemon itself: what it holds, its settings, its background work and
//! the event stream.

use crate::app::App;
use crate::jobs::Downloads;
use crate::moves::ModelMove;
use serde::{Deserialize, Serialize, Serializer};

/// Where the daemon listens unless `listen` in its `config.toml` says
/// otherwise.
pub const DEFAULT_ADDRESS: &str = "127.0.0.1:8642";

/// What an app holds altogether.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AppUsage {
    pub app: App,
    pub files: u64,
    pub bytes: u64,
}

/// One model in the totals.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Repository {
    pub provider: String,
    pub name: String,
    /// The commit `main` pointed at when the provider was last asked.
    pub commit: Option<String>,
    /// Files of the kept revisions that are in the store.
    pub stored_files: u64,
    pub stored_bytes: u64,
    /// App files that hold this model's content.
    pub files: u64,
    pub bytes: u64,
    pub verified: u64,
    pub mismatch: u64,
    pub not_upstream: u64,
    pub unchecked: u64,
    /// The owner archived the model: its files are on the archive disk only.
    pub archived: bool,
}

/// The daemon as a process.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DaemonInfo {
    pub pid: u32,
    /// Seconds since the epoch.
    pub started_at: i64,
    pub listen: String,
    pub executable: Option<String>,
    /// The launchd label it runs under; `None` when it was started by hand.
    pub managed_by: Option<String>,
    /// A Hugging Face token is sent with requests.
    pub token: bool,
    /// Where the token comes from: a variable's name or a file's path.
    pub token_source: Option<String>,
    pub max_connections: u64,
    pub speed_limit: u64,
    /// The whole store is being checked.
    pub checking: bool,
    pub last_check_at: Option<i64>,
}

/// What the daemon holds and what it is doing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DaemonStatus {
    pub version: String,
    pub home: String,
    pub endpoint: String,
    /// The backup archive's folder, when one is configured.
    pub archive_path: Option<String>,
    pub archive_attached: bool,
    /// Every archive, the backup archive first.
    #[serde(default)]
    pub archives: Vec<ArchiveSetting>,
    /// Every store, the one in dedupd's home first.
    #[serde(default)]
    pub stores: Vec<StoreSetting>,
    pub store_files: u64,
    pub store_bytes: u64,
    /// Bytes of app files that share disk blocks with the store.
    pub shared_bytes: u64,
    /// Bytes of the downloads in flight, and how many have arrived.
    pub downloading_total: u64,
    pub downloading_done: u64,
    pub apps: Vec<AppUsage>,
    pub repositories: Vec<Repository>,
    pub daemon: DaemonInfo,
    /// The virus scanner, if the owner has one.
    #[serde(default)]
    pub scanner: crate::audit::ScannerInfo,
}

/// What one pass over the app folders did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ScanResult {
    /// App files that no longer exist and were dropped from the records.
    pub forgotten: u64,
    /// App files brought into the store.
    pub adopted: u64,
    pub adopted_bytes: u64,
    /// Files that were in the store but not in its records, such as after
    /// the database was removed, and are recorded again.
    #[serde(default)]
    pub recognised: u64,
    /// Duplicate app files swapped for clones.
    pub reclaimed: u64,
    pub reclaimed_bytes: u64,
    /// Files copied to the archive disk.
    pub archived: u64,
    pub errors: Vec<String>,
}

/// The check of the whole store: the one that is running, or what the last
/// one found.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StoreCheck {
    pub running: bool,
    /// Seconds since the epoch.
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub checked: u64,
    pub bytes: u64,
    /// sha256 of the files whose content no longer matches their name.
    pub damaged: Vec<String>,
    /// sha256 of the files that are in neither the store nor the archive.
    pub missing: Vec<String>,
    pub only_in_archive: u64,
    /// Files that are not in the store while the archive disk is away, so
    /// nothing says whether it has them.
    #[serde(default)]
    pub archive_away: u64,
    pub error: Option<String>,
}

/// One archive (a cold location) as the settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ArchiveSetting {
    pub name: String,
    pub path: String,
    /// It gets a copy of every stored file (the backup).
    pub backup: bool,
    /// Its disk is attached.
    pub attached: bool,
    /// It is on the same disk as the store, so it is no protection against
    /// losing that disk.
    pub same_disk_as_store: bool,
}

/// One store (a warm location) as the status and the settings show it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct StoreSetting {
    pub name: String,
    pub path: String,
    /// The store in dedupd's own home, which cannot be removed.
    pub primary: bool,
    /// Its disk is attached.
    pub attached: bool,
    /// The apps whose folders are on its disk, which it serves.
    pub apps: Vec<crate::app::App>,
    /// The size of its disk and the bytes free on it; 0 while it is away.
    pub total: u64,
    pub free: u64,
}

/// The request body of `PUT config/stores`: the stores besides the one in
/// dedupd's home. A picked folder becomes the `dedupd` folder in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoresBody {
    pub stores: Vec<ArchiveEntry>,
}

/// One archive in a request to change the list: its name (empty for the
/// disk's name) and the folder picked for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ArchiveEntry {
    pub name: String,
    pub path: String,
}

/// The request body of `PUT config/archives`: the whole list of archives,
/// and the folder of the one that is the backup, if any. A picked folder
/// becomes the `dedupd` folder in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ArchivesBody {
    pub archives: Vec<ArchiveEntry>,
    #[serde(default)]
    pub backup: Option<String>,
}

/// The settings in the daemon's config file, defaults filled in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DaemonSettings {
    pub path: String,
    pub listen: String,
    pub hf_endpoint: String,
    /// The backup archive's folder (`archive` in the file).
    pub archive: Option<String>,
    /// Every archive, the backup archive first.
    #[serde(default)]
    pub archives: Vec<ArchiveSetting>,
    /// Every store, the one in dedupd's home first.
    #[serde(default)]
    pub stores: Vec<StoreSetting>,
    pub bionic_models: String,
    pub ollama_models: String,
    pub hf_cache: String,
    pub reclaim: bool,
    pub set_env: bool,
    pub verify_days: u64,
    pub scan_interval: u64,
    pub max_connections: u64,
    pub speed_limit: u64,
    /// The percentages of the GPU's memory a model is judged by; 80 and 100
    /// from a daemon older than 0.6.0.
    #[serde(default = "default_fit_up_to")]
    pub fit_up_to: u64,
    #[serde(default = "default_tight_up_to")]
    pub tight_up_to: u64,
    /// The running daemon still uses older settings.
    pub restart_needed: bool,
}

fn default_fit_up_to() -> u64 {
    80
}

fn default_tight_up_to() -> u64 {
    100
}

/// A setting, by its name in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum Setting {
    Listen,
    HfEndpoint,
    Archive,
    BionicModels,
    OllamaModels,
    HfCache,
    Reclaim,
    SetEnv,
    VerifyDays,
    ScanInterval,
    MaxConnections,
    SpeedLimit,
    FitUpTo,
    TightUpTo,
}

crate::all_variants!(
    Setting: Listen,
    HfEndpoint,
    Archive,
    BionicModels,
    OllamaModels,
    HfCache,
    Reclaim,
    SetEnv,
    VerifyDays,
    ScanInterval,
    MaxConnections,
    SpeedLimit,
    FitUpTo,
    TightUpTo,
);

impl Setting {
    /// The name in `config.toml`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Setting::Listen => "listen",
            Setting::HfEndpoint => "hf_endpoint",
            Setting::Archive => "archive",
            Setting::BionicModels => "bionic_models",
            Setting::OllamaModels => "ollama_models",
            Setting::HfCache => "hf_cache",
            Setting::Reclaim => "reclaim",
            Setting::SetEnv => "set_env",
            Setting::VerifyDays => "verify_days",
            Setting::ScanInterval => "scan_interval",
            Setting::MaxConnections => "max_connections",
            Setting::SpeedLimit => "speed_limit",
            Setting::FitUpTo => "fit_up_to",
            Setting::TightUpTo => "tight_up_to",
        }
    }
}

/// A setting's new value. On the wire it is the plain JSON value, and
/// `null` for `Unset`.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum))]
pub enum SettingValue {
    Text {
        value: String,
    },
    Number {
        value: u64,
    },
    Flag {
        value: bool,
    },
    /// Remove the setting, so its default applies.
    Unset,
}

impl Serialize for SettingValue {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            SettingValue::Text { value } => s.serialize_str(value),
            SettingValue::Number { value } => s.serialize_u64(*value),
            SettingValue::Flag { value } => s.serialize_bool(*value),
            SettingValue::Unset => s.serialize_none(),
        }
    }
}

/// A setting to change.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct SettingChange {
    pub key: Setting,
    pub value: SettingValue,
}

/// The last lines of the daemon's log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct LogTail {
    pub path: String,
    pub lines: Vec<String>,
}

/// What `dedupd daemon status --json` prints: the launchd agent that runs the
/// daemon at login, and the program it runs. The app's Daemon screen reads
/// it from the command it carries, not from the daemon, which may not run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentState {
    /// The launchd label.
    pub label: String,
    /// The agent's file under `~/Library/LaunchAgents`.
    pub plist: String,
    /// The agent's file is there.
    pub installed: bool,
    /// launchd has the agent loaded.
    pub running: bool,
    pub home: String,
    /// The copy of dedupd the agent runs, under the home.
    pub program: String,
    /// The version that copy reports; `None` when it is not there.
    pub installed_version: Option<String>,
    /// That copy is the same file, byte for byte, as the program asked.
    pub same_build: bool,
    /// The version of the program asked.
    pub version: String,
    pub log: String,
}

/// How the `dedupd` command stands on the owner's search path (`dedupd
/// shell-command status --json`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShellCommandLink {
    /// Nothing is at the path.
    Absent,
    /// A link to the program asked.
    Linked,
    /// A link dedupd made, to the program of another copy of the app.
    Elsewhere,
    /// A link dedupd made, to a program that is no longer there.
    Broken,
    /// Something that dedupd did not make is at the path; it is never
    /// written over or removed.
    Occupied,
}

/// What `dedupd shell-command status --json` prints. The app's Settings read
/// it from the command they carry, not from the daemon.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShellCommandState {
    /// Where the link is, or would be made: `dedupd` in the chosen folder.
    pub path: String,
    pub link: ShellCommandLink,
    /// What the link points at, when it is a link dedupd made.
    pub target: Option<String>,
    /// The program asked, with its links followed.
    pub program: String,
    /// That program is the one inside an app (`Contents/Helpers/dedupd`),
    /// which is the only kind a link is made to.
    pub in_app: bool,
    /// The folder is on the search path of the command's caller. From the
    /// app that is the login session's, not the owner's shell's.
    pub on_path: bool,
}

/// One line of the daemon's event stream: everything that changes often.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct DaemonEvent {
    pub seq: u64,
    /// Goes up when what the store or the apps hold has changed.
    pub library: u64,
    /// The whole store is being checked.
    pub checking: bool,
    /// The archive or restore of one model that is running, or the last one.
    pub moving: Option<ModelMove>,
    /// The install, update or removal of a scanning engine that runs, or the
    /// last one.
    pub scanner: Option<crate::scanner::EngineWork>,
    pub downloads: Downloads,
}

/// The answer to a request that failed, with why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Failure {
    pub error: String,
}

/// The answer to a request that starts something in the background.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Started {
    pub started: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn settings_from_an_older_daemon_read_with_the_standard_limits() {
        let old = r#"{"path": "p", "listen": "l", "hf_endpoint": "h", "archive": null,
            "bionic_models": "b", "ollama_models": "o", "hf_cache": "c", "reclaim": true,
            "set_env": false, "verify_days": 7, "scan_interval": 300, "max_connections": 8,
            "speed_limit": 0, "restart_needed": false}"#;
        let settings: DaemonSettings = serde_json::from_str(old).unwrap();
        assert_eq!((settings.fit_up_to, settings.tight_up_to), (80, 100));
    }

    #[test]
    fn a_change_is_sent_as_the_plain_value() {
        let changes: BTreeMap<Setting, SettingValue> = [
            (Setting::Listen, SettingValue::Text { value: "a".into() }),
            (Setting::VerifyDays, SettingValue::Number { value: 3 }),
            (Setting::Reclaim, SettingValue::Flag { value: false }),
            (Setting::Archive, SettingValue::Unset),
        ]
        .into();
        assert_eq!(
            serde_json::to_string(&changes).unwrap(),
            r#"{"listen":"a","archive":null,"reclaim":false,"verify_days":3}"#
        );
    }

    #[test]
    fn a_setting_is_named_as_in_the_config_file() {
        let read: Setting = serde_json::from_str("\"max_connections\"").unwrap();
        assert_eq!(read.as_str(), "max_connections");
        crate::same_words(&Setting::ALL, Setting::as_str);
    }
}
