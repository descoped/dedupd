//! What the names of a model's files say, before any of them is fetched.
//!
//! A name proves nothing about the bytes, and a hostile file can wear any
//! name; the point is the other way round: a model repository that holds a
//! program, a script or weights that load by running code is not an
//! ordinary model, and the owner is told before it is downloaded. Only the
//! files a pull would fetch are judged, so a quantization of a GGUF
//! repository is not held up by what lies beside it.
//!
//! The table below is the one place that says which kind of file is how
//! serious: move an extension between the lists to change it.

use super::{Finding, Kind, Level};

/// Programs, libraries and installers.
const EXECUTABLE: &[&str] = &[
    "exe", "dll", "dylib", "so", "bat", "cmd", "com", "scr", "msi", "pkg", "dmg", "ps1", "vbs",
    "jar", "apk", "elf", "appimage", "command", "scpt", "terminal", "workflow",
];
/// Scripts and code a loader may run.
const CODE: &[&str] = &["py", "pyc", "sh", "bash", "zsh", "pl", "rb", "php", "js"];
/// Weights and data that load through pickle.
const PICKLE: &[&str] = &["pkl", "pickle", "pt", "pth", "ckpt", "bin", "joblib"];
const ARCHIVE: &[&str] = &[
    "zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "zst", "whl", "npz", "keras",
];

/// The extension of the last part of a path, lower case.
fn extension(path: &str) -> Option<String> {
    let name = path.rsplit('/').next()?;
    let (_, ext) = name.rsplit_once('.')?;
    Some(ext.to_ascii_lowercase())
}

/// What the names of `paths` say.
pub fn judge<'a>(paths: impl IntoIterator<Item = &'a str>) -> Vec<Finding> {
    let mut found = Vec::new();
    for path in paths {
        let Some(ext) = extension(path) else { continue };
        let ext = ext.as_str();
        let (level, kind) = if EXECUTABLE.contains(&ext) {
            (Level::Forbidden, Kind::ExecutableFile)
        } else if CODE.contains(&ext) {
            (Level::Caution, Kind::CodeFile)
        } else if PICKLE.contains(&ext) {
            (Level::Caution, Kind::PickleWeights)
        } else if ARCHIVE.contains(&ext) {
            (Level::Caution, Kind::ArchiveFile)
        } else {
            continue;
        };
        found.push(Finding {
            name: String::new(),
            level,
            kind,
            file: path.to_string(),
            amount: 0,
        });
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(paths: &[&str]) -> Vec<(Level, Kind)> {
        judge(paths.iter().copied())
            .into_iter()
            .map(|f| (f.level, f.kind))
            .collect()
    }

    #[test]
    fn ordinary_model_files_have_no_findings() {
        let paths = [
            "model-Q4_K_M.gguf",
            "model-00001-of-00002.safetensors",
            "config.json",
            "tokenizer.json",
            "tokenizer.model",
            "chat_template.jinja",
            "README.md",
            "LICENSE",
            "sub/dir/generation_config.json",
        ];
        assert_eq!(kinds(&paths), vec![]);
    }

    #[test]
    fn a_program_is_forbidden_whatever_the_case_or_folder() {
        assert_eq!(
            kinds(&[
                "loader.EXE",
                "bin/helper.dylib",
                "setup.msi",
                "open.command"
            ]),
            vec![(Level::Forbidden, Kind::ExecutableFile); 4]
        );
    }

    #[test]
    fn code_pickle_and_archives_are_cautions() {
        assert_eq!(
            kinds(&[
                "modeling_x.py",
                "run.sh",
                "pytorch_model.bin",
                "m.ckpt",
                "extra.tar.gz",
                "data.zip"
            ]),
            vec![
                (Level::Caution, Kind::CodeFile),
                (Level::Caution, Kind::CodeFile),
                (Level::Caution, Kind::PickleWeights),
                (Level::Caution, Kind::PickleWeights),
                (Level::Caution, Kind::ArchiveFile),
                (Level::Caution, Kind::ArchiveFile),
            ]
        );
    }

    #[test]
    fn a_dot_inside_a_folder_name_is_not_an_extension() {
        assert_eq!(kinds(&["v1.exe/README", "a.b/c"]), vec![]);
    }

    #[test]
    fn the_finding_names_the_file_as_the_repository_does() {
        let found = judge(["src/x.py"]);
        assert_eq!(found[0].file, "src/x.py");
    }
}
