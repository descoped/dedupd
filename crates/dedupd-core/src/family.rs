//! One model in all the editions dedupd holds of it. The rules (which
//! repositories are one family, and when one edition would do) are in
//! `dedupd_api::family`; this gathers what they are asked about.

use crate::db::Db;
use crate::library;
use crate::place::AppDirs;
use crate::profile::Installed;
use crate::store::Store;
use anyhow::Result;
use dedupd_api::family::{Edition, FamilyDetail, overlap};
use dedupd_api::library::{Format, LibraryModel, ModelDetail};
use std::sync::Mutex;

/// The editions one repository holds: each of its variants that is stored
/// or in an app. An archived repository, and one whose files are only
/// partly here, is one edition as a whole.
fn editions(detail: &ModelDetail) -> Vec<Edition> {
    let model = &detail.model;
    let held: Vec<Edition> = detail
        .variants
        .iter()
        .filter(|v| v.weights_stored || !v.placed_in.is_empty())
        .map(|v| Edition::of(&model.repo, v))
        .collect();
    if !held.is_empty() && model.archived_at.is_none() {
        return held;
    }
    let has = |format: &str| model.meta.formats.iter().any(|f| f == format);
    vec![Edition {
        repo: model.repo.clone(),
        spec: model.repo.clone(),
        quant: None,
        format: if has("gguf") {
            Format::Gguf
        } else if has("mlx") {
            Format::Mlx
        } else {
            Format::Other
        },
        bytes: model.stored_bytes,
        placed_in: model.apps.iter().map(|a| a.app).collect(),
        usable_by: model.fit.runs_in.clone(),
        fit: model.fit.clone(),
        archived: model.archived_at.is_some(),
        weights_stored: false,
    }]
}

/// The family `repo` belongs to, with every edition of it in the library.
/// `None` when the library has no such repository.
pub fn of_repo(
    db: &Mutex<Db>,
    store: &Store,
    dirs: &AppDirs,
    repo: &str,
    installed: &Installed,
) -> Result<Option<FamilyDetail>> {
    let models: Vec<LibraryModel> = library::models(&crate::db::lock(db), installed)?;
    let Some(family) = models
        .iter()
        .find(|m| m.repo == repo)
        .map(|m| m.family.clone())
    else {
        return Ok(None);
    };
    let mut found = Vec::new();
    for model in models.iter().filter(|m| m.family.key == family.key) {
        // One forgotten or deleted since the list was read is left out.
        if let Some(detail) = library::model(db, store, dirs, &model.repo, installed)? {
            found.extend(editions(&detail));
        }
    }
    let mut overlap = overlap(&found);
    if let Some(overlap) = &mut overlap {
        // What the store holds of them: two quantizations can be one file,
        // which the sum of the editions counts twice.
        overlap.bytes = models
            .iter()
            .filter(|m| overlap.others.contains(&m.repo))
            .map(|m| m.stored_bytes)
            .sum();
    }
    Ok(Some(FamilyDetail {
        family,
        overlap,
        editions: found,
    }))
}
