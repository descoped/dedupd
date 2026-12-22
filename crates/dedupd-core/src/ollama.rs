//! The Ollama side of a Hugging Face repository: the manifest that Hugging
//! Face's registry generates for a GGUF, and the layers it names.

use anyhow::{Context, Result};
use serde::Deserialize;

/// What dedupd presents itself as when asking for a manifest, since the
/// registry's answer depends on the client.
pub const USER_AGENT: &str = "ollama/0.40.16 (arm64 darwin) Go/go1.24.0";
pub const MANIFEST_TYPE: &str = "application/vnd.docker.distribution.manifest.v2+json";
/// The tag Ollama uses when a model name has none.
pub const DEFAULT_TAG: &str = "latest";
/// The registry host Ollama records for models pulled from Hugging Face.
pub const HOST: &str = "hf.co";

#[derive(Debug, Clone, Deserialize)]
pub struct Layer {
    #[serde(rename = "mediaType", default)]
    pub media_type: String,
    pub digest: String,
    #[serde(default)]
    pub size: u64,
}

impl Layer {
    /// The hex sha256 of the layer.
    pub fn sha256(&self) -> Result<&str> {
        digest_hex(&self.digest)
            .with_context(|| format!("layer digest {} is not a sha256", self.digest))
    }
}

impl Layer {
    /// Whether the layer is text the model is shown with every conversation:
    /// the template or the system prompt.
    pub fn is_shown_to_the_model(&self) -> bool {
        matches!(
            self.media_type.as_str(),
            "application/vnd.ollama.image.template" | "application/vnd.ollama.image.system"
        )
    }

    /// Whether the layer holds settings only: no weights, no template.
    fn is_settings(&self) -> bool {
        [".v1+json", ".params", ".license"]
            .iter()
            .any(|end| self.media_type.ends_with(end))
    }
}

/// The hex part of a `sha256:<64 hex digits>` digest; `None` for anything
/// else.
pub fn digest_hex(digest: &str) -> Option<&str> {
    let hex = digest.strip_prefix("sha256:")?;
    // Lower case only, as the store and the database name a file.
    crate::names::is_sha256(hex).then_some(hex)
}

#[derive(Debug, Clone, Deserialize)]
pub struct Manifest {
    pub config: Layer,
    #[serde(default)]
    pub layers: Vec<Layer>,
}

impl Manifest {
    pub fn parse(body: &str) -> Result<Self> {
        let m: Manifest = serde_json::from_str(body).context("the Ollama manifest is not valid")?;
        for l in m.all() {
            l.sha256()?;
        }
        Ok(m)
    }

    /// The layers the audit reads: what the model is shown, and every file
    /// of weights or of a kind this version does not know.
    pub fn to_be_judged(&self) -> impl Iterator<Item = &Layer> {
        self.layers.iter().filter(|l| !l.is_settings())
    }

    /// The config and every layer: all the files Ollama needs for the model.
    pub fn all(&self) -> impl Iterator<Item = &Layer> {
        std::iter::once(&self.config).chain(self.layers.iter())
    }
}
