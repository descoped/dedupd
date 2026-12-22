//! The `models` command: the library, one model at a time, with the
//! editions of each.

use crate::{Opened, human};
use anyhow::Result;
use dedupd_api::app::App;
use dedupd_api::library::LibraryModel;
use dedupd_core::library;
use dedupd_core::profile::Installed;
use std::collections::BTreeMap;

/// Where an edition is, in a few words.
fn place(model: &LibraryModel) -> String {
    if model.archived_at.is_some() {
        return "archived".to_string();
    }
    let apps: Vec<&str> = model.apps.iter().map(|a| App::title(a.app)).collect();
    if apps.is_empty() {
        "in the store only".to_string()
    } else {
        apps.join(", ")
    }
}

pub fn cmd_models(o: &Opened, as_json: bool) -> Result<()> {
    let installed = Installed::detect(&o.engine.dirs).on(&o.engine.machines());
    let models = library::models(&o.engine.db(), &installed)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&models)?);
        return Ok(());
    }
    if models.is_empty() {
        println!("No models yet.");
        return Ok(());
    }
    let mut families: BTreeMap<&str, Vec<&LibraryModel>> = BTreeMap::new();
    for model in &models {
        families.entry(&model.family.key).or_default().push(model);
    }
    for editions in families.values() {
        let family = &editions[0].family;
        println!("{}/{}", family.organisation, family.name);
        for model in editions {
            println!(
                "  {}  {}  {}",
                model.repo,
                human(model.stored_bytes),
                place(model)
            );
        }
    }
    Ok(())
}
