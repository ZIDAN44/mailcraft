//! MailCraft's private keys held where it can't read them, signing and decrypting S/MIME mail
//! there through [`mailcraft_smime::PrivateKey`]:
//!
//! * [`pkcs11`]: a smart card or token (a PIV card, a YubiKey, a national ID card, a company's
//!   badge), through the PKCS #11 module its maker ships (OpenSC's, for most). The key never
//!   leaves the card; the card asks for its PIN.
//! * [`macos`]: an identity in the macOS Keychain (one imported there, or a card macOS reads
//!   itself), signing and decrypting through the Security framework.
//! * [`windows`]: an identity in the Windows certificate store, its key in CNG.
//!
//! The Keychain's and CNG's decrypting have no safe binding: `macos/sec.rs` and `windows/cng.rs`
//! are the only files that allow `unsafe` (the crate denies it; every other crate forbids it),
//! each block with its `SAFETY:` reasoning, as PhotoCraft's tablet crate does.
//!
//! What a key is, is said by [`KeyRef`], which MailCraft keeps instead of the key: where to find
//! it again. Native only (they load the system's code).
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use serde::{Deserialize, Serialize};

#[cfg(target_os = "macos")]
pub mod macos;
pub mod pkcs11;
#[cfg(windows)]
pub mod windows;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Error {
    /// The card's module couldn't be loaded, or said something went wrong.
    #[error("the smart card: {0}")]
    Card(String),
    /// The PIN was wrong (or the card is locked).
    #[error("the PIN is wrong, or the card is locked")]
    Pin,
    /// The card has few PIN tries left, so a kept PIN isn't tried: the user gives it.
    #[error("the card has few PIN tries left, so MailCraft won't try it: give its PIN again (File › Info › Security › Use a smart card…)")]
    PinAtRisk,
    /// The card's key shows only after its PIN, and there's none to give.
    #[error("the card needs its PIN (give it in File › Info › Security › Use a smart card…)")]
    NeedPin,
    /// The certificate (or its key) isn't there any more.
    #[error("the certificate isn't on the card or in the keychain any more")]
    Missing,
    #[error("the keychain: {0}")]
    Keychain(String),
}

/// Where a key is, kept in place of the key itself.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum KeyRef {
    /// On a smart card: the module's path, the token's serial number and the key's `CKA_ID`
    /// (hex). Its PIN is kept in the system's keychain, or asked for.
    #[serde(rename_all = "camelCase")]
    Card { module: String, token: String, id: String },
    /// In the macOS Keychain: the certificate's SHA-1 (hex), what the Keychain finds it by.
    #[serde(rename_all = "camelCase")]
    Keychain { sha1: String },
    /// In the Windows certificate store (Current User › Personal): the certificate's SHA-256
    /// (hex). The key stays in CNG.
    #[serde(rename_all = "camelCase")]
    WindowsStore { sha256: String },
}

/// A certificate found with a private key beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: KeyRef,
    /// What it's called there (the token's label, the Keychain's name).
    pub label: String,
    /// The certificate (DER).
    pub cert: Vec<u8>,
}

/// What a certificate is looked for to do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Use {
    /// Mail signed and encrypted: an address in it.
    #[default]
    Mail,
    /// Signing in to a server: one that may prove who a client is.
    SignIn,
}

impl Use {
    /// Whether the certificate `der` is one, `addressed` for one with an address in it.
    #[cfg(any(windows, target_os = "macos"))]
    fn takes(self, der: &[u8], addressed: bool) -> bool {
        match self {
            Use::Mail => addressed,
            Use::SignIn => mailcraft_smime::cert::signs_in(der),
        }
    }
}

pub(crate) fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub(crate) fn unhex(s: &str) -> Option<Vec<u8>> {
    if !s.len().is_multiple_of(2) {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|p| u8::from_str_radix(p, 16).ok())).collect()
}

/// What a key signs as a TLS client, each way its kind can, checked as a server does.
#[cfg(test)]
pub(crate) fn check_signs_in(cert: &[u8], key: &mut dyn mailcraft_smime::PrivateKey) {
    use mailcraft_smime::key::Signing;
    let der = rustls_pki_types::CertificateDer::from(cert);
    let shown = webpki::EndEntityCert::try_from(&der).unwrap();
    let message = b"a handshake so far";
    let digest = ring::digest::digest(&ring::digest::SHA256, message);
    let rsa = mailcraft_smime::cert::info(cert).unwrap().key.starts_with("RSA");
    let ways: &[(Signing, &dyn rustls_pki_types::SignatureVerificationAlgorithm)] = if rsa {
        &[(Signing::Sha256, webpki::ring::RSA_PKCS1_2048_8192_SHA256), (Signing::PssSha256, webpki::ring::RSA_PSS_2048_8192_SHA256_LEGACY_KEY)]
    } else {
        &[(Signing::Sha256, webpki::ring::ECDSA_P256_SHA256)]
    };
    for (how, algorithm) in ways {
        let signature = key.sign(*how, digest.as_ref()).unwrap_or_else(|e| panic!("{how:?}: {e}"));
        assert!(shown.verify_signature(*algorithm, message, &signature).is_ok(), "{how:?}");
        assert!(shown.verify_signature(*algorithm, b"another", &signature).is_err(), "{how:?}");
    }
}
