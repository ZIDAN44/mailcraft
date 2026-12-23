//! The LDAP directories a profile gives (issue #536): a list, each with its server. One that
//! can't be read is left out whole and said: asked otherwise than the organisation meant, it could
//! find those its filter leaves out, or be signed in to in clear.

use mailcraft_model::{LdapDirectory, LdapFilter, LdapSignIn, Security, ServerConfig};

use super::*;

/// The most directories a profile gives, and the most servers one may send on to.
const DIRECTORIES_MAX: usize = 20;
const OTHERS_MAX: usize = 8;
/// The longest search base and user name.
const PLACE_MAX: usize = 400;

pub(super) fn read(v: &Value, at: &str, domains: &[String], ignored: &mut Vec<String>) -> Vec<GivenDirectory> {
    let Some(list) = v.as_array() else {
        note(ignored, format!("{at}: not a list"));
        return Vec::new();
    };
    if list.len() > DIRECTORIES_MAX {
        note(ignored, format!("{at}: more than {DIRECTORIES_MAX}, the rest left out"));
    }
    let one = |(i, d): (usize, &Value)| {
        let here = format!("{at}[{i}]");
        match d.as_object() {
            Some(d) => directory(d, &here, domains, ignored),
            None => {
                note(ignored, format!("{here}: not an object"));
                None
            }
        }
    };
    list.iter().take(DIRECTORIES_MAX).enumerate().filter_map(one).collect()
}

fn server_of(v: &Value, at: &str, usual: (u16, &str), ignored: &mut Vec<String>) -> Option<ServerConfig> {
    let s = server(v, at, usual, ignored)?;
    Some(ServerConfig { host: s.host, port: s.port, security: Security::from_code(&s.security)? })
}

fn directory(o: &serde_json::Map<String, Value>, at: &str, domains: &[String], ignored: &mut Vec<String>) -> Option<GivenDirectory> {
    for k in o.keys() {
        match k.as_str() {
            "name" | "server" | "base" | "user" | "signIn" | "filter" | "others" => {}
            "password" => note(ignored, format!("{at}.password: a profile never gives a password; each person types theirs")),
            _ => note(ignored, format!("{at}.{k}: not a directory's setting")),
        }
    }
    let Some(server) = o.get("server").and_then(|s| server_of(s, &format!("{at}.server"), (636, "tls"), ignored)) else {
        note(ignored, format!("{at}: left out, without its server"));
        return None;
    };
    let sign_in = match o.get("signIn").map(|s| s.as_str().and_then(LdapSignIn::from_code)) {
        None => LdapSignIn::Password,
        Some(Some(s)) => s,
        Some(None) => {
            note(ignored, format!("{at}: left out, its signIn isn't `password`, `domain` or `certificate`"));
            return None;
        }
    };
    if sign_in == LdapSignIn::Certificate && server.security == Security::None {
        note(ignored, format!("{at}: left out, a certificate signs in only over an encrypted connection"));
        return None;
    }
    let filter = text(o.get("filter"), &format!("{at}.filter"), usize::MAX, ignored).unwrap_or_default();
    if o.get("filter").is_some_and(|f| !f.is_string()) || !filter.is_empty() && LdapFilter::parse(&filter).is_err() {
        note(ignored, format!("{at}: left out, its filter can't be read"));
        return None;
    }
    let mut others = Vec::new();
    match o.get("others").map(Value::as_array) {
        None => {}
        Some(None) => note(ignored, format!("{at}.others: not a list")),
        Some(Some(list)) => {
            for (i, v) in list.iter().take(OTHERS_MAX).enumerate() {
                let here = format!("{at}.others[{i}]");
                match other_of(v, &here, &server, ignored) {
                    // Signed in to as the first is: never with less encryption.
                    Some(s) if s.security == Security::None && server.security != Security::None => {
                        note(ignored, format!("{here}: without encryption"))
                    }
                    Some(s) => others.push(s),
                    None => {}
                }
            }
        }
    }
    let user = text(o.get("user"), &format!("{at}.user"), PLACE_MAX, ignored).filter(|_| sign_in != LdapSignIn::Certificate);
    let signs_in = o.contains_key("signIn") || user.is_some();
    Some(GivenDirectory {
        id: String::new(),
        name: text(o.get("name"), &format!("{at}.name"), 100, ignored).unwrap_or_else(|| server.host.clone()),
        base: text(o.get("base"), &format!("{at}.base"), PLACE_MAX, ignored).unwrap_or_default(),
        user: user.unwrap_or_default(),
        server,
        sign_in,
        signs_in,
        filter,
        others,
        domains: domains.to_vec(),
    })
}

/// Another server of the directory whose first is `first`. One that doesn't say its encryption is
/// reached as the first is: the plain port has its encrypted twin where the first has TLS, as in
/// the names a directory gives, which this is to match (`net`'s `ldap/servers.rs`), and port 636 is
/// always encrypted.
fn other_of(v: &Value, at: &str, first: &ServerConfig, ignored: &mut Vec<String>) -> Option<ServerConfig> {
    let mut s = server_of(v, at, (LdapDirectory::port_for(first.security), first.security.code()), ignored)?;
    let said = match v {
        Value::String(s) => s.trim().splitn(3, ':').count() > 2,
        v => v.get("security").is_some_and(Value::is_string),
    };
    let (plain, tls) = (LdapDirectory::port_for(Security::None), LdapDirectory::port_for(Security::Tls));
    if !said && s.port != tls {
        s.security = first.security;
        if s.security == Security::Tls && s.port == plain {
            s.port = tls;
        }
    }
    Some(s)
}

/// Give each its id: its server's name, and a number where several have the same.
pub(super) fn name_each(o: &mut Organisation) {
    let mut seen: Vec<String> = Vec::new();
    for d in std::iter::once(&mut o.top).chain(&mut o.profiles).flat_map(|p| &mut p.directories) {
        let first = format!("ldap-org-{}", d.server.host);
        // A server's own name may end in a number too.
        let mut ids = std::iter::once(first.clone()).chain((2u32..).map(|n| format!("{first}-{n}")));
        d.id = ids.find(|id| !seen.contains(id)).unwrap_or(first);
        seen.push(d.id.clone());
    }
}
