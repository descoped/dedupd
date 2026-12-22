//! `dedupd apps`: what each app's profile says, for the apps as they are
//! installed.

use crate::{Opened, human, show};
use anyhow::Result;
use dedupd_api::library::VersionState;
use dedupd_core::profile::{self, Installed, Method};
use serde_json::json;

/// "GGUF and MLX", with the bit widths when the method is limited to some.
fn takes(method: &Method) -> String {
    let formats: Vec<&str> = method.formats.iter().map(|f| f.label()).collect();
    let widths: Vec<String> = method.bits.iter().map(|b| format!("{b}-bit")).collect();
    match widths.is_empty() {
        true => formats.join(", "),
        false => format!("{} ({})", formats.join(", "), widths.join(", ")),
    }
}

fn tried(state: VersionState) -> &'static str {
    match state {
        VersionState::Tested => "dedupd was tested with this version",
        VersionState::Untested => "dedupd was not tested with this version",
        VersionState::Broken => "known not to work with this version",
        VersionState::Unknown => "not found on this Mac",
    }
}

pub fn cmd_apps(o: &Opened, model: Option<String>, as_json: bool) -> Result<()> {
    let Some(model) = model else {
        return overview(o, &o.engine.installed(), as_json);
    };
    eprintln!("dedupd: `apps {model}` is now `show {model} --all`; the old form works until 1.0.");
    let detail = show::detail(o, &model)?;
    if as_json {
        println!("{}", serde_json::to_string_pretty(&detail.variants)?);
    } else {
        show::print_variants(o, &detail, true);
    }
    Ok(())
}

fn overview(o: &Opened, installed: &Installed, as_json: bool) -> Result<()> {
    if as_json {
        let apps: Vec<_> = installed
            .profiles()
            .map(|p| {
                let version = installed.version(p.app);
                json!({
                    "app": p.app.as_str(),
                    "name": installed.name(p),
                    "models": o.engine.dirs.models(p.app),
                    "version": version,
                    "version_state": p.version_state(None, version),
                    "methods": p.methods,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&apps)?);
        return Ok(());
    }
    if let Some(mac) = o.engine.machines().first() {
        println!(
            "This Mac: {}, {} memory, {} of it for the GPU",
            mac.chip,
            human(mac.memory),
            human(mac.gpu_memory)
        );
    }
    for p in installed.profiles() {
        let version = installed.version(p.app);
        let folder = o.engine.dirs.models(p.app);
        println!(
            "{}{} ({})",
            installed.name(p),
            version.map(|v| format!(" {v}")).unwrap_or_default(),
            // A folder of files has no version that would say it is there.
            match folder {
                Some(folder) if version.is_none() && p.app.is_cache() && folder.is_dir() =>
                    "a cache, which states no version",
                _ => tried(p.version_state(None, version)),
            }
        );
        if let Some(folder) = folder {
            println!("  models in {}", folder.display());
        }
        for m in &p.methods {
            println!(
                "  {:<22} {}, {}{}",
                takes(m),
                m.id,
                profile::cost_label(m.cost),
                if m.built { "" } else { "; not built yet" }
            );
        }
    }
    Ok(())
}
