//! The apps dedupd puts models into.

use crate::library::{Cost, Format};
use serde::{Deserialize, Serialize};

/// An app, or a family of tools that read one folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ffi", derive(uniffi::Enum), uniffi(name = "ModelApp"))]
pub enum App {
    /// Bionic and LM Studio, which share `~/.lmstudio`.
    Bionic,
    Ollama,
    /// The Hugging Face cache, which `huggingface_hub`, MLX tools and
    /// llama.cpp all read.
    #[cfg_attr(feature = "ffi", uniffi(name = "huggingFace"))]
    Hf,
    /// The cache that the tools of the model's own source read, for a source
    /// whose tools do not use the Hugging Face cache. What it is called is
    /// the source's to say (`ModelSource.cache`).
    #[serde(rename = "source-cache")]
    SourceCache,
}

crate::all_variants!(App: Bionic, Ollama, Hf, SourceCache);

impl App {
    /// The app's short name, as the control API and the database write it.
    pub const fn as_str(self) -> &'static str {
        match self {
            App::Bionic => "bionic",
            App::Ollama => "ollama",
            App::Hf => "hf",
            App::SourceCache => "source-cache",
        }
    }

    /// Whether it only keeps files for tools that ask for a model by its
    /// name, and runs none itself.
    pub const fn is_cache(self) -> bool {
        matches!(self, App::Hf | App::SourceCache)
    }

    /// The app's name in a sentence; for the cache of a source, where its
    /// name is not known.
    pub const fn title(self) -> &'static str {
        match self {
            App::Bionic => "Bionic",
            App::Ollama => "Ollama",
            App::Hf => "the Hugging Face cache",
            App::SourceCache => "the cache of its source",
        }
    }
}

impl std::fmt::Display for App {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.pad(self.as_str())
    }
}

/// One app as dedupd sees it on this Mac.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AppInfo {
    pub app: App,
    /// The app's name at the start of a sentence.
    pub name: String,
    /// The installed version, when dedupd found it.
    pub version: Option<String>,
    /// The formats dedupd can put into it, from its profile, each with the
    /// cheapest way. Whether one model of such a format can go in is each
    /// variant's decision.
    pub takes: Vec<Taken>,
}

/// A format an app can be given, and the new disk space the cheapest way
/// to do it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Taken {
    pub format: Format,
    pub cost: Cost,
}

/// A Mac that models can be run on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Machine {
    /// The chip, as macOS names it.
    pub chip: String,
    pub memory: u64,
    /// How much of the memory macOS lets the GPU use.
    pub gpu_memory: u64,
    /// The largest weights that count as fitting, in bytes: what the owner's
    /// limit leaves of `gpu_memory`. 0 from a daemon older than 0.6.0.
    #[serde(default)]
    pub fits_up_to: u64,
    /// The largest that can be loaded at all; more is too large. 0 from a
    /// daemon older than 0.6.0.
    #[serde(default)]
    pub tight_up_to: u64,
}

/// The answer to `apps`: every app there is with
/// these sources, in the order of [`App::ALL`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct AppList {
    pub apps: Vec<AppInfo>,
    /// This Mac, which each variant's `fit` is judged against; none when
    /// it could not be read.
    #[serde(default)]
    pub machine: Option<Machine>,
    /// The sites this daemon downloads models from, Hugging Face first.
    #[serde(default)]
    pub sources: Vec<crate::source::ModelSource>,
}

/// A name that is not one of the apps.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownApp(pub String);

impl std::fmt::Display for UnknownApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The cache of a source is named by the source, which this cannot.
        let names: Vec<&str> = App::ALL
            .iter()
            .filter(|app| **app != App::SourceCache)
            .map(|app| app.as_str())
            .collect();
        let (last, first) = names.split_last().expect("there are apps");
        write!(
            f,
            "unknown app {}; use {} or {last} (also: mlx, llama.cpp)",
            self.0,
            first.join(", ")
        )
    }
}

impl std::error::Error for UnknownApp {}

impl std::str::FromStr for App {
    type Err = UnknownApp;

    /// The short name, or another name people know the app by.
    fn from_str(s: &str) -> Result<Self, UnknownApp> {
        Ok(match s.trim().to_lowercase().as_str() {
            "bionic" | "lmstudio" | "lm-studio" => App::Bionic,
            "ollama" => App::Ollama,
            "hf" | "huggingface" | "mlx" | "llama.cpp" | "llamacpp" => App::Hf,
            "source-cache" => App::SourceCache,
            other => return Err(UnknownApp(other.to_string())),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_machine_from_an_older_daemon_reads_with_no_limits() {
        let old = r#"{"chip": "M4", "memory": 100, "gpu_memory": 75}"#;
        let machine: Machine = serde_json::from_str(old).unwrap();
        assert_eq!((machine.fits_up_to, machine.tight_up_to), (0, 0));
    }

    #[test]
    fn names_read_back() {
        for app in App::ALL {
            assert_eq!(app.as_str().parse::<App>(), Ok(app));
            let json = serde_json::to_string(&app).unwrap();
            assert_eq!(json, format!("\"{}\"", app.as_str()));
        }
        assert_eq!("LM-Studio".parse::<App>(), Ok(App::Bionic));
        assert_eq!(
            "gimp".parse::<App>().unwrap_err().to_string(),
            "unknown app gimp; use bionic, ollama or hf (also: mlx, llama.cpp)"
        );
    }
}
