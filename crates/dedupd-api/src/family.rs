//! The catalogue: which repositories are the same model in another package.
//!
//! A model is published many times: by its maker, and again as GGUF, as MLX
//! in several bit widths, by several publishers. Those are its *editions*,
//! and together they are a *family*. Grouping never changes what an action
//! works on, which is always one repository.
//!
//! The provider's own word is not enough to group by. A repository states
//! which model it was made from, but a fine-tune of a model is often listed
//! as a "quantized" one, and a plain conversion as a "finetune". So the name
//! decides too: without the words that only say how it is packaged, it must
//! be the name of the model it was made from. A match that is missed leaves
//! two rows; a wrong one could have the owner delete the wrong model.

use crate::app::App;
use crate::library::{Fit, FitState, Format, ModelMeta, Variant};
use serde::{Deserialize, Serialize};

/// The model a repository is an edition of.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Family {
    /// The same for every edition, whatever the spelling of its name.
    pub key: String,
    /// Who made the model, as far as the editions say.
    pub organisation: String,
    /// The model's name without the words for its package.
    pub name: String,
}

/// One edition that is on this Mac or in an archive: a quantization of a
/// GGUF repository, or a repository that is taken whole.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Edition {
    pub repo: String,
    /// What to ask for to get it: `org/repo:Q4_K_M`, or `org/repo`.
    pub spec: String,
    /// The quantization, for one of a GGUF repository.
    pub quant: Option<String>,
    pub format: Format,
    pub bytes: u64,
    /// The apps that have it.
    pub placed_in: Vec<App>,
    /// The apps dedupd can put it into.
    pub usable_by: Vec<App>,
    pub fit: Fit,
    /// It is in an archive only.
    pub archived: bool,
    /// All its weights are in the store. One that was downloaded in part, or
    /// whose files are elsewhere, is no reason to delete another.
    #[serde(default)]
    pub weights_stored: bool,
}

/// One edition would do for every app that has one of several.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct Overlap {
    /// The edition that would do, by its `spec`.
    pub keep: String,
    /// The apps that run one of the editions now, all of which can use it.
    pub apps: Vec<App>,
    /// The other repositories, which could be deleted.
    pub others: Vec<String>,
    /// About what deleting them frees.
    pub bytes: u64,
}

/// A family in the library.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct FamilyDetail {
    pub family: Family,
    pub editions: Vec<Edition>,
    pub overlap: Option<Overlap>,
}

impl Edition {
    /// The edition a variant of `repo` is.
    pub fn of(repo: &str, variant: &Variant) -> Self {
        Self {
            repo: repo.to_string(),
            spec: variant.spec.clone(),
            quant: (variant.spec != repo).then(|| variant.name.clone()),
            format: variant.format,
            bytes: variant.bytes,
            placed_in: variant.placed_in.clone(),
            usable_by: variant.usable_by.clone(),
            fit: variant.fit.clone(),
            archived: false,
            weights_stored: variant.weights_stored,
        }
    }
}

/// Words at the end of a repository's name that say how the weights are
/// packaged and nothing about the model.
const PACKAGE: [&str; 34] = [
    "gguf",
    "mlx",
    "awq",
    "gptq",
    "exl2",
    "exl3",
    "onnx",
    "safetensors",
    "bnb",
    "hqq",
    "dwq",
    "autoround",
    "imatrix",
    "i1",
    "ud",
    "quantized",
    "quant",
    "quants",
    "f16",
    "fp16",
    "bf16",
    "f32",
    "fp32",
    "fp8",
    "fp4",
    "int8",
    "int4",
    "nf4",
    "nvfp4",
    "mxfp4",
    "mxfp8",
    "w4a16",
    "w8a8",
    "w8a16",
];

/// Words that belong to the package only when they follow one of its words:
/// `FP8-dynamic`, `DWQ-v2`.
const AFTER_PACKAGE: [&str; 3] = ["dynamic", "v2", "mixed"];

/// What stands between the words of a name.
const SEPARATORS: [char; 4] = ['-', '.', '_', ' '];

fn all_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_package(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    if PACKAGE.contains(&word.as_str()) {
        return true;
    }
    // `4bit`, `8bits`, `4.5bpw`, and the group size in `4bit-gs32`.
    let bits = word.strip_suffix("bits").or(word.strip_suffix("bit"));
    if bits.is_some_and(all_digits) || word.strip_prefix("gs").is_some_and(all_digits) {
        return true;
    }
    if let Some(rate) = word.strip_suffix("bpw") {
        return rate.split('.').all(all_digits);
    }
    // `Q8`, `Q4_K_M`, `IQ3_XXS`.
    let quant = word.strip_prefix("iq").or(word.strip_prefix('q'));
    quant.is_some_and(|rest| {
        let mut parts = rest.split('_');
        parts
            .next()
            .is_some_and(|bits| bits.len() == 1 && all_digits(bits))
            && parts.all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_alphanumeric()))
    })
}

/// `name` without the last word when that is a word for the package.
fn without_last(name: &str) -> Option<&str> {
    SEPARATORS.iter().find_map(|separator| {
        let (rest, word) = name.rsplit_once(*separator)?;
        if rest.is_empty() {
            return None;
        }
        let word_of_it = is_package(word)
            || (AFTER_PACKAGE.contains(&word.to_ascii_lowercase().as_str())
                && without_last(rest).is_some());
        word_of_it.then_some(rest)
    })
}

/// A model's name without the words for its package.
fn plain(name: &str) -> &str {
    let mut name = name;
    while let Some(rest) = without_last(name) {
        name = rest;
    }
    name
}

/// A name for comparing: lower case, with one kind of separator.
fn normal(name: &str) -> String {
    name.to_ascii_lowercase().replace(['.', '_', ' '], "-")
}

fn family(organisation: &str, name: &str) -> Family {
    Family {
        key: format!("{}/{}", organisation.to_ascii_lowercase(), normal(name)),
        organisation: organisation.to_string(),
        name: name.to_string(),
    }
}

/// The family of a repository, from its name at its source (`org/name`, so
/// a publisher's model is the same one whichever source it is from) and what
/// the provider says of it. One that no other belongs to is a family of its
/// own.
pub fn of(name: &str, meta: &ModelMeta) -> Family {
    let (organisation, name) = name.split_once('/').unwrap_or(("", name));
    let own = plain(name);
    let made_by = |relation: &str| {
        let prefix = format!("base_model:{relation}:");
        meta.tags.iter().any(|t| t.starts_with(&prefix))
    };
    // An adapter is not the model it adapts, and a merge is a new one.
    if made_by("adapter") || made_by("merge") {
        return family(organisation, name);
    }
    if let Some((maker, base)) = meta.base_model.as_deref().and_then(|b| b.split_once('/')) {
        let stem = plain(base);
        // Some publishers put the maker's name in front: `Qwen_Qwen3-8B`.
        let mine = own
            .split_once('_')
            .filter(|(front, _)| front.eq_ignore_ascii_case(maker))
            .map_or(own, |(_, rest)| rest);
        // A repository that carries the very name of its base and says
        // nothing of a package may be somebody's training of it.
        let packaged = made_by("quantized")
            || own.len() < name.len()
            || meta.formats.iter().any(|f| f == "gguf" || f == "mlx");
        if packaged && normal(mine) == normal(stem) {
            return family(maker, stem);
        }
    }
    family(organisation, own)
}

/// Whether one edition would do for every app that runs one of them, when
/// there are several. Only what an app runs counts: a repository in the
/// Hugging Face cache is there for tools that ask for it by its name, so
/// another edition does not stand in for it.
pub fn overlap(editions: &[Edition]) -> Option<Overlap> {
    let held: Vec<&Edition> = editions
        .iter()
        .filter(|e| !e.archived && !e.fit.runs_in.is_empty())
        .collect();
    let runs = |e: &Edition| -> Vec<App> {
        let mut apps = e.placed_in.clone();
        apps.retain(|a| *a != App::Hf);
        apps
    };
    let apps: Vec<App> = App::ALL
        .into_iter()
        .filter(|app| held.iter().any(|e| runs(e).contains(app)))
        .collect();
    if apps.is_empty() {
        return None;
    }
    // The one the most apps have already, so the least is to be activated;
    // of those the largest, which is the closest to the original.
    let keep = held
        .iter()
        .filter(|e| e.weights_stored && e.fit.state == FitState::Fits)
        .filter(|e| apps.iter().all(|app| e.usable_by.contains(app)))
        .max_by_key(|e| (runs(e).len(), e.bytes))?;
    let in_the_cache = |repo: &str| {
        editions
            .iter()
            .any(|e| e.repo == repo && e.placed_in.contains(&App::Hf))
    };
    let removable: Vec<&&Edition> = held
        .iter()
        .filter(|e| e.repo != keep.repo && !in_the_cache(&e.repo))
        .collect();
    let mut others: Vec<String> = removable.iter().map(|e| e.repo.clone()).collect();
    others.sort();
    others.dedup();
    if others.is_empty() {
        return None;
    }
    Some(Overlap {
        keep: keep.spec.clone(),
        apps,
        others,
        bytes: removable.iter().map(|e| e.bytes).sum(),
    })
}

/// The family rule, for the app's canned daemon.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn family_of(name: String, meta: ModelMeta) -> Family {
    of(&name, &meta)
}

/// The overlap rule, for the app's canned daemon.
#[cfg_attr(feature = "ffi", uniffi::export)]
pub fn family_overlap(editions: Vec<Edition>) -> Option<Overlap> {
    overlap(&editions)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(repo: &str, base: Option<&str>, relation: &str) -> String {
        let tags = base
            .map(|b| {
                vec![
                    format!("base_model:{b}"),
                    format!("base_model:{relation}:{b}"),
                ]
            })
            .unwrap_or_default();
        let meta = ModelMeta {
            base_model: base.map(str::to_string),
            tags,
            formats: ["gguf", "mlx"]
                .into_iter()
                .filter(|f| repo.to_lowercase().contains(f))
                .map(str::to_string)
                .collect(),
            ..ModelMeta::default()
        };
        of(repo, &meta).key
    }

    #[test]
    fn the_apps_canned_daemon_gets_the_same_family() {
        let meta = ModelMeta {
            formats: vec!["gguf".into()],
            base_model: Some("Qwen/Qwen3-8B".into()),
            ..ModelMeta::default()
        };
        let name = "unsloth/Qwen3-8B-GGUF";
        let family = family_of(name.into(), meta.clone());
        assert_eq!(family, of(name, &meta));
        assert_eq!(family.key, "qwen/qwen3-8b");
    }

    #[test]
    fn package_words_are_taken_off_the_end_of_a_name() {
        for (name, want) in [
            ("Qwen3.8-27B-MLX-4bit", "Qwen3.8-27B"),
            ("Qwen3.8-27B", "Qwen3.8-27B"),
            (
                "Llama-3.3-70B-Instruct-Q4_K_M-GGUF",
                "Llama-3.3-70B-Instruct",
            ),
            ("model.Q4_K_M", "model"),
            ("Phi-5-mini-instruct-i1-GGUF", "Phi-5-mini-instruct"),
            ("Qwen3-8B-FP8-dynamic", "Qwen3-8B"),
            ("gemma-3-4b-it-4bit-DWQ-v2", "gemma-3-4b-it"),
            ("Mistral-7B-exl2-4.5bpw", "Mistral-7B"),
            ("Qwen3-4B-unsloth-bnb-4bit", "Qwen3-4B-unsloth"),
            // Words of the model itself stay.
            ("parakeet-tdt-0.6b-v2", "parakeet-tdt-0.6b-v2"),
            ("gemma-4-26B-A4B-it-QAT-GGUF", "gemma-4-26B-A4B-it-QAT"),
            ("Model-Uncensored-GGUF", "Model-Uncensored"),
            ("GGUF", "GGUF"),
        ] {
            assert_eq!(plain(name), want, "{name}");
        }
    }

    /// Repositories as they are on Hugging Face (2026-12-22), with the
    /// relation it states for each.
    #[test]
    fn repackaged_models_are_one_family() {
        let qwen = "qwen/qwen3-8-27b";
        assert_eq!(key("Qwen/Qwen3.8-27B", None, ""), qwen);
        let base = Some("Qwen/Qwen3.8-27B");
        assert_eq!(
            key("mlx-community/Qwen3.8-27B-4bit", base, "quantized"),
            qwen
        );
        assert_eq!(
            key("bartowski/Qwen_Qwen3.8-27B-GGUF", base, "quantized"),
            qwen
        );
        // A conversion the provider lists as a fine-tune.
        assert_eq!(key("someone/Qwen3.8-27B-mlx", base, "finetune"), qwen);
        // One publisher that names no base model.
        assert_eq!(
            key("ornith-ai/Ornith-1.5-9B-GGUF", None, ""),
            key("ornith-ai/Ornith-1.5-9B-MLX-8bit", None, "")
        );
    }

    #[test]
    fn another_model_is_not_taken_into_the_family() {
        for (repo, base, relation) in [
            // Listed as quantized, and a training of its own.
            (
                "AtomicChat/Qwen4-35B-A3B-Uncensored-GGUF",
                "Qwen/Qwen4-35B-A3B",
                "quantized",
            ),
            (
                "cross-encoder/ms-marco-MiniLM-L6-v2",
                "cross-encoder/ms-marco-MiniLM-L12-v2",
                "quantized",
            ),
            // The card names the wrong base.
            (
                "mlx-community/gemma-3-27b-it-4bit",
                "google/gemma-3-27b-pt",
                "finetune",
            ),
            (
                "mlx-community/Qwen2.5-Coder-7B-Instruct-4bit",
                "Qwen/Qwen2.5-Coder-7B",
                "finetune",
            ),
            // Somebody's training under the same name.
            ("someone/Qwen3.8-27B", "Qwen/Qwen3.8-27B", "finetune"),
            ("someone/Qwen3.8-27B-GGUF", "Qwen/Qwen3.8-27B", "adapter"),
            ("someone/Qwen3.8-27B-GGUF", "Qwen/Qwen3.8-27B", "merge"),
        ] {
            assert_ne!(
                key(repo, Some(base), relation),
                key(base, None, ""),
                "{repo}"
            );
        }
        // Without a stated base, another publisher's is not guessed.
        assert_ne!(
            key("someone/Qwen3.8-27B-GGUF", None, ""),
            key("Qwen/Qwen3.8-27B", None, "")
        );
    }

    fn edition(repo: &str, bytes: u64, placed_in: &[App], usable_by: &[App]) -> Edition {
        Edition {
            repo: repo.into(),
            spec: repo.into(),
            quant: None,
            format: Format::Mlx,
            bytes,
            placed_in: placed_in.to_vec(),
            usable_by: usable_by.to_vec(),
            fit: Fit {
                state: FitState::Fits,
                runs_in: usable_by
                    .iter()
                    .copied()
                    .filter(|a| *a != App::Hf)
                    .collect(),
                ..Fit::default()
            },
            archived: false,
            weights_stored: true,
        }
    }

    #[test]
    fn one_edition_that_every_app_can_use_makes_the_others_spare() {
        let all = [App::Bionic, App::Ollama, App::Hf];
        let gguf = edition("a/gguf", 10, &[App::Ollama], &all);
        let mlx = edition("b/mlx", 20, &[App::Bionic], &[App::Bionic, App::Hf]);
        let found = overlap(&[gguf.clone(), mlx.clone()]).unwrap();
        assert_eq!((found.keep.as_str(), found.bytes), ("a/gguf", 20));
        assert_eq!(found.others, ["b/mlx"]);
        assert_eq!(found.apps.len(), 2);

        // Neither does for both.
        let only_ollama = edition("a/gguf", 10, &[App::Ollama], &[App::Ollama]);
        assert_eq!(overlap(&[only_ollama, mlx.clone()]), None);
        // The one that would do is too large for this Mac.
        let mut large = gguf.clone();
        large.fit.state = FitState::TooLarge;
        assert_eq!(overlap(&[large, mlx.clone()]), None);
        // The one that would do is here in part only.
        let mut partly = gguf.clone();
        partly.weights_stored = false;
        assert_eq!(overlap(&[partly, mlx.clone()]), None);
        // A tool asks for the other by its name.
        let mut cached = mlx.clone();
        cached.placed_in.push(App::Hf);
        assert_eq!(overlap(&[gguf.clone(), cached]), None);
        // The other is archived, so it takes no space here.
        let mut away = mlx;
        away.archived = true;
        assert_eq!(overlap(&[gguf.clone(), away]), None);
        // Two quantizations of one repository cannot be deleted apart.
        assert_eq!(
            overlap(&[gguf.clone(), edition("a/gguf", 5, &[], &all)]),
            None
        );
        // No app has any of them.
        let spare = |repo| edition(repo, 1, &[], &all);
        assert_eq!(overlap(&[spare("a/x"), spare("b/x")]), None);
    }
}
