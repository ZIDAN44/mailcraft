//! The certificate a directory is signed in to with: read from a `.p12` file, or one whose key is
//! held elsewhere (a smart card, the system's store; [`crate::session::CardSearch`]). It's held
//! here from when it's chosen until the directory is kept, and its key goes to the network layer
//! as a password does.

use mailcraft_model::{CertificateKey, LdapCertificate};
use mailcraft_smime as smime;

use super::*;

/// Why a certificate isn't taken: it's for something else.
pub const LDAP_CERTIFICATE_OTHER_USE: &str = "that certificate isn't one for signing in to servers";

/// A certificate chosen, with its key as the keychain keeps it.
#[derive(Clone, Debug)]
pub struct Chosen {
    certificate: LdapCertificate,
    key: Secret,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl Session {
    /// Take the certificate and key in a `.p12` file for a directory to be signed in to with.
    pub(crate) fn choose_ldap_file(&mut self, path: &str, password: &str) -> CmdResult {
        let data = crate::cmd::read_capped(path, 1 << 20)?;
        let me = smime::read_p12(&data, password).map_err(|e| CmdError::Params(e.to_string()))?;
        let key = CertificateKey { key: hex(&me.key), chain: me.chain.iter().map(|c| hex(c)).collect(), ..CertificateKey::default() };
        self.choose_ldap(key, me.chain.first().map(Vec::as_slice).unwrap_or_default())
    }

    /// The same, of the key found at `index` by the last look for held ones.
    pub(crate) fn choose_ldap_held(&mut self, index: usize) -> CmdResult {
        let (held, pin) = self.cards.found(index).ok_or_else(|| CmdError::Params(format!("no certificate {index} was found")))?;
        let at = serde_json::from_str(&held.at).map_err(|_| CmdError::Params("the certificate's key can't be found again".into()))?;
        let (cert, key) = (held.cert.clone(), CertificateKey { chain: vec![hex(&held.cert)], held: Some(at), pin, ..CertificateKey::default() });
        self.choose_ldap(key, &cert)
    }

    fn choose_ldap(&mut self, key: CertificateKey, cert: &[u8]) -> CmdResult {
        let info = smime::cert::info(cert).map_err(|e| CmdError::Params(e.to_string()))?;
        if !smime::cert::signs_in(cert) {
            return Err(CmdError::Params(LDAP_CERTIFICATE_OTHER_USE.into()));
        }
        let key = serde_json::to_string(&key).map(Secret).map_err(|e| CmdError::Failed(e.to_string()))?;
        let said = serde_json::json!({"certificate": info.fingerprint, "name": info.name, "issuer": info.issuer, "until": info.not_after});
        self.directory.ldap_certificate = Some(Chosen { certificate: LdapCertificate { name: info.name, fingerprint: info.fingerprint }, key });
        Ok(said)
    }

    /// The certificate chosen last, for a directory not kept yet.
    pub fn ldap_chosen(&self) -> Option<&LdapCertificate> {
        self.directory.ldap_certificate.as_ref().map(|c| &c.certificate)
    }

    /// `d` with the certificate it's signed in to with: the one `named` by its fingerprint, which is
    /// the one chosen last or the one it has. One that signs in otherwise has none.
    pub(super) fn with_certificate(&self, d: &mut LdapDirectory, named: Option<&str>) -> Result<(), CmdError> {
        if d.sign_in != LdapSignIn::Certificate {
            d.certificate = None;
            return Ok(());
        }
        if d.server.security == Security::None {
            return Err(CmdError::Params(LDAP_CERTIFICATE_ENCRYPTED.into()));
        }
        // The certificate says who the user is.
        d.user.clear();
        if let Some(named) = named.map(str::trim).filter(|n| d.certificate.as_ref().is_none_or(|c| c.fingerprint != *n)) {
            d.certificate = self.ldap_chosen().filter(|c| c.fingerprint == named).cloned();
        }
        if d.certificate.is_none() {
            return Err(CmdError::Params(LDAP_CERTIFICATE_NEEDED.into()));
        }
        Ok(())
    }

    /// The key of `d`'s certificate, when it's the one chosen last.
    pub(super) fn chosen_key(&self, d: &LdapDirectory) -> Option<Secret> {
        self.directory.ldap_certificate.as_ref().filter(|c| d.certificate.as_ref() == Some(&c.certificate)).map(|c| c.key.clone())
    }
}
