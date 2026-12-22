//! ModelScope's cache on this Mac, which its `modelscope` package keeps and
//! `mlx_lm` and vLLM read when they are told to use ModelScope.
//!
//! As modelscope 1.40 (modelscope-hub 0.7) has it: the files as they are, in
//! `models/<org>--<name>/snapshots/<revision>/`, and beside it a link
//! `models/<org>/<name>` for older programs. A folder that a version up to
//! 1.37 filled, with every `.` of the name as `___`, is used in place of the
//! new one while there is anything in it, so dedupd does the same.

use dedupd_provider::{CacheLayout, CachedModel, ToolCache, names};
use std::fs;
use std::io::{ErrorKind, Result};
use std::path::{Path, PathBuf};

pub const CACHE: ToolCache = ToolCache {
    title: "ModelScope cache",
    short_title: "MS cache",
    tools: "modelscope, mlx_lm and vLLM",
    layout: &Layout,
};

/// The branch the tools ask for when none is named.
const DEFAULT_BRANCH: &str = "master";

#[derive(Debug)]
pub struct Layout;

/// The folders in `dir`, by name and without links; none when it is not
/// there.
fn folders(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
    };
    let mut found: Vec<_> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect();
    found.sort();
    Ok(found)
}

fn snapshots(root: &Path, name: &str) -> PathBuf {
    let folder = name.replacen('/', "--", 1);
    root.join("models").join(folder).join("snapshots")
}

/// Where versions up to 1.37 put a model: in the cache's folder when that
/// was named, in `hub` below it otherwise.
fn older(root: &Path, name: &str) -> [PathBuf; 2] {
    let (org, name) = name.split_once('/').unwrap_or(("", name));
    let folder = Path::new(org).join(name.replace('.', "___"));
    [root.to_path_buf(), root.join("hub")].map(|base| base.join("models").join(&folder))
}

fn holds_something(dir: &Path) -> bool {
    !dir.is_symlink() && fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}

impl CacheLayout for Layout {
    fn root(&self, env: &dyn Fn(&str) -> Option<PathBuf>, home: &Path) -> PathBuf {
        env("MODELSCOPE_CACHE")
            .or_else(|| env("MS_CACHE_HOME"))
            .unwrap_or_else(|| home.join(".cache/modelscope"))
    }

    fn folder(&self, root: &Path, name: &str, revision: &str) -> PathBuf {
        if let Some(there) = older(root, name).into_iter().find(|d| holds_something(d)) {
            return there;
        }
        let revision = match revision {
            "main" => DEFAULT_BRANCH,
            other => other,
        };
        snapshots(root, name).join(revision)
    }

    fn models(&self, root: &Path) -> Result<Vec<CachedModel>> {
        let mut found = Vec::new();
        for (folder, dir) in folders(&root.join("models"))? {
            let name = folder.replacen("--", "/", 1);
            if !names::is_repo_name(&name) {
                continue;
            }
            for (revision, folder) in folders(&dir.join("snapshots"))? {
                found.push(CachedModel {
                    name: name.clone(),
                    revision: Some(revision).filter(|r| r != DEFAULT_BRANCH),
                    folder,
                });
            }
        }
        for base in [root.join("models"), root.join("hub/models")] {
            for (org, dir) in folders(&base)? {
                for (folder, dir) in folders(&dir)? {
                    let name = format!("{org}/{}", folder.replace("___", "."));
                    if names::is_repo_name(&name) {
                        found.push(CachedModel {
                            name,
                            revision: None,
                            folder: dir,
                        });
                    }
                }
            }
        }
        Ok(found)
    }

    fn is_own_file(&self, path: &str) -> bool {
        // `.msc`, `.mdl` and `.mv` are the records of the older versions,
        // `._____temp` is the folder they downloaded into.
        matches!(path, ".msc" | ".mdl" | ".mv")
            || path.starts_with("._____temp/")
            || path.ends_with(".incomplete")
            || path.ends_with(".parallel_tmp")
            || path.ends_with(".DS_Store")
    }

    fn clear_links(&self, root: &Path, name: &str) -> Result<()> {
        let of = snapshots(root, name);
        for base in [root.join("models"), root.join("hub/models")] {
            let link = base.join(name);
            let Ok(target) = fs::read_link(&link) else {
                continue;
            };
            // Only the tools' own link into this model's folder, and only
            // when nothing is behind it any more.
            let folder = of.parent().and_then(Path::file_name);
            let into = target.components().any(|c| Some(c.as_os_str()) == folder);
            if into && !link.exists() {
                fs::remove_file(&link)?;
                // Each is kept when another model is in it.
                for folder in link.ancestors().skip(1).take(2) {
                    let _ = fs::remove_dir(folder);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAME: &str = "Org/Repo-2.5";

    fn write(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"x").unwrap();
    }

    #[test]
    fn the_folder_is_where_the_tools_say() {
        let home = Path::new("/home");
        assert_eq!(
            Layout.root(&|_| None, home),
            Path::new("/home/.cache/modelscope")
        );
        let older = |name: &str| (name == "MS_CACHE_HOME").then(|| PathBuf::from("/older"));
        assert_eq!(Layout.root(&older, home), Path::new("/older"));
        assert_eq!(
            Layout.root(&|name| Some(PathBuf::from("/").join(name)), home),
            Path::new("/MODELSCOPE_CACHE")
        );
    }

    #[test]
    fn a_revision_has_a_folder_and_an_older_folder_goes_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let new = root.join("models/Org--Repo-2.5/snapshots");
        assert_eq!(Layout.folder(root, NAME, "main"), new.join("master"));
        assert_eq!(Layout.folder(root, NAME, "v1.0"), new.join("v1.0"));

        let old = root.join("hub/models/Org/Repo-2___5");
        fs::create_dir_all(&old).unwrap();
        // With nothing in it the tools pass it by.
        assert_eq!(Layout.folder(root, NAME, "main"), new.join("master"));
        write(&old.join("config.json"));
        assert_eq!(Layout.folder(root, NAME, "main"), old);
    }

    #[test]
    fn models_are_found_in_every_layout_and_links_are_not_followed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(Layout.models(root).unwrap(), []);
        let new = root.join("models/Org--Repo-2.5/snapshots");
        write(&new.join("master/config.json"));
        write(&new.join("v1/config.json"));
        write(&root.join("hub/models/Org/Old-1___5/config.json"));
        write(&root.join("models/no-name-of-a-model/x"));
        fs::create_dir_all(root.join("models/Org")).unwrap();
        std::os::unix::fs::symlink(
            "../Org--Repo-2.5/snapshots/master",
            root.join("models/Org/Repo-2.5"),
        )
        .unwrap();
        let found: Vec<_> = Layout
            .models(root)
            .unwrap()
            .into_iter()
            .map(|m| (m.name, m.revision, m.folder))
            .collect();
        let old = root.join("hub/models/Org/Old-1___5");
        assert_eq!(
            found,
            [
                (NAME.into(), None, new.join("master")),
                (NAME.into(), Some("v1".into()), new.join("v1")),
                ("Org/Old-1.5".into(), None, old),
            ]
        );
    }

    #[test]
    fn only_a_link_to_what_is_gone_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let model = root.join("models/Org--Repo-2.5");
        write(&model.join("snapshots/master/config.json"));
        let link = root.join("models").join(NAME);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink("../Org--Repo-2.5/snapshots/master", &link).unwrap();
        Layout.clear_links(root, NAME).unwrap();
        assert!(link.exists());

        fs::remove_dir_all(&model).unwrap();
        // One that the owner made to somewhere else stays.
        let own = root.join("models/Org/Own");
        std::os::unix::fs::symlink("/nowhere", &own).unwrap();
        Layout.clear_links(root, "Org/Own").unwrap();
        Layout.clear_links(root, NAME).unwrap();
        assert!(own.is_symlink() && !link.is_symlink());
        fs::remove_file(&own).unwrap();
        std::os::unix::fs::symlink("../Org--Repo-2.5/snapshots/master", &link).unwrap();
        Layout.clear_links(root, NAME).unwrap();
        assert!(!root.join("models").exists() && root.is_dir());
    }

    #[test]
    fn a_part_of_a_download_is_no_file_of_the_model() {
        for own in [
            ".msc",
            "._____temp/model.safetensors",
            "sub/model.safetensors.incomplete",
            "model.safetensors.parallel_tmp",
        ] {
            assert!(Layout.is_own_file(own), "{own}");
        }
        for of_the_model in ["config.json", ".gitattributes", "sub/.mdl.json"] {
            assert!(!Layout.is_own_file(of_the_model), "{of_the_model}");
        }
    }
}
