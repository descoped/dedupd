//! The owner's consent to a model the safety check forbids.
//!
//! A forbidden model is not downloaded and not activated. The one way past
//! is the owner's own act in the app, which signs what it consents to with a
//! key that lives in the Secure Enclave and asks for Touch ID or the login
//! password each time it is used. This module holds what the daemon needs to
//! check that: the public key (`<home>/override-key.json`), the words that
//! are signed, and the check itself. The private key is never here and
//! never leaves the chip.
//!
//! What is signed names the action (a download, which stores the model and
//! activates nothing, or an activation), the model, the commit, the job and
//! a digest of the forbidden findings, and it runs out. A program that can
//! call the control API (it has the caller token) can ask for the words to
//! be signed, and cannot sign them.

use std::path::Path;

use anyhow::{Context, Result};
use dedupd_api::audit::{Finding, Level};
use p256::ecdsa::signature::hazmat::PrehashVerifier;
use p256::ecdsa::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Home;

/// How long a request to sign stays good, in seconds.
pub const VALID_FOR: i64 = 120;

/// The words a signature stands behind, and where the findings end up.
/// Changing one changes what a signature means, so the version leads.
const MESSAGE_VERSION: &str = "dedupd-override-v1";
const REPLACE_VERSION: &str = "dedupd-override-key-v1";

/// The findings that stop a model: the ones of the level `Forbidden`.
pub fn forbidden(findings: &[Finding]) -> Vec<Finding> {
    findings
        .iter()
        .filter(|f| f.level == Level::Forbidden)
        .cloned()
        .collect()
}

/// A digest of the forbidden findings, equal for equal findings whatever
/// order they were found in. It is part of what is signed, so a signature
/// given for some findings does not stand for others.
pub fn digest(findings: &[Finding]) -> String {
    let mut lines: Vec<String> = forbidden(findings)
        .iter()
        .map(|f| {
            // The kind by its word on the wire, which does not change with
            // the order the variants are written in.
            let kind = serde_json::to_string(&f.kind).unwrap_or_default();
            format!("{kind}|{}|{}|{}", f.file, f.amount, f.name)
        })
        .collect();
    lines.sort();
    lines.dedup();
    let mut hash = Sha256::new();
    for line in lines {
        hash.update(line.len().to_le_bytes());
        hash.update(line.as_bytes());
    }
    hex(&hash.finalize())
}

/// What the owner's key signs for one consent.
pub struct Consent<'a> {
    /// `download` or `activation`.
    pub action: &'a str,
    pub job: i64,
    pub repo: &'a str,
    pub commit: &'a str,
    pub digest: &'a str,
    /// Seconds since the epoch.
    pub expires: i64,
    /// Random, one per request, so a signature is used once.
    pub nonce: &'a str,
}

impl Consent<'_> {
    /// The text that is signed. Its lines are fixed and in order; a value
    /// cannot hold a line break (names and digests are checked where they
    /// come in), so one consent cannot be read as another.
    pub fn message(&self) -> String {
        format!(
            "{MESSAGE_VERSION}\n{}\n{}\n{}\n{}\n{}\n{}\n{}",
            self.action, self.job, self.repo, self.commit, self.digest, self.expires, self.nonce
        )
    }
}

/// What replacing the enrolled key signs, by the old key: the old key, the
/// time it was enrolled and the new key. The time makes the signature good
/// for that enrollment only: if the key goes from A to B and back to A, the
/// new enrollment of A has another time, so an old signature cannot move it
/// again.
pub fn replace_message(old: &Key, new_public_key: &str) -> String {
    format!(
        "{REPLACE_VERSION}\n{}\n{}\n{new_public_key}",
        old.public_key, old.enrolled_at
    )
}

/// The key that is enrolled: the public half of the one in the Secure
/// Enclave, as the 65 bytes of its uncompressed point, in hexadecimal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Key {
    pub public_key: String,
    /// Seconds since the epoch.
    pub enrolled_at: i64,
}

impl Key {
    fn path(home: &Home) -> std::path::PathBuf {
        home.root().join("override-key.json")
    }

    /// The enrolled key, if there is one. A file that cannot be read is an
    /// error and not "none": an owner whose key was replaced by damage must
    /// not be treated as one who never enrolled.
    pub fn load(home: &Home) -> Result<Option<Self>> {
        let path = Self::path(home);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e).with_context(|| format!("reading {}", path.display())),
        };
        let key: Self = serde_json::from_str(&text)
            .with_context(|| format!("{} is not an override key", path.display()))?;
        anyhow::ensure!(
            verifying_key(&key.public_key).is_some(),
            "{} does not hold a P-256 public key",
            path.display()
        );
        Ok(Some(key))
    }

    /// Keep `key` as the enrolled one, in one step.
    pub fn store(home: &Home, key: &Self) -> Result<()> {
        let path = Self::path(home);
        write(&path, &serde_json::to_vec_pretty(key)?)
            .with_context(|| format!("writing {}", path.display()))
    }
}

fn write(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    crate::paths::write_in_one_step(path, bytes)
}

/// The key a hexadecimal point stands for; none when it is not a point on
/// the curve.
fn verifying_key(public_key_hex: &str) -> Option<VerifyingKey> {
    VerifyingKey::from_sec1_bytes(&unhex(public_key_hex)?).ok()
}

/// Whether `public_key_hex` is a P-256 public key.
pub fn is_public_key(public_key_hex: &str) -> bool {
    verifying_key(public_key_hex).is_some()
}

/// Whether `signature_hex` (an ASN.1 DER ECDSA signature, as CryptoKit
/// writes it) is the key's signature of `message`, made over its SHA-256.
pub fn verify(public_key_hex: &str, message: &str, signature_hex: &str) -> bool {
    let (Some(key), Some(sig)) = (verifying_key(public_key_hex), unhex(signature_hex)) else {
        return false;
    };
    let Ok(sig) = Signature::from_der(&sig) else {
        return false;
    };
    key.verify_prehash(&Sha256::digest(message.as_bytes()), &sig)
        .is_ok()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) || !text.is_ascii() {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use dedupd_api::audit::Kind;
    use p256::ecdsa::SigningKey;
    use p256::ecdsa::signature::hazmat::PrehashSigner;

    fn finding(kind: Kind, file: &str, amount: u64) -> Finding {
        Finding {
            level: Level::Forbidden,
            kind,
            file: file.into(),
            amount,
            name: String::new(),
        }
    }

    fn keys() -> (SigningKey, String) {
        let signing = SigningKey::from_bytes(&[7u8; 32].into()).unwrap();
        let public = hex(signing.verifying_key().to_sec1_point(false).as_ref());
        (signing, public)
    }

    fn sign(key: &SigningKey, message: &str) -> String {
        let sig: Signature = key
            .sign_prehash(&Sha256::digest(message.as_bytes()))
            .unwrap();
        hex(sig.to_der().as_bytes())
    }

    #[test]
    fn the_digest_does_not_depend_on_the_order_and_ignores_cautions() {
        let a = finding(Kind::BytesAfterTensors, "m.gguf", 10);
        let b = finding(Kind::CodeFile, "run.py", 0);
        let mut caution = finding(Kind::CodeFile, "x.py", 0);
        caution.level = Level::Caution;
        assert_eq!(
            digest(&[a.clone(), b.clone()]),
            digest(&[b.clone(), caution, a.clone()])
        );
        assert_ne!(digest(std::slice::from_ref(&a)), digest(&[a.clone(), b]));
        // The same kind with another amount is another finding.
        assert_ne!(
            digest(&[a]),
            digest(&[finding(Kind::BytesAfterTensors, "m.gguf", 11)])
        );
    }

    #[test]
    fn a_signature_by_the_key_for_the_message_is_taken_and_no_other() {
        let (signing, public) = keys();
        let consent = Consent {
            action: "download",
            job: 3,
            repo: "org/repo",
            commit: "abc",
            digest: "d1",
            expires: 100,
            nonce: "n1",
        };
        let message = consent.message();
        let sig = sign(&signing, &message);
        assert!(verify(&public, &message, &sig));
        // Another model, action, job, digest, expiry or nonce is another
        // message, and the signature does not stand for it.
        for other in [
            Consent {
                repo: "org/other",
                ..consent_copy(&consent)
            },
            Consent {
                action: "activation",
                ..consent_copy(&consent)
            },
            Consent {
                job: 4,
                ..consent_copy(&consent)
            },
            Consent {
                digest: "d2",
                ..consent_copy(&consent)
            },
            Consent {
                expires: 101,
                ..consent_copy(&consent)
            },
            Consent {
                nonce: "n2",
                ..consent_copy(&consent)
            },
            Consent {
                commit: "abd",
                ..consent_copy(&consent)
            },
        ] {
            assert!(!verify(&public, &other.message(), &sig));
        }
        // Another key does not match.
        let other = SigningKey::from_bytes(&[9u8; 32].into()).unwrap();
        assert!(!verify(&public, &message, &sign(&other, &message)));
    }

    fn consent_copy<'a>(c: &Consent<'a>) -> Consent<'a> {
        Consent { ..*c }
    }

    #[test]
    fn what_is_not_a_key_or_a_signature_is_not_taken() {
        let (signing, public) = keys();
        let sig = sign(&signing, "m");
        assert!(verify(&public, "m", &sig));
        for bad in ["", "zz", "0", &sig[..sig.len() - 2], &format!("{sig}00")] {
            assert!(!verify(&public, "m", bad), "{bad}");
        }
        assert!(!verify("", "m", &sig));
        assert!(!verify(&"04".repeat(65), "m", &sig));
        assert!(is_public_key(&public));
        assert!(!is_public_key(&public[2..]));
        assert!(!is_public_key("not hex"));
    }

    #[test]
    fn the_enrolled_key_is_kept_and_read_back() {
        let dir = tempfile::tempdir().unwrap();
        let home = Home::new(dir.path().to_path_buf());
        assert_eq!(Key::load(&home).unwrap(), None);
        let (_, public) = keys();
        let key = Key {
            public_key: public,
            enrolled_at: 5,
        };
        Key::store(&home, &key).unwrap();
        assert_eq!(Key::load(&home).unwrap(), Some(key));
        // A file that cannot be read is not "no key".
        std::fs::write(dir.path().join("override-key.json"), "{").unwrap();
        assert!(Key::load(&home).is_err());
    }
}
