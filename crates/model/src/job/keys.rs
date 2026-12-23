//! Keys held where MailCraft can't read them, and what their authorities say of them.

use serde::{Deserialize, Serialize};

/// A certificate with its private key held where MailCraft can't read it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeldKey {
    /// What it's called there (the card's label, the keychain's name).
    pub label: String,
    /// The certificate (DER).
    pub cert: Vec<u8>,
    /// Where the key is, for the network layer to find it again (opaque here).
    pub at: String,
}

/// A certificate with its key, as the keychain keeps them: the key itself, or where it's held.
/// Never in the settings, nor shown.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificateKey {
    /// PKCS #8, as hex; empty for one held elsewhere.
    #[serde(default)]
    pub key: String,
    /// The certificate first, then the ones that issued it (DER), as hex.
    pub chain: Vec<String>,
    /// Where the key is, when it's held elsewhere ([`HeldKey::at`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<serde_json::Value>,
    /// The PIN of the card it's on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pin: Option<super::Secret>,
}

/// Whether a certificate's authority withdrew it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "camelCase")]
pub enum Revocation {
    /// Not withdrawn; the answer holds until `until` (Unix seconds), when it says.
    Good { until: Option<i64> },
    /// Withdrawn at `at` (Unix seconds).
    Revoked { at: i64 },
    /// No answer to go by (none given, or none to trust), and why.
    Unknown { why: String },
}
