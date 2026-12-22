//! Whether a model fits in this Mac's memory, judged by the size of its
//! weights against what the GPU may use. An estimate: what a model needs
//! beyond its weights (the context) depends on how it is run.
//!
//! The app's canned daemon says the same verdicts and sentences
//! (`FixtureData+Fit.swift`); a change here is made there too.

use crate::kind::Kind;
use crate::profile::Installed;
use crate::{human, profile, select};
use dedupd_api::app::{App, Machine};
use dedupd_api::library::{Fit, FitState, ModelMeta};
use serde_json::Value;

/// The machine that lets its GPU use the most memory.
fn largest(machines: &[Machine]) -> Option<&Machine> {
    machines.iter().max_by_key(|m| m.gpu_memory)
}

fn fit(state: FitState, need: u64, reason: String) -> Fit {
    Fit {
        state,
        runs_in: Vec::new(),
        need,
        memory: memory_for(need),
        reason,
    }
}

/// The memory `weights` bytes of a model need: they and a quarter again for
/// the context, which is what the standard limit of four fifths leaves.
fn memory_for(weights: u64) -> u64 {
    weights.saturating_add(weights / 4)
}

/// The verdict for `weights` bytes of a model. `machines` are the Macs a
/// model can be run on, each by itself; none is not judged.
pub fn judge(weights: u64, machines: &[Machine]) -> Fit {
    verdict(weights, machines, "")
}

fn verdict(weights: u64, machines: &[Machine], about: &str) -> Fit {
    let Some(mac) = largest(machines).filter(|_| weights > 0) else {
        return Fit::default();
    };
    let (size, may_use) = (human(weights), human(mac.gpu_memory));
    if weights > mac.tight_up_to {
        let over = match mac.tight_up_to < mac.gpu_memory {
            true => format!("the limit of {} set for this Mac", human(mac.tight_up_to)),
            false => format!("the {may_use} this Mac's GPU may use"),
        };
        fit(
            FitState::TooLarge,
            weights,
            format!("{about}{size}, more than {over}"),
        )
    } else if weights > mac.fits_up_to {
        fit(
            FitState::Tight,
            weights,
            format!(
                "{about}{size}, which leaves little of the {may_use} this Mac's GPU may use for the context"
            ),
        )
    } else {
        fit(
            FitState::Fits,
            weights,
            format!("{about}{size} of the {may_use} this Mac's GPU may use"),
        )
    }
}

/// The verdict for a model of this kind: one that no app runs is
/// `unsupported`, however small it is.
pub fn of_kind(fit: Fit, kind: Option<Kind>) -> Fit {
    let Some((kind, apps)) = kind.and_then(|k| {
        let (apps, runs) = profile::runners(k);
        (!runs).then_some((k, apps))
    }) else {
        return fit;
    };
    Fit {
        state: FitState::Unsupported,
        reason: format!(
            "{} are not known to run {}",
            apps.join(" and "),
            kind.models()
        ),
        ..fit
    }
}

/// Whether the model is an adapter, which changes another model and does
/// not run by itself.
pub fn is_adapter(meta: &ModelMeta) -> bool {
    meta.tags
        .iter()
        .any(|tag| tag.starts_with("base_model:adapter:"))
}

/// The apps that could run a model the provider describes like this, under
/// the name `repo`, whose weights are `ggufs` GGUF files (none for another
/// format).
pub fn runners(repo: &str, meta: &ModelMeta, ggufs: usize, installed: &Installed) -> Vec<App> {
    if is_adapter(meta) {
        return Vec::new();
    }
    let bits = named_bits(meta.tags.iter().map(String::as_str), repo);
    let bits = bits.map(|b| vec![b]);
    profile::would_run(installed, ggufs, &meta.formats, Kind::of(meta), bits)
}

/// The verdict with those apps, for a model whose files are not listed: a
/// GGUF repository is taken to hold it in one file.
pub fn with_runners(fit: Fit, repo: &str, meta: &ModelMeta, installed: &Installed) -> Fit {
    let ggufs = usize::from(meta.formats.iter().any(|f| f == "gguf"));
    let runs_in = runners(repo, meta, ggufs, installed);
    Fit { runs_in, ..fit }
}

/// How many bytes one number of this type takes; the types are the ones the
/// provider counts parameters by.
fn width(kind: &str) -> Option<f64> {
    Some(match kind {
        "F64" | "I64" | "U64" => 8.0,
        "F32" | "I32" | "U32" => 4.0,
        "F16" | "BF16" | "I16" | "U16" => 2.0,
        "I8" | "U8" | "BOOL" | "F8_E4M3" | "F8_E5M2" => 1.0,
        _ => return None,
    })
}

/// The bit width an MLX repository's tags or name say it was quantized to.
fn named_bits<'a>(tags: impl IntoIterator<Item = &'a str>, name: &str) -> Option<u32> {
    let width = |word: &str| -> Option<u32> {
        let word = word.to_ascii_lowercase();
        let digits = word
            .strip_suffix("-bit")
            .or_else(|| word.strip_suffix("bit"))?;
        digits.parse().ok().filter(|bits| (1..=16).contains(bits))
    };
    // `org/Model-8bit`, `org/Model-8-bit`.
    tags.into_iter().find_map(width).or_else(|| {
        let name = name.to_ascii_lowercase().replace("-bit", "bit");
        name.rsplit(['-', '_', '/']).find_map(width)
    })
}

/// [`named_bits`] of the provider's description of a repository.
fn tagged_bits(info: &Value) -> Option<u32> {
    let tags = info.get("tags").and_then(Value::as_array);
    let tags = tags.into_iter().flatten().filter_map(Value::as_str);
    let name = info.get("id").and_then(Value::as_str).unwrap_or_default();
    named_bits(tags, name)
}

/// The bytes an MLX repository of `bits` bits takes, from the provider's
/// count of its parameters. A quantized layer's parameters are counted as
/// `U32`, one for each, and take `bits` bits each, with a tenth more for
/// their scales.
fn mlx_bytes(info: &Value, parameters: u64, bits: u32) -> u64 {
    let packed = |count: u64| count as f64 * f64::from(bits) / 8.0 * 1.1;
    let counted = info
        .get("safetensors")
        .and_then(|s| s.get("parameters"))
        .and_then(Value::as_object);
    let bytes = match counted {
        Some(counted) => counted
            .iter()
            .filter_map(|(kind, count)| {
                let count = count.as_u64()?;
                Some(match kind.as_str() {
                    "U32" => packed(count),
                    other => count as f64 * width(other)?,
                })
            })
            .sum(),
        None => packed(parameters),
    };
    bytes as u64
}

/// The billions of parameters a repository's name states: the 35 of
/// `org/Model-35B-A3B-GGUF`.
fn named_billions(repo: &str) -> Option<f64> {
    let name = repo.rsplit('/').next()?.to_ascii_lowercase();
    name.split(['-', '_'])
        .find_map(|word| word.strip_suffix('b')?.parse().ok())
        .filter(|billions| *billions >= 1.0)
}

/// The verdict for a repository whose files are not listed yet (a search
/// result), from the provider's count of its parameters. `info` is the
/// provider's description of it and `formats` the formats it lists.
pub fn estimate(info: &Value, formats: &[String], machines: &[Machine]) -> Fit {
    let Some(mac) = largest(machines) else {
        return Fit::default();
    };
    let lists = |format: &str| formats.iter().any(|f| f == format);
    let counted = |part: &str| {
        info.get(part)
            .and_then(|p| p.get("total"))
            .and_then(Value::as_u64)
            .filter(|n| *n > 0)
            // The provider counts one file of the repository, which can be
            // a small helper beside the model: a count under a tenth of
            // what the name states is not the model's.
            .filter(|n| {
                let name = info.get("id").and_then(Value::as_str);
                let stated = name.and_then(named_billions);
                stated.is_none_or(|billions| *n as f64 >= billions * 1e8)
            })
    };
    if lists("gguf") {
        let Some(parameters) = counted("gguf").or_else(|| counted("safetensors")) else {
            return Fit::default();
        };
        // About 2.4 bits a parameter in the smallest quantizations in use,
        // and about 4.8 around Q4.
        let (smallest, typical) = (parameters / 10 * 3, parameters / 10 * 6);
        let may_use = human(mac.gpu_memory);
        return if smallest > mac.tight_up_to {
            fit(
                FitState::TooLarge,
                smallest,
                format!(
                    "About {} even in the smallest GGUF, more than the {may_use} this Mac's GPU may use",
                    human(smallest)
                ),
            )
        } else if typical > mac.fits_up_to {
            fit(
                FitState::Tight,
                typical,
                format!(
                    "About {} around Q4, so only a smaller quantization leaves room in the {may_use} this Mac's GPU may use",
                    human(typical)
                ),
            )
        } else {
            fit(
                FitState::Fits,
                typical,
                format!(
                    "About {} around Q4, of the {may_use} this Mac's GPU may use",
                    human(typical)
                ),
            )
        };
    }
    let parameters = counted("safetensors");
    // Another source states the size of all the files, which are the weights but
    // for a few small ones. More than 4 bytes a parameter (32 bits each) is
    // the weights more than once, in several formats: then the count says
    // more, at the usual 16 bits.
    let stated = info
        .pointer("/source/file_size")
        .and_then(Value::as_u64)
        .filter(|bytes| *bytes > 0);
    if let Some(bytes) = stated {
        match parameters {
            Some(n) if bytes > n.saturating_mul(9) / 2 => {
                if !lists("mlx") {
                    return verdict(n.saturating_mul(2), machines, "About ");
                }
            }
            _ => return verdict(bytes, machines, "About "),
        }
    }
    let Some(parameters) = parameters else {
        return Fit::default();
    };
    if lists("mlx") {
        let bytes = mlx_bytes(info, parameters, tagged_bits(info).unwrap_or(4));
        return verdict(bytes, machines, "About ");
    }
    let bytes: f64 = info
        .get("safetensors")
        .and_then(|s| s.get("parameters"))
        .and_then(Value::as_object)
        .map(|counted| {
            counted
                .iter()
                .filter_map(|(kind, count)| Some(count.as_u64()? as f64 * width(kind)?))
                .sum()
        })
        .unwrap_or(0.0);
    if bytes == 0.0 {
        return Fit::default();
    }
    verdict(bytes as u64, machines, "About ")
}

/// How good a balance of size and quality the quantization in a variant's
/// name is; lower is better. `None` when the name does not say.
pub fn balance_rank(name: &str) -> Option<u32> {
    const BEST: [&str; 13] = [
        "q4_k_m", "q5_k_m", "q4_k_xl", "q4_k_l", "q4_k_s", "q4_k", "q6_k", "q5_k_s", "q5_k_xl",
        "q5_k", "iq4_xs", "q4_1", "q4_0",
    ];
    let label = select::quant_label(name).to_lowercase();
    if let Some(place) = BEST.iter().position(|q| *q == label) {
        return Some(place as u32);
    }
    if ["f16", "bf16", "fp16"].contains(&label.as_str()) {
        return Some(70);
    }
    if ["f32", "fp32"].contains(&label.as_str()) {
        return Some(80);
    }
    let bits = label
        .strip_prefix("iq")
        .or_else(|| label.strip_prefix('q'))
        .and_then(|rest| rest.split(|c: char| !c.is_ascii_digit()).next())
        .and_then(|digits| digits.parse::<u32>().ok())?;
    match bits {
        4 => Some(20),
        5 => Some(21),
        6 => Some(22),
        8 => Some(30),
        3 => Some(40),
        2 => Some(50),
        1 => Some(60),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const GB: u64 = 1_000_000_000;

    fn mac(gpu: u64) -> Vec<Machine> {
        vec![Machine {
            chip: "Apple M0".into(),
            memory: gpu + GB,
            gpu_memory: gpu,
            fits_up_to: gpu / 5 * 4,
            tight_up_to: gpu,
        }]
    }

    #[test]
    fn four_fifths_fits_and_the_whole_is_tight() {
        let machines = mac(100 * GB);
        assert_eq!(judge(80 * GB, &machines).state, FitState::Fits);
        assert_eq!(judge(81 * GB, &machines).state, FitState::Tight);
        assert_eq!(judge(100 * GB, &machines).state, FitState::Tight);
        let over = judge(101 * GB, &machines);
        assert_eq!(over.state, FitState::TooLarge);
        assert_eq!(
            over.reason,
            "101.00 GB, more than the 100.00 GB this Mac's GPU may use"
        );
    }

    #[test]
    fn the_memory_needed_leaves_room_for_the_context() {
        let machines = mac(100 * GB);
        assert_eq!(judge(80 * GB, &machines).memory, 100 * GB);
        assert_eq!(judge(0, &machines).memory, 0);
    }

    #[test]
    fn a_kind_no_app_runs_is_said_so_whatever_its_size() {
        let small = judge(GB, &mac(100 * GB));
        let image = of_kind(small.clone(), Some(Kind::Image));
        assert_eq!(image.state, FitState::Unsupported);
        assert_eq!(
            image.reason,
            "Bionic and Ollama are not known to run image models"
        );
        assert_eq!(of_kind(small.clone(), Some(Kind::Language)), small);
        assert_eq!(of_kind(small.clone(), None), small);
    }

    #[test]
    fn a_count_of_another_file_is_not_believed() {
        let machines = mac(100 * GB);
        let of = |name: &str, parameters: u64| {
            let info = json!({"id": name, "gguf": {"total": parameters}});
            estimate(&info, &["gguf".into()], &machines).state
        };
        let named = "org/Model-35B-A3B-GGUF";
        assert_eq!(of(named, 27_000_000), FitState::Unknown);
        assert_eq!(of(named, 35_000_000_000), FitState::Fits);
        // A name that states no size says nothing against the count.
        assert_eq!(of("org/Model-4bit-GGUF", 27_000_000), FitState::Fits);
    }

    #[test]
    fn only_what_an_app_can_take_names_it() {
        let installed = Installed::unknown();
        let runs = |formats: &[&str], tags: &[&str]| {
            let meta = ModelMeta {
                formats: formats.iter().map(|f| f.to_string()).collect(),
                tags: tags.iter().map(|t| t.to_string()).collect(),
                ..ModelMeta::default()
            };
            let fit = judge(GB, &mac(100 * GB));
            with_runners(fit, "org/model", &meta, &installed).runs_in
        };
        assert_eq!(runs(&["gguf"], &[]), [App::Bionic, App::Ollama]);
        // Ollama is asked about an MLX model, so it has to be there.
        assert_eq!(runs(&["mlx", "safetensors"], &[]), [App::Bionic]);
        assert!(runs(&["safetensors"], &[]).is_empty());
        assert!(runs(&["gguf"], &["base_model:adapter:org/base"]).is_empty());
    }

    #[test]
    fn what_cannot_be_measured_is_not_judged() {
        assert_eq!(judge(GB, &[]).state, FitState::Unknown);
        assert_eq!(judge(0, &mac(GB)).state, FitState::Unknown);
    }

    #[test]
    fn the_largest_of_several_machines_counts() {
        let mut machines = mac(10 * GB);
        machines.extend(mac(100 * GB));
        assert_eq!(judge(50 * GB, &machines).state, FitState::Fits);
    }

    #[test]
    fn a_search_result_is_estimated_by_its_parameters() {
        let machines = mac(100 * GB);
        let gguf = |parameters: u64| {
            estimate(
                &json!({"gguf": {"total": parameters}}),
                &["gguf".into()],
                &machines,
            )
            .state
        };
        assert_eq!(gguf(27 * GB), FitState::Fits);
        assert_eq!(gguf(200 * GB), FitState::Tight);
        assert_eq!(gguf(400 * GB), FitState::TooLarge);
        // A 4-bit MLX model: its quantized parameters are counted as U32.
        let info = json!({
            "tags": ["mlx", "4-bit"],
            "safetensors": {"total": 27_356_728_560u64,
                            "parameters": {"U32": 26_893_352_960u64, "BF16": 463_375_600}},
        });
        let judged = estimate(&info, &["mlx".into()], &machines);
        assert!((15 * GB..17 * GB).contains(&judged.need), "{}", judged.need);
        // The width can be in the name alone.
        let named = json!({"id": "org/Model-8bit", "tags": ["mlx"],
                           "safetensors": {"total": 27 * GB, "parameters": {"U32": 27 * GB}}});
        let judged = estimate(&named, &["mlx".into()], &machines);
        assert!((29 * GB..30 * GB).contains(&judged.need), "{}", judged.need);
        // Weights that are not quantized take their full width.
        let full = json!({"safetensors": {"total": GB, "parameters": {"BF16": 60 * GB}}});
        assert_eq!(
            estimate(&full, &["safetensors".into()], &machines).state,
            FitState::TooLarge
        );
        assert_eq!(
            estimate(&json!({}), &["gguf".into()], &machines).state,
            FitState::Unknown
        );
    }

    #[test]
    fn a_balanced_quantization_comes_first() {
        let rank = |name: &str| balance_rank(name).unwrap_or(u32::MAX);
        assert!(rank("Q4_K_M") < rank("Q5_K_M"));
        assert!(rank("Q6_K") < rank("Q8_0"));
        assert!(rank("Q8_0") < rank("IQ3_M"));
        assert!(rank("IQ2_XS") < rank("BF16"));
        assert!(rank("Model-UD-Q4_K_M") == rank("q4_k_m"));
        assert_eq!(balance_rank("Qwen3.8-27B-NariQ-3.0bpw"), None);
    }

    #[test]
    fn the_owners_limits_move_where_a_model_is_tight_and_too_large() {
        use crate::machine::{FitLimits, machine};
        let standard = machine("Apple M4".into(), 32_000, 20_000);
        assert_eq!(
            (standard.fits_up_to, standard.tight_up_to),
            (16_000, 20_000)
        );
        let stricter = FitLimits {
            fits: 50,
            tight: 70,
        }
        .on(standard.clone());
        let state = |bytes, mac: &Machine| judge(bytes, std::slice::from_ref(mac)).state;
        assert_eq!(state(15_000, &standard), FitState::Fits);
        assert_eq!(state(15_000, &stricter), FitState::TooLarge);
        assert_eq!(state(12_000, &stricter), FitState::Tight);
        let refused = judge(15_000, std::slice::from_ref(&stricter));
        assert!(
            refused.reason.contains("the limit of"),
            "{}",
            refused.reason
        );
    }
}
