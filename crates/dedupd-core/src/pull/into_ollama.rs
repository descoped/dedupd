//! The Ollama side of a pull: the manifest Hugging Face's registry
//! generates, and putting the model into Ollama.

use super::dest;
use super::preflight::{self, Source};
use super::{PullRequest, ollama_mlx, profile};
use crate::audit::{Finding, Level};
use crate::engine::{Engine, blocking};
use crate::fetch::{Expect, Unwatched};
use crate::hub::{HubError, Snapshot, TreeEntry, model_meta};
use crate::kind::Kind;
use crate::names::source_name;
use crate::ollama;
use crate::place::{self, Item, Placed};
use crate::profile::Installed;
use crate::refusals::{Refusal, Refusals};
use crate::select;
use anyhow::{Context, Result, anyhow, bail};
use dedupd_api::app::App;
use dedupd_api::jobs::NotActivated;
use dedupd_api::library::DecisionState;
use std::path::Path;
use std::sync::Arc;

/// Get the manifest Hugging Face's registry generates for `repo:tag` and
/// archive it. Returns it with its body as the registry sent it.
async fn ollama_manifest(
    engine: &Arc<Engine>,
    repo_id: i64,
    repo: &str,
    tag: &str,
    offline: bool,
) -> Result<(ollama::Manifest, String)> {
    let mut upstream_error = None;
    let mut fetched = None;
    if !offline {
        let url = format!("{}/manifests/{tag}", engine.registry_url(repo)?);
        let sent = engine
            .fetcher
            .get(&url)
            .header(reqwest::header::USER_AGENT, ollama::USER_AGENT)
            .header(reqwest::header::ACCEPT, ollama::MANIFEST_TYPE)
            .send()
            .await;
        match sent {
            Ok(resp) if resp.status().is_success() => {
                let media_type = resp
                    .headers()
                    .get(reqwest::header::CONTENT_TYPE)
                    .and_then(|v| v.to_str().ok())
                    .unwrap_or(ollama::MANIFEST_TYPE)
                    .to_string();
                // A connection lost while the answer arrives is the same
                // trouble as one that never opened: the kept manifest is
                // tried, and the failure passes.
                match resp.text().await {
                    Ok(text) => {
                        let manifest = ollama::Manifest::parse(&text)?;
                        engine.db().save_manifest(
                            repo_id,
                            tag,
                            ollama::USER_AGENT,
                            &media_type,
                            &text,
                        )?;
                        fetched = Some((manifest, text));
                    }
                    Err(e) => {
                        upstream_error =
                            Some(anyhow::Error::new(HubError::Transport(e)).context(format!(
                                "the answer from {} was cut off",
                                source_name(repo)
                            )))
                    }
                }
            }
            // Typed, so a caller can tell a passing trouble from an answer.
            Ok(resp) => {
                let status = resp.status().as_u16();
                upstream_error = Some(
                    anyhow::Error::new(HubError::Status { status, url }).context(format!(
                        "{} has no Ollama manifest for {repo}:{tag} (HTTP {status})",
                        source_name(repo)
                    )),
                )
            }
            Err(e) => {
                upstream_error = Some(
                    anyhow::Error::new(HubError::Transport(e))
                        .context(format!("could not reach {}", source_name(repo))),
                )
            }
        }
    }
    let (manifest, body) = match fetched {
        Some(found) => found,
        None => {
            let archived = engine
                .db()
                .manifest(repo_id, tag, Some(ollama::USER_AGENT))?;
            match archived {
                Some((_, body)) => (ollama::Manifest::parse(&body)?, body),
                None => {
                    return Err(upstream_error.unwrap_or_else(|| {
                        anyhow!("no Ollama manifest for {repo}:{tag} is archived")
                    }));
                }
            }
        }
    };
    Ok((manifest, body))
}

/// Where a layer comes from. One that is a file of the repository comes from
/// the repository; the layers Hugging Face generates exist only in its
/// registry.
fn layer_url(engine: &Engine, repo: &str, snap: &Snapshot, sha: &str) -> Result<String> {
    let file = |e: &&TreeEntry| e.lfs_sha256.as_deref() == Some(sha);
    Ok(match snap.entries.iter().find(file) {
        Some(e) => engine.file_url(repo, &snap.commit, &e.path)?,
        None => format!("{}/blobs/sha256:{sha}", engine.registry_url(repo)?),
    })
}

/// Make sure every layer the manifest names is in the store.
async fn ollama_layers(
    engine: &Arc<Engine>,
    repo: &str,
    tag: &str,
    manifest: &ollama::Manifest,
    snap: &Snapshot,
    offline: bool,
) -> Result<()> {
    for layer in manifest.all() {
        let sha = layer.sha256()?;
        let owned = sha.to_string();
        // In the store, or brought back from the archive disk; recorded
        // when the database does not know it yet.
        let local = blocking(engine, move |engine| {
            if !engine.store.ensure_stored(&owned)? {
                return Ok(false);
            }
            if engine.db().blob(&owned)?.is_none()
                && let Some(path) = engine.store.find(&owned)
            {
                let size = std::fs::metadata(path)?.len();
                engine.db().upsert_blob(&owned, size, None)?;
            }
            Ok(true)
        })
        .await?;
        if local {
            continue;
        }
        if offline {
            bail!("layer {} of {repo}:{tag} is not in the store", layer.digest);
        }
        let url = layer_url(engine, repo, snap, sha)?;
        let size = (layer.size > 0).then_some(layer.size);
        let got = engine
            .fetcher
            .fetch(
                &engine.store,
                &url,
                size,
                &Expect::Sha256(sha.to_string()),
                &Unwatched,
            )
            .await
            .with_context(|| format!("fetching layer {}", layer.digest))?;
        engine.db().upsert_blob(&got.sha256, got.size, None)?;
    }
    Ok(())
}

/// Whether the manifest is for this weights file. Without a named
/// quantization the tag is Hugging Face's choice, which need not be the
/// file the patterns selected.
fn is_for(manifest: &ollama::Manifest, weights: &TreeEntry) -> bool {
    let wanted = weights.lfs_sha256.as_deref();
    manifest.all().any(|l| l.sha256().ok() == wanted)
}

/// The one weights file of a plan that Ollama could be given with Hugging
/// Face's manifest, and the manifest's tag.
fn for_ollama<'a>(req: &'a PullRequest, plan: &'a super::Plan) -> Option<(&'a TreeEntry, &'a str)> {
    let weights = select::weights(&plan.entries);
    let [only] = weights.as_slice() else {
        return None;
    };
    if !select::is_gguf(&only.path) || select::is_draft(&only.path) {
        return None;
    }
    let info: serde_json::Value = serde_json::from_str(&plan.snap.info_json).unwrap_or_default();
    let kind = Kind::of(&model_meta(&info));
    if profile::profile(App::Ollama).kind_refusal(kind).is_some() {
        return None;
    }
    let tag = req.selection.quant.as_deref();
    Some((only, tag.unwrap_or(ollama::DEFAULT_TAG)))
}

/// Whether the registry is asked: Ollama is to have the model, or files of
/// it are to be downloaded, and its settings with them. Putting a stored
/// model into another app needs nobody.
async fn wanted(engine: &Arc<Engine>, req: &PullRequest, plan: &super::Plan) -> Result<bool> {
    if req.apps.contains(&App::Ollama) {
        return Ok(true);
    }
    let entries = plan.entries.clone();
    blocking(engine, move |engine| {
        for entry in &entries {
            match engine.db().blob_for_entry(entry)? {
                Some(blob) if engine.store.find(&blob.sha256).is_some() => {}
                _ => return Ok(true),
            }
        }
        Ok(false)
    })
    .await
}

/// The manifest for `weights`: the kept one when it is for that file, else
/// what the registry says now, when it may be asked.
async fn manifest_for(
    engine: &Arc<Engine>,
    req: &PullRequest,
    plan: &super::Plan,
    weights: &TreeEntry,
    tag: &str,
    ask: bool,
) -> Result<Option<ollama::Manifest>> {
    let (repo_id, asked) = (plan.repo_id, tag.to_string());
    let kept = blocking(engine, move |engine| {
        engine
            .db()
            .manifest(repo_id, &asked, Some(ollama::USER_AGENT))
    })
    .await?
    .and_then(|(_, body)| ollama::Manifest::parse(&body).ok())
    // One kept for an earlier revision names that one's weights.
    .filter(|manifest| is_for(manifest, weights));
    if kept.is_some() || req.offline || plan.from_archive || !ask {
        return Ok(kept);
    }
    let (manifest, _) = ollama_manifest(engine, plan.repo_id, &req.repo, tag, false).await?;
    Ok(is_for(&manifest, weights).then_some(manifest))
}

/// What the audit says of the layers Ollama would be given besides the files
/// of the plan, each by its sha256, and whether all of them could be seen. A
/// manifest or a layer that cannot be had now has no finding here: a layer
/// is looked at again before it is placed.
pub(super) async fn look_at_layers(
    engine: &Arc<Engine>,
    req: &PullRequest,
    plan: &super::Plan,
) -> (Vec<(String, Vec<Finding>)>, bool) {
    let Some((weights, tag)) = for_ollama(req, plan) else {
        return (Vec::new(), true);
    };
    let ask = wanted(engine, req, plan).await.unwrap_or(true);
    let Ok(Some(manifest)) = manifest_for(engine, req, plan, weights, tag, ask).await else {
        return (Vec::new(), false);
    };
    let can_ask = !req.offline && !plan.from_archive;
    let (repo, snap, entries) = (&req.repo, &plan.snap, &plan.entries);
    let looked = layer_findings(engine, repo, snap, entries, &manifest, can_ask).await;
    let all_seen = looked.iter().all(|(_, found)| found.is_ok());
    let found = looked
        .into_iter()
        .filter_map(|(sha, found)| Some((sha, found.ok()?)));
    (found.collect(), all_seen)
}

/// Judge the layers of `manifest` that are not files of `entries`.
async fn layer_findings(
    engine: &Arc<Engine>,
    repo: &str,
    snap: &Snapshot,
    entries: &[TreeEntry],
    manifest: &ollama::Manifest,
    can_ask: bool,
) -> Vec<(String, Result<Vec<Finding>>)> {
    let mut all = Vec::new();
    for layer in manifest.to_be_judged() {
        let Ok(sha) = layer.sha256() else { continue };
        if entries.iter().any(|e| e.lfs_sha256.as_deref() == Some(sha)) {
            continue;
        }
        let url = match layer_url(engine, repo, snap, sha) {
            Ok(url) => url,
            Err(e) => {
                all.push((sha.to_string(), Err(e)));
                continue;
            }
        };
        let kept = {
            let sha = sha.to_string();
            blocking(engine, move |engine| Ok(engine.store.find(&sha).is_some())).await
        };
        let found = if !can_ask && !matches!(kept, Ok(true)) {
            Err(anyhow!("the layer sha256:{sha} is not in the store"))
        } else if layer.is_shown_to_the_model() {
            preflight::judge_template_layer(engine, SETTINGS, sha, Source::url(&url)).await
        } else {
            let size = (layer.size > 0).then_some(layer.size);
            let from = Source::url(&url);
            preflight::judge_file(engine, OTHER_LAYER, size, Some(sha), from, true).await
        };
        all.push((sha.to_string(), found));
    }
    all
}

/// Where a finding in the template or the system prompt was made.
const SETTINGS: &str = "the settings given to Ollama with the model";
/// The same for a file only the manifest names, such as a projector.
const OTHER_LAYER: &str = "a file Ollama takes with the model";

/// Why the layers may not be placed, if so: a finding that stops a model,
/// which the owner has not agreed to. They are in the store by now.
async fn stopped_by_layers(
    engine: &Arc<Engine>,
    repo: &str,
    plan: &super::Plan,
    manifest: &ollama::Manifest,
) -> Result<Option<String>> {
    let agreed = plan
        .agreed_layers
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clone();
    let (snap, entries) = (&plan.snap, &plan.entries);
    for (sha, found) in layer_findings(engine, repo, snap, entries, manifest, false).await {
        let found = found?;
        if let Some(finding) = found.iter().find(|f| f.level == Level::Forbidden)
            && !agreed.contains(&sha)
        {
            return Ok(Some(crate::audit::words::sentence(finding)));
        }
    }
    Ok(None)
}

/// Keep what only Hugging Face's registry has and Ollama will need (the
/// settings and the template) when a GGUF is downloaded for other apps, so
/// that activating it in Ollama later needs nobody. `Err` says why it could
/// not be kept, which does not fail the download.
pub(super) async fn keep_for_ollama(
    engine: &Arc<Engine>,
    req: &PullRequest,
    plan: &super::Plan,
) -> Result<()> {
    if req.offline || plan.from_archive || req.apps.contains(&App::Ollama) {
        return Ok(());
    }
    let Some((weights, tag)) = for_ollama(req, plan) else {
        return Ok(());
    };
    // The layers are looked at again when the manifest is a kept one,
    // because a fetch of them may have stopped part of the way.
    if let Some(manifest) = manifest_for(engine, req, plan, weights, tag, true).await? {
        ollama_layers(engine, &req.repo, tag, &manifest, &plan.snap, false).await?;
    }
    Ok(())
}

/// Place the selection into Ollama. The inner `Err` is why it was not
/// placed, which does not fail the pull.
pub(super) async fn place_into_ollama(
    engine: &Arc<Engine>,
    req: &PullRequest,
    plan: &super::Plan,
    items: &Arc<Vec<Item>>,
) -> Result<Result<Placed, NotActivated>> {
    let (repo_id, snap, entries) = (plan.repo_id, &plan.snap, plan.entries.as_slice());
    let skip = |reason: String| NotActivated::lasting(App::Ollama, reason);
    // The app's profile says whether this selection can go in, and why not.
    let weights = select::weights(entries);
    let info: serde_json::Value = serde_json::from_str(&snap.info_json).unwrap_or_default();
    let config = items
        .iter()
        .find(|i| i.rel_path == "config.json")
        .map(|i| i.sha256.clone());
    // The decision reads files (the apps' versions, the refusals kept,
    // the model's config.json), so it is made off the async runtime.
    let (ggufs, meta, asked) = (weights.len(), model_meta(&info), config.clone());
    let name = req.repo.clone();
    let draft = !weights.is_empty() && weights.iter().all(|w| select::is_draft(&w.path));
    let (installed, decision) = blocking(engine, move |engine| {
        let installed = Installed::detect(&engine.dirs);
        let decision = profile::decide_for(
            &engine.store,
            &installed,
            &Refusals::load(engine.store.home()),
            profile::Asked {
                repo: &name,
                ggufs,
                formats: &meta.formats,
                kind: Kind::of(&meta),
                draft,
                config: asked.as_deref(),
            },
        )
        .of(App::Ollama)
        .clone();
        Ok((installed, decision))
    })
    .await?;
    if decision.state != DecisionState::Ready {
        return Ok(Err(skip(decision.reason)));
    }
    if decision.method.as_deref() == Some(ollama_mlx::METHOD) {
        let Some(command) = installed.command(App::Ollama).map(Path::to_path_buf) else {
            return Ok(Err(skip("Ollama's command line tool was not found".into())));
        };
        let (repo, items) = (req.repo.clone(), items.clone());
        let placed = blocking(engine, move |engine| {
            ollama_mlx::place(
                &dest(engine, repo_id, &repo),
                &command,
                ollama::DEFAULT_TAG,
                &items,
            )
        })
        .await?;
        let version = installed.version(App::Ollama);
        if let (Err(ollama_mlx::NotPlaced::Ollama(said)), Some(version), Some(config)) =
            (&placed, version, config)
        {
            // Ollama's answer holds for this model and this version; keep it,
            // so the model is not offered to it again.
            let refusal = Refusal {
                app: App::Ollama,
                version: version.to_string(),
                method: ollama_mlx::METHOD.to_string(),
                config,
                reason: said.clone(),
                lasting: true,
                at: crate::now(),
            };
            let kept = blocking(engine, move |engine| {
                Refusals::record(engine.store.home(), refusal)
            })
            .await;
            if let Err(e) = kept {
                eprintln!("dedupd: could not keep Ollama's answer: {e:#}");
            }
        }
        return Ok(placed.map_err(|why| match (&why, version) {
            (ollama_mlx::NotPlaced::Ollama(said), Some(version)) => {
                skip(crate::refusals::sentence("Ollama", version, said))
            }
            (ollama_mlx::NotPlaced::Trouble(_), _) => NotActivated {
                temporary: true,
                ..skip(why.to_string())
            },
            _ => skip(why.to_string()),
        }));
    }
    let tag = req
        .selection
        .quant
        .as_deref()
        .unwrap_or(ollama::DEFAULT_TAG);
    let found = ollama_manifest(engine, repo_id, &req.repo, tag, req.offline).await;
    // The sentence on top says it; the causes under it repeat it.
    let not_now = |e: anyhow::Error| NotActivated {
        temporary: crate::hub::is_temporary(&e),
        ..skip(e.to_string())
    };
    let (manifest, body) = match found {
        Ok(m) => m,
        Err(e) => return Ok(Err(not_now(e))),
    };
    // The profile gives Ollama a GGUF only when there is a weights file;
    // that rule is in another file, so it is not leaned on here.
    let Some(first) = weights.first() else {
        return Ok(Err(skip("the selection has no weights file".into())));
    };
    if !is_for(&manifest, first) {
        return Ok(Err(skip(format!(
            "its tag {tag} is a different file than {}; name the quantization, as in {}:Q8_0",
            first.path, req.repo
        ))));
    }
    if let Err(e) = ollama_layers(engine, &req.repo, tag, &manifest, snap, req.offline).await {
        return Ok(Err(not_now(e)));
    }
    // The last look before Ollama has them: the manifest may be another one
    // than the check before the download saw.
    if let Some(why) = stopped_by_layers(engine, &req.repo, plan, &manifest).await? {
        return Ok(Err(skip(why)));
    }
    let (repo, tag) = (req.repo.clone(), tag.to_string());
    let placed = blocking(engine, move |engine| {
        place::place_ollama(&dest(engine, repo_id, &repo), &tag, &manifest, &body)
    })
    .await?;
    Ok(Ok(placed))
}
