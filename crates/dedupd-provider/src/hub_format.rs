//! How Hugging Face describes a model: the JSON of its model info. Hugging
//! Face's client reads its answers with this, and so does whoever reads one
//! that was kept (`kept`), also in a build without that client.

use dedupd_api::library::ModelMeta;
use serde_json::Value;

/// What the Hub's model info says about a model, in the terms the owner
/// thinks in. Read from a search result, the live model info or an archived
/// one alike; what an answer does not carry stays empty.
pub fn model_meta(info: &Value) -> ModelMeta {
    let text = |v: &Value| v.as_str().map(str::to_string);
    let field = |name: &str| info.get(name).and_then(text);
    let number = |name: &str| info.get(name).and_then(|v| v.as_u64());
    // A card field that is one value or a list of them.
    let card = |name: &str| -> Vec<String> {
        match info.get("cardData").and_then(|c| c.get(name)) {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a.iter().filter_map(text).collect(),
            _ => Vec::new(),
        }
    };
    let tags: Vec<String> = info
        .get("tags")
        .and_then(|t| t.as_array())
        .map(|a| a.iter().filter_map(text).collect())
        .unwrap_or_default();
    let tagged = |prefix: &str| {
        tags.iter()
            .filter_map(|t| t.strip_prefix(prefix))
            .find(|rest| !rest.contains(':'))
            .map(str::to_string)
    };
    let library_name = field("library_name");
    let mut formats = Vec::new();
    for format in ["gguf", "mlx", "safetensors", "onnx"] {
        if tags.iter().any(|t| t == format) || library_name.as_deref() == Some(format) {
            formats.push(format.to_string());
        }
    }
    let gguf = info.get("gguf");
    ModelMeta {
        author: field("author").or_else(|| {
            let id = field("id").or_else(|| field("modelId"))?;
            id.split_once('/').map(|(org, _)| org.to_string())
        }),
        pipeline_tag: field("pipeline_tag"),
        license: card("license")
            .into_iter()
            .next()
            .or_else(|| tagged("license:")),
        base_model: card("base_model")
            .into_iter()
            .next()
            .or_else(|| tagged("base_model:")),
        parameters: info
            .get("safetensors")
            .and_then(|s| s.get("total"))
            .and_then(|v| v.as_u64())
            .or_else(|| gguf.and_then(|g| g.get("total")).and_then(|v| v.as_u64())),
        architecture: gguf
            .and_then(|g| g.get("architecture"))
            .and_then(text)
            .or_else(|| {
                info.get("config")
                    .and_then(|c| c.get("model_type"))
                    .and_then(text)
            }),
        context_length: gguf
            .and_then(|g| g.get("context_length"))
            .and_then(|v| v.as_u64()),
        // `false`, or the kind of approval: "auto" or "manual".
        gated: info
            .get("gated")
            .is_some_and(|g| g.as_bool().unwrap_or(!g.is_null())),
        private: info.get("private").and_then(|v| v.as_bool()) == Some(true),
        formats,
        languages: card("language"),
        library_name,
        tags,
        downloads: number("downloads"),
        likes: number("likes"),
        last_modified: field("lastModified"),
        created_at: field("createdAt"),
        used_storage: number("usedStorage"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_what_the_model_info_says() {
        let info = serde_json::json!({
            "id": "bartowski/SmolLM2-135M-Instruct-GGUF",
            "gated": "auto",
            "tags": ["gguf", "text-generation", "license:apache-2.0",
                     "base_model:quantized:HuggingFaceTB/SmolLM2-135M-Instruct",
                     "base_model:HuggingFaceTB/SmolLM2-135M-Instruct"],
            "pipeline_tag": "text-generation",
            "gguf": {"total": 134515008u64, "architecture": "llama", "context_length": 8192},
            "cardData": {"language": ["en"]},
            "downloads": 104143
        });
        let m = model_meta(&info);
        assert_eq!(m.author.as_deref(), Some("bartowski"));
        assert_eq!(m.formats, ["gguf"]);
        assert_eq!(m.license.as_deref(), Some("apache-2.0"));
        assert_eq!(
            m.base_model.as_deref(),
            Some("HuggingFaceTB/SmolLM2-135M-Instruct")
        );
        assert_eq!(
            (m.parameters, m.context_length),
            (Some(134515008), Some(8192))
        );
        assert!(m.gated && !m.private);
        assert_eq!(m.languages, ["en"]);
        assert!(!model_meta(&serde_json::json!({"gated": false})).gated);
    }
}
