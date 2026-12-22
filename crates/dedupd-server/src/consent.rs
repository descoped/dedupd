//! The owner's consent to a job the safety check stopped (`dedupd_core::consent`):
//! the key, the request to sign and the signature that lets the job go on.
//!
//! A request is made for one job and holds that job's findings as they are
//! then. It is used once, runs out after `consent::VALID_FOR` seconds, and
//! is checked again when the signature comes: the job must still wait for
//! the same findings. Whoever calls the control API can ask for a request;
//! only the holder of the enrolled key can sign it.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use axum::http::StatusCode;
use axum::response::Response;
use dedupd_api::consent::{ConsentGiven, ConsentRequest, EnrollKey, OverrideKey};
use dedupd_api::jobs::{JobKind, JobRef};
use dedupd_core::activity::{self, Happened};
use dedupd_core::consent::{self, Consent, Key};
use dedupd_core::queue::QueueError;

use crate::answer::{error, internal, ok};
use crate::{Server, access, epoch, held};

/// How many requests wait for a signature at once (one for each job; the
/// queue holds few). A caller that asks for more pushes out the oldest, so
/// asking cannot fill the memory.
const MOST_PENDING: usize = 16;

/// A request that waits for its signature.
struct Pending {
    job: i64,
    message: String,
    digest: String,
    action: &'static str,
    repo: String,
    expires: i64,
}

/// The requests that wait, by their id.
#[derive(Default)]
pub struct Requests(Mutex<HashMap<String, Pending>>);

impl Requests {
    fn add(&self, id: String, pending: Pending, now: i64) {
        let mut all = held(&self.0);
        // One open request for each job: asking again replaces it, and a
        // caller that asks for other jobs cannot push this one out.
        all.retain(|_, p| p.expires > now && p.job != pending.job);
        while all.len() >= MOST_PENDING {
            let Some(oldest) = all
                .iter()
                .min_by_key(|(_, p)| p.expires)
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            all.remove(&oldest);
        }
        all.insert(id, pending);
    }

    /// The request, taken out: a signature is used once, right or wrong.
    fn take(&self, id: &str) -> Option<Pending> {
        held(&self.0).remove(id)
    }
}

fn key_answer(key: Option<Key>) -> OverrideKey {
    match key {
        Some(k) => OverrideKey {
            enrolled: true,
            public_key: k.public_key,
            enrolled_at: k.enrolled_at,
        },
        None => OverrideKey {
            enrolled: false,
            public_key: String::new(),
            enrolled_at: 0,
        },
    }
}

/// Add a line to the history (a file, under a lock), off the request threads.
async fn say(server: &Server, repo: String, text: String) {
    let home = server.home.clone();
    let _ = crate::answer::blocking(move || {
        activity::record(
            &home,
            Happened {
                action: dedupd_api::activity::ActivityAction::Override,
                repo,
                app: None,
                result: Ok(text),
            },
        );
        Ok(())
    })
    .await;
}

/// The key that is enrolled, if any.
pub async fn key(server: &Arc<Server>) -> Response {
    let home = server.home.clone();
    match crate::answer::blocking(move || Key::load(&home)).await {
        Ok(key) => ok(key_answer(key)),
        Err(e) => internal(format!("{e:#}")),
    }
}

/// Enroll the owner's key, or replace it with one the old key signs for.
pub async fn enroll(server: &Arc<Server>, body: EnrollKey) -> Response {
    if !consent::is_public_key(&body.public_key) {
        return error(
            StatusCode::BAD_REQUEST,
            "that is not a P-256 public key, as the hexadecimal of its 65 bytes",
        );
    }
    let home = server.home.clone();
    let public_key = body.public_key.clone();
    let me = server.clone();
    let result = crate::answer::blocking(move || {
        // Reading the key that is there and writing the new one is one step.
        let _one = held(&me.enrolling);
        let current = Key::load(&home)?;
        // The key that is held, asked for again: the app enrolls on connect
        // and when the owner agrees, and the two can meet.
        if let Some(same) = current.as_ref().filter(|k| k.public_key == public_key) {
            return Ok(Ok((same.clone(), None)));
        }
        if let Some(old) = &current {
            let message = consent::replace_message(old, &public_key);
            let signed = body
                .signature
                .as_deref()
                .is_some_and(|s| consent::verify(&old.public_key, &message, s));
            if !signed {
                return Ok(Err(StatusCode::FORBIDDEN));
            }
        }
        let key = Key {
            public_key,
            enrolled_at: epoch(),
        };
        Key::store(&home, &key)?;
        Ok(Ok((key, Some(current.is_some()))))
    })
    .await;
    match result {
        Ok(Ok((key, replaced))) => {
            if let Some(replaced) = replaced {
                say(server, String::new(), activity::override_key(replaced)).await;
            }
            ok(key_answer(Some(key)))
        }
        Ok(Err(status)) => error(
            status,
            "a key is already enrolled; replacing it takes the old key's signature",
        ),
        Err(e) => internal(format!("{e:#}")),
    }
}

fn refusal(e: &anyhow::Error) -> Response {
    let status = match e.downcast_ref::<QueueError>() {
        Some(QueueError::NoSuchJob(_)) => StatusCode::NOT_FOUND,
        Some(QueueError::NotAllowed(_)) => StatusCode::CONFLICT,
        None => StatusCode::INTERNAL_SERVER_ERROR,
    };
    error(status, e)
}

/// What the owner would sign for job `id`: its forbidden findings, its
/// model and its commit.
pub async fn request(server: &Arc<Server>, id: i64) -> Response {
    let job = match server.queue.get(id) {
        Ok(job) => job,
        Err(e) => return refusal(&e),
    };
    if !job.overridable() {
        return error(
            StatusCode::CONFLICT,
            format!("download {id} is not waiting on the safety check"),
        );
    }
    let Some(commit) = job.commit.clone() else {
        return error(
            StatusCode::CONFLICT,
            format!("download {id} has no settled revision yet"),
        );
    };
    let home = server.home.clone();
    match crate::answer::blocking(move || Key::load(&home)).await {
        Ok(Some(_)) => {}
        Ok(None) => {
            return error(
                StatusCode::CONFLICT,
                "no key is enrolled yet; the app enrolls one when it first asks to agree to a model",
            );
        }
        Err(e) => return internal(format!("{e:#}")),
    }
    let (request_id, nonce) = match (access::random_hex(16), access::random_hex(16)) {
        (Ok(a), Ok(b)) => (a, b),
        (Err(e), _) | (_, Err(e)) => return internal(format!("{e:#}")),
    };
    let action = match job.kind {
        JobKind::Download => "download",
        JobKind::Activation => "activation",
    };
    let expires = epoch() + consent::VALID_FOR;
    let digest = consent::digest(&job.findings);
    let message = Consent {
        action,
        job: id,
        repo: &job.repo,
        commit: &commit,
        digest: &digest,
        expires,
        nonce: &nonce,
    }
    .message();
    server.consents.add(
        request_id.clone(),
        Pending {
            job: id,
            message: message.clone(),
            digest,
            action,
            repo: job.repo.clone(),
            expires,
        },
        epoch(),
    );
    ok(ConsentRequest {
        id: request_id,
        message,
        action: action.to_string(),
        repo: job.repo,
        commit,
        findings: consent::forbidden(&job.findings),
        expires_at: expires,
    })
}

/// The signature of a request: when it is the enrolled key's, for this job
/// and these findings, and has not run out, the job goes on.
pub async fn give(server: &Arc<Server>, id: i64, body: ConsentGiven) -> Response {
    let Some(pending) = server.consents.take(&body.id) else {
        return error(
            StatusCode::CONFLICT,
            "that request is not waiting any longer; ask again",
        );
    };
    if pending.job != id || pending.expires < epoch() {
        return error(
            StatusCode::CONFLICT,
            "that request was for another download or has run out; ask again",
        );
    }
    let home = server.home.clone();
    let key = match crate::answer::blocking(move || Key::load(&home)).await {
        Ok(Some(key)) => key,
        Ok(None) => return error(StatusCode::CONFLICT, "no key is enrolled"),
        Err(e) => return internal(format!("{e:#}")),
    };
    if !consent::verify(&key.public_key, &pending.message, &body.signature) {
        return error(
            StatusCode::FORBIDDEN,
            "the signature is not the enrolled key's for this request",
        );
    }
    let queue = server.queue.clone();
    let digest = pending.digest.clone();
    let given = crate::answer::blocking(move || queue.consent(id, &digest)).await;
    match given {
        Ok(()) => {
            let words = server
                .queue
                .get(id)
                .map(|j| {
                    consent::forbidden(&j.findings)
                        .iter()
                        .map(dedupd_core::audit::words::sentence)
                        .collect::<Vec<_>>()
                        .join("; ")
                })
                .unwrap_or_default();
            say(
                server,
                pending.repo,
                activity::consented(pending.action, &words),
            )
            .await;
            server.touch();
            ok(JobRef { id })
        }
        Err(e) => refusal(&e),
    }
}
