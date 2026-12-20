//! The owner's consent to a model the safety check forbids: the key that
//! signs it, and the request to sign.
//!
//! The override is the app's alone. It signs, with a key in the Secure
//! Enclave that asks for Touch ID or the password at each use, words the
//! daemon gives it; the daemon checks the signature against the public key
//! enrolled here. A caller of the control API that has no such key can ask
//! for the words and cannot sign them.

use serde::{Deserialize, Serialize};

use crate::audit::Finding;

/// The key the daemon holds for checking a consent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct OverrideKey {
    /// Whether a key is enrolled.
    pub enrolled: bool,
    /// The public key, as the hexadecimal of its 65-byte uncompressed point;
    /// empty when none is enrolled.
    pub public_key: String,
    /// Seconds since the epoch; 0 when none is enrolled.
    pub enrolled_at: i64,
}

/// A key to enroll. The first one needs nothing more. To replace one that
/// is enrolled, `signature` is the old key's (hexadecimal, ASN.1 DER) of
/// `dedupd-override-key-v1`, the old public key, the time it was enrolled
/// (`OverrideKey::enrolled_at`) and the new public key, one on each line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct EnrollKey {
    pub public_key: String,
    #[serde(default)]
    pub signature: Option<String>,
}

/// What the daemon asks the owner to sign to let one job go on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ConsentRequest {
    /// Names this request when the signature is returned.
    pub id: String,
    /// The text to sign, as it is. It names the action, the job, the model,
    /// its commit, a digest of the findings and when the request runs out.
    pub message: String,
    /// `download` (the model is stored and put into no app) or `activation`.
    pub action: String,
    pub repo: String,
    pub commit: String,
    /// The findings the signature is for, in the order the job holds them.
    pub findings: Vec<Finding>,
    /// Seconds since the epoch.
    pub expires_at: i64,
}

/// The owner's signature of a [`ConsentRequest`]'s message.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg_attr(feature = "ffi", derive(uniffi::Record))]
pub struct ConsentGiven {
    pub id: String,
    /// Hexadecimal of an ASN.1 DER ECDSA signature over the SHA-256 of the
    /// message.
    pub signature: String,
}
