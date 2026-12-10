//! Choosing which files of a repository to fetch and place.

use crate::hub::TreeEntry;
use anyhow::{Result, bail};
use dedupd_api::library::VariantKind;
use std::collections::BTreeMap;

/// The quantization Hugging Face serves to Ollama when no tag is given.
const DEFAULT_QUANT: &str = "Q4_K_M";

#[derive(Debug, Clone, Default)]
pub struct Selection {
    /// A quantization name such as `Q4_K_M`, matched against GGUF file names.
    pub quant: Option<String>,
    /// Glob patterns (`*`, `?`). When given, exactly the matching files.
    pub include: Vec<String>,
}

/// Match `text` against a pattern where `*` is any run of characters and `?`
/// is any one character. Case-insensitive.
pub(crate) fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let (mut pi, mut ti, mut star, mut mark) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    p[pi..].iter().all(|c| *c == '*')
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

pub fn is_gguf(path: &str) -> bool {
    path.to_lowercase().ends_with(".gguf")
}

/// The vision add-on of a model. Repositories name it `mmproj-F16.gguf` or
/// `Model-mmproj-F16.gguf`.
fn is_projector(path: &str) -> bool {
    file_name(path).to_lowercase().contains("mmproj")
}

/// A small model that helps another one answer faster (speculative
/// decoding), not a model to run by itself.
pub(crate) fn is_draft(path: &str) -> bool {
    let group = gguf_group(&file_name(path).to_lowercase());
    group.starts_with("mtp-") || group.ends_with("-draft")
}

/// The data a repository's quantizations were made with. No app runs it.
fn is_imatrix(path: &str) -> bool {
    let group = gguf_group(&file_name(path).to_lowercase());
    // A quantization made with one says so too, and is a model; the data
    // itself is `name.imatrix` even when the name holds a quantization.
    group.ends_with(".imatrix")
        || (group.starts_with("imatrix") || group.ends_with("imatrix"))
            && quant_token(&group).is_none()
}

/// Weights that are not the GGUF a variant is made of: another edition in
/// the same repository, or a part of a GGUF cut up under another ending.
fn is_other_weights(e: &TreeEntry) -> bool {
    const ENDINGS: [&str; 13] = [
        ".safetensors",
        ".bin",
        ".pt",
        ".pth",
        ".ckpt",
        ".onnx",
        ".onnx_data",
        ".h5",
        ".msgpack",
        ".npz",
        ".tflite",
        ".mlmodel",
        ".nemo",
    ];
    let path = e.path.to_lowercase();
    ENDINGS.iter().any(|end| path.ends_with(end))
        || (e.lfs_sha256.is_some() && path.contains(".gguf") && !is_gguf(&path))
}

/// Whether a file goes with every quantization of a GGUF repository: the
/// small files and the vision add-on.
fn is_shared(e: &TreeEntry) -> bool {
    if is_gguf(&e.path) {
        is_projector(&e.path)
    } else {
        !is_other_weights(e)
    }
}

/// The files one choice of a GGUF repository is made of. A draft model takes
/// no vision add-on.
fn files_of(entries: &[TreeEntry], group: &str, parts: &[&TreeEntry]) -> Vec<TreeEntry> {
    let mut files: Vec<TreeEntry> = entries
        .iter()
        .filter(|e| is_shared(e) && !(is_draft(group) && is_projector(&e.path)))
        .chain(parts.iter().copied())
        .cloned()
        .collect();
    files.sort_by(|a, b| a.path.cmp(&b.path));
    files
}

/// The GGUF choices of a repository, each with its parts.
fn gguf_groups(entries: &[TreeEntry]) -> BTreeMap<String, Vec<&TreeEntry>> {
    let mut groups: BTreeMap<String, Vec<&TreeEntry>> = BTreeMap::new();
    for e in weights(entries) {
        groups.entry(gguf_group(&e.path)).or_default().push(e);
    }
    groups
}

/// The name of a GGUF without the `-00001-of-00004` part of a split file.
fn gguf_group(path: &str) -> String {
    // The ending in any case, as `is_gguf` takes it.
    let stem = if is_gguf(path) {
        &path[..path.len() - ".gguf".len()]
    } else {
        path
    };
    let parts: Vec<&str> = stem.rsplitn(4, '-').collect();
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    if parts.len() == 4 && digits(parts[0]) && parts[1] == "of" && digits(parts[2]) {
        parts[3].to_string()
    } else {
        stem.to_string()
    }
}

/// The quantization in a GGUF's name, for example `Q4_K_M` in
/// `Model-Q4_K_M`. The whole name when it does not say.
pub(crate) fn quant_label(group: &str) -> String {
    let name = file_name(group);
    quant_token(name).unwrap_or(name).to_string()
}

/// The part of a file's name that names a quantization, if it has one.
fn quant_token(name: &str) -> Option<&str> {
    let looks_like_one = |token: &str| {
        let t = token.to_lowercase();
        let digit_after = |prefix: &str| {
            t.strip_prefix(prefix)
                .and_then(|rest| rest.bytes().next())
                .is_some_and(|b| b.is_ascii_digit())
        };
        ["iq", "q", "bf", "fp", "f", "mxfp"]
            .iter()
            .any(|p| digit_after(p))
    };
    name.rsplit(['-', '.']).find(|token| looks_like_one(token))
}

/// One thing a repository can be downloaded as: a quantization of a GGUF
/// repository, or all the files of any other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Variant {
    pub kind: VariantKind,
    /// The quantization, or `all files`.
    pub name: String,
    /// What to write after `org/repo:` to get this variant. `None` for a
    /// repository that is taken whole.
    pub quant: Option<String>,
    /// The weight files. More than one for a split GGUF.
    pub weights: Vec<String>,
    /// Every file of the variant, the small ones included.
    pub files: Vec<TreeEntry>,
    pub bytes: u64,
    /// A draft model, which helps another one and is not run by itself.
    pub draft: bool,
}

impl Variant {
    /// A GGUF in several parts, which Ollama cannot use.
    pub fn is_split(&self) -> bool {
        self.kind == VariantKind::Gguf && self.weights.len() > 1
    }

    /// The bytes that are loaded into memory to run it: the GGUF's parts and
    /// its vision add-on, or the weights of one edition of a repository that
    /// is taken whole.
    pub fn loaded_bytes(&self) -> u64 {
        if self.kind == VariantKind::Files {
            return whole_weights(&self.files);
        }
        let size = |e: &TreeEntry| e.size;
        let parts: u64 = self
            .files
            .iter()
            .filter(|e| self.weights.contains(&e.path))
            .map(size)
            .sum();
        // A repository offers its add-on in several precisions; one is used.
        let add_on = self
            .files
            .iter()
            .filter(|e| is_gguf(&e.path) && is_projector(&e.path))
            .map(size)
            .max()
            .unwrap_or(0);
        parts + add_on
    }
}

/// The weights of a repository that is taken whole. Safetensors files are
/// preferred to the same weights in another form, and the ones at the top of
/// the repository to the copies some keep in folders.
fn whole_weights(files: &[TreeEntry]) -> u64 {
    let ending = |e: &TreeEntry, end: &str| e.path.to_lowercase().ends_with(end);
    let safetensors: Vec<&TreeEntry> = files.iter().filter(|e| ending(e, ".safetensors")).collect();
    let chosen: Vec<&TreeEntry> = if safetensors.is_empty() {
        files.iter().filter(|e| is_other_weights(e)).collect()
    } else {
        safetensors
    };
    let top: u64 = chosen
        .iter()
        .filter(|e| !e.path.contains('/'))
        .map(|e| e.size)
        .sum();
    if top > 0 {
        top
    } else {
        chosen.iter().map(|e| e.size).sum()
    }
}

/// What the repository can be downloaded as, smallest first.
pub fn variants(entries: &[TreeEntry]) -> Vec<Variant> {
    let groups = gguf_groups(entries);
    if groups.is_empty() {
        return vec![Variant {
            kind: VariantKind::Files,
            name: "all files".into(),
            quant: None,
            weights: entries
                .iter()
                .filter(|e| e.lfs_sha256.is_some())
                .map(|e| e.path.clone())
                .collect(),
            bytes: entries.iter().map(|e| e.size).sum(),
            files: entries.to_vec(),
            draft: false,
        }];
    }
    // Two files can carry one quantization (two base models in one
    // repository). Their label would name both, so each is then named by
    // its file, which `select` reads as exactly that file. A draft model is
    // always named by its file and takes no label from a model.
    let mut labelled: BTreeMap<String, usize> = BTreeMap::new();
    for group in groups.keys().filter(|g| !is_draft(g)) {
        *labelled
            .entry(quant_label(group).to_lowercase())
            .or_default() += 1;
    }
    let mut out: Vec<Variant> = groups
        .iter()
        .map(|(group, parts)| {
            let files = files_of(entries, group, parts);
            let label = quant_label(group);
            let label = if !is_draft(group) && labelled[&label.to_lowercase()] == 1 {
                label
            } else {
                file_name(group).to_string()
            };
            Variant {
                kind: VariantKind::Gguf,
                name: label.clone(),
                quant: Some(label),
                weights: parts.iter().map(|e| e.path.clone()).collect(),
                bytes: files.iter().map(|e| e.size).sum(),
                files,
                draft: is_draft(group),
            }
        })
        .collect();
    out.sort_by(|a, b| a.bytes.cmp(&b.bytes).then_with(|| a.name.cmp(&b.name)));
    out
}

/// The GGUF files among `entries` that are models: not a vision add-on or
/// quantization data. A draft model counts, as it can be downloaded by name;
/// a repository of nothing else is of those.
pub fn weights(entries: &[TreeEntry]) -> Vec<&TreeEntry> {
    entries
        .iter()
        .filter(|e| is_gguf(&e.path) && !is_projector(&e.path) && !is_imatrix(&e.path))
        .collect()
}

/// Pick the files to fetch.
///
/// With `include` patterns, exactly the files that match. Otherwise every
/// file of a repository that has no GGUF weights (an MLX or safetensors
/// repository), or one quantization of a GGUF repository plus its small files
/// and its vision add-on, without the weights of other editions.
pub fn select(entries: &[TreeEntry], sel: &Selection) -> Result<Vec<TreeEntry>> {
    if !sel.include.is_empty() {
        let picked: Vec<TreeEntry> = entries
            .iter()
            .filter(|e| {
                sel.include
                    .iter()
                    .any(|p| glob_match(p, &e.path) || glob_match(p, file_name(&e.path)))
            })
            .cloned()
            .collect();
        if picked.is_empty() {
            bail!("no file matches {}", sel.include.join(", "));
        }
        return Ok(picked);
    }

    let groups = gguf_groups(entries);
    if groups.is_empty() {
        if let Some(q) = &sel.quant {
            bail!("the repository has no GGUF files, so there is no quantization {q} to pick");
        }
        return Ok(entries.to_vec());
    }

    // A quantization means a model; a draft model only when nothing else
    // is there, or when it is named in full.
    let mut models: Vec<&String> = groups.keys().filter(|g| !is_draft(g)).collect();
    if models.is_empty() {
        models = groups.keys().collect();
    }
    // A name that is exactly one file's quantization wins over names that
    // merely contain it: `Q4_K` is not `Q4_K_M`.
    let wanted = |q: &str| -> Vec<&String> {
        let q = q.to_lowercase();
        // A whole file name is that file and no other.
        let named: Vec<&String> = groups
            .keys()
            .filter(|g| file_name(g).to_lowercase() == q)
            .collect();
        if named.len() == 1 {
            return named;
        }
        let exact: Vec<&String> = models
            .iter()
            .copied()
            .filter(|g| quant_label(g).to_lowercase() == q)
            .collect();
        if exact.len() == 1 {
            return exact;
        }
        // A part of a name never means a draft model: those are chosen by
        // their whole name.
        models
            .iter()
            .copied()
            .filter(|g| file_name(g).to_lowercase().contains(&q))
            .collect()
    };
    let choices = || {
        groups
            .keys()
            .map(|g| file_name(g).to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let group = match &sel.quant {
        Some(q) => match wanted(q).as_slice() {
            [one] => (*one).clone(),
            [] => bail!(
                "no GGUF file matches {q}. The repository has: {}",
                choices()
            ),
            _ => bail!(
                "{q} matches more than one GGUF. Be more specific; the repository has: {}",
                choices()
            ),
        },
        None if models.len() == 1 => models[0].clone(),
        None => match wanted(DEFAULT_QUANT).as_slice() {
            [one] => (*one).clone(),
            _ => bail!(
                "the repository has several GGUF files; name one, for example org/repo:Q8_0. It has: {}",
                choices()
            ),
        },
    };

    Ok(files_of(entries, &group, &groups[&group]))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(path: &str) -> TreeEntry {
        TreeEntry {
            path: path.into(),
            size: 1,
            git_oid: "g".into(),
            lfs_sha256: is_gguf(path).then(|| "s".into()),
        }
    }

    fn paths(v: &[TreeEntry]) -> Vec<&str> {
        v.iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn a_split_file_with_an_upper_case_ending_is_one_group() {
        assert_eq!(gguf_group("m-Q4_K_M-00001-of-00002.GGUF"), "m-Q4_K_M");
        assert_eq!(gguf_group("m-Q4_K_M-00002-of-00002.gguf"), "m-Q4_K_M");
        assert_eq!(gguf_group("m-Q4_K_M.Gguf"), "m-Q4_K_M");
    }

    #[test]
    fn glob() {
        assert!(glob_match("*.gguf", "Model-Q4_K_M.GGUF"));
        assert!(glob_match(
            "model-0000?-of-*.safetensors",
            "model-00001-of-00004.safetensors"
        ));
        assert!(!glob_match("*.gguf", "config.json"));
        assert!(glob_match("*", ""));
    }

    #[test]
    fn repository_without_gguf_is_taken_whole() {
        let e = [entry("config.json"), entry("model.safetensors")];
        assert_eq!(select(&e, &Selection::default()).unwrap().len(), 2);
    }

    #[test]
    fn picks_one_quantization_and_keeps_small_files() {
        let e = [
            entry("README.md"),
            entry("m-Q4_K_M.gguf"),
            entry("m-Q8_0.gguf"),
            entry("mmproj-f16.gguf"),
        ];
        let default = select(&e, &Selection::default()).unwrap();
        assert_eq!(
            paths(&default),
            ["README.md", "m-Q4_K_M.gguf", "mmproj-f16.gguf"]
        );
        let q8 = select(
            &e,
            &Selection {
                quant: Some("q8_0".into()),
                include: vec![],
            },
        )
        .unwrap();
        assert_eq!(paths(&q8), ["README.md", "m-Q8_0.gguf", "mmproj-f16.gguf"]);
        assert!(
            select(
                &e,
                &Selection {
                    quant: Some("Q2".into()),
                    include: vec![]
                }
            )
            .is_err()
        );
    }

    #[test]
    fn split_gguf_is_one_choice() {
        let e = [
            entry("m-MXFP4-00001-of-00002.gguf"),
            entry("m-MXFP4-00002-of-00002.gguf"),
        ];
        assert_eq!(select(&e, &Selection::default()).unwrap().len(), 2);
    }

    #[test]
    fn several_quantizations_without_a_default_is_an_error() {
        let e = [entry("m-Q5_K_M.gguf"), entry("m-Q8_0.gguf")];
        let err = select(&e, &Selection::default()).unwrap_err().to_string();
        assert!(err.contains("m-Q5_K_M") && err.contains("m-Q8_0"));
    }

    #[test]
    fn two_files_with_one_quantization_can_each_be_chosen() {
        let e = [
            entry("README.md"),
            entry("Small-Q4_K_M.gguf"),
            entry("Large-Q4_K_M.gguf"),
            entry("Large-Q4_K_M-GGUF-Q4_K_M.gguf"),
            entry("Large-Q8_0.gguf"),
        ];
        let found = variants(&e);
        let quants: Vec<&str> = found.iter().filter_map(|v| v.quant.as_deref()).collect();
        assert_eq!(quants.len(), 4);
        // Every variant's own spec selects that variant's files, and no other's.
        for variant in &found {
            let sel = Selection {
                quant: variant.quant.clone(),
                include: vec![],
            };
            let chosen = select(&e, &sel).unwrap_or_else(|e| panic!("{:?}: {e}", variant.quant));
            let mut want: Vec<&str> = variant.files.iter().map(|f| f.path.as_str()).collect();
            want.sort_unstable();
            assert_eq!(paths(&chosen), want, "{:?}", variant.quant);
        }
        // The one that is alone with its quantization keeps the short name.
        assert!(quants.contains(&"Q8_0"));
        // A spec made of such a name passes the check on what a person types.
        for quant in quants {
            assert!(
                crate::names::parse_model(&format!("org/repo:{quant}")).is_ok(),
                "{quant}"
            );
        }
    }

    #[test]
    fn an_exact_quantization_name_is_not_ambiguous() {
        let e = [entry("m-Q4_K.gguf"), entry("m-Q4_K_M.gguf")];
        let sel = Selection {
            quant: Some("Q4_K".into()),
            include: vec![],
        };
        assert_eq!(paths(&select(&e, &sel).unwrap()), ["m-Q4_K.gguf"]);
    }

    #[test]
    fn variants_list_what_can_be_downloaded() {
        let e = [
            entry("README.md"),
            entry("Model-Q4_K_M.gguf"),
            entry("Model-IQ3_M.gguf"),
            entry("Model.f16-00001-of-00002.gguf"),
            entry("Model.f16-00002-of-00002.gguf"),
            entry("mmproj-f16.gguf"),
        ];
        let v = variants(&e);
        let names: Vec<&str> = v.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["IQ3_M", "Q4_K_M", "f16"]);
        assert!(v[2].is_split() && !v[0].is_split());
        // Each variant selects exactly its own files.
        for variant in &v {
            let sel = Selection {
                quant: variant.quant.clone(),
                include: vec![],
            };
            assert_eq!(select(&e, &sel).unwrap(), variant.files);
        }

        let whole = variants(&[entry("config.json"), entry("model.safetensors")]);
        assert_eq!((whole.len(), whole[0].kind), (1, VariantKind::Files));
        assert_eq!(whole[0].quant, None);
    }

    fn quant(q: &str) -> Selection {
        Selection {
            quant: Some(q.into()),
            include: vec![],
        }
    }

    #[test]
    fn a_gguf_leaves_out_the_other_editions_of_a_repository() {
        let mut e = vec![
            entry("README.md"),
            entry("image-Q4_0.gguf"),
            entry("image-Q8_0.gguf"),
            entry("image-FP8-comfy.safetensors"),
            entry("image-BF16/diffusion_pytorch_model.safetensors"),
            entry("image-BF16/config.json"),
            entry("old/pytorch_model.bin"),
        ];
        e.push(TreeEntry {
            lfs_sha256: Some("s".into()),
            ..entry("image-Q6_K.gguf-split-a")
        });
        assert_eq!(
            paths(&select(&e, &quant("Q4_0")).unwrap()),
            ["README.md", "image-BF16/config.json", "image-Q4_0.gguf"]
        );
        assert_eq!(variants(&e)[0].files.len(), 3);
        // A pattern still reaches them.
        let all = Selection {
            quant: None,
            include: vec!["*.safetensors".into()],
        };
        assert_eq!(select(&e, &all).unwrap().len(), 2);
    }

    #[test]
    fn a_vision_add_on_named_after_the_model_goes_with_it() {
        let e = [
            entry("Nari-2.0bpw.gguf"),
            entry("Nari-3.0bpw.gguf"),
            entry("Nari-mmproj-BF16.gguf"),
        ];
        let found = variants(&e);
        assert_eq!(found.len(), 2);
        for variant in &found {
            assert_eq!(variant.weights.len(), 1);
            assert!(
                variant
                    .files
                    .iter()
                    .any(|f| f.path == "Nari-mmproj-BF16.gguf")
            );
        }
    }

    #[test]
    fn a_draft_model_does_not_stand_in_the_way_of_a_quantization() {
        let e = [
            entry("MTP/mtp-Model-Q4_0.gguf"),
            entry("Model-Q4_0.gguf"),
            entry("Model-IQ4_XS-MTP.gguf"),
            entry("Model-MTP-draft.gguf"),
            entry("mmproj-F16.gguf"),
        ];
        let found = variants(&e);
        let names: Vec<&str> = found.iter().map(|v| v.name.as_str()).collect();
        // The draft is a choice of its own, under its file's name; a model
        // that has a draft head inside it is a model.
        assert!(names.contains(&"Q4_0") && names.contains(&"mtp-Model-Q4_0"));
        assert!(names.contains(&"IQ4_XS"), "{names:?}");
        assert_eq!(
            paths(&select(&e, &quant("Q4_0")).unwrap()),
            ["Model-Q4_0.gguf", "mmproj-F16.gguf"]
        );
        assert_eq!(
            paths(&select(&e, &quant("mtp-Model-Q4_0")).unwrap()),
            ["MTP/mtp-Model-Q4_0.gguf"]
        );
        for variant in &found {
            let sel = Selection {
                quant: variant.quant.clone(),
                include: vec![],
            };
            assert_eq!(select(&e, &sel).unwrap(), variant.files, "{}", variant.name);
        }
    }

    #[test]
    fn a_draft_is_never_taken_for_a_quantization_no_model_has() {
        let e = [
            entry("Model-Q8_0.gguf"),
            entry("Model-UD-Q4_K_XL.gguf"),
            entry("MTP/mtp-Model-Q4_K_M.gguf"),
        ];
        // Neither the default quantization nor one asked for reaches it.
        assert!(select(&e, &Selection::default()).is_err());
        assert!(select(&e, &quant("Q4_K_M")).is_err());
        assert_eq!(
            paths(&select(&e, &quant("mtp-Model-Q4_K_M")).unwrap()),
            ["MTP/mtp-Model-Q4_K_M.gguf"]
        );
    }

    #[test]
    fn quantization_data_is_not_a_model() {
        let e = [
            entry("imatrix_unsloth.gguf"),
            entry("Model.imatrix.gguf"),
            entry("Model-F16.imatrix.gguf"),
            entry("Model-Q4_K_M-imatrix.gguf"),
        ];
        let found = variants(&e);
        assert_eq!(found.len(), 1);
        assert_eq!(paths(&found[0].files), ["Model-Q4_K_M-imatrix.gguf"]);
    }

    #[test]
    fn what_is_loaded_is_less_than_what_is_downloaded() {
        let sized = |path: &str, size: u64| TreeEntry {
            size,
            ..entry(path)
        };
        let gguf = [
            sized("README.md", 1),
            sized("m-Q4_K_M.gguf", 100),
            sized("mmproj-F16.gguf", 10),
            sized("mmproj-F32.gguf", 20),
        ];
        assert_eq!(variants(&gguf)[0].loaded_bytes(), 120);
        // The copy in a folder and the older form of the same weights are
        // not loaded with the ones at the top.
        let whole = [
            sized("model-00001-of-00002.safetensors", 100),
            sized("model-00002-of-00002.safetensors", 50),
            sized("original/consolidated.safetensors", 150),
            sized("pytorch_model.bin", 150),
            sized("tokenizer.json", 7),
        ];
        assert_eq!(variants(&whole)[0].loaded_bytes(), 150);
        // A repository laid out in folders has all its weights there.
        let folders = [
            sized("unet/a.safetensors", 5),
            sized("vae/b.safetensors", 3),
        ];
        assert_eq!(variants(&folders)[0].loaded_bytes(), 8);
    }

    #[test]
    fn include_patterns_win() {
        let e = [entry("a/b.gguf"), entry("c.json")];
        let sel = Selection {
            quant: None,
            include: vec!["*.json".into()],
        };
        assert_eq!(paths(&select(&e, &sel).unwrap()), ["c.json"]);
    }
}
