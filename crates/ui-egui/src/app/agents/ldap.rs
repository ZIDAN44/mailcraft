//! What an agent's question says of an LDAP directory's command (issue #536): the server as it is
//! and as it would be, whom it signs in as, and whether a password goes there: that there is one,
//! never the password itself.

use mailcraft_engine::model::{LdapDirectory, LdapSignIn};
use serde_json::Value;

use super::shown::{server_whole, whole};
use crate::*;

/// A directory line by line, whole.
fn lines(d: &LdapDirectory) -> Vec<String> {
    let none = || tl!("None").to_string();
    vec![
        tf!("Name: {name}", name = whole(&d.name)),
        tf!("Directory server: {server}", server = server_whole(&d.server)),
        tf!("Search base: {base}", base = if d.base.is_empty() { none() } else { whole(&d.base) }),
        tf!("Search filter: {filter}", filter = if d.filter.is_empty() { none() } else { whole(&d.filter) }),
        tf!("Signs in as: {user}", user = signs_in_as(d).unwrap_or_else(none)),
        tf!(
            "Other servers it asks and signs in to: {servers}",
            servers = if d.others.is_empty() { none() } else { d.others.iter().map(server_whole).collect::<Vec<_>>().join("; ") }
        ),
    ]
}

/// Who signs in, and with what, unless it's the password sent.
fn signs_in_as(d: &LdapDirectory) -> Option<String> {
    match d.sign_in {
        LdapSignIn::Password => (!d.anonymous()).then(|| whole(&d.user)),
        LdapSignIn::Domain => Some(format!("{} ({})", whole(&d.user), tl!("Windows account"))),
        LdapSignIn::Certificate => {
            let c = d.certificate.as_ref();
            Some(format!("{} ({}, {})", c.map(|c| whole(&c.name)).unwrap_or_default(), tl!("Certificate"), c.map_or("", |c| &c.fingerprint)))
        }
    }
}

/// A directory command's params (and a news feed's sign-in's) as the question's details show
/// them: its password covered.
pub(super) fn covered(command: &str, params: &Value) -> Value {
    let mut shown = params.clone();
    if (command.starts_with("ldap.") || command == "feed.signIn")
        && let Some(p) = shown.get_mut("password")
    {
        *p = Value::from("•••");
    }
    shown
}

impl MailApp {
    pub(super) fn described_ldap(&self, command: &str, params: &Value) -> Vec<String> {
        let s = self.session.as_agent();
        let named = params.get("directory").and_then(Value::as_str).and_then(|w| s.ldap_directory(w)).filter(|_| command != "ldap.add");
        match command {
            "ldap.list" => vec![tl!("Shows the agent your directories: their servers, and whom each is signed in to as").to_string()],
            "ldap.certificate" => match params.get("path").and_then(Value::as_str) {
                Some(path) => vec![tf!("Reads the certificate and its key in {file}, to sign in to a directory with", file = whole(path))],
                None => {
                    let found =
                        params.get("held").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).and_then(|i| s.card_search().info(i));
                    vec![tf!("Certificate: {name}", name = found.map(|c| whole(&c.name)).unwrap_or_default())]
                }
            },
            "ldap.remove" => {
                let mut out = named.map(lines).unwrap_or_default();
                out.push(if named.is_some_and(|d| s.ldap_is_given(&d.id)) {
                    tl!("Signs out of the directory, and forgets its password").to_string()
                } else {
                    tl!("Removes the directory, and forgets its password").to_string()
                });
                out
            }
            "ldap.add" | "ldap.update" | "ldap.check" => {
                // As the run makes it.
                let Ok(d) = s.ldap_from(params) else { return Vec::new() };
                let now = lines(&d);
                let mut out: Vec<String> = match named {
                    Some(old) => lines(old)
                        .into_iter()
                        .zip(now)
                        .filter(|(was, now)| was != now)
                        .flat_map(|(was, now)| [tf!("Was: {text}", text = was), tf!("Now: {text}", text = now)])
                        .collect(),
                    None => now,
                };
                if let Some(old) = named {
                    out.insert(0, tf!("Directory: {name}", name = whole(&old.name)));
                }
                let given = params.get("password").and_then(Value::as_str).is_some_and(|p| !p.is_empty());
                // Every server it's signed in to, whether or not that's what changes.
                let to = std::iter::once(&d.server).chain(&d.others).map(|o| whole(&o.host)).collect::<Vec<_>>().join(", ");
                if let Some(c) = d.certificate.as_ref().filter(|_| d.sign_in == LdapSignIn::Certificate) {
                    out.push(tf!("The certificate {name} is shown to {server}", name = whole(&c.name), server = to));
                } else if given {
                    // Kept in place of the one it has, where it has one.
                    out.push(tf!("A new password goes to {server}", server = to));
                } else if !d.anonymous() && !s.ldap_needs_password(&d) {
                    out.push(tf!("The password it has goes to {server}", server = to));
                }
                out
            }
            _ => Vec::new(),
        }
    }
}
