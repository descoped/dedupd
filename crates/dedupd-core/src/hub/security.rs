//! What Hugging Face itself says about the safety of a revision's files:
//! `securityRepoStatus` of the revision's info (`?securityStatus=true`), the
//! result of the Hub's own scanners for malware and unsafe pickle imports.
//!
//! The answer is somebody else's data and is read defensively: the shape of
//! `filesWithIssues` is not documented, so an entry may be a file name or an
//! object, and what it says of its level is read from a few usual words. A
//! signal can only make a model look worse (a finding for a file of the
//! download); the absence of a signal says nothing, and an unscanned
//! revision is told as unscanned, never as clean.

use super::{HubClient, HubError};
use dedupd_api::audit::{Finding, HubScan, Kind, Level};
use serde_json::Value;

/// Entries read at most from one answer.
const MOST_ENTRIES: usize = 500;

/// The Hub's own verdict about the files of `commit`.
pub struct Signals {
    pub scan: HubScan,
    pub findings: Vec<Finding>,
}

impl Signals {
    /// The Hub was not asked (offline), or its answer carried no scan status.
    pub fn not_asked() -> Self {
        Self {
            scan: HubScan::NotAsked,
            findings: Vec::new(),
        }
    }

    /// The Hub was asked and its answer could not be had or read.
    pub fn unavailable() -> Self {
        Self {
            scan: HubScan::Unavailable,
            findings: Vec::new(),
        }
    }
}

impl HubClient {
    /// Ask for the Hub's scan result of `commit`, for the files in `files`
    /// (a flagged file that the download does not fetch is of no concern).
    pub async fn security_signals(
        &self,
        repo: &str,
        commit: &str,
        files: &[&str],
    ) -> Result<Signals, HubError> {
        if !crate::names::is_repo_name(repo) || !super::is_commit(commit) {
            return Err(HubError::Malformed(format!("{repo}@{commit}")));
        }
        let url = format!(
            "{}/api/models/{repo}/revision/{commit}?securityStatus=true",
            self.endpoint()
        );
        let info: Value = self
            .get(&url, repo, None)
            .await?
            .json()
            .await
            .map_err(|e| HubError::Malformed(format!("security status of {repo}: {e}")))?;
        Ok(read(&info, files))
    }
}

/// Read `securityRepoStatus` of a revision's info.
pub fn read(info: &Value, files: &[&str]) -> Signals {
    let Some(status) = info.get("securityRepoStatus").filter(|v| v.is_object()) else {
        return Signals::not_asked();
    };
    let done = status.get("scansDone").and_then(Value::as_bool);
    let entries = status
        .get("filesWithIssues")
        .and_then(Value::as_array)
        .map_or(&[][..], Vec::as_slice);
    let mut findings = Vec::new();
    // Entries whose file could not be told, and entries not read at all: what
    // they say is unknown, so a scan without findings cannot be called clean.
    let mut unread = entries.len() > MOST_ENTRIES;
    for entry in entries.iter().take(MOST_ENTRIES) {
        let (file, words) = describe(entry);
        if file.is_empty() {
            unread = true;
            continue;
        }
        // Only the files this download is about.
        if !files.contains(&file.as_str()) {
            continue;
        }
        findings.push(judge(file, &words));
    }
    findings.sort_by(|a, b| a.file.cmp(&b.file));
    findings.dedup_by(|a, b| a.file == b.file && a.kind == b.kind && a.name == b.name);
    let scan = if !findings.is_empty() {
        HubScan::Flagged
    } else if unread {
        HubScan::Unavailable
    } else if done == Some(true) {
        HubScan::Clean
    } else {
        HubScan::NotScanned
    };
    Signals { scan, findings }
}

/// The file an entry names, and the lowercase words it gives for what is
/// wrong with it: its text values and the names of the flags that are set
/// (`virusFound: true` gives `virusfound`; `safe: false` gives `unsafe`).
fn describe(entry: &Value) -> (String, String) {
    match entry {
        Value::String(path) => (path.clone(), String::new()),
        Value::Object(fields) => {
            let file = [
                "path",
                "rfilename",
                "filename",
                "file_path",
                "filePath",
                "name",
                "file",
            ]
            .iter()
            .find_map(|k| fields.get(*k).and_then(Value::as_str))
            .unwrap_or_default()
            .to_owned();
            let mut words = String::new();
            for (key, value) in fields {
                if ![
                    "path",
                    "rfilename",
                    "filename",
                    "file_path",
                    "filePath",
                    "name",
                    "file",
                ]
                .contains(&key.as_str())
                {
                    flatten(key, value, 0, &mut words);
                }
            }
            words.make_ascii_lowercase();
            (file, words)
        }
        _ => (String::new(), String::new()),
    }
}

fn flatten(key: &str, value: &Value, depth: usize, out: &mut String) {
    if depth > 4 || out.len() > 4096 {
        return;
    }
    out.push(' ');
    match value {
        Value::String(s) => {
            out.push_str(key);
            out.push(' ');
            out.push_str(s);
        }
        Value::Bool(true) => out.push_str(key),
        Value::Bool(false) if key.eq_ignore_ascii_case("safe") => out.push_str("unsafe"),
        // An empty list or object is a field with nothing in it: its name
        // says nothing (`virusNames: []` is no virus).
        Value::Array(items) if !items.is_empty() => {
            out.push_str(key);
            for item in items.iter().take(50) {
                flatten(key, item, depth + 1, out);
            }
        }
        Value::Object(fields) if !fields.is_empty() => {
            out.push_str(key);
            for (k, v) in fields {
                flatten(k, v, depth + 1, out);
            }
        }
        _ => {}
    }
}

/// A finding for a file the Hub lists, by the words it gives: a virus or an
/// unsafe verdict is forbidden, anything else listed is a caution.
fn judge(file: String, words: &str) -> Finding {
    let malware = ["virus", "malware", "malicious", "trojan"]
        .iter()
        .any(|w| words.contains(w));
    let unsafe_ = ["unsafe", "dangerous"].iter().any(|w| words.contains(w));
    let (level, kind) = if malware {
        (Level::Forbidden, Kind::HubMalware)
    } else if unsafe_ {
        (Level::Forbidden, Kind::HubUnsafe)
    } else {
        (Level::Caution, Kind::HubFlagged)
    };
    Finding {
        level,
        kind,
        file: if crate::names::is_file_path(&file) {
            file
        } else {
            String::new()
        },
        amount: 0,
        name: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FILES: &[&str] = &["model.gguf", "tokenizer.py"];

    #[test]
    fn no_field_says_nothing() {
        let s = read(&json!({"id": "a/b"}), FILES);
        assert_eq!((s.scan, s.findings.len()), (HubScan::NotAsked, 0));
    }

    #[test]
    fn an_unfinished_scan_is_not_clean_and_a_finished_one_without_issues_is() {
        let undone = read(
            &json!({"securityRepoStatus": {"scansDone": false, "filesWithIssues": []}}),
            FILES,
        );
        assert_eq!(undone.scan, HubScan::NotScanned);
        let done = read(
            &json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": []}}),
            FILES,
        );
        assert_eq!(done.scan, HubScan::Clean);
    }

    #[test]
    fn a_flagged_file_of_the_download_is_a_finding_and_one_outside_it_is_not() {
        let info = json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": [
            {"path": "model.gguf", "level": "unsafe", "avScan": ["Win.Test.Name"]},
            "tokenizer.py",
            {"path": "other-quant.gguf", "level": "unsafe"},
        ]}});
        let s = read(&info, FILES);
        assert_eq!(s.scan, HubScan::Flagged);
        assert_eq!(s.findings.len(), 2);
        let gguf = s.findings.iter().find(|f| f.file == "model.gguf").unwrap();
        assert_eq!((gguf.level, gguf.kind), (Level::Forbidden, Kind::HubUnsafe));
        let py = s
            .findings
            .iter()
            .find(|f| f.file == "tokenizer.py")
            .unwrap();
        assert_eq!((py.level, py.kind), (Level::Caution, Kind::HubFlagged));
    }

    #[test]
    fn a_virus_word_makes_it_malware() {
        let info = json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": [
            {"path": "model.gguf", "avScan": {"virusFound": true}}
        ]}});
        let s = read(&info, FILES);
        assert_eq!(
            (s.findings[0].level, s.findings[0].kind),
            (Level::Forbidden, Kind::HubMalware)
        );
        // A flag that is not set says nothing.
        let none = json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": [
            {"path": "model.gguf", "avScan": {"virusFound": false}}
        ]}});
        assert_eq!(read(&none, FILES).findings[0].kind, Kind::HubFlagged);
        let info = json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": [
            {"path": "model.gguf", "message": "virus found: Win.Test"}
        ]}});
        assert_eq!(read(&info, FILES).findings[0].kind, Kind::HubMalware);
    }

    #[test]
    fn what_cannot_be_read_is_ignored_not_trusted() {
        let info = json!({"securityRepoStatus": {"scansDone": true, "filesWithIssues": [1, null, [], {"x": 1}]}});
        let s = read(&info, FILES);
        // Not clean: what the entries say is not known.
        assert_eq!((s.scan, s.findings.len()), (HubScan::Unavailable, 0));
        assert_eq!(
            read(&json!({"securityRepoStatus": 7}), FILES).scan,
            HubScan::NotAsked
        );
    }
}
