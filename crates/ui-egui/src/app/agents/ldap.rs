//! What an agent's question says of an LDAP directory's command (issue #536): the server as it is
//! and as it would be, whom it signs in as, and whether a password goes there: that there is one,
//! never the password itself.

use mailcraft_engine::model::LdapDirectory;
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
        tf!("Signs in as: {user}", user = if d.anonymous() { none() } else { whole(&d.user) }),
    ]
}

/// A directory command's params as the question's details show them: its password covered.
pub(super) fn covered(command: &str, params: &Value) -> Value {
    let mut shown = params.clone();
    if command.starts_with("ldap.")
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
            "ldap.remove" => {
                let mut out = named.map(lines).unwrap_or_default();
                out.push(tl!("Removes the directory, and forgets its password").to_string());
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
                if given {
                    // Kept in place of the one it has, where it has one.
                    out.push(tf!("A new password goes to {server}", server = whole(&d.server.host)));
                } else if !d.anonymous() && !s.ldap_needs_password(&d) {
                    out.push(tf!("The password it has goes to {server}", server = whole(&d.server.host)));
                }
                out
            }
            _ => Vec::new(),
        }
    }
}
