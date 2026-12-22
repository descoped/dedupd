//! Which sites dedupd downloads models from. This is the only place that
//! names them: the core and the daemon are handed what is listed here.
//!
//! Each one is a crate of its own. Hugging Face is in every build; every
//! other one is a cargo feature of this program.

use anyhow::{Result, ensure};
use dedupd_api::app::{App, UnknownApp};
use dedupd_core::config::Config;
use dedupd_provider::governor::Governor;
use dedupd_provider::{Providers, Source};
use dedupd_provider_huggingface::{HuggingFace, SOURCE, Token};
use std::sync::Arc;

/// The sources besides Hugging Face that are built in.
const MORE: &[&Source] = &[
    #[cfg(feature = "modelscope")]
    &dedupd_provider_modelscope::SOURCE,
];

/// The words for the apps, as a list for the help.
pub fn app_words() -> String {
    let own = App::ALL.into_iter().filter(|app| *app != App::SourceCache);
    let mut words: Vec<&str> = own.map(App::as_str).collect();
    words.extend(MORE.iter().filter(|s| s.cache.is_some()).map(|s| s.id));
    words.join(", ")
}

/// The app a word on the command line stands for: an app's own, or a
/// source's for the cache its tools read.
pub fn app(word: &str) -> Result<App, String> {
    let cache = |id: &str| MORE.iter().any(|s| s.cache.is_some() && s.id == id);
    if cache(&word.trim().to_lowercase()) {
        return Ok(App::SourceCache);
    }
    match word.parse() {
        Ok(app) if app != App::SourceCache => Ok(app),
        Ok(_) | Err(UnknownApp(_)) => Err(format!(
            "unknown app {word}; use one of {} (also: mlx, llama.cpp)",
            app_words()
        )),
    }
}

/// The providers that are built in, Hugging Face first, which `governor`
/// paces together with the downloads. Hugging Face is asked at `endpoint`,
/// else at the address in the settings (`hf_endpoint`), else at its own;
/// every other one at the address in `[endpoints]` or at its own. Fails when
/// the settings name one that is not here.
pub fn built_in(
    config: &Config,
    endpoint: Option<&str>,
    governor: &Arc<Governor>,
) -> Result<Providers> {
    let here = endpoint.or(config.hf_endpoint());
    let hugging_face = HuggingFace::new(here.unwrap_or(SOURCE.endpoint), None)?
        .with_token(Token::from_environment())
        .with_governor(governor.clone());
    let mut all = Providers::default();
    all.push(hugging_face);
    #[cfg(feature = "modelscope")]
    {
        use dedupd_provider_modelscope::{ModelScope, SOURCE};
        let endpoint = config.endpoint(&SOURCE).unwrap_or(SOURCE.endpoint);
        all.push(ModelScope::new(endpoint)?);
    }
    for id in config.endpoints.iter().flatten().map(|(id, _)| id) {
        let known = all.iter().any(|p| p.source().id == id && id != SOURCE.id);
        ensure!(
            known,
            "[endpoints] in the settings names {id}, which is no source to set"
        );
    }
    Ok(all)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_api::hub::SearchSort;
    use std::collections::BTreeMap;

    fn with(config: &Config, endpoint: Option<&str>) -> Result<Providers> {
        built_in(config, endpoint, &Governor::new(8, 0))
    }

    #[test]
    fn the_cache_of_a_source_goes_by_the_word_of_the_source() {
        assert_eq!(app("HF"), Ok(App::Hf));
        for source in MORE.iter().filter(|s| s.cache.is_some()) {
            assert_eq!(app(source.id), Ok(App::SourceCache));
        }
        // The word of the control API, which no help names.
        let refused = app(App::SourceCache.as_str()).unwrap_err();
        assert!(refused.starts_with("unknown app source-cache"), "{refused}");
    }

    #[test]
    fn an_address_is_for_a_source_that_is_built_in() {
        let set = |id: &str| Config {
            endpoints: Some(BTreeMap::from([(id.into(), "http://127.0.0.1:1".into())])),
            ..Config::default()
        };
        // Hugging Face has a setting of its own.
        for id in ["elsewhere", SOURCE.id] {
            let refused = with(&set(id), None).err().unwrap().to_string();
            assert!(refused.contains(id), "{refused}");
        }
        for source in with(&Config::default(), None).unwrap().sources().iter() {
            if source.id == SOURCE.id {
                continue;
            }
            let there = with(&set(source.id), None).unwrap();
            let url = there
                .at(source.id)
                .unwrap()
                .file_url("org/name", "main", "a");
            assert!(url.starts_with("http://127.0.0.1:1/"), "{url}");
        }
    }

    #[test]
    fn hugging_face_is_asked_at_the_address_given_then_the_one_set() {
        let set = Config {
            hf_endpoint: Some("http://127.0.0.1:2".into()),
            ..Config::default()
        };
        let at = |config: &Config, endpoint| {
            let all = with(config, endpoint).unwrap();
            all.hub().unwrap().endpoint().to_string()
        };
        assert_eq!(at(&set, Some("http://127.0.0.1:3")), "http://127.0.0.1:3");
        assert_eq!(at(&set, None), "http://127.0.0.1:2");
        assert_eq!(at(&Config::default(), None), "https://huggingface.co");
    }

    #[test]
    fn a_source_with_a_cache_is_a_word_for_it() {
        assert_eq!(app("lm-studio"), Ok(App::Bionic));
        let refused = app("gimp").unwrap_err();
        assert!(refused.contains("unknown app gimp"), "{refused}");
        let sources = with(&Config::default(), None).unwrap().sources();
        let ids: Vec<&str> = sources.iter().map(|s| s.id).collect();
        assert_eq!(ids[1..], MORE.iter().map(|s| s.id).collect::<Vec<_>>());
        // There is one place for such a cache (`App::SourceCache`).
        assert!(sources.iter().filter(|s| s.cache.is_some()).count() <= 1);
        for source in sources.iter().filter(|s| s.cache.is_some()) {
            assert_eq!(app(source.id), Ok(App::SourceCache));
            assert!(refused.contains(source.id), "{refused}");
        }
    }

    #[test]
    fn no_two_sources_can_be_taken_for_each_other() {
        let sources = with(&Config::default(), None).unwrap().sources();
        let all: Vec<_> = sources.iter().collect();
        for source in &all {
            // The app starts a search in this order, at any source.
            assert!(source.sorts.contains(&SearchSort::Trending));
            assert_eq!(all.iter().filter(|s| s.id == source.id).count(), 1);
            assert_eq!(all.iter().filter(|s| s.host == source.host).count(), 1);
        }
        assert_eq!(cfg!(feature = "modelscope"), all.len() == 2);
        assert_eq!(all[0], &SOURCE, "a plain name and an empty word are its");
    }
}
