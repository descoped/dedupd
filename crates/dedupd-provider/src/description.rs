//! A model's description as it is kept in the database (`Snapshot.info_json`)
//! and read again later, also by a build without the provider it came from.
//!
//! Hugging Face's is kept as it was sent, because its clients are answered
//! with it. A provider with a format of its own keeps the read facts
//! beside its answer ([`keep`]).

use dedupd_api::library::ModelMeta;
use serde_json::{Value, json};

/// Where [`keep`] puts the facts. Hugging Face uses no such field.
const FACTS: &str = "dedupd_meta";
/// Where [`keep`] puts the site's own answer.
const ANSWER: &str = "answer";

/// The description to keep of a model: its name at the site as the site
/// spells it, what was read of the site's answer, and the answer itself.
pub fn keep(name: &str, meta: &ModelMeta, answer: Value) -> String {
    json!({"id": name, FACTS: meta, ANSWER: answer}).to_string()
}

/// What a description says of its model. What it does not carry stays empty,
/// and so does everything of one that cannot be read.
pub fn meta(info_json: &str) -> ModelMeta {
    let info = parsed(info_json);
    match info.get(FACTS) {
        Some(facts) => serde_json::from_value(facts.clone()).unwrap_or_default(),
        None => crate::hub_format::model_meta(&info),
    }
}

/// The model's name at the site, as the site spells it.
pub fn name(info_json: &str) -> Option<String> {
    Some(parsed(info_json).get("id")?.as_str()?.to_string())
}

fn parsed(info_json: &str) -> Value {
    serde_json::from_str(info_json).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_read_as_its_provider_read_it() {
        let read = ModelMeta {
            license: Some("mit".into()),
            formats: vec!["gguf".into()],
            gated: true,
            ..ModelMeta::default()
        };
        let kept = keep("Org/Repo", &read, json!({"id": 7, "license": "other"}));
        assert_eq!(meta(&kept), read);
        assert_eq!(name(&kept).as_deref(), Some("Org/Repo"));
        // Facts another build kept may be fewer.
        let less = r#"{"id": "Org/Repo", "dedupd_meta": {"license": "mit"}}"#;
        assert_eq!(meta(less).license.as_deref(), Some("mit"));

        let hubs = r#"{"id": "org/repo", "tags": ["gguf", "license:mit"]}"#;
        assert_eq!(meta(hubs).license.as_deref(), Some("mit"));
        assert_eq!(meta(hubs).formats, ["gguf"]);
        assert_eq!(meta("not JSON"), ModelMeta::default());
        assert_eq!(name("[]"), None);
    }
}
