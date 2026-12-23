//! The sign-ins that send no password (RFC 4513 §5.2): to a Windows domain's directory by
//! Kerberos, else NTLM; to one that takes Kerberos as SASL has it (RFC 4752); and with a
//! certificate of the user's own.

use std::io::{Read, Write};

use super::certificate::Asked;
use super::layer::{Layered, PIECE_MAX, Seal};
use super::{NetError, Outcome, Result, Session, ber, op, refused, said, spnego};
use crate::exchange::kerberos::{Negotiation, Service, Why};
use crate::exchange::ntlm;

/// "Who am I?" (RFC 4532).
const WHO_AM_I: &[u8] = b"1.3.6.1.4.1.4203.1.11.3";
/// More steps than any sign-in takes.
const STEPS: usize = 4;
/// A sign-in that isn't finished yet (`saslBindInProgress`).
const GO_ON: i32 = 14;
/// A kind of sign-in the server doesn't take (`authMethodNotSupported`).
pub(super) const NOT_TAKEN: i32 = 7;
/// More than Kerberos adds to a message it encrypts (RFC 4121 §4.2.4).
const KERBEROS_ADDS: usize = 128;

/// Who signs in to a domain, and to which server.
pub struct Member<'a> {
    /// `CORP\riley` or `riley@corp.example`; a bare name is one of the directory's own domain.
    pub user: &'a str,
    pub password: &'a str,
    pub host: &'a str,
    /// Where the directory is searched, which names its domain.
    pub base: &'a str,
    /// The TLS channel's binding; without TLS, what follows the sign-in is sealed.
    pub channel: Option<&'a [u8]>,
}

impl Member<'_> {
    /// The domain a name typed without one is in: the search base's (`dc=corp,dc=example`), else
    /// the server's.
    fn domain(&self) -> String {
        let parts = self.base.split(',').filter_map(|p| p.trim().split_once('=')).filter(|(k, _)| k.trim().eq_ignore_ascii_case("dc"));
        let named = parts.map(|(_, v)| v.trim()).collect::<Vec<_>>().join(".");
        if named.contains('.') { named } else { self.host.split_once('.').map(|(_, d)| d.to_string()).unwrap_or_default() }
    }
}

/// Why Kerberos didn't sign in.
enum NoKerberos {
    /// NTLM may: there's no Kerberos server, or the directory takes no Kerberos.
    AskNtlm(NetError),
    /// Nothing would, or it would count as a second wrong password.
    Stop(NetError),
}

impl From<NetError> for NoKerberos {
    fn from(e: NetError) -> NoKerberos {
        NoKerberos::Stop(e)
    }
}

/// What's chosen of what a server `offer`s to protect the connection with once signed in (RFC
/// 4752 §3.1: the kinds it has, then the longest message it takes): the answer to it, and how
/// much is encrypted at a time, or none inside `tls` (Active Directory takes no encryption inside
/// another).
fn protection(offer: &[u8], tls: bool) -> Result<([u8; 4], Option<usize>)> {
    let &[kinds, a, b, c] = offer else { return Err(NetError::Protocol("the directory's sign-in couldn't be read".into())) };
    if tls && kinds & 1 != 0 {
        return Ok(([1, 0, 0, 0], None));
    }
    if tls && kinds & 4 == 0 {
        return Err(NetError::Auth("the directory asks for a kind of protection inside TLS that MailCraft doesn't have".into()));
    }
    if kinds & 4 == 0 {
        return Err(NetError::Tls("the directory won't encrypt the connection after the sign-in: use SSL/TLS or STARTTLS".into()));
    }
    let most = usize::try_from(u32::from_be_bytes([0, a, b, c])).unwrap_or_default();
    let piece = most.checked_sub(KERBEROS_ADDS).filter(|n| *n > 0);
    let piece = piece.ok_or_else(|| NetError::Protocol("the directory takes no message long enough to ask it anything".into()))?;
    let [_, a, b, c] = u32::try_from(PIECE_MAX).unwrap_or_default().to_be_bytes();
    Ok(([4, a, b, c], Some(piece)))
}

impl<S: Read + Write> Session<S> {
    /// One step of a sign-in by `mechanism`: how it went, with what the server sent for it.
    fn step(&mut self, mechanism: &str, token: &[u8]) -> Result<Outcome> {
        let parts = [ber::element(ber::OCTETS, mechanism.as_bytes()), ber::element(ber::OCTETS, token)];
        let id = self.send(ber::group(op::BIND, &[ber::number(ber::INTEGER, 3), ber::element(ber::OCTETS, b""), ber::group(0xa3, &parts)]))?;
        self.answer(id, op::BIND_ANSWER)
    }

    /// Sign in with the certificate the TLS handshake showed; `first`, TLS was there from the
    /// first byte.
    pub fn sign_in_certificate(&mut self, first: bool, asked: &Asked) -> Result<()> {
        if !asked.at_all() {
            return Err(NetError::Auth(
                "the directory didn't ask for a certificate: it may take another sign-in, or a certificate only on another port".into(),
            ));
        }
        if !asked.shown() {
            return Err(NetError::Auth("the directory takes no signature this certificate's key can make: choose another certificate".into()));
        }
        // Active Directory has already signed in whoever's certificate it is on such a
        // connection, and refuses to be asked for it (MS-ADTS 5.1.1.2).
        if first && self.signed_in_as()?.is_some() {
            return Ok(());
        }
        // As whoever the certificate is: said by a name left empty. Without one, OpenLDAP only
        // asks for it.
        let o = self.step("EXTERNAL", b"")?;
        match o.code {
            0 => Ok(()),
            NOT_TAKEN => Err(refused(&o)),
            _ => Err(NetError::Auth(said("the directory took the certificate, but knows no one by it", &o))),
        }
    }

    /// Who the server says is signed in, if anyone is and it says.
    pub(super) fn signed_in_as(&mut self) -> Result<Option<String>> {
        let id = self.send(ber::group(op::EXTENDED, &[ber::element(0x80, WHO_AM_I)]))?;
        let o = self.answer(id, op::EXTENDED_ANSWER)?;
        // Nobody is an empty name, or an empty one of an entry's (RFC 4513 §5.2.1.8).
        let nobody = |who: &str| matches!(who.trim().to_ascii_lowercase().as_str(), "" | "dn:");
        Ok(Some(String::from_utf8_lossy(&o.value).into_owned()).filter(|who| o.code == 0 && !nobody(who)))
    }
}

impl<S: Read + Write> Session<Layered<S>> {
    /// Sign in as `who`, by Kerberos where its domain's server can be asked, else NTLM. The
    /// password itself is sent to neither.
    pub fn sign_in_domain(&mut self, who: &Member<'_>) -> Result<()> {
        if who.password.is_empty() {
            return Err(NetError::Auth("there's no password for it".into()));
        }
        let mut no_kerberos = None;
        // Kerberos knows a server by its name alone.
        if who.host.parse::<std::net::IpAddr>().is_err() {
            match self.kerberos(who) {
                Ok(()) => return Ok(()),
                Err(NoKerberos::Stop(e)) => return Err(e),
                Err(NoKerberos::AskNtlm(e)) => {
                    log::info!("LDAP: no sign-in by Kerberos ({}); trying NTLM", e.to_string().split(" (").next().unwrap_or_default());
                    no_kerberos = Some(e);
                }
            }
        }
        self.ntlm(who, no_kerberos.as_ref())
    }

    /// A ticket for the directory from `who`'s domain, and the first token made with it.
    fn ticket(&self, who: &Member<'_>, sealed: bool) -> std::result::Result<(Negotiation, Vec<u8>), NoKerberos> {
        let service = Service { kind: "ldap", host: who.host, binding: who.channel, sealed };
        let member = format!("x@{}", who.domain());
        Negotiation::start(who.user, &member, who.password, service).map_err(|f| match f.why {
            Why::BadPassword | Why::Refused => NoKerberos::Stop(f.error),
            Why::ClientNotFound | Why::NoKdc | Why::Other => NoKerberos::AskNtlm(f.error),
        })
    }

    fn kerberos(&mut self, who: &Member<'_>) -> std::result::Result<(), NoKerberos> {
        let (mut n, mut token) = self.ticket(who, who.channel.is_none())?;
        let mut proved = false;
        for step in 0..STEPS {
            let wrapped = if step == 0 { spnego::first(spnego::KERBEROS, &token) } else { spnego::next(&token) };
            let o = self.step("GSS-SPNEGO", &wrapped)?;
            match o.code {
                0 | GO_ON => {}
                // One outside a Windows domain may take Kerberos without Windows' wrapping.
                NOT_TAKEN if step == 0 => return self.gssapi(who),
                NOT_TAKEN | 8 | 13 => return Err(NoKerberos::Stop(refused(&o))),
                _ => return Err(NoKerberos::AskNtlm(refused(&o))),
            }
            token = Vec::new();
            let back = spnego::token(&o.value).unwrap_or_default();
            if !back.is_empty() && !proved {
                (token, proved) = n.step(back)?;
            }
            if o.code == 0 {
                if who.channel.is_none() {
                    // Its keys are only sure once the server has shown it has them too.
                    if !proved {
                        return Err(NoKerberos::Stop(NetError::Auth("the directory didn't prove it's the domain's own".into())));
                    }
                    self.seal_from_any_number(Seal::Kerberos(Box::new(n.sealed())))?;
                }
                return Ok(());
            }
        }
        Err(NoKerberos::Stop(NetError::Protocol("the sign-in went on without an end".into())))
    }

    /// Kerberos as SASL has it (RFC 4752): each proves itself to the other, then what protects the
    /// connection from there is agreed on, signed.
    fn gssapi(&mut self, who: &Member<'_>) -> std::result::Result<(), NoKerberos> {
        const GSSAPI: &str = "GSSAPI";
        // Able to sign and encrypt inside TLS too: what's agreed on is signed.
        let (mut n, token) = self.ticket(who, true)?;
        let went_on = |o: Outcome| match o.code {
            GO_ON => Ok(o.value),
            0 => Err(NoKerberos::Stop(NetError::Protocol("the directory took a sign-in that wasn't finished".into()))),
            _ => Err(NoKerberos::Stop(refused(&o))),
        };
        let back = went_on(self.step(GSSAPI, &token)?)?;
        let (token, proved) = n.step(&back)?;
        if !proved {
            return Err(NoKerberos::Stop(NetError::Auth("the directory didn't prove it's the domain's own".into())));
        }
        let offer = went_on(self.step(GSSAPI, &token)?)?;
        let mut sealed = n.sealed();
        let (answer, piece) = protection(&sealed.open_signed(&offer)?, who.channel.is_some())?;
        // As whoever the ticket is: said by no name after it.
        let answer = sealed.seal(&answer)?;
        let o = self.step(GSSAPI, &answer)?;
        if o.code != 0 {
            return Err(NoKerberos::Stop(refused(&o)));
        }
        // Its messages are numbered from its offer on, so none can be dropped unseen.
        if let Some(piece) = piece {
            self.stream.seal_pieces(Seal::Kerberos(Box::new(sealed)), piece);
        }
        Ok(())
    }

    /// `no_kerberos`: why Kerberos, tried first, didn't sign in.
    fn ntlm(&mut self, who: &Member<'_>, no_kerberos: Option<&NetError>) -> Result<()> {
        let hello = if who.channel.is_some() { ntlm::negotiate() } else { ntlm::negotiate_sealed() };
        let o = self.step("GSS-SPNEGO", &spnego::first(spnego::NTLM, &hello))?;
        if o.code == NOT_TAKEN {
            // Then it was Kerberos or nothing: what stopped that is what there is to fix.
            return Err(match no_kerberos {
                Some(e) => {
                    let why = if let NetError::Auth(why) = e { why.clone() } else { e.to_string() };
                    NetError::Auth(format!("the directory takes no Windows sign-in but Kerberos, and there was none: {why}"))
                }
                None => refused(&o),
            });
        }
        if o.code != GO_ON {
            return Err(if o.code == 0 { NetError::Protocol("the directory took a sign-in that wasn't finished".into()) } else { refused(&o) });
        }
        let challenge = spnego::token(&o.value).ok_or_else(|| NetError::Protocol("the directory's sign-in couldn't be read".into()))?;
        let kinds = spnego::kinds(spnego::NTLM);
        let (answer, seal) = match who.channel {
            Some(c) => {
                let answer = ntlm::answer(challenge, who.user, who.password, Some(&crate::stream::binding::ntlm_hash(c)))?;
                (spnego::next(&answer), None)
            }
            None => {
                let target = format!("ldap/{}", who.host.to_ascii_lowercase());
                let (answer, mut sealed) = ntlm::answer_sealed(&hello, challenge, who.user, who.password, &target)?;
                (spnego::last(&answer, &sealed.sign_kinds(&kinds)?), Some(sealed))
            }
        };
        let o = self.step("GSS-SPNEGO", &answer)?;
        if o.code != 0 {
            return Err(refused(&o));
        }
        if let Some(mut sealed) = seal {
            // A server too old to sign them hasn't checked the messages either, and one that
            // isn't the domain's can't.
            if !spnego::signature(&o.value).is_some_and(|s| sealed.signed_kinds(&kinds, s)) {
                return Err(NetError::Tls("the directory didn't prove that nobody changed the sign-in on its way: use SSL/TLS or STARTTLS".into()));
            }
            self.stream.seal(sealed);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's offered is taken where it protects the connection, and nothing less is.
    #[test]
    fn a_connection_is_protected_as_it_has_to_be() {
        // TLS is there already: nothing more, unless the server will have it.
        let mine = [4, 0x10, 0, 0];
        assert_eq!(protection(&[7, 1, 0, 0], true).unwrap(), ([1, 0, 0, 0], None));
        assert_eq!(protection(&[6, 1, 0, 0], true).unwrap(), (mine, Some(65536 - KERBEROS_ADDS)));
        assert_eq!(protection(&[1, 0, 0, 0], true).unwrap(), ([1, 0, 0, 0], None));
        assert_eq!(protection(&[3, 1, 0, 0], true).unwrap(), ([1, 0, 0, 0], None));
        assert!(matches!(protection(&[2, 1, 0, 0], true), Err(NetError::Auth(_))));
        // Without it, encrypted or not at all: signed alone could be read by anyone.
        assert_eq!(protection(&[7, 0, 0x10, 0], false).unwrap(), (mine, Some(4096 - KERBEROS_ADDS)));
        for kinds in [0, 1, 2, 3] {
            assert!(matches!(protection(&[kinds, 1, 0, 0], false), Err(NetError::Tls(_))), "{kinds}");
        }
        for odd in [&[][..], &[4], &[4, 0, 0], &[4, 0, 0, 0], &[4, 0, 0, 128], &[4, 1, 0, 0, 0]] {
            assert!(matches!(protection(odd, false), Err(NetError::Protocol(_))), "{odd:?}");
        }
    }

    #[test]
    fn a_name_without_a_domain_is_the_directorys() {
        let domain = |base, host| Member { user: "riley", password: "pw", host, base, channel: None }.domain();
        assert_eq!(domain("OU=People, DC=corp, DC=example", "dc1.other.example"), "corp.example");
        assert_eq!(domain("", "dc1.corp.example"), "corp.example");
        assert_eq!(domain("o=Studio", "server"), "");
    }
}
