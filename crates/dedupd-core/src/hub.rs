//! Read-only client for the Hugging Face Hub API: just enough to learn what a
//! repository revision contains.

mod provider;
pub mod security;

pub use provider::{SOURCE, made_from};

use dedupd_provider::governor::{self, Class, Governor};
use dedupd_provider::{ProviderError, RepoFile, Snapshot, is_commit};
use serde::Deserialize;
use std::sync::Arc;

pub const DEFAULT_ENDPOINT: &str = "https://huggingface.co";

#[derive(Deserialize)]
struct RawEntry {
    #[serde(rename = "type")]
    kind: String,
    path: String,
    oid: String,
    #[serde(default)]
    size: u64,
    lfs: Option<RawLfs>,
}

#[derive(Deserialize)]
struct RawLfs {
    oid: String,
}

pub use crate::token::Token;

pub struct HubClient {
    http: reqwest::Client,
    endpoint: String,
    token: Arc<Token>,
    governor: Arc<Governor>,
}

impl HubClient {
    pub fn new(endpoint: impl Into<String>, token: Option<String>) -> Result<Self, ProviderError> {
        let http = reqwest::Client::builder()
            .user_agent(dedupd_provider::USER_AGENT)
            .connect_timeout(std::time::Duration::from_secs(10))
            .timeout(std::time::Duration::from_secs(60))
            .build()?;
        Ok(Self {
            http,
            endpoint: endpoint.into().trim_end_matches('/').to_string(),
            token: Token::fixed(token),
            governor: Governor::new(governor::DEFAULT_CONNECTIONS, 0),
        })
    }

    /// Send `token`, shared with the fetcher, in place of a fixed one.
    pub fn with_token(mut self, token: Arc<Token>) -> Self {
        self.token = token;
        self
    }

    /// The token this client sends.
    pub fn token(&self) -> &Arc<Token> {
        &self.token
    }

    /// Share `governor` with everything else that asks the provider.
    pub fn with_governor(mut self, governor: Arc<Governor>) -> Self {
        self.governor = governor;
        self
    }

    pub fn endpoint(&self) -> &str {
        &self.endpoint
    }

    /// Whether a token is sent with requests to the Hub.
    pub fn has_token(&self) -> bool {
        self.token.get().is_some()
    }

    /// Where `token_from_environment` would read the token from: the name
    /// of the variable or the path of the file. `None` when there is none.
    pub fn token_source() -> Option<String> {
        crate::token::source()
    }

    /// A GET under the endpoint, for the parts of the Hub API this client
    /// has no method of its own for. `what` names the thing asked about in
    /// the error.
    ///
    /// The path goes into the address as it is: the caller has checked
    /// every part of it that came from outside (`names`).
    pub async fn api(
        &self,
        path_and_query: &str,
        what: &str,
    ) -> Result<reqwest::Response, ProviderError> {
        let url = format!("{}{path_and_query}", self.endpoint);
        self.get(&url, what, None).await
    }

    /// The token other Hugging Face tools use: `HF_TOKEN`, else the token file.
    pub fn token_from_environment() -> Option<String> {
        crate::token::from_environment()
    }

    async fn get(
        &self,
        url: &str,
        repo: &str,
        auth: Option<&str>,
    ) -> Result<reqwest::Response, ProviderError> {
        // The token goes to the configured endpoint only, never anywhere a
        // response might point.
        if !crate::token::goes_to(&self.endpoint, url) {
            return Err(ProviderError::Malformed(format!(
                "refusing to follow a link away from {}: {url}",
                self.endpoint
            )));
        }
        let mut req = self.http.get(url);
        if let Some(value) = auth {
            req = req.header(reqwest::header::AUTHORIZATION, value);
        } else if let Some(t) = self.token.get() {
            req = req.bearer_auth(t);
        }
        let _permit = self.governor.permit(Class::Api).await;
        let resp = req.send().await?;
        self.governor.observe(resp.headers());
        let status = resp.status().as_u16();
        match status {
            200 => Ok(resp),
            429 | 503 => {
                let pause = governor::retry_after(resp.headers())
                    .unwrap_or(std::time::Duration::from_secs(30));
                let held = self.governor.congested(Some(pause));
                Err(ProviderError::Busy {
                    seconds: held.as_secs().max(1),
                })
            }
            401 | 403 | 404 | 410 => Err(ProviderError::NotAvailable {
                repo: repo.to_string(),
                site: SOURCE.title,
                status,
            }),
            _ => Err(ProviderError::Status {
                status,
                url: url.to_string(),
            }),
        }
    }

    /// Resolve `revision` (a branch, tag or commit) and list its files.
    pub async fn snapshot(&self, repo: &str, revision: &str) -> Result<Snapshot, ProviderError> {
        self.snapshot_as(repo, revision, None).await
    }

    /// Like `snapshot`, but asking with the caller's own `Authorization`
    /// value when it has one, so the Hub decides what that caller may see.
    pub async fn snapshot_as(
        &self,
        repo: &str,
        revision: &str,
        auth: Option<&str>,
    ) -> Result<Snapshot, ProviderError> {
        // Checked here, whoever calls: both go into the address, and the
        // daemon's own token may go with it.
        if !crate::names::is_model_name(repo) || !crate::names::is_revision(revision) {
            return Err(ProviderError::Malformed(format!(
                "{repo}@{revision} is not a model and a revision"
            )));
        }
        // One segment of the address, as the provider's own client writes
        // it: `refs/pr/3` goes as `refs%2Fpr%2F3`.
        let info_url = format!(
            "{}/api/models/{repo}/revision/{}",
            self.endpoint,
            dedupd_api::url::encode_component(revision)
        );
        let info_json = self.get(&info_url, repo, auth).await?.text().await?;
        let info: serde_json::Value = serde_json::from_str(&info_json)
            .map_err(|e| ProviderError::Malformed(format!("model info: {e}")))?;
        let commit = info
            .get("sha")
            .and_then(|v| v.as_str())
            .filter(|s| is_commit(s))
            .ok_or_else(|| ProviderError::Malformed("model info has no commit sha".into()))?
            .to_string();

        let mut pages: Vec<serde_json::Value> = Vec::new();
        let mut next = Some(format!(
            "{}/api/models/{repo}/tree/{commit}?recursive=true&expand=false",
            self.endpoint
        ));
        let mut asked = Pages::default();
        while let Some(url) = next {
            asked.turn(&url)?;
            let resp = self.get(&url, repo, auth).await?;
            next = resp
                .headers()
                .get(reqwest::header::LINK)
                .and_then(|v| v.to_str().ok())
                .and_then(next_link);
            let page: Vec<serde_json::Value> = resp
                .json()
                .await
                .map_err(|e| ProviderError::Malformed(format!("tree listing: {e}")))?;
            pages.extend(page);
        }

        let mut entries = Vec::new();
        for value in &pages {
            let raw = RawEntry::deserialize(value)
                .map_err(|e| ProviderError::Malformed(format!("tree entry: {e}")))?;
            if raw.kind == "file" {
                // These become file names on this Mac (in an app's folder,
                // in the store), so a listing that holds anything but a
                // plain path and plain hashes is refused whole.
                let hash_ok = match &raw.lfs {
                    Some(lfs) => crate::names::is_sha256(&lfs.oid),
                    None => crate::names::is_git_oid(&raw.oid),
                };
                if !crate::names::is_file_path(&raw.path) || !hash_ok {
                    let hash = raw
                        .lfs
                        .as_ref()
                        .map_or(raw.oid.as_str(), |l| l.oid.as_str());
                    // Hugging Face shows a file it has blocked with its hash
                    // replaced by asterisks: nothing to verify it against.
                    let withheld = !hash.is_empty() && hash.bytes().all(|b| b == b'*');
                    return Err(ProviderError::Malformed(if withheld {
                        format!(
                            "Hugging Face withholds the hash of {:?} in {repo} (it shows a file it has blocked that way), so there is nothing to verify it against and dedupd does not download this model",
                            raw.path
                        )
                    } else {
                        format!(
                            "the file listing of {repo} holds a path or hash that is not one: {:?}",
                            raw.path
                        )
                    }));
                }
                entries.push(RepoFile {
                    path: raw.path,
                    size: raw.size,
                    git_oid: raw.oid,
                    lfs_sha256: raw.lfs.map(|l| l.oid),
                });
            }
        }

        Ok(Snapshot {
            commit,
            info_json,
            tree_json: serde_json::Value::Array(pages).to_string(),
            entries,
        })
    }
}

impl HubClient {
    /// The Hugging Face account the token belongs to. `None` when there is
    /// no token, or when it belongs to an organisation, which likes nothing.
    /// Hugging Face limits how often this may be asked; the caller keeps
    /// the answer.
    pub async fn whoami(&self) -> Result<Option<String>, ProviderError> {
        if !self.has_token() {
            return Ok(None);
        }
        let url = format!("{}/api/whoami-v2", self.endpoint);
        let me: serde_json::Value = self
            .get(&url, "your account", None)
            .await?
            .json()
            .await
            .map_err(|e| ProviderError::Malformed(format!("account: {e}")))?;
        if me.get("type").and_then(|v| v.as_str()) != Some("user") {
            return Ok(None);
        }
        let name = me.get("name").and_then(|v| v.as_str()).unwrap_or_default();
        if !crate::names::is_name_part(name) {
            return Err(ProviderError::Malformed(format!("account name {name:?}")));
        }
        Ok(Some(name.to_string()))
    }

    /// The models `user` has liked, as `org/repo`. Likes are public on
    /// Hugging Face; datasets, Spaces and names that are not a model's
    /// are left out.
    pub async fn liked_models(&self, user: &str) -> Result<Vec<String>, ProviderError> {
        if !crate::names::is_name_part(user) {
            return Err(ProviderError::Malformed(format!("account name {user:?}")));
        }
        let mut models = Vec::new();
        let mut next = Some(format!("{}/api/users/{user}/likes", self.endpoint));
        let mut asked = Pages::default();
        while let Some(url) = next {
            asked.turn(&url)?;
            let resp = self.get(&url, "your likes", None).await?;
            next = resp
                .headers()
                .get(reqwest::header::LINK)
                .and_then(|v| v.to_str().ok())
                .and_then(next_link);
            let page: Vec<serde_json::Value> = resp
                .json()
                .await
                .map_err(|e| ProviderError::Malformed(format!("likes: {e}")))?;
            for like in &page {
                let repo = &like["repo"];
                if repo["type"].as_str() == Some("model")
                    && let Some(name) = repo["name"].as_str()
                    && crate::names::is_repo_name(name)
                {
                    models.push(name.to_string());
                }
            }
        }
        Ok(models)
    }
}

/// The most pages of one listing that are followed. Hugging Face gives a
/// thousand entries a page, so this is far past any real repository.
const MAX_PAGES: usize = 1000;

/// The pages of one listing asked so far: a provider that keeps naming a
/// next page (a fault, or a link back to a page already read) is stopped
/// here, not followed for ever.
#[derive(Default)]
struct Pages {
    asked: std::collections::HashSet<String>,
}

impl Pages {
    /// Note that `url` is asked next; an error when it was asked before or
    /// the listing has gone on for too long.
    fn turn(&mut self, url: &str) -> Result<(), ProviderError> {
        if self.asked.len() >= MAX_PAGES {
            return Err(ProviderError::Malformed(format!(
                "a listing of more than {MAX_PAGES} pages"
            )));
        }
        if !self.asked.insert(url.to_string()) {
            return Err(ProviderError::Malformed(format!(
                "a listing whose next page is one already read: {url}"
            )));
        }
        Ok(())
    }
}

/// Pull the `rel="next"` target out of a `Link` header.
pub fn next_link(header: &str) -> Option<String> {
    header.split(',').find_map(|part| {
        let (target, params) = part.split_once(';')?;
        let is_next = params
            .split(';')
            .any(|p| p.trim().replace('"', "") == "rel=next");
        let url = target.trim().strip_prefix('<')?.strip_suffix('>')?;
        is_next.then(|| url.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use wiremock::matchers::{header, method, path, query_param, query_param_is_missing};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

    #[test]
    fn parses_link_header() {
        assert_eq!(
            next_link(r#"<https://h/api/x?cursor=abc>; rel="next""#).as_deref(),
            Some("https://h/api/x?cursor=abc")
        );
        assert_eq!(
            next_link(r#"<https://h/a>; rel="prev", <https://h/b>; rel="next""#).as_deref(),
            Some("https://h/b")
        );
        assert_eq!(next_link(r#"<https://h/a>; rel="xet-auth""#), None);
    }

    #[tokio::test]
    async fn snapshot_follows_pagination_and_sends_the_token() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/models/org/repo/revision/main"))
            .and(header("authorization", "Bearer secret"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
            .mount(&server)
            .await;
        let tree = format!("/api/models/org/repo/tree/{COMMIT}");
        Mock::given(method("GET"))
            .and(path(tree.clone()))
            .and(query_param_is_missing("cursor"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "link",
                        format!(
                            r#"<{}{tree}?recursive=true&cursor=p2>; rel="next""#,
                            server.uri()
                        )
                        .as_str(),
                    )
                    .set_body_json(json!([
                        {"type": "directory", "oid": "d", "size": 0, "path": "sub"},
                        {"type": "file", "oid": "1111111111111111111111111111111111111111", "size": 5, "path": "config.json"}
                    ])),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(tree))
            .and(query_param("cursor", "p2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"type": "file", "oid": "g2", "size": 9, "path": "sub/model.gguf",
                 "lfs": {"oid": "5555555555555555555555555555555555555555555555555555555555555555", "size": 9, "pointerSize": 134}, "xetHash": "x"}
            ])))
            .mount(&server)
            .await;

        let hub = HubClient::new(server.uri(), Some("secret".into())).unwrap();
        let snap = hub.snapshot("org/repo", "main").await.unwrap();
        assert_eq!(snap.commit, COMMIT);
        assert_eq!(
            snap.entries,
            vec![
                RepoFile {
                    path: "config.json".into(),
                    size: 5,
                    git_oid: "1111111111111111111111111111111111111111".into(),
                    lfs_sha256: None
                },
                RepoFile {
                    path: "sub/model.gguf".into(),
                    size: 9,
                    git_oid: "g2".into(),
                    lfs_sha256: Some(
                        "5555555555555555555555555555555555555555555555555555555555555555".into()
                    )
                },
            ]
        );
        // The archived tree keeps every field the Hub sent, across both pages.
        let archived: serde_json::Value = serde_json::from_str(&snap.tree_json).unwrap();
        assert_eq!(archived.as_array().unwrap().len(), 3);
        assert_eq!(archived[2]["xetHash"], "x");
    }

    #[tokio::test]
    async fn a_listing_with_a_path_or_hash_that_is_not_one_is_refused() {
        let good_oid = "1".repeat(40);
        let good_sha = "5".repeat(64);
        let cases = [
            json!({"type": "file", "oid": good_oid, "size": 1, "path": "../../outside"}),
            json!({"type": "file", "oid": good_oid, "size": 1, "path": "/etc/hosts"}),
            json!({"type": "file", "oid": good_oid, "size": 1, "path": "a/../../b"}),
            json!({"type": "file", "oid": "../../x", "size": 1, "path": "config.json"}),
            json!({"type": "file", "oid": good_oid, "size": 1, "path": "m.gguf",
                   "lfs": {"oid": "../../../x", "size": 1, "pointerSize": 134}}),
            json!({"type": "file", "oid": good_oid, "size": 1, "path": "m.gguf",
                   "lfs": {"oid": "/Users/example/.ssh/id_ed25519", "size": 1, "pointerSize": 134}}),
        ];
        for bad in cases {
            let server = MockServer::start().await;
            Mock::given(method("GET"))
                .and(path("/api/models/org/repo/revision/main"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
                .mount(&server)
                .await;
            Mock::given(method("GET"))
                .and(path(format!("/api/models/org/repo/tree/{COMMIT}")))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                    {"type": "file", "oid": good_oid, "size": 1, "path": "ok.json"},
                    {"type": "file", "oid": good_oid, "size": 1, "path": "big.gguf",
                     "lfs": {"oid": good_sha, "size": 1, "pointerSize": 134}},
                    bad.clone()
                ])))
                .mount(&server)
                .await;
            let hub = HubClient::new(server.uri(), None).unwrap();
            assert!(
                matches!(
                    hub.snapshot("org/repo", "main").await,
                    Err(ProviderError::Malformed(_))
                ),
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn missing_repo_is_reported_as_not_available() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .respond_with(ResponseTemplate::new(401))
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), None).unwrap();
        let err = hub.snapshot("org/gone", "main").await.unwrap_err();
        assert!(matches!(
            err,
            ProviderError::NotAvailable { status: 401, .. }
        ));
    }

    #[tokio::test]
    async fn a_listing_whose_next_page_is_itself_is_stopped() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/models/org/repo/revision/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
            .mount(&server)
            .await;
        let again = format!(
            r#"<{}/api/models/org/repo/tree/{COMMIT}?recursive=true&expand=false>; rel="next""#,
            server.uri()
        );
        Mock::given(method("GET"))
            .and(path(format!("/api/models/org/repo/tree/{COMMIT}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("link", again.as_str())
                    .set_body_json(json!([])),
            )
            .expect(1)
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), None).unwrap();
        let said = hub.snapshot("org/repo", "main").await.unwrap_err();
        assert!(said.to_string().contains("already read"), "{said}");

        let mut pages = Pages::default();
        for n in 0..MAX_PAGES {
            pages.turn(&format!("page {n}")).unwrap();
        }
        assert!(pages.turn("one more").is_err());
    }

    #[tokio::test]
    async fn a_name_or_a_revision_that_is_not_one_is_not_asked_about() {
        // Nothing is mounted: a request would be answered 404, which reads
        // as "not available". These are refused before any request.
        let server = MockServer::start().await;
        let hub = HubClient::new(server.uri(), Some("secret".into())).unwrap();
        for (repo, revision) in [
            ("org/repo", ".."),
            ("org/repo", "main?x=1"),
            ("org/repo", "main#x"),
            ("..", "main"),
            ("org/repo/../../x", "main"),
            ("org/re po", "main"),
        ] {
            assert!(
                matches!(
                    hub.snapshot(repo, revision).await,
                    Err(ProviderError::Malformed(_))
                ),
                "{repo}@{revision}"
            );
        }
        assert!(server.received_requests().await.unwrap().is_empty());
        // A single name from before organisations is asked about.
        assert!(matches!(
            hub.snapshot("gpt2", "refs/pr/3").await,
            Err(ProviderError::NotAvailable { .. })
        ));
    }

    #[tokio::test]
    async fn a_file_whose_hash_is_withheld_is_refused_and_the_reason_is_said() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/models/org/repo/revision/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
            .mount(&server)
            .await;
        let blocked = "*".repeat(64);
        Mock::given(method("GET"))
            .and(path(format!("/api/models/org/repo/tree/{COMMIT}")))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"type": "file", "path": "pytorch_model.bin", "size": 5, "oid": "*".repeat(40),
                 "lfs": {"oid": blocked, "size": 5, "pointerSize": 130}}
            ])))
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), None).unwrap();
        let Err(ProviderError::Malformed(why)) = hub.snapshot("org/repo", "main").await else {
            panic!("a listing with a withheld hash was taken");
        };
        assert!(
            why.contains("withholds the hash of \"pytorch_model.bin\""),
            "{why}"
        );
    }

    #[tokio::test]
    async fn refuses_a_next_link_on_another_host() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/models/org/repo/revision/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path(format!("/api/models/org/repo/tree/{COMMIT}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("link", r#"<https://elsewhere.example/x>; rel="next""#)
                    .set_body_json(json!([])),
            )
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), Some("secret".into())).unwrap();
        assert!(matches!(
            hub.snapshot("org/repo", "main").await,
            Err(ProviderError::Malformed(_))
        ));
    }

    #[tokio::test]
    async fn refuses_a_next_link_on_a_host_that_only_begins_like_the_endpoint() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/models/org/repo/revision/main"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({"sha": COMMIT})))
            .mount(&server)
            .await;
        // `http://127.0.0.1:1234` and `http://127.0.0.1:12345` share a prefix.
        let lookalike = format!("{}5/x", server.uri());
        Mock::given(method("GET"))
            .and(path(format!("/api/models/org/repo/tree/{COMMIT}")))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("link", format!(r#"<{lookalike}>; rel="next""#).as_str())
                    .set_body_json(json!([])),
            )
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), Some("secret".into())).unwrap();
        assert!(matches!(
            hub.snapshot("org/repo", "main").await,
            Err(ProviderError::Malformed(_))
        ));
    }

    #[tokio::test]
    async fn reads_whose_token_it_is_and_the_models_they_like() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/whoami-v2"))
            .and(header("authorization", "Bearer secret"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"type": "user", "name": "ove"})),
            )
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/users/ove/likes"))
            .and(query_param("cursor", "2"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"createdAt": "2026-01-01T00:00:00.000Z", "repo": {"name": "org/second", "type": "model"}}
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/users/ove/likes"))
            .and(query_param_is_missing("cursor"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header(
                        "link",
                        format!(
                            r#"<{}/api/users/ove/likes?cursor=2>; rel="next""#,
                            server.uri()
                        )
                        .as_str(),
                    )
                    .set_body_json(json!([
                        {"repo": {"name": "org/first", "type": "model"}},
                        {"repo": {"name": "org/data", "type": "dataset"}},
                        {"repo": {"name": "org/app", "type": "space"}},
                        {"repo": {"name": "../../etc", "type": "model"}}
                    ])),
            )
            .mount(&server)
            .await;
        let hub = HubClient::new(server.uri(), Some("secret".into())).unwrap();
        assert_eq!(hub.whoami().await.unwrap().as_deref(), Some("ove"));
        assert_eq!(
            hub.liked_models("ove").await.unwrap(),
            ["org/first", "org/second"]
        );
        assert!(hub.liked_models("../x").await.is_err());
        // No token: nobody to ask about, and nothing is sent.
        let anonymous = HubClient::new(server.uri(), None).unwrap();
        assert_eq!(anonymous.whoami().await.unwrap(), None);
    }

    #[tokio::test]
    async fn a_token_signed_in_later_is_sent_without_a_restart() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/whoami-v2"))
            .and(header("authorization", "Bearer second"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({"type": "user", "name": "ove"})),
            )
            .mount(&server)
            .await;
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("token");
        let read = file.clone();
        let token = Token::read_by(move || {
            std::fs::read_to_string(&read)
                .ok()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
        });
        let hub = HubClient::new(server.uri(), None)
            .unwrap()
            .with_token(token.clone());
        assert!(!hub.has_token());
        assert!(!token.refresh(), "still none");

        std::fs::write(&file, "second\n").unwrap();
        assert!(token.refresh());
        assert!(!token.refresh(), "the same again");
        assert_eq!(hub.whoami().await.unwrap().as_deref(), Some("ove"));

        std::fs::remove_file(&file).unwrap();
        assert!(token.refresh());
        assert!(!hub.has_token(), "signed out");
        assert!(!Token::fixed(Some("x".into())).refresh());
    }
}
