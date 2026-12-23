//! The sign-ins that send no password (RFC 4513 §5.2): to a Windows domain's directory by
//! Kerberos, else NTLM, and with a certificate of the user's own.

use std::io::{Read, Write};

use super::certificate::Asked;
use super::layer::{Layered, Seal};
use super::{NetError, Outcome, Result, Session, ber, op, refused, said, spnego};
use crate::exchange::kerberos::{Negotiation, Service, Why};
use crate::exchange::ntlm;

/// "Who am I?" (RFC 4532).
const WHO_AM_I: &[u8] = b"1.3.6.1.4.1.4203.1.11.3";
/// More steps than any sign-in takes.
const STEPS: usize = 4;
/// A sign-in that isn't finished yet (`saslBindInProgress`).
const GO_ON: i32 = 14;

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

impl<S: Read + Write> Session<S> {
    /// One step of a sign-in by `mechanism`: how it went, with what the server sent for it.
    fn step(&mut self, mechanism: &str, token: &[u8]) -> Result<Outcome> {
        let parts = [ber::element(ber::OCTETS, mechanism.as_bytes()), ber::element(ber::OCTETS, token)];
        let id = self.send(ber::group(op::BIND, &[ber::number(ber::INTEGER, 3), ber::element(ber::OCTETS, b""), ber::group(0xa3, &parts)]))?;
        let o = self.answer(id, op::BIND_ANSWER)?;
        match o.code {
            7 => Err(NetError::Auth(said("the directory doesn't take this kind of sign-in", &o))),
            _ => Ok(o),
        }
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
        // Kerberos knows a server by its name alone.
        if who.host.parse::<std::net::IpAddr>().is_err() {
            match self.kerberos(who) {
                Ok(()) => return Ok(()),
                Err(NoKerberos::Stop(e)) => return Err(e),
                Err(NoKerberos::AskNtlm(e)) => {
                    log::info!("LDAP: no sign-in by Kerberos ({}); trying NTLM", e.to_string().split(" (").next().unwrap_or_default())
                }
            }
        }
        self.ntlm(who)
    }

    fn kerberos(&mut self, who: &Member<'_>) -> std::result::Result<(), NoKerberos> {
        let service = Service { kind: "ldap", host: who.host, binding: who.channel, sealed: who.channel.is_none() };
        let member = format!("x@{}", who.domain());
        let (mut n, mut token) = Negotiation::start(who.user, &member, who.password, service).map_err(|f| match f.why {
            Why::BadPassword | Why::Refused => NoKerberos::Stop(f.error),
            Why::ClientNotFound | Why::NoKdc | Why::Other => NoKerberos::AskNtlm(f.error),
        })?;
        let mut proved = false;
        for step in 0..STEPS {
            let wrapped = if step == 0 { spnego::first(spnego::KERBEROS, &token) } else { spnego::next(&token) };
            let o = self.step("GSS-SPNEGO", &wrapped)?;
            match o.code {
                0 | GO_ON => {}
                8 | 13 => return Err(NoKerberos::Stop(refused(&o))),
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

    fn ntlm(&mut self, who: &Member<'_>) -> Result<()> {
        let hello = if who.channel.is_some() { ntlm::negotiate() } else { ntlm::negotiate_sealed() };
        let o = self.step("GSS-SPNEGO", &spnego::first(spnego::NTLM, &hello))?;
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

    #[test]
    fn a_name_without_a_domain_is_the_directorys() {
        let domain = |base, host| Member { user: "riley", password: "pw", host, base, channel: None }.domain();
        assert_eq!(domain("OU=People, DC=corp, DC=example", "dc1.other.example"), "corp.example");
        assert_eq!(domain("", "dc1.corp.example"), "corp.example");
        assert_eq!(domain("o=Studio", "server"), "");
    }
}
