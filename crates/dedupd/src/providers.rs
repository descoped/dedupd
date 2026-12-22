//! Which sites dedupd downloads models from. This is the only place that
//! names them: the core and the daemon are handed what is listed here.
//!
//! Hugging Face is always there. Every other one is a crate of its own and a
//! cargo feature of this program.

use anyhow::{Result, ensure};
use dedupd_core::config::Config;
use dedupd_provider::Provider;

/// The providers that are built in besides Hugging Face, each at the address
/// the settings give for it (`[endpoints]` in `config.toml`) or at its own.
/// Fails when the settings name one that is not here.
pub fn others(config: &Config) -> Result<Vec<Box<dyn Provider>>> {
    let found: Vec<Box<dyn Provider>> = vec![
        #[cfg(feature = "modelscope")]
        Box::new(dedupd_provider_modelscope::ModelScope::new(
            config
                .endpoint(&dedupd_provider_modelscope::SOURCE)
                .unwrap_or(dedupd_provider_modelscope::DEFAULT_ENDPOINT),
        )?),
    ];
    for id in config.endpoints.iter().flatten().map(|(id, _)| id) {
        let known = found.iter().any(|p| p.source().id == id);
        ensure!(
            known,
            "[endpoints] in the settings names {id}, which is no source to set"
        );
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_api::hub::SearchSort;
    use dedupd_core::hub;
    use std::collections::BTreeMap;

    #[test]
    fn an_address_is_for_a_source_that_is_built_in() {
        let set = |id: &str| Config {
            endpoints: Some(BTreeMap::from([(id.into(), "http://127.0.0.1:1".into())])),
            ..Config::default()
        };
        // Hugging Face has a setting of its own.
        for id in ["elsewhere", hub::SOURCE.id] {
            let refused = others(&set(id)).err().unwrap().to_string();
            assert!(refused.contains(id), "{refused}");
        }
        for provider in others(&Config::default()).unwrap() {
            let there = others(&set(provider.source().id)).unwrap();
            let url = there[0].file_url("org/name", "main", "a");
            assert!(url.starts_with("http://127.0.0.1:1/"), "{url}");
        }
    }

    #[test]
    fn no_two_sources_can_be_taken_for_each_other() {
        let mut all = vec![&hub::SOURCE];
        all.extend(
            others(&Config::default())
                .unwrap()
                .iter()
                .map(|p| p.source()),
        );
        for source in &all {
            // The app starts a search in this order, at any source.
            assert!(source.sorts.contains(&SearchSort::Trending));
            assert_eq!(all.iter().filter(|s| s.id == source.id).count(), 1);
            assert_eq!(all.iter().filter(|s| s.host == source.host).count(), 1);
        }
        assert_eq!(cfg!(feature = "modelscope"), all.len() == 2);
    }
}
