//! What a repository holds at one revision.

use dedupd_api::audit::{Finding, HubScan};

/// One file of a repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RepoFile {
    pub path: String,
    pub size: u64,
    /// Git blob id. For LFS files this is the id of the pointer file, not of
    /// the content. Empty when the site does not say.
    pub git_oid: String,
    /// sha256 of the content. Hugging Face gives it only for files stored in
    /// LFS, ModelScope for every file.
    pub lfs_sha256: Option<String>,
}

impl RepoFile {
    /// The name the Hub and the Hugging Face cache give the file's content:
    /// the sha256 for an LFS file, the git blob id otherwise.
    pub fn etag(&self) -> &str {
        self.lfs_sha256.as_deref().unwrap_or(&self.git_oid)
    }

    /// What a download of the file must hash to.
    pub fn expect(&self) -> Expect {
        match &self.lfs_sha256 {
            Some(sha) => Expect::Sha256(sha.clone()),
            None => Expect::GitOid(self.git_oid.clone()),
        }
    }
}

/// What a downloaded file must hash to before it may enter the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Expect {
    /// The sha256 of the content: the Hub's `lfs.oid`, an Ollama layer digest.
    Sha256(String),
    /// The git blob id, which is how the Hub names files that are not in LFS.
    GitOid(String),
}

/// Everything a site says about one revision. The two raw answers are kept
/// in the database as they are.
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub commit: String,
    /// The model's description, which `description::meta` can read.
    pub info_json: String,
    /// The file listing, as the site gave it. Read back only for Hugging
    /// Face's models, to answer its own clients.
    pub tree_json: String,
    pub entries: Vec<RepoFile>,
}

/// What a site says of a model now, for a look before a download.
pub struct Described {
    /// The model's description, which `description::meta` can read.
    pub info_json: String,
    pub files: Vec<RepoFile>,
    pub commit: Option<String>,
}

/// A site's own verdict about the files of a commit.
pub struct Signals {
    pub scan: HubScan,
    pub findings: Vec<Finding>,
}

impl Signals {
    /// The site was not asked (offline), has no scan, or its answer carried
    /// no scan status.
    pub fn not_asked() -> Self {
        Self {
            scan: HubScan::NotAsked,
            findings: Vec::new(),
        }
    }

    /// The site was asked and its answer could not be had or read.
    pub fn unavailable() -> Self {
        Self {
            scan: HubScan::Unavailable,
            findings: Vec::new(),
        }
    }
}

/// True for a full 40-character git commit id.
pub fn is_commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The branch or tag name in `revision`; `None` when it is a commit id,
/// which is not a ref.
pub fn ref_name(revision: &str) -> Option<&str> {
    (!is_commit(revision)).then_some(revision)
}
