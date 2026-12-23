//! A certificate of the user's own, shown to a directory as the connection is encrypted: its
//! key signs the handshake wherever it is, in memory, on a smart card or in the system's store.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mailcraft_smime::key::Signing;
use rustls::client::ResolvesClientCert;
use rustls::pki_types::CertificateDer;
use rustls::sign::{CertifiedKey, Signer, SigningKey};
use rustls::{SignatureAlgorithm, SignatureScheme};

use crate::NetError;
use crate::stream::Shown;

/// Signs a digest with the certificate's key, or says why it can't.
pub type Sign = dyn Fn(Signing, &[u8]) -> Result<Vec<u8>, String> + Send + Sync;

/// The certificate, and how its key is asked.
#[derive(Clone)]
pub struct Identity {
    /// The certificate first, then the ones that issued it (DER).
    pub chain: Vec<Vec<u8>>,
    pub sign: Arc<Sign>,
}

/// How a handshake went with it.
#[derive(Default)]
pub struct Asked {
    /// The server asked who MailCraft is.
    asked: AtomicBool,
    /// It takes a signature the certificate's key can make: only then is the certificate shown.
    shown: AtomicBool,
    /// Why the key couldn't sign, in its own words: rustls has only an error of its own for it.
    failed: Mutex<Option<String>>,
}

impl Asked {
    pub fn at_all(&self) -> bool {
        self.asked.load(Ordering::Relaxed)
    }

    /// The certificate was shown to it.
    pub fn shown(&self) -> bool {
        self.shown.load(Ordering::Relaxed)
    }

    pub fn failed(&self) -> Option<String> {
        self.failed.lock().ok().and_then(|f| f.clone())
    }
}

impl Identity {
    /// What shows it in one handshake, and how that goes.
    pub fn shown(&self) -> (Shown, Arc<Asked>) {
        let asked = Arc::new(Asked::default());
        (Arc::new(Showing { identity: self.clone(), asked: asked.clone() }), asked)
    }
}

struct Showing {
    identity: Identity,
    asked: Arc<Asked>,
}

impl std::fmt::Debug for Showing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("a certificate of the user's")
    }
}

impl ResolvesClientCert for Showing {
    fn resolve(&self, _authorities: &[&[u8]], _schemes: &[SignatureScheme]) -> Option<Arc<CertifiedKey>> {
        self.asked.asked.store(true, Ordering::Relaxed);
        let chain: Vec<CertificateDer<'static>> = self.identity.chain.iter().map(|c| CertificateDer::from(c.clone())).collect();
        let kind = Kind::of(&mailcraft_smime::cert::info(chain.first()?).ok()?.key)?;
        let key = Key { kind, sign: self.identity.sign.clone(), asked: self.asked.clone() };
        Some(Arc::new(CertifiedKey::new(chain, Arc::new(key))))
    }

    fn has_certs(&self) -> bool {
        true
    }
}

/// What kind of key it is: a TLS 1.3 signature's name says its curve too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Rsa,
    P256,
    P384,
}

impl Kind {
    /// As a certificate's key is described (`RSA 2048`, `EC P-256`).
    fn of(key: &str) -> Option<Kind> {
        match key {
            "EC P-256" => Some(Kind::P256),
            "EC P-384" => Some(Kind::P384),
            k => k.starts_with("RSA").then_some(Kind::Rsa),
        }
    }
}

/// A connection's failure as the certificate's, where it was: the key that couldn't sign, or the
/// server refusing the certificate.
pub fn said(e: NetError, asked: &Asked) -> NetError {
    if let Some(why) = asked.failed() {
        return NetError::Auth(why);
    }
    let words = match &e {
        NetError::Tls(w) => w.clone(),
        NetError::Io(e) => e.to_string(),
        _ => return e,
    };
    match words.split_once("received fatal alert: ") {
        Some((_, alert)) if asked.at_all() => NetError::Auth(format!("the directory refused the certificate ({alert})")),
        _ => e,
    }
}

#[derive(Clone)]
struct Key {
    kind: Kind,
    sign: Arc<Sign>,
    asked: Arc<Asked>,
}

impl std::fmt::Debug for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Key").field("kind", &self.kind).finish_non_exhaustive()
    }
}

impl SigningKey for Key {
    fn choose_scheme(&self, offered: &[SignatureScheme]) -> Option<Box<dyn Signer>> {
        use SignatureScheme as S;
        // The older padding first, where TLS 1.2 still has it: every card and store can do it.
        let ways: &[(S, Signing)] = match self.kind {
            Kind::Rsa => &[(S::RSA_PKCS1_SHA256, Signing::Sha256), (S::RSA_PSS_SHA256, Signing::PssSha256)],
            Kind::P256 => &[(S::ECDSA_NISTP256_SHA256, Signing::Sha256)],
            Kind::P384 => &[(S::ECDSA_NISTP384_SHA384, Signing::EcSha384)],
        };
        let (scheme, how) = ways.iter().find(|(s, _)| offered.contains(s))?;
        self.asked.shown.store(true, Ordering::Relaxed);
        Some(Box::new(OneSignature { key: self.clone(), scheme: *scheme, how: *how }))
    }

    fn algorithm(&self) -> SignatureAlgorithm {
        if self.kind == Kind::Rsa { SignatureAlgorithm::RSA } else { SignatureAlgorithm::ECDSA }
    }
}

#[derive(Debug)]
struct OneSignature {
    key: Key,
    scheme: SignatureScheme,
    how: Signing,
}

impl Signer for OneSignature {
    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, rustls::Error> {
        let hash = if self.how == Signing::EcSha384 { &ring::digest::SHA384 } else { &ring::digest::SHA256 };
        (self.key.sign)(self.how, ring::digest::digest(hash, message).as_ref()).map_err(|why| {
            if let Ok(mut failed) = self.key.asked.failed.lock() {
                *failed = Some(why);
            }
            rustls::Error::General("the certificate's key couldn't sign".into())
        })
    }

    fn scheme(&self) -> SignatureScheme {
        self.scheme
    }
}
