//! An LDAP directory people are looked up in (issue #536): a company's or a school's address
//! list, beside the accounts' own. Read only: MailCraft writes nothing to it.

use serde::{Deserialize, Serialize};

use super::{Security, ServerConfig};

mod filter;

pub use filter::{FILTER_BRACKETS, FILTER_CONDITION, FILTER_MAX, FILTER_TOO_DEEP, FILTER_TOO_LONG, LdapFilter};

/// The port LDAP listens on in plain text, upgraded with STARTTLS or not (RFC 4511 §5.2).
const LDAP_PORT: u16 = 389;
/// The port of LDAP over TLS from the first byte.
const LDAPS_PORT: u16 = 636;

/// How a directory is signed in to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LdapSignIn {
    /// A user name and its password; no user name: no sign-in.
    #[default]
    Password,
    /// The user's account in a Windows domain, by Kerberos, else NTLM: the password proves who
    /// they are and never crosses the network.
    Domain,
    /// A certificate of the user's own, shown as the connection is encrypted.
    Certificate,
}

impl LdapSignIn {
    pub fn code(self) -> &'static str {
        match self {
            LdapSignIn::Password => "password",
            LdapSignIn::Domain => "domain",
            LdapSignIn::Certificate => "certificate",
        }
    }

    pub fn from_code(code: &str) -> Option<LdapSignIn> {
        [LdapSignIn::Password, LdapSignIn::Domain, LdapSignIn::Certificate].into_iter().find(|s| s.code() == code)
    }
}

/// The certificate a directory is signed in to with, as it's shown. Its key, or where that is,
/// is kept as a password is.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LdapCertificate {
    /// Whose it is.
    pub name: String,
    /// Its SHA-256 (`AB:CD:…`).
    pub fingerprint: String,
}

/// A directory the user added, with how to reach it. Its password is never here: the network
/// layer keeps it with the other passwords, under [`LdapDirectory::secret_name`].
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LdapDirectory {
    /// Its own among the directories and accounts (`ldap-1`; accounts are `a1`, `a2`…).
    pub id: String,
    /// What the user calls it, and what it's called where it can't be asked.
    pub name: String,
    pub server: ServerConfig,
    /// Where in the directory people are looked for (`ou=people,dc=example,dc=org`); empty: where
    /// the server says its entries are.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
    /// The name it's signed in to with (`uid=riley,ou=people,dc=example,dc=org`, or
    /// `riley@example.org` on Active Directory); empty: no sign-in.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
    #[serde(default, skip_serializing_if = "is_default")]
    pub sign_in: LdapSignIn,
    /// The certificate, for [`LdapSignIn::Certificate`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub certificate: Option<LdapCertificate>,
    /// Which of its people are found (RFC 4515, [`LdapFilter`]); empty: all.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub filter: String,
    /// The other servers it may send MailCraft on to, each named by the user: asked, and signed
    /// in to, as this one is. No other server it names is.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub others: Vec<ServerConfig>,
}

fn is_default(s: &LdapSignIn) -> bool {
    *s == LdapSignIn::default()
}

impl LdapDirectory {
    /// The port a directory listens on with `security`, unless its administrator chose another.
    pub fn port_for(security: Security) -> u16 {
        if security == Security::Tls { LDAPS_PORT } else { LDAP_PORT }
    }

    /// Whether it's asked without a sign-in.
    pub fn anonymous(&self) -> bool {
        self.sign_in == LdapSignIn::Password && self.user.trim().is_empty()
    }

    /// The name its password is kept under. The server, the user name, how it signs in and
    /// whether the connection is encrypted are in it, so a password given for one is never sent to
    /// another, nor in clear where it was given for an encrypted connection or a sign-in that
    /// doesn't send it: it's asked for again. A certificate's key is never sent: it's the
    /// certificate's wherever it's shown.
    pub fn secret_name(&self) -> String {
        // First, and the user name last: nothing typed in one can read as another.
        let how = match (self.sign_in, self.server.security) {
            (LdapSignIn::Certificate, _) => {
                return format!("ldap|certificate|{}", self.certificate.as_ref().map(|c| c.fingerprint.as_str()).unwrap_or_default());
            }
            (LdapSignIn::Domain, _) => "domain",
            (LdapSignIn::Password, Security::None) => "clear",
            (LdapSignIn::Password, _) => "tls",
        };
        format!("ldap|{how}|{}|{}", self.server.host.trim().to_ascii_lowercase(), self.user.trim())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A password kept for one server, user or encrypted connection is no other's.
    #[test]
    fn a_password_is_kept_for_where_it_was_given() {
        let d = LdapDirectory {
            id: "ldap-1".into(),
            server: ServerConfig { host: "ldap.example.org".into(), port: LDAPS_PORT, security: Security::Tls },
            user: "riley".into(),
            ..Default::default()
        };
        let mut other = d.clone();
        other.server.host = "ldap.example.com".into();
        assert_ne!(d.secret_name(), other.secret_name());
        let mut other = d.clone();
        other.user = "morgan".into();
        assert_ne!(d.secret_name(), other.secret_name());
        let mut other = d.clone();
        other.server.security = Security::None;
        assert_ne!(d.secret_name(), other.secret_name(), "never in clear by a change of encryption alone");
        let mut odd = other.clone();
        (odd.user, odd.server.security) = ("riley|clear".into(), Security::Tls);
        assert_ne!(odd.secret_name(), other.secret_name(), "nor by a name that says so");
        // Nor by a change to a sign-in that sends it.
        let mut other = d.clone();
        other.sign_in = LdapSignIn::Domain;
        assert_ne!(d.secret_name(), other.secret_name());
        // Its name, its port, STARTTLS for TLS: the same server's still.
        let mut same = d.clone();
        (same.name, same.server.port, same.server.security) = ("Office".into(), LDAP_PORT, Security::StartTls);
        same.server.host = "LDAP.example.org ".into();
        assert_eq!(d.secret_name(), same.secret_name());
    }
}
