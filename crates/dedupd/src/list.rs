//! `dedupd list`: the models in the library, a row for each.

use crate::{Opened, human};
use anyhow::Result;
use dedupd_api::app::App;
use dedupd_api::library::{LibraryModel, VariantKind};
use dedupd_core::db::PROVIDER_OLLAMA;
use dedupd_core::library;
use dedupd_provider::Sources;

/// What the owner asked to see.
pub struct Asked {
    pub apps: Vec<App>,
    pub archived: bool,
    pub json: bool,
}

impl Asked {
    fn wants(&self, model: &LibraryModel) -> bool {
        (self.apps.is_empty() || model.apps.iter().any(|a| self.apps.contains(&a.app)))
            && (!self.archived || model.archived_at.is_some())
    }
}

/// One row of the table.
struct Row([String; 6]);

const HEADER: [&str; 6] = ["NAME", "SOURCE", "FORMAT", "SIZE", "APPS", "STATE"];

/// The format, and for a GGUF repository the quantizations that are stored.
fn format_of(
    o: &Opened,
    model: &LibraryModel,
    installed: &dedupd_core::profile::Installed,
) -> Result<String> {
    let e = &o.engine;
    let Some(detail) = library::model(&e.db, &e.store, &e.dirs, &model.repo, installed)? else {
        return Ok(String::new());
    };
    let stored: Vec<&str> = detail
        .variants
        .iter()
        .filter(|v| v.weights_stored && v.kind == VariantKind::Gguf)
        .map(|v| v.name.as_str())
        .collect();
    let format = detail.variants.first().map_or("-", |v| v.format.label());
    Ok(match stored.len() {
        0 => format.to_string(),
        1..=2 => format!("{format} {}", stored.join(", ")),
        n => format!("{format} {}, {} more", stored[0], n - 1),
    })
}

/// The site the model is from.
pub fn source(sources: &Sources, model: &LibraryModel) -> String {
    match model.provider.as_str() {
        PROVIDER_OLLAMA => "Ollama library".to_string(),
        _ => sources.title(&model.repo).to_string(),
    }
}

/// Whether the files are what the model's source lists, in a few words.
fn state(model: &LibraryModel) -> String {
    let mut words = Vec::new();
    if model.archived_at.is_some() {
        words.push("archived".to_string());
    } else if model.apps.is_empty() {
        words.push("stored".to_string());
    } else {
        words.push("active".to_string());
    }
    if model.mismatch > 0 {
        words.push(format!("{} files differ from the source", model.mismatch));
    }
    words.join(", ")
}

pub fn cmd_list(o: &Opened, asked: &Asked) -> Result<()> {
    let installed = o.engine.installed();
    let mut models = library::models(&o.engine.db(), &installed)?;
    let all = models.len();
    models.retain(|m| asked.wants(m));
    if asked.json {
        println!("{}", serde_json::to_string_pretty(&models)?);
        return Ok(());
    }
    if models.is_empty() {
        println!("{}", nothing(all));
        return Ok(());
    }
    // By the model's own name, so its editions stand together whoever
    // published them.
    models.sort_by_cached_key(|m| (m.family.name.to_lowercase(), m.repo.to_lowercase()));
    let sources = o.engine.sources();
    let mut rows = Vec::with_capacity(models.len());
    for model in &models {
        let apps: Vec<&str> = model.apps.iter().map(|a| a.app.as_str()).collect();
        rows.push(Row([
            model.repo.clone(),
            source(&sources, model),
            format_of(o, model, &installed)?,
            human(model.stored_bytes),
            match apps.is_empty() {
                true => "-".to_string(),
                false => apps.join(", "),
            },
            state(model),
        ]));
    }
    print!("{}", table(&rows));
    Ok(())
}

fn nothing(all: usize) -> &'static str {
    if all == 0 {
        "No models yet. `dedupd pull org/repo --for ollama` downloads one; `dedupd adopt` adds those your apps already hold."
    } else {
        "No model matches."
    }
}

/// The rows under their headings, each column as wide as its widest cell.
fn table(rows: &[Row]) -> String {
    let mut widths = HEADER.map(str::len);
    for Row(cells) in rows {
        for (width, cell) in widths.iter_mut().zip(cells) {
            *width = (*width).max(cell.chars().count());
        }
    }
    let line = |cells: [&str; 6]| {
        let mut out = String::new();
        for (i, (cell, width)) in cells.iter().zip(widths).enumerate() {
            let gap = " ".repeat(width - cell.chars().count());
            // Sizes are read from the right.
            match i {
                3 => out.push_str(&format!("{gap}{cell}  ")),
                _ => out.push_str(&format!("{cell}{gap}  ")),
            }
        }
        format!("{}\n", out.trim_end())
    };
    let mut out = line(HEADER);
    for Row(cells) in rows {
        out.push_str(&line([0, 1, 2, 3, 4, 5].map(|i| cells[i].as_str())));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn columns_stand_under_their_headings() {
        let row = |cells: [&str; 6]| Row(cells.map(str::to_string));
        let text = table(&[
            row([
                "org/long-name-GGUF",
                "Hugging Face",
                "GGUF Q4_K_M",
                "5.62 GB",
                "ollama",
                "active",
            ]),
            row(["o/b", "ModelScope", "MLX", "165.84 GB", "-", "stored"]),
        ]);
        assert_eq!(
            text,
            "NAME                SOURCE        FORMAT            SIZE  APPS    STATE\n\
             org/long-name-GGUF  Hugging Face  GGUF Q4_K_M    5.62 GB  ollama  active\n\
             o/b                 ModelScope    MLX          165.84 GB  -       stored\n"
        );
    }
}
