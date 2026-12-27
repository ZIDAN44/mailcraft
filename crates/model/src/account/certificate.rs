//! Certificates whose trust the user may decide for an account's server.

use serde::{Deserialize, Serialize};

/// Why a mail server on this computer was refused: it showed a certificate of its own, which no
/// authority vouches for and the user hasn't trusted. The refusal says these words, then the
/// server and the certificate's fingerprint.
pub const LOCAL_CERTIFICATE: &str = "the mail server on this computer uses a certificate of its own that isn't trusted yet";

/// Why a mail server elsewhere was refused (issue #105): no authority MailCraft or this computer
/// trusts vouches for its certificate, and the user hasn't trusted it.
pub const REMOTE_CERTIFICATE: &str = "no authority this computer trusts vouches for the mail server's certificate, and it isn't trusted yet";

/// Why a mail server elsewhere was refused (issue #402): its certificate is made out to other
/// names than the one the account uses, as a domain's own name for its mail service's server
/// shows, and the user hasn't trusted it.
pub const OTHER_NAMES_CERTIFICATE: &str = "the mail server's certificate is made out to other names, and it isn't trusted yet";

/// A server's certificate that no authority vouches for, as it was shown: what the user is asked
/// whether to trust, by its fingerprint, for the account.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct UntrustedCertificate {
    /// The server, as the account names it.
    pub host: String,
    /// The certificate's SHA-256 in hex: what trusting it keeps.
    pub fingerprint: String,
    /// The server isn't on this computer (one that is, a bridge to a mail service, makes its own
    /// certificate as a matter of course).
    pub remote: bool,
    /// Whom it's for (its common name), and who issued it (an authority's name, or its own).
    pub subject: String,
    pub issuer: String,
    /// The server names it's for.
    pub names: Vec<String>,
    /// Valid from and until (Unix seconds; 0 when it couldn't be read).
    pub not_before: i64,
    pub not_after: i64,
    /// It isn't made out to the server's name (`names` are others), on a server elsewhere
    /// (issue #402): trusting it trusts a certificate for other names there.
    pub other_names: bool,
    /// The connection is for CalDAV or CardDAV, not mail.
    pub dav: bool,
    /// The certificate version isn't supported by the normal verifier.
    pub unsupported_version: bool,
}

impl UntrustedCertificate {
    /// What its refusal says: why, then the server and the fingerprint.
    pub fn refusal(&self) -> String {
        let why = if self.dav {
            match (self.remote, self.other_names) {
                (_, true) => "the calendar or address book server's certificate is made out to other names, and it isn't trusted yet",
                (true, false) => "the calendar or address book server's certificate isn't trusted yet",
                (false, false) => "the calendar or address book server on this computer uses a certificate of its own that isn't trusted yet",
            }
        } else {
            match (self.remote, self.other_names) {
                (_, true) => OTHER_NAMES_CERTIFICATE,
                (true, false) => REMOTE_CERTIFICATE,
                (false, false) => LOCAL_CERTIFICATE,
            }
        };
        format!("{why} ({} {})", self.host, self.fingerprint)
    }
}
