//! A directory kept on several servers (RFC 4511 §4.1.10, §4.5.3): each names the others to go
//! on asking. Only those the user has allowed are asked, and signed in to; the rest are told of,
//! for the user to allow or not. A server that could send MailCraft anywhere it liked would be
//! given the password there.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mailcraft_model::{DirectoryPerson, LdapDirectory, Security, ServerConfig};

use super::search::{PEOPLE_ALL, PEOPLE_MAX};
use super::{Client, Limits, Proof, Secure};
use crate::{NetError, Result, stream};

/// The most of a directory's other servers, or parts, asked for one search.
const ASKED_MAX: usize = 8;
/// The most names of servers looked at in one search, and told of.
const NAMED_MAX: usize = 64;
/// No further server is asked for a search that has taken this long.
const LONG_ENOUGH: Duration = Duration::from_secs(30);

/// A password a server refused isn't sent to it again for this long: each letter typed is a search,
/// and a few wrong passwords lock a Windows account. Long enough for a domain to forget the last
/// try, short enough for an account unlocked meanwhile.
const REFUSED_FOR: Duration = Duration::from_secs(30 * 60);

/// A server that refused the password, when, and its words.
type Refusal = (ServerConfig, Instant, String);

/// What outlives a directory's connections: the servers that refused its password, and whether
/// it's to be asked anything more.
#[derive(Clone, Debug, Default)]
pub struct Watch {
    refused: Arc<Mutex<Vec<Refusal>>>,
    /// Working offline since.
    pub offline: Arc<AtomicBool>,
    /// The directory was changed or removed since.
    pub over: Arc<AtomicBool>,
}

impl Watch {
    fn stopped(&self) -> bool {
        self.offline.load(Ordering::Relaxed) || self.over.load(Ordering::Relaxed)
    }

    /// The same password was tried again in the directory's settings, as `tried` tells: who
    /// refused it then does still, and no other.
    pub fn tried_again(&self, tried: &Watch) {
        let still = tried.refused.lock().unwrap_or_else(PoisonError::into_inner).clone();
        *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = still;
    }

    /// Connect to `d`'s server with `proof`, unless it refused that password a while ago.
    fn connect(&self, d: &LdapDirectory, proof: &Proof, limits: Limits, secure: Secure) -> Result<Client> {
        let refused = || self.refused.lock().unwrap_or_else(PoisonError::into_inner);
        let password = matches!(proof, Proof::Password(_));
        if password && let Some((_, _, words)) = refused().iter().find(|(s, at, _)| same(s, &d.server) && at.elapsed() < REFUSED_FOR) {
            return Err(NetError::Auth(words.clone()));
        }
        let r = Client::open_with(d, proof, limits, secure);
        let mut all = refused();
        all.retain(|(s, _, _)| !same(s, &d.server));
        if let Err(e @ NetError::Auth(words)) = &r
            && password
            && super::wrong_password(e)
        {
            all.push((d.server.clone(), Instant::now(), words.clone()));
        }
        r
    }
}

/// What a search of the directory came to.
#[derive(Debug, Default)]
pub struct Answered {
    pub people: Vec<DirectoryPerson>,
    /// There are more people than these.
    pub more: bool,
    /// The servers it named that the user hasn't allowed.
    pub others: Vec<ServerConfig>,
    /// Why servers the user allowed weren't asked to the end, each with its name.
    pub unreached: Vec<String>,
    /// The directory itself has no one there: it only names other servers, and none of them was
    /// asked.
    pub refused: Option<NetError>,
}

/// A directory, connected to and signed in to where it's asked.
pub struct Directory {
    d: LdapDirectory,
    proof: Proof,
    limits: Limits,
    secure: Secure,
    first: Client,
    others: Vec<(ServerConfig, Client)>,
    watch: Watch,
}

impl Directory {
    /// Connect to `d`, as it says, and sign in. The certificate is checked as any website's:
    /// what a mail account may trust beside that is no directory's.
    pub fn open(d: &LdapDirectory, proof: Proof, watch: &Watch) -> Result<Directory> {
        Directory::open_with(d, proof, watch, Limits::default(), stream::tls_showing)
    }

    pub(crate) fn open_with(d: &LdapDirectory, proof: Proof, watch: &Watch, limits: Limits, secure: Secure) -> Result<Directory> {
        let first = watch.connect(d, &proof, limits, secure)?;
        Ok(Directory { d: d.clone(), proof, limits, secure, first, others: Vec::new(), watch: watch.clone() })
    }

    /// Whether another search can be asked on its connection.
    pub fn usable(&mut self) -> bool {
        self.first.usable()
    }

    /// Who's found for `query` (`None`: anyone at all, for a check); `all`, as many as MailCraft
    /// shows rather than the first.
    pub fn search(&mut self, query: Option<&str>, all: bool) -> Result<Answered> {
        let began = Instant::now();
        let most = if all { PEOPLE_ALL } else { PEOPLE_MAX };
        let found = self.first.search(None, query, all)?;
        let mut answered = Answered { people: found.people, more: found.more, refused: found.elsewhere, ..Answered::default() };
        let mut addresses: HashSet<String> = answered.people.iter().map(|p| p.email.to_lowercase()).collect();
        // Where it was searched, which a server named without a place of its own is searched at
        // too: the directory's own answer where the user gave none.
        let here = LdapDirectory { base: self.first.base.clone(), ..self.d.clone() };
        let mut waiting: Vec<Named> = named(&found.named, &here);
        // Two servers naming each other would be asked for ever.
        let mut seen: Vec<Named> = vec![Named { server: here.server.clone(), base: here.base.clone() }];
        let mut asked = 0usize;
        while let Some(next) = waiting.pop() {
            if self.watch.stopped() {
                break;
            }
            // As it's to be asked, so two names for one server are asked once.
            let allowed = as_allowed(&self.d, &next.server);
            let is_allowed = allowed.is_some();
            let next = Named { server: allowed.unwrap_or(next.server), base: next.base };
            if seen.iter().any(|s| s.is(&next)) || seen.len() >= NAMED_MAX {
                continue;
            }
            seen.push(next.clone());
            let Named { server, base } = next;
            if !is_allowed {
                if !answered.others.contains(&server) {
                    answered.others.push(server);
                }
                continue;
            }
            if asked >= ASKED_MAX || began.elapsed() > LONG_ENOUGH {
                answered.unreached.push(format!("{}: not asked, as the search had taken long enough", server.host));
                continue;
            }
            asked += 1;
            match self.ask(&server, &base, query, all) {
                Ok(found) => {
                    answered.more |= found.more;
                    waiting.extend(named(&found.named, &here));
                    if found.elsewhere.is_none() {
                        answered.refused = None;
                    }
                    for p in found.people {
                        if answered.people.len() >= most {
                            answered.more = true;
                        } else if addresses.insert(p.email.to_lowercase()) {
                            answered.people.push(p);
                        }
                    }
                }
                Err(e) => answered.unreached.push(format!("{}: {e}", server.host)),
            }
        }
        Ok(answered)
    }

    /// Search one of its other servers, or another part of its own.
    fn ask(&mut self, server: &ServerConfig, base: &str, query: Option<&str>, all: bool) -> Result<super::Page> {
        if same(server, &self.d.server) {
            return self.first.search(Some(base), query, all);
        }
        let kept = self.others.iter().position(|(s, _)| s == server).map(|at| self.others.swap_remove(at).1);
        let mut client = match kept.and_then(|mut c| c.usable().then_some(c)) {
            Some(c) => c,
            None => {
                let d = LdapDirectory { server: server.clone(), ..self.d.clone() };
                self.watch.connect(&d, &self.proof, self.limits, self.secure)?
            }
        };
        let found = client.search(Some(base), query, all)?;
        self.others.push((server.clone(), client));
        Ok(found)
    }
}

/// A server named to go on asking, and where on it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Named {
    server: ServerConfig,
    base: String,
}

impl Named {
    fn is(&self, other: &Named) -> bool {
        same(&self.server, &other.server) && self.base.eq_ignore_ascii_case(&other.base)
    }
}

fn same(a: &ServerConfig, b: &ServerConfig) -> bool {
    a.host.trim().eq_ignore_ascii_case(b.host.trim()) && (a.port, a.security) == (b.port, b.security)
}

/// How the server `named` is asked, when it's `d`'s own or one the user (or their organisation)
/// allowed; `None` when it's neither. Never encrypted less than it was allowed or is named.
///
/// LDAP's two usual ports are one server's, and a name that gives no port says nothing of which
/// it answers on: it's asked where it was allowed. A port of its own is that server alone, and
/// the name says how it's encrypted there, which an entry giving only the port can't.
fn as_allowed(d: &LdapDirectory, named: &ServerConfig) -> Option<ServerConfig> {
    let usual = |s: &ServerConfig| [Security::Tls, Security::None].map(LdapDirectory::port_for).contains(&s.port);
    let here = |s: &ServerConfig| s.host.trim().eq_ignore_ascii_case(named.host.trim());
    let both_usual = |s: &ServerConfig| here(s) && usual(s) && usual(named);
    if same(&d.server, named) || both_usual(&d.server) {
        return Some(d.server.clone());
    }
    let on_its_port = d.others.iter().find(|o| here(o) && o.port == named.port);
    let allowed = on_its_port.or_else(|| d.others.iter().find(|o| both_usual(o)))?;
    let as_it_was_allowed = named.security == Security::None || usual(named) && allowed.security != Security::None;
    Some(if as_it_was_allowed { allowed.clone() } else { named.clone() })
}

fn named(urls: &[String], d: &LdapDirectory) -> Vec<Named> {
    urls.iter().filter_map(|u| read(u, d)).collect()
}

/// The server an LDAP address names (RFC 4516), as `d` is reached: never without encryption
/// where `d` has it. `None` for one that can't be read, names no server, or is of a part of
/// Active Directory that holds no people.
fn read(url: &str, d: &LdapDirectory) -> Option<Named> {
    let (scheme, rest) = url.split_once("://")?;
    let encrypted = match scheme.to_ascii_lowercase().as_str() {
        "ldap" => false,
        "ldaps" => true,
        _ => return None,
    };
    let (at, rest) = rest.split_once('/').unwrap_or((rest, ""));
    // An IPv6 address is in brackets, its colons its own.
    let (host, port) = match at.strip_prefix('[').and_then(|a| a.split_once(']')) {
        Some((host, port)) => (host.parse::<std::net::Ipv6Addr>().ok()?.to_string(), port.strip_prefix(':')),
        None => at.split_once(':').map_or((at.to_string(), None), |(h, p)| (h.to_string(), Some(p))),
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':')) {
        return None;
    }
    let port = port.filter(|p| !p.is_empty()).map(str::parse::<u16>).transpose().ok()?;
    let security = match (d.server.security, encrypted) {
        (_, true) => Security::Tls,
        // The usual port has its encrypted twin; one of its own can be asked to encrypt.
        (Security::Tls, false) if port.is_none_or(|p| p == 389) => Security::Tls,
        (Security::Tls, false) => Security::StartTls,
        (as_it_is, false) => as_it_is,
    };
    let usual = if security == Security::Tls { 636 } else { 389 };
    let port = port.filter(|p| *p != 0 && (encrypted || *p != 389)).unwrap_or(usual);
    let base = decoded(rest.split('?').next().unwrap_or_default())?;
    let no_people = ["dc=domaindnszones,", "dc=forestdnszones,", "cn=configuration,", "cn=schema,"];
    if no_people.iter().any(|p| base.to_ascii_lowercase().starts_with(p)) {
        return None;
    }
    let base = if base.is_empty() { d.base.trim().to_string() } else { base };
    Some(Named { server: ServerConfig { host, port, security }, base })
}

/// Text with its `%20`s read, on one line.
fn decoded(text: &str) -> Option<String> {
    let mut out = Vec::with_capacity(text.len());
    let mut rest = text.bytes();
    while let Some(b) = rest.next() {
        out.push(match b {
            b'%' => {
                let mut digit = || rest.next().and_then(|d| char::from(d).to_digit(16)).and_then(|d| u8::try_from(d).ok());
                (digit()? << 4) | digit()?
            }
            b => b,
        });
    }
    String::from_utf8(out).ok().filter(|s| s.len() <= 1024 && !s.chars().any(char::is_control))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn directory(security: Security) -> LdapDirectory {
        LdapDirectory {
            server: ServerConfig { host: "ldap.studio.example".into(), port: 636, security },
            base: "dc=studio".into(),
            ..Default::default()
        }
    }

    #[test]
    fn servers_are_reached_no_less_safely_than_the_one_that_names_them() {
        use Security::{None as Clear, StartTls, Tls};
        let at = |url: &str, how| read(url, &directory(how)).map(|n| (n.server.host, n.server.port, n.server.security, n.base));
        let is = |host: &str, port, how, base: &str| Some((host.to_string(), port, how, base.to_string()));
        assert_eq!(at("ldap://Oslo.studio.example/ou=Oslo,dc=studio", Tls), is("oslo.studio.example", 636, Tls, "ou=Oslo,dc=studio"));
        assert_eq!(at("ldap://oslo.studio.example:389/", Tls), is("oslo.studio.example", 636, Tls, "dc=studio"));
        assert_eq!(at("ldap://oslo.studio.example:3890", Tls), is("oslo.studio.example", 3890, StartTls, "dc=studio"));
        assert_eq!(at("ldap://oslo.studio.example/", StartTls), is("oslo.studio.example", 389, StartTls, "dc=studio"));
        assert_eq!(at("ldaps://oslo.studio.example/", StartTls), is("oslo.studio.example", 636, Tls, "dc=studio"));
        assert_eq!(at("ldap://oslo.studio.example/", Clear), is("oslo.studio.example", 389, Clear, "dc=studio"));
        assert_eq!(at("LDAPS://oslo.studio.example:1636/ou=a%20b??sub?(cn=x)", Clear), is("oslo.studio.example", 1636, Tls, "ou=a b"));
        assert_eq!(at("ldap://[2001:db8::1]:3890/", StartTls), is("2001:db8::1", 3890, StartTls, "dc=studio"));
        for odd in [
            "",
            "ldap:///dc=studio",
            "http://oslo.studio.example/",
            "ldap://riley@evil.example/",
            "ldap://oslo.studio.example:99999/",
            "ldap://oslo .example/",
            "ldap://oslo.example/%zz",
            "ldap://oslo.example/%0a",
            "ldap://[not an address]/",
            "ldap://DomainDnsZones.corp.example/DC=DomainDnsZones,DC=corp,DC=example",
            "ldap://ForestDnsZones.corp.example/DC=ForestDnsZones,DC=corp,DC=example",
            "ldap://corp.example/CN=Configuration,DC=corp,DC=example",
        ] {
            assert_eq!(at(odd, Tls), None, "{odd}");
        }
    }

    /// How the server a name reads as is asked, where `first` and `others` are the directory's.
    fn asked(first: (u16, Security), others: &[(&str, u16, Security)], url: &str) -> Option<(u16, Security)> {
        let at = |host: &str, port, security| ServerConfig { host: host.into(), port, security };
        let mut d = directory(first.1);
        d.server.port = first.0;
        d.others = others.iter().map(|(host, port, security)| at(host, *port, *security)).collect();
        as_allowed(&d, &read(url, &d).unwrap().server).map(|s| (s.port, s.security))
    }

    #[test]
    fn an_allowed_server_is_asked_as_it_was_allowed() {
        use Security::{None as Clear, StartTls, Tls};
        const DC2: &str = "dc2.example";
        // LDAP's usual ports are one server's, whichever the name reads as.
        for first in [(636, Tls), (389, StartTls), (389, Clear)] {
            for allowed in [(389, StartTls), (636, Tls)] {
                for url in ["ldap://dc2.example/", "ldap://DC2.example:389/", "ldap://dc2.example:636/", "ldaps://dc2.example/"] {
                    assert_eq!(asked(first, &[(DC2, allowed.0, allowed.1)], url), Some(allowed), "{first:?} {allowed:?} {url}");
                }
            }
            // Its own server too.
            assert_eq!(asked(first, &[], "ldaps://ldap.studio.example/"), Some(first));
        }
        // Not in clear where it's named encrypted.
        assert_eq!(asked((389, Clear), &[(DC2, 389, Clear)], "ldap://dc2.example/"), Some((389, Clear)));
        assert_eq!(asked((389, Clear), &[(DC2, 389, Clear)], "ldaps://dc2.example/"), Some((636, Tls)));
        // A port of its own is one server's alone, encrypted as the name says, but never less
        // than it was allowed.
        for first in [(636, Tls), (389, StartTls), (389, Clear)] {
            assert_eq!(asked(first, &[(DC2, 1636, StartTls)], "ldaps://dc2.example:1636/"), Some((1636, Tls)));
            assert_eq!(asked(first, &[(DC2, 1389, Tls)], "ldap://dc2.example:1389/").map(|(_, s)| s != Clear), Some(true));
            assert_eq!(asked(first, &[(DC2, 1636, Tls), (DC2, 636, Tls)], "ldaps://dc2.example:2636/"), None);
            assert_eq!(asked(first, &[(DC2, 1636, Tls)], "ldap://dc2.example/"), None);
            assert_eq!(asked(first, &[(DC2, 636, Tls)], "ldap://dc3.example/"), None);
        }
        // The one allowed on that very port before its twin.
        assert_eq!(asked((636, Tls), &[(DC2, 389, StartTls), (DC2, 636, Tls)], "ldap://dc2.example/"), Some((636, Tls)));
    }

    proptest! {
        /// Whatever a server names, it's never reached without the encryption the user chose.
        #[test]
        fn nothing_named_is_asked_in_clear(url in r"(ldap|ldaps|LDAP)://[ -~]{0,40}") {
            for how in [Security::Tls, Security::StartTls] {
                if let Some(n) = read(&url, &directory(how)) {
                    prop_assert!(n.server.security != Security::None && !n.server.host.is_empty() && n.server.port != 0);
                }
            }
        }
    }
}
