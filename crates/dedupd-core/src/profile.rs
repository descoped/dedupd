//! App profiles: for each app, the ways a model can be put into it, what
//! each costs in disk space, and the versions of the app it was tested with.
//!
//! The profiles are data (`profiles/*.toml`, compiled in). `Profile::decide`
//! turns a profile, what is known about a model and the installed version of
//! the app into one answer: the method, its cost and a reason in a sentence.
//! The same input always gives the same answer.

use crate::kind::Kind;
use crate::place::AppDirs;
use crate::refusals::Refusals;
use crate::store::Store;
use dedupd_api::app::{App, AppInfo, Machine, Taken};
use dedupd_api::library::{Cost, Decision, DecisionState, Format, VersionState};
use dedupd_provider::{Sources, names};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const SOURCES: [&str; 4] = [
    include_str!("../profiles/bionic.toml"),
    include_str!("../profiles/ollama.toml"),
    include_str!("../profiles/hf.toml"),
    include_str!("../profiles/source_cache.toml"),
];

/// New disk space a method takes, in words.
pub fn cost_label(cost: Cost) -> &'static str {
    match cost {
        Cost::None => "no new disk space",
        Cost::Megabytes => "some megabytes of new disk space",
        Cost::Full => "a second copy",
    }
}

/// Where an app's installed version is read from.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Detect {
    /// The app bundle whose `Info.plist` states the version.
    pub bundle: Option<String>,
    /// A file in the app's models folder that holds the version.
    pub file: Option<String>,
    /// The app's command line tool, inside the bundle.
    pub command: Option<String>,
}

/// A trait of a model that can rule a method out. A profile names one by
/// its lower-case word; a word that is not here does not parse, so a
/// misspelt one cannot leave a model offered that the app cannot take.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Trait {
    /// A GGUF in several parts.
    Split,
    /// A draft model, which helps another one answer faster.
    Draft,
}

/// One way of putting a model into an app.
///
/// `dedupd apps --json` prints this as it is: a field renamed here is
/// renamed in that output.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Method {
    pub id: String,
    /// Whether dedupd can do it. A method that is not built yet still
    /// tells the owner that the app could take the model.
    pub built: bool,
    pub cost: Cost,
    /// The formats it applies to.
    pub formats: Vec<Format>,
    /// The quantization widths the app runs; empty when that does not matter.
    #[serde(default)]
    pub bits: Vec<u32>,
    /// The kinds of model the app runs; empty when it takes files of any
    /// kind. A model whose kind is not known is not refused.
    #[serde(default)]
    pub kinds: Vec<Kind>,
    /// The method asks the installed app about the model, so the app has
    /// to be found.
    #[serde(default)]
    pub needs_app: bool,
    /// What rules the method out: a trait of the model and the reason.
    #[serde(default)]
    pub unless: BTreeMap<Trait, String>,
    /// What to tell the owner when this is the answer.
    pub says: String,
    /// The versions of the app it was run against.
    #[serde(default)]
    pub tested: Vec<String>,
    /// The versions it is known not to work with.
    #[serde(default)]
    pub broken: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub app: App,
    /// The app's name at the start of a sentence.
    pub name: String,
    /// What to say when no method applies to the model's format.
    pub otherwise: String,
    #[serde(default)]
    pub detect: Detect,
    /// Cheapest first.
    #[serde(rename = "method")]
    pub methods: Vec<Method>,
}

/// What a decision needs to know about a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Traits {
    pub format: Format,
    /// A GGUF in several parts.
    pub split: bool,
    pub draft: bool,
    /// What the model is for, where that is known.
    pub kind: Option<Kind>,
    /// The quantization widths in the model: `None` while they are not
    /// known (the model is not downloaded yet), empty for a model that is
    /// not quantized.
    pub bits: Option<Vec<u32>>,
}

impl Traits {
    /// The traits of a set of files with `ggufs` GGUF weight files among
    /// them.
    pub fn of_files(ggufs: usize, formats: &[String]) -> Self {
        let format = match ggufs {
            0 if formats.iter().any(|f| f == "mlx") => Format::Mlx,
            0 => Format::Other,
            _ => Format::Gguf,
        };
        Self {
            format,
            split: ggufs > 1,
            draft: false,
            kind: None,
            bits: None,
        }
    }

    pub fn with_bits(mut self, bits: Option<Vec<u32>>) -> Self {
        self.bits = bits;
        self
    }

    fn has(&self, which: Trait) -> bool {
        match which {
            Trait::Split => self.split,
            Trait::Draft => self.draft,
        }
    }
}

/// The quantization widths of the model whose `config.json` is at `path`;
/// `None` when the file cannot be read.
fn quantization_of(path: &Path) -> Option<Vec<u32>> {
    let config = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    Some(quantization_bits(&config))
}

/// The quantization widths an MLX model's `config.json` names: its default
/// and those of the layers that differ.
///
/// Read by the reader the placer uses (`ollama_mlx::Ways`), so the two
/// never judge by different widths. A width too large to be one is given
/// as the largest number, which no app runs.
pub fn quantization_bits(config: &serde_json::Value) -> Vec<u32> {
    let mut out: Vec<u32> = crate::ollama_mlx::Ways::from_config(config)
        .bits()
        .into_iter()
        .map(|bits| u32::try_from(bits).unwrap_or(u32::MAX))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn list(items: &[String]) -> String {
    match items {
        [] => String::new(),
        [one] => one.clone(),
        [most @ .., last] => format!("{} and {last}", most.join(", ")),
    }
}

fn widths(bits: &[u32]) -> String {
    list(
        &bits
            .iter()
            .map(|b| format!("{b}-bit"))
            .collect::<Vec<String>>(),
    )
}

impl Method {
    fn runs(&self, kind: Kind) -> bool {
        self.kinds.is_empty() || self.kinds.contains(&kind)
    }
}

impl Profile {
    /// Whether `version` of the app was tried: `tested`, `untested`,
    /// `broken`, or `unknown` without a version. For one method, or for any
    /// of them when none is given.
    pub fn version_state(&self, method: Option<&Method>, version: Option<&str>) -> VersionState {
        let Some(version) = version else {
            return VersionState::Unknown;
        };
        let listed = |pick: fn(&Method) -> &Vec<String>| match method {
            Some(m) => pick(m).iter().any(|v| v == version),
            None => self
                .methods
                .iter()
                .any(|m| pick(m).iter().any(|v| v == version)),
        };
        if listed(|m| &m.broken) {
            VersionState::Broken
        } else if listed(|m| &m.tested) {
            VersionState::Tested
        } else {
            VersionState::Untested
        }
    }

    /// Why a model with other bit widths than the app runs is refused. The
    /// claim was only observed with the tested versions, and says so for
    /// any other.
    fn width_reason(&self, method: &Method, traits: &Traits, version: Option<&str>) -> String {
        let wrong: Vec<u32> = traits
            .bits
            .iter()
            .flatten()
            .copied()
            .filter(|b| !method.bits.contains(b))
            .collect();
        let (wrong, runs, format) = (widths(&wrong), widths(&method.bits), traits.format.label());
        match version.filter(|v| method.tested.iter().any(|t| t == v)) {
            Some(v) => format!(
                "{} {v} cannot run {wrong} {format} models; it runs {runs} ones",
                self.name
            ),
            None => format!(
                "{} could not run {wrong} {format} models when dedupd tried it ({}); it ran {runs} ones",
                self.name,
                list(&method.tested)
            ),
        }
    }

    /// Why the model's bit widths rule a method out, if they do.
    fn width_refusal(
        &self,
        method: &Method,
        traits: &Traits,
        version: Option<&str>,
    ) -> Option<String> {
        let bits = traits.bits.as_ref().filter(|_| !method.bits.is_empty())?;
        if bits.is_empty() {
            return Some(format!(
                "dedupd gives {} only {} models that are quantized ({}), and this one is not",
                self.name,
                traits.format.label(),
                widths(&method.bits)
            ));
        }
        bits.iter()
            .any(|b| !method.bits.contains(b))
            .then(|| self.width_reason(method, traits, version))
    }

    fn kind_reason(&self, kind: Kind) -> String {
        format!("{} is not known to run {}", self.name, kind.models())
    }

    /// Why no method of the app takes a model of this kind, if none does.
    /// For a placement that asks nothing else of the profile.
    pub fn kind_refusal(&self, kind: Option<Kind>) -> Option<String> {
        kind.filter(|k| !self.methods.iter().any(|m| m.runs(*k)))
            .map(|k| self.kind_reason(k))
    }

    /// The method for a model, given the app's installed version.
    pub fn decide(&self, traits: &Traits, version: Option<&str>) -> Decision {
        self.decide_as_found(traits, version, version.is_some())
    }

    /// The method for a model, given the app's installed version and
    /// whether the app is `there`: an app can be installed and not say its
    /// version in a way dedupd reads.
    pub fn decide_as_found(&self, traits: &Traits, version: Option<&str>, there: bool) -> Decision {
        let answer = |state: DecisionState, method: Option<&Method>, reason: String| Decision {
            app: self.app,
            state,
            method: method
                .filter(|_| state != DecisionState::No)
                .map(|m| m.id.clone()),
            cost: method
                .filter(|_| state != DecisionState::No)
                .map(|m| m.cost),
            reason,
            version: version.map(str::to_string),
            version_state: self.version_state(method, version),
        };
        // The first reason a method that fits the format gives for not
        // being used, and the first method that is only waiting to be built.
        let mut refused: Option<(&Method, String)> = None;
        let mut planned: Option<&Method> = None;
        for method in &self.methods {
            if !method.formats.contains(&traits.format) {
                continue;
            }
            let reason = if version.is_some_and(|v| method.broken.iter().any(|b| b == v)) {
                Some(format!(
                    "This does not work with {} {}",
                    self.name,
                    version.unwrap_or_default()
                ))
            } else if let Some((_, reason)) = method.unless.iter().find(|(t, _)| traits.has(**t)) {
                Some(reason.clone())
            } else if let Some(kind) = traits.kind.filter(|k| !method.runs(*k)) {
                Some(self.kind_reason(kind))
            } else if let Some(reason) = self.width_refusal(method, traits, version) {
                Some(reason)
            } else if method.needs_app && version.is_none() {
                Some(if there {
                    format!(
                        "The version of {} could not be read, and dedupd asks it about the model first",
                        self.name
                    )
                } else {
                    format!(
                        "{} was not found on this Mac, and dedupd asks it about the model first",
                        self.name
                    )
                })
            } else {
                None
            };
            match reason {
                Some(reason) => {
                    refused.get_or_insert((method, reason));
                }
                None if method.built => {
                    return answer(DecisionState::Ready, Some(method), method.says.clone());
                }
                None => {
                    planned.get_or_insert(method);
                }
            }
        }
        match (planned, refused) {
            (Some(method), _) => answer(DecisionState::Planned, Some(method), method.says.clone()),
            (None, Some((method, reason))) => answer(DecisionState::No, Some(method), reason),
            (None, None) => answer(DecisionState::No, None, self.otherwise.clone()),
        }
    }
}

/// Every app's profile, in the order of `App::ALL`.
pub fn profiles() -> &'static [Profile] {
    static PROFILES: OnceLock<Vec<Profile>> = OnceLock::new();
    PROFILES.get_or_init(|| {
        let parsed: Vec<Profile> = SOURCES
            .iter()
            .map(|text| toml::from_str(text).expect("a profile that is compiled in is valid"))
            .collect();
        App::ALL
            .iter()
            .map(|app| {
                parsed
                    .iter()
                    .find(|p| p.app == *app)
                    .cloned()
                    .expect("every app has a profile")
            })
            .collect()
    })
}

pub fn profile(app: App) -> &'static Profile {
    profiles()
        .iter()
        .find(|p| p.app == app)
        .expect("every app has a profile")
}

/// The versions of the apps that are installed, and their command line
/// tools.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Installed {
    versions: BTreeMap<&'static str, String>,
    commands: BTreeMap<&'static str, PathBuf>,
    /// The apps whose bundle is there, whether or not its version could
    /// be read.
    bundles: BTreeSet<&'static str>,
    /// The Macs a model can be run on, which its fit is judged against.
    pub machines: Vec<Machine>,
    /// Where files can be downloaded from. A model with the host of no such
    /// site in its name is given to no app.
    pub sources: Sources,
}

/// The value of `CFBundleShortVersionString` in an XML property list.
fn bundle_version(plist: &Path) -> Option<String> {
    let text = std::fs::read_to_string(plist).ok()?;
    let rest = text.split("<key>CFBundleShortVersionString</key>").nth(1)?;
    let value = rest.split("<string>").nth(1)?.split("</string>").next()?;
    Some(value.trim().to_string()).filter(|v| !v.is_empty())
}

impl Installed {
    /// Nothing is known about any app.
    pub fn unknown() -> Self {
        Self::default()
    }

    /// The same apps, on these Macs.
    pub fn on(mut self, machines: &[Machine]) -> Self {
        self.machines = machines.to_vec();
        self
    }

    /// The same apps, for models from these sources.
    pub fn for_sources(mut self, sources: Sources) -> Self {
        self.sources = sources;
        self
    }

    /// Read each app's version from where its profile says it is.
    pub fn detect(dirs: &AppDirs) -> Self {
        let mut found = BTreeMap::new();
        let mut commands = BTreeMap::new();
        let mut bundles = BTreeSet::new();
        for p in profiles() {
            if let Some(bundle) = &p.detect.bundle
                && dirs.apps.join(bundle).join("Contents").is_dir()
            {
                bundles.insert(p.app.as_str());
            }
            if let (Some(bundle), Some(command)) = (&p.detect.bundle, &p.detect.command) {
                let command = dirs.apps.join(bundle).join(command);
                if command.is_file() {
                    commands.insert(p.app.as_str(), command);
                }
            }
            let version = match (&p.detect.bundle, &p.detect.file) {
                (Some(bundle), _) => {
                    bundle_version(&dirs.apps.join(bundle).join("Contents/Info.plist"))
                }
                (None, Some(file)) => dirs
                    .models(p.app)
                    .and_then(|dir| std::fs::read_to_string(dir.join(file)).ok())
                    .map(|v| v.trim().to_string())
                    .filter(|v| !v.is_empty()),
                (None, None) => None,
            };
            if let Some(version) = version {
                found.insert(p.app.as_str(), version);
            }
        }
        Self {
            versions: found,
            commands,
            bundles,
            machines: Vec::new(),
            sources: Sources::default(),
        }
    }

    /// Whether the app is installed: its version was read, or its bundle
    /// is there.
    pub fn is_there(&self, app: App) -> bool {
        self.versions.contains_key(app.as_str()) || self.bundles.contains(app.as_str())
    }

    pub fn with(mut self, app: App, version: &str) -> Self {
        self.versions.insert(app.as_str(), version.to_string());
        self
    }

    pub fn version(&self, app: App) -> Option<&str> {
        self.versions.get(app.as_str()).map(String::as_str)
    }

    /// The profiles of the apps there can be with these sources: the cache
    /// of a source's tools is left out when no source has one.
    pub fn profiles(&self) -> impl Iterator<Item = &'static Profile> {
        let cache = self.sources.with_cache().is_some();
        profiles()
            .iter()
            .filter(move |p| p.app != App::SourceCache || cache)
    }

    /// The app's name at the start of a sentence.
    pub fn name(&self, profile: &Profile) -> String {
        match self.sources.with_cache() {
            Some((_, cache)) if profile.app == App::SourceCache => format!("The {}", cache.title),
            _ => profile.name.clone(),
        }
    }

    /// The app's command line tool, when the app is installed and has one.
    pub fn command(&self, app: App) -> Option<&Path> {
        self.commands.get(app.as_str()).map(PathBuf::as_path)
    }
}

/// The answer of every app for one model.
fn decisions(traits: &Traits, installed: &Installed) -> Vec<Decision> {
    installed
        .profiles()
        .map(|p| p.decide_as_found(traits, installed.version(p.app), installed.is_there(p.app)))
        .collect()
}

/// What is asked about one variant.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    /// The model's name, which says what source it is from.
    pub repo: &'a str,
    /// The number of GGUF weight files.
    pub ggufs: usize,
    /// The formats the provider lists for the repository.
    pub formats: &'a [String],
    /// What the model is for, where the provider says.
    pub kind: Option<Kind>,
    /// The variant is a draft model.
    pub draft: bool,
    /// The sha256 of the variant's `config.json`. The bit widths are read
    /// from that file once it is in the store; before that they are not
    /// known.
    pub config: Option<&'a str>,
}

/// What every app says about one variant, and the format it was judged
/// as. The one way to decide: the Library, Discover and a pull all ask here.
pub fn decide_for(
    store: &Store,
    installed: &Installed,
    refusals: &Refusals,
    asked: Asked,
) -> Judged {
    let mut traits = Traits::of_files(asked.ggufs, asked.formats);
    traits.kind = asked.kind;
    traits.draft = asked.draft;
    if asked.ggufs == 0 {
        traits = traits.with_bits(
            asked
                .config
                .and_then(|sha| store.find(sha))
                .and_then(|path| quantization_of(&path)),
        );
    }
    Judged {
        format: traits.format,
        decisions: decisions(&traits, installed)
            .into_iter()
            .map(|d| unless_refused(d, refusals, asked.config))
            .map(
                |d| match not_from_there(&installed.sources, asked.repo, d.app) {
                    Some(reason) => Decision {
                        state: DecisionState::No,
                        method: None,
                        reason,
                        ..d
                    },
                    None => d,
                },
            )
            .collect(),
    }
}

/// Why a model is given to `app` by no method because of where it is from,
/// if so.
fn not_from_there(sources: &Sources, repo: &str, app: App) -> Option<String> {
    // From Ollama's own library, or kept by a build with another source:
    // nobody can be asked for its files, so an activation would fail.
    let foreign = names::host(repo).is_some() && sources.of(repo).is_none();
    if foreign || !names::is_model_name(names::without_host(repo)) {
        return Some("the model is from a source this dedupd does not download from".into());
    }
    not_in_cache(sources, repo, app)
}

/// Why a model is not put into `app` when that is a cache and the model is
/// from another source: a cache names a model as its own source does. The
/// cache it does go into is named.
pub fn not_in_cache(sources: &Sources, repo: &str, app: App) -> Option<String> {
    let own = sources.of(repo).and_then(|(source, _)| source.cache);
    let holds = match (app, own) {
        (App::Hf, None) if names::host(repo).is_none() => return None,
        (App::SourceCache, Some(_)) => return None,
        (App::Hf, _) => "the Hugging Face cache holds only models from Hugging Face".to_string(),
        (App::SourceCache, _) => {
            let Some((source, cache)) = sources.with_cache() else {
                return Some("no source this dedupd has keeps a cache of its own".into());
            };
            format!(
                "the {} holds only models from {}",
                cache.title, source.title
            )
        }
        _ => return None,
    };
    let title = sources.title(repo);
    Some(match own {
        Some(own) => format!("{holds}; one from {title} goes into the {}", own.title),
        None => format!("{holds}, and this one is from {title}"),
    })
}

/// Of `apps`, those that run models; the others only keep files.
pub fn running(apps: &[App]) -> Vec<App> {
    apps.iter()
        .copied()
        .filter(|app| {
            let methods = &profile(*app).methods;
            methods.iter().any(|m| !m.kinds.is_empty())
        })
        .collect()
}

/// The apps that run models and could be given a model of these formats:
/// for one whose files are not judged one by one, a search result or a row
/// of the library.
pub fn would_run(
    installed: &Installed,
    ggufs: usize,
    formats: &[String],
    kind: Option<Kind>,
    bits: Option<Vec<u32>>,
) -> Vec<App> {
    let mut traits = Traits::of_files(ggufs, formats).with_bits(bits);
    traits.kind = kind;
    let ready: Vec<App> = decisions(&traits, installed)
        .into_iter()
        .filter(|d| d.state == DecisionState::Ready)
        .map(|d| d.app)
        .collect();
    running(&ready)
}

/// The names of the apps that run models, and whether one of them runs this
/// kind. An app whose profile names no kinds only keeps files.
pub fn runners(kind: Kind) -> (Vec<&'static str>, bool) {
    let running = || {
        profiles()
            .iter()
            .filter(|p| p.methods.iter().any(|m| !m.kinds.is_empty()))
    };
    let names = running().map(|p| p.name.as_str()).collect();
    let runs = running().any(|p| p.methods.iter().any(|m| m.kinds.contains(&kind)));
    (names, runs)
}

/// The answer of [`decide_for`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Judged {
    pub format: Format,
    /// One per app there is with these sources, in the order of `App::ALL`.
    pub decisions: Vec<Decision>,
}

impl Judged {
    /// The apps that can take the variant now.
    pub fn ready(&self) -> Vec<App> {
        self.decisions
            .iter()
            .filter(|d| d.state == DecisionState::Ready)
            .map(|d| d.app)
            .collect()
    }

    /// One app's answer.
    pub fn of(&self, app: App) -> &Decision {
        self.decisions
            .iter()
            .find(|d| d.app == app)
            .expect("every app has a profile")
    }
}

/// Every app with its installed version and the formats dedupd can put
/// into it.
pub fn apps(installed: &Installed) -> Vec<AppInfo> {
    installed
        .profiles()
        .map(|p| AppInfo {
            app: p.app,
            name: installed.name(p),
            version: installed.version(p.app).map(str::to_string),
            takes: taken(p),
        })
        .collect()
}

/// The formats an app can be given now (those a built method takes), each
/// with its cheapest method's cost. Methods are listed cheapest first.
fn taken(profile: &Profile) -> Vec<Taken> {
    Format::ALL
        .into_iter()
        .filter_map(|format| {
            profile
                .methods
                .iter()
                .find(|m| m.built && m.formats.contains(&format))
                .map(|m| Taken {
                    format,
                    cost: m.cost,
                })
        })
        .collect()
}

/// Turn a `ready` answer into `no` when this version of the app said no to
/// the model (known by the sha256 of its `config.json`) when it was asked
/// before.
fn unless_refused(mut d: Decision, refusals: &Refusals, config: Option<&str>) -> Decision {
    if d.state != DecisionState::Ready {
        return d;
    }
    let (Some(config), Some(version), Some(method)) =
        (config, d.version.as_deref(), d.method.as_deref())
    else {
        return d;
    };
    let Some(refusal) = refusals.find(d.app, version, method, config) else {
        return d;
    };
    let name = profiles()
        .iter()
        .find(|p| p.app == d.app)
        .map_or(d.app.title(), |p| p.name.as_str());
    d.reason = crate::refusals::sentence(name, version, &refusal.reason);
    d.state = DecisionState::No;
    d.method = None;
    d.cost = None;
    d
}

#[cfg(test)]
mod tests {
    use super::*;

    fn traits(format: Format) -> Traits {
        Traits {
            format,
            split: false,
            draft: false,
            kind: None,
            bits: None,
        }
    }

    #[test]
    fn a_kind_an_app_does_not_run_is_not_offered_to_it() {
        let mut image = traits(Format::Gguf);
        image.kind = Some(Kind::Image);
        assert_eq!(
            states(&image),
            [
                (App::Bionic, DecisionState::No),
                (App::Ollama, DecisionState::No),
                // The cache keeps files for any tool.
                (App::Hf, DecisionState::Ready),
            ]
        );
        assert_eq!(
            profile(App::Ollama).decide(&image, None).reason,
            "Ollama is not known to run image models"
        );
        image.kind = Some(Kind::Embedding);
        assert!(
            states(&image)
                .iter()
                .all(|(_, s)| *s == DecisionState::Ready)
        );

        let mut draft = traits(Format::Gguf);
        draft.draft = true;
        assert_eq!(
            profile(App::Ollama).decide(&draft, None).state,
            DecisionState::No
        );
        assert_eq!(
            profile(App::Bionic).decide(&draft, None).state,
            DecisionState::Ready
        );
    }

    fn states(traits: &Traits) -> Vec<(App, DecisionState)> {
        decisions(traits, &Installed::unknown())
            .into_iter()
            .map(|d| (d.app, d.state))
            .collect()
    }

    use DecisionState::{No, Planned, Ready};

    #[test]
    fn every_app_has_a_profile_with_a_method() {
        let all = profiles();
        assert_eq!(all.len(), App::ALL.len());
        for (p, app) in all.iter().zip(App::ALL) {
            assert_eq!(p.app, app);
            assert!(!p.methods.is_empty());
            // A cache of a source's tools states no version.
            let detected = p.detect.bundle.is_some() || p.detect.file.is_some();
            assert_eq!(detected, app != App::SourceCache);
        }
    }

    #[test]
    fn a_single_gguf_is_ready_everywhere_and_costs_nothing() {
        let all = decisions(&traits(Format::Gguf), &Installed::unknown());
        for d in &all {
            assert_eq!(d.state, Ready);
            assert_eq!(d.method.as_deref(), Some("clone"));
            assert_eq!(d.cost, Some(Cost::None));
            assert_eq!(d.version_state, VersionState::Unknown);
        }
        assert_eq!(all.len(), 3);
    }

    #[test]
    fn a_split_gguf_is_refused_by_ollama_with_the_reason() {
        let mut t = traits(Format::Gguf);
        t.split = true;
        assert_eq!(
            states(&t),
            vec![(App::Bionic, Ready), (App::Ollama, No), (App::Hf, Ready)]
        );
        let ollama = profile(App::Ollama).decide(&t, None);
        assert_eq!(
            ollama.reason,
            "Ollama cannot use a GGUF that is split into parts"
        );
        assert_eq!(ollama.method, None);
        assert_eq!(ollama.cost, None);
    }

    #[test]
    fn an_mlx_model_goes_into_ollama_when_its_widths_are_run() {
        for bits in [None, Some(vec![4]), Some(vec![4, 8])] {
            let t = traits(Format::Mlx).with_bits(bits);
            let d = profile(App::Ollama).decide(&t, Some("0.40.16"));
            assert_eq!(d.state, Ready);
            assert_eq!(d.method.as_deref(), Some("clone-with-rewritten-index"));
            assert_eq!(d.cost, Some(Cost::Megabytes));
            assert_eq!(d.version_state, VersionState::Tested);
            // Another version is used all the same, and said to be untried.
            let d = profile(App::Ollama).decide(&t, Some("0.41.0"));
            assert_eq!(d.state, Ready);
            assert_eq!(d.version_state, VersionState::Untested);
        }
    }

    #[test]
    fn the_method_that_asks_the_app_needs_the_app() {
        let t = traits(Format::Mlx).with_bits(Some(vec![4]));
        assert_eq!(
            states(&t),
            vec![(App::Bionic, Ready), (App::Ollama, No), (App::Hf, Ready)]
        );
        assert_eq!(
            profile(App::Ollama).decide(&t, None).reason,
            "Ollama was not found on this Mac, and dedupd asks it about the model first"
        );
        // Installed, with a version dedupd cannot read: said as it is.
        assert_eq!(
            profile(App::Ollama).decide_as_found(&t, None, true).reason,
            "The version of Ollama could not be read, and dedupd asks it about the model first"
        );
        let dir = tempfile::tempdir().unwrap();
        let mut dirs = AppDirs::under(dir.path());
        dirs.apps = dir.path().join("Applications");
        let contents = dirs.apps.join("Ollama.app/Contents");
        std::fs::create_dir_all(&contents).unwrap();
        std::fs::write(contents.join("Info.plist"), b"bplist00\x01\x02").unwrap();
        let installed = Installed::detect(&dirs);
        assert!(installed.is_there(App::Ollama) && installed.version(App::Ollama).is_none());
        assert!(!installed.is_there(App::Bionic));
        assert!(
            decisions(&t, &installed)[1]
                .reason
                .starts_with("The version of Ollama could not be read")
        );
    }

    #[test]
    fn a_trait_the_code_does_not_know_does_not_parse() {
        let known = SOURCES
            .iter()
            .find(|text| text.contains("[method.unless]"))
            .expect("a profile rules something out");
        assert!(toml::from_str::<Profile>(known).is_ok());
        let misspelt = known.replacen("\nsplit = ", "\nsplitt = ", 1);
        assert_ne!(&misspelt, known);
        let said = toml::from_str::<Profile>(&misspelt)
            .unwrap_err()
            .to_string();
        assert!(said.contains("splitt"), "{said}");
    }

    #[test]
    fn the_widths_are_the_placers_and_one_too_large_is_none_an_app_runs() {
        let config = serde_json::json!({"quantization": {
            "group_size": 64, "bits": 4,
            "a.b": {"group_size": 64, "bits": 8},
            // No group size: the placer does not use this entry, so the
            // profile does not judge by it.
            "c.d": {"bits": 5},
            "e.f": {"group_size": 64, "bits": 4_294_967_300u64},
        }});
        assert_eq!(quantization_bits(&config), [4, 8, u32::MAX]);
        assert_eq!(quantization_bits(&serde_json::json!({})), Vec::<u32>::new());
    }

    #[test]
    fn a_method_that_is_not_built_is_planned() {
        let mut p = profile(App::Ollama).clone();
        p.methods[1].built = false;
        let d = p.decide(&traits(Format::Mlx), Some("0.40.16"));
        assert_eq!(d.state, Planned);
        assert_eq!(d.method.as_deref(), Some("clone-with-rewritten-index"));
    }

    #[test]
    fn a_model_that_is_not_quantized_is_refused_where_widths_matter() {
        let t = traits(Format::Mlx).with_bits(Some(vec![]));
        let d = profile(App::Ollama).decide(&t, Some("0.40.16"));
        assert_eq!(d.state, No);
        assert_eq!(
            d.reason,
            "dedupd gives Ollama only MLX models that are quantized (4-bit and 8-bit), \
             and this one is not"
        );
        assert_eq!(profile(App::Bionic).decide(&t, None).state, Ready);
    }

    #[test]
    fn other_widths_are_refused_and_the_claim_names_what_was_tested() {
        let t = traits(Format::Mlx).with_bits(Some(vec![5]));
        let tested = profile(App::Ollama).decide(&t, Some("0.40.16"));
        assert_eq!(tested.state, No);
        assert_eq!(
            tested.reason,
            "Ollama 0.40.16 cannot run 5-bit MLX models; it runs 4-bit and 8-bit ones"
        );
        let other = profile(App::Ollama).decide(&t, Some("0.41.0"));
        assert_eq!(other.version_state, VersionState::Untested);
        assert_eq!(
            other.reason,
            "Ollama could not run 5-bit MLX models when dedupd tried it (0.40.16); \
             it ran 4-bit and 8-bit ones"
        );
        let mixed = traits(Format::Mlx).with_bits(Some(vec![4, 6]));
        assert!(
            profile(App::Ollama)
                .decide(&mixed, None)
                .reason
                .contains("6-bit MLX models")
        );
    }

    #[test]
    fn another_format_only_goes_into_the_hugging_face_cache() {
        let t = traits(Format::Other);
        assert_eq!(
            states(&t),
            vec![(App::Bionic, No), (App::Ollama, No), (App::Hf, Ready)]
        );
        assert_eq!(
            profile(App::Ollama).decide(&t, None).reason,
            "Ollama cannot run this format"
        );
    }

    #[test]
    fn a_version_is_tested_untested_or_unknown() {
        let t = traits(Format::Gguf);
        let p = profile(App::Bionic);
        assert_eq!(
            p.decide(&t, Some("1.2.0+2")).version_state,
            VersionState::Tested
        );
        assert_eq!(
            p.decide(&t, Some("9.9")).version_state,
            VersionState::Untested
        );
        assert_eq!(p.decide(&t, Some("9.9")).state, Ready);
        assert_eq!(p.decide(&t, None).version_state, VersionState::Unknown);
    }

    #[test]
    fn a_broken_version_skips_the_method() {
        let mut p = profile(App::Bionic).clone();
        p.methods[0].broken = vec!["2.0".into()];
        let d = p.decide(&traits(Format::Gguf), Some("2.0"));
        assert_eq!(d.state, No);
        assert_eq!(d.version_state, VersionState::Broken);
        assert_eq!(d.reason, "This does not work with Bionic 2.0");
    }

    #[test]
    fn the_widths_come_from_the_default_and_from_each_layer() {
        let plain =
            serde_json::json!({"quantization": {"group_size": 64, "bits": 4, "mode": "affine"}});
        assert_eq!(quantization_bits(&plain), [4]);
        let mixed = serde_json::json!({"quantization": {
            "group_size": 64, "bits": 4,
            "model.layers.0.mlp": {"group_size": 64, "bits": 8},
            "model.layers.1.mlp": {"group_size": 64, "bits": 4},
            "model.norm": false,
        }});
        assert_eq!(quantization_bits(&mixed), [4, 8]);
        assert!(quantization_bits(&serde_json::json!({"model_type": "qwen"})).is_empty());
    }

    #[test]
    fn the_installed_versions_are_read_from_the_bundle_and_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let dirs = AppDirs::under(dir.path());
        assert_eq!(Installed::detect(&dirs), Installed::unknown());
        let bundle = dirs.apps.join("Ollama.app/Contents");
        std::fs::create_dir_all(&bundle).unwrap();
        std::fs::write(
            bundle.join("Info.plist"),
            "<plist><dict>\n<key>CFBundleName</key>\n<string>Ollama</string>\n\
             <key>CFBundleShortVersionString</key>\n\t<string>0.40.16</string>\n</dict></plist>",
        )
        .unwrap();
        std::fs::create_dir_all(&dirs.hf_cache).unwrap();
        std::fs::write(dirs.hf_cache.join("version.txt"), "1\n").unwrap();
        let found = Installed::detect(&dirs);
        assert_eq!(found.version(App::Ollama), Some("0.40.16"));
        assert_eq!(found.version(App::Hf), Some("1"));
        assert_eq!(found.version(App::Bionic), None);
        // The command line tool is found when it is in the bundle.
        assert_eq!(found.command(App::Ollama), None);
        let tool = dirs.apps.join("Ollama.app/Contents/Resources/ollama");
        std::fs::create_dir_all(tool.parent().unwrap()).unwrap();
        std::fs::write(&tool, "").unwrap();
        assert_eq!(
            Installed::detect(&dirs).command(App::Ollama),
            Some(tool.as_path())
        );
    }

    #[test]
    fn a_refusal_turns_ready_into_no_for_that_version_and_model() {
        use crate::refusals::Refusal;
        let dir = tempfile::tempdir().unwrap();
        let home = crate::Home::new(dir.path());
        let mut t = traits(Format::Mlx);
        t.bits = Some(vec![4]);
        let ready = profile(App::Ollama).decide(&t, Some("0.40.16"));
        assert_eq!(ready.state, Ready);
        Refusals::record(
            &home,
            Refusal {
                app: App::Ollama,
                version: "0.40.16".into(),
                method: ready.method.clone().unwrap(),
                config: "c0".into(),
                reason: r#"unsupported MLX architecture: model "NoSuchForCausalLM""#.into(),
                lasting: true,
                at: 1,
            },
        )
        .unwrap();
        let known = Refusals::load(&home);

        let no = unless_refused(ready.clone(), &known, Some("c0"));
        assert_eq!(no.state, No);
        assert_eq!(no.method, None);
        assert_eq!(no.cost, None);
        assert_eq!(
            no.reason,
            "Ollama 0.40.16 can't run this model: it doesn't support the model type \
             NoSuchForCausalLM for MLX models."
        );
        // Another model, another version, or no config: asked again.
        assert_eq!(unless_refused(ready.clone(), &known, Some("c1")), ready);
        assert_eq!(unless_refused(ready.clone(), &known, None), ready);
        let newer = profile(App::Ollama).decide(&t, Some("0.41.0"));
        assert_eq!(unless_refused(newer.clone(), &known, Some("c0")), newer);
    }
}
