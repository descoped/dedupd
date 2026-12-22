//! The way a model is asked for, `org/repo[:quant][@revision]`, and what a
//! name may be (`dedupd_provider::names`). Text a person typed reaches a
//! provider only through these.

use anyhow::{Result, bail};
use dedupd_provider::Sources;
pub use dedupd_provider::names::*;

/// Split `org/repo[:quant][@revision]` as typed on the command line. Every
/// part is checked: a quantization is a short word, and a revision is a
/// branch, tag or commit with nothing in it that climbs out of a path. A
/// model from another source than Hugging Face is written with that source's
/// host in front, or as the address of its page, and its name keeps the host.
pub fn parse_model(sources: &Sources, spec: &str) -> Result<(String, Option<String>, String)> {
    let spec = spec.trim();
    let addressed = sources.at_address(spec);
    let text = addressed.map_or(spec, |(_, rest)| rest);
    let (rest, revision) = text.split_once('@').unwrap_or((text, "main"));
    let (repo, quant) = match rest.split_once(':') {
        Some((repo, quant)) => (repo, Some(quant)),
        None => (rest, None),
    };
    let found = match addressed {
        Some((source, _)) => Some((source, repo)),
        None => sources.of(repo),
    };
    match found {
        Some((source, name))
            if is_repo_name(name) && quant.is_none_or(is_tag) && is_revision(revision) =>
        {
            Ok((
                source.named(name),
                quant.map(str::to_string),
                revision.into(),
            ))
        }
        _ => {
            bail!("{spec} is not a model name; use org/repo, org/repo:Q4_K_M or org/repo@revision")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_provider::Source;
    use dedupd_provider_huggingface::SOURCE;

    const THERE: Source = Source {
        id: "there",
        title: "There",
        host: "there.example",
        endpoint: "https://there.example",
        web_hosts: &["there.example"],
        models_under: "models",
        sorts: &[],
        own_order: "",
        unsupported: &[],
        cache: None,
    };

    #[test]
    fn a_model_name_is_read_and_checked() {
        let sources: Sources = [&SOURCE, &THERE].into_iter().collect();
        let ok = |spec: &str| parse_model(&sources, spec).unwrap();
        assert_eq!(ok("org/repo"), ("org/repo".into(), None, "main".into()));
        assert_eq!(
            ok(" https://huggingface.co/org_x/Repo-1.5_b:Q4_K_M@refs/pr/3 "),
            (
                "org_x/Repo-1.5_b".into(),
                Some("Q4_K_M".into()),
                "refs/pr/3".into()
            )
        );
        assert_eq!(ok("hf.co/org/repo@v1.0").2, "v1.0");
        // A prefix is taken off once: `hf.co` is also a name.
        assert_eq!(ok("hf.co/hf.co/repo").0, "hf.co/repo");
        assert!(parse_model(&sources, "hf.co/hf.co/org/repo").is_err());
        assert!(is_model_name("gpt2") && is_model_name("org/repo"));
        assert!(!is_model_name("a/b/c") && !is_model_name("..") && !is_model_name(""));

        for hostile in [
            "",
            "org",
            "org/repo/extra",
            "org/..",
            "../etc/passwd",
            "org/re..po",
            "org/re--po",
            "org/-repo",
            "org/repo.",
            "org/repo.git",
            "org/re po",
            "org/repo;rm",
            "org/$(id)",
            "org/re%2Fpo",
            "org/repo:../../x",
            "org/repo:Q4/../x",
            "org/repo:",
            "org/repo@",
            "org/repo@../../main",
            "org/repo@/etc",
            "org/repo@main//x",
            "org/repo@-x",
            "org/repo@main?x=1",
            "https://evil.example/org/repo",
            "https://there.example/org/repo",
            "https://there.example/models/org/../x",
            "http://there.example/models/org/repo",
            "there.example.example/org/repo",
            "org/rep\u{43e}",
        ] {
            assert!(
                parse_model(&sources, hostile).is_err(),
                "{hostile:?} was taken"
            );
        }
        assert!(is_repo_name(&format!("org/{}", "a".repeat(96))));
        assert!(!is_repo_name(&format!("org/{}", "a".repeat(97))));
        assert!(!is_repo_name("org/repo:Q4_K_M"));
        assert!(!is_repo_name("org/repo@main"));
    }

    #[test]
    fn a_model_from_another_source_keeps_its_host() {
        let here: Sources = [&SOURCE].into_iter().collect();
        let both: Sources = [&SOURCE, &THERE].into_iter().collect();
        for spec in [
            "there.example/org/repo:Q8_0",
            "https://there.example/models/org/repo:Q8_0",
        ] {
            let read = parse_model(&both, spec).unwrap();
            let want = (
                "there.example/org/repo".into(),
                Some("Q8_0".into()),
                "main".into(),
            );
            assert_eq!(read, want);
            // Kept by a build that had the source: no name this one can ask for.
            assert!(parse_model(&here, spec).is_err());
        }
        let page = "https://there.example/models/org/repo/summary";
        assert_eq!(
            parse_model(&both, page).unwrap().0,
            "there.example/org/repo"
        );
        assert!(parse_model(&both, "there.example/repo").is_err());
    }
}
