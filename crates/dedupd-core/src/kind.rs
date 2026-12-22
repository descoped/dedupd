//! What a model is for, read from what the provider says about it. An app
//! profile names the kinds it runs, so a model is not offered to an app that
//! loads its format and cannot run it.

use dedupd_api::library::ModelMeta;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    /// Text in and out, also with pictures or sound as input.
    Language,
    /// Turns text into vectors, or ranks it.
    Embedding,
    /// Makes pictures, video or 3D shapes.
    Image,
    /// Takes or makes speech or other sound.
    Speech,
    /// Another task that is none of the above, such as detecting objects.
    Other,
}

impl Kind {
    /// The kind of a model; `None` when the provider says nothing that
    /// tells, and then no app is ruled out by it.
    pub fn of(meta: &ModelMeta) -> Option<Self> {
        match meta.pipeline_tag.as_deref() {
            Some(task) => Self::of_task(task),
            None => meta.architecture.as_deref().and_then(Self::of_architecture),
        }
    }

    fn of_task(task: &str) -> Option<Self> {
        Some(match task {
            "text-generation"
            | "text2text-generation"
            | "image-text-to-text"
            | "audio-text-to-text"
            | "video-text-to-text"
            | "any-to-any"
            | "visual-question-answering"
            | "image-to-text"
            | "summarization"
            | "translation"
            | "question-answering"
            | "conversational" => Self::Language,
            "feature-extraction" | "sentence-similarity" | "text-ranking" => Self::Embedding,
            "text-to-image"
            | "image-to-image"
            | "text-to-video"
            | "image-to-video"
            | "video-to-video"
            | "unconditional-image-generation"
            | "text-to-3d"
            | "image-to-3d" => Self::Image,
            "automatic-speech-recognition"
            | "text-to-speech"
            | "text-to-audio"
            | "audio-to-audio"
            | "audio-classification"
            | "voice-activity-detection" => Self::Speech,
            "image-classification"
            | "object-detection"
            | "image-segmentation"
            | "depth-estimation"
            | "zero-shot-image-classification"
            | "mask-generation"
            | "keypoint-detection"
            | "video-classification"
            | "time-series-forecasting"
            | "robotics"
            | "reinforcement-learning" => Self::Other,
            // A task not listed here is not judged.
            _ => return None,
        })
    }

    /// The architectures a GGUF names that are known not to be language
    /// models, for a repository that states no task.
    fn of_architecture(architecture: &str) -> Option<Self> {
        const IMAGE: [&str; 9] = [
            "flux", "sd1", "sd3", "sdxl", "wan", "hyvid", "ltxv", "hidream", "lumina2",
        ];
        if IMAGE.contains(&architecture) || architecture.starts_with("qwen_image") {
            Some(Self::Image)
        } else if architecture == "whisper" {
            Some(Self::Speech)
        } else {
            None
        }
    }

    /// Models of this kind, as they are named in a sentence.
    pub fn models(self) -> &'static str {
        match self {
            Self::Language => "language models",
            Self::Embedding => "embedding models",
            Self::Image => "image models",
            Self::Speech => "speech models",
            Self::Other => "models of this kind",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta(task: Option<&str>, architecture: Option<&str>) -> ModelMeta {
        dedupd_provider::hub_format::model_meta(&serde_json::json!({
            "pipeline_tag": task,
            "gguf": {"architecture": architecture},
        }))
    }

    #[test]
    fn the_task_says_the_kind_and_the_architecture_stands_in() {
        let of = |task, architecture| Kind::of(&meta(task, architecture));
        assert_eq!(of(Some("image-text-to-text"), None), Some(Kind::Language));
        assert_eq!(of(Some("sentence-similarity"), None), Some(Kind::Embedding));
        assert_eq!(of(Some("text-to-image"), Some("llama")), Some(Kind::Image));
        assert_eq!(of(None, Some("qwen_image21")), Some(Kind::Image));
        assert_eq!(of(None, Some("whisper")), Some(Kind::Speech));
        // What says nothing certain rules nothing out.
        assert_eq!(of(None, Some("qwen35")), None);
        assert_eq!(of(Some("a-task-of-tomorrow"), None), None);
        assert_eq!(of(None, None), None);
    }
}
