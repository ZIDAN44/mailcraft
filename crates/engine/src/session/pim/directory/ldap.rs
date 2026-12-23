//! The user's LDAP directories (issue #536): added, changed, checked and removed here, and asked
//! with the organisation's directory whenever people are looked up ([`super`]). Each password goes
//! to the network layer, which keeps it with the others; none is kept in the settings.

use mailcraft_model::job::Secret;
use mailcraft_model::{Checked, LdapDirectory, Security};

use super::*;

/// The most directories there can be.
const DIRECTORIES_MAX: usize = 10;
/// The longest name, server, search base and user name taken, in characters.
const NAME_MAX: usize = 100;
const HOST_MAX: usize = 253;
const PLACE_MAX: usize = 1_000;
/// The longest name a password is kept under (Windows takes 513 characters, the directory's id
/// among them).
const SECRET_NAME_MAX: usize = 500;

/// Why a directory without encryption isn't asked where the organisation requires it.
pub const LDAP_ENCRYPTION_REQUIRED: &str = "your organisation requires encrypted connections: choose SSL/TLS or STARTTLS";
/// Why a directory that's signed in to isn't tried or kept without its password.
pub const LDAP_PASSWORD_NEEDED: &str = "type the directory's password";
const FULL: &str = "there are ten directories already, the most there can be: remove one first";
const USER_TOO_LONG: &str = "the user name is too long for its password to be kept";
/// The start of an LDAP directory's name among [`Session::address_book`]'s sources.
const SOURCE: &str = "directory:";

/// A check asked for, and how it went: `None` while the directory is being tried.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LdapCheck {
    pub check: u64,
    pub result: Option<Checked>,
    /// Someone was found there.
    pub found: bool,
}

impl Session {
    /// The user's LDAP directories, as they were added. None in a browser, which can't connect
    /// to one.
    pub fn ldap_directories(&self) -> &[LdapDirectory] {
        if self.jmap_only { &[] } else { &self.prefs.ldap_directories }
    }

    /// One of them, by its id, or its name in any letters.
    pub fn ldap_directory(&self, which: &str) -> Option<&LdapDirectory> {
        let (all, w) = (self.ldap_directories(), which.trim());
        all.iter().find(|d| d.id == w).or_else(|| all.iter().find(|d| d.name.eq_ignore_ascii_case(w)))
    }

    /// Why the organisation doesn't let `d` be asked. `None`: it does.
    pub fn org_refuses_ldap(&self, d: &LdapDirectory) -> Option<&'static str> {
        (self.org.require_encryption && d.server.security == Security::None).then_some(LDAP_ENCRYPTION_REQUIRED)
    }

    /// The ids of the LDAP directories asked about people.
    pub(super) fn ldap_asked(&self) -> Vec<String> {
        self.ldap_directories().iter().filter(|d| self.org_refuses_ldap(d).is_none()).map(|d| d.id.clone()).collect()
    }

    /// Whether what directory `id` answers can have been changed on its way: it's asked without
    /// encryption, so who it names isn't taken for someone the user knows.
    pub(crate) fn directory_in_clear(&self, id: &str) -> bool {
        self.ldap_directory(id).is_some_and(|d| d.id == id && d.server.security == Security::None)
    }

    /// The LDAP directories as Select Names lists them: (source, name).
    pub fn ldap_books(&self) -> Vec<(String, String)> {
        let asked = self.ldap_asked();
        self.ldap_directories().iter().filter(|d| asked.contains(&d.id)).map(|d| (format!("{SOURCE}{}", d.id), d.name.clone())).collect()
    }

    /// Whether an address book's source ([`Session::address_book`]) is there to open.
    pub fn has_address_book(&self, source: &str) -> bool {
        match source {
            "all" | "people" => true,
            "directory" => !self.directory_accounts().is_empty(),
            _ => self.address_books().iter().any(|(b, _, _)| b == source) || self.ldap_books().iter().any(|(b, _)| b == source),
        }
    }

    /// Which directories an address book's source asks: every one for everyone's, the
    /// organisation's for `directory`, an LDAP one for its own; `None` for contacts alone.
    pub(in crate::session) fn directories_of(&self, source: &str) -> Option<Vec<String>> {
        match source {
            "directory" => Some(self.directory_accounts()),
            _ if source == "people" || source.starts_with("book:") => None,
            _ => Some(match source.strip_prefix(SOURCE) {
                Some(id) => self.ldap_asked().into_iter().filter(|d| d == id).collect(),
                None => self.directories(),
            }),
        }
    }

    /// The directory `ldap.add`, `ldap.update` and `ldap.check` with `v` make: the one named in it
    /// with what's given changed, or a new one. An agent's question names it too.
    pub fn ldap_from(&self, v: &serde_json::Value) -> Result<LdapDirectory, CmdError> {
        use crate::p;
        let bad = |why: String| Err(CmdError::Params(why));
        let mut d = match p::str(v, "directory") {
            Some(which) => self.ldap_directory(which).cloned().ok_or_else(|| no_such(which))?,
            None if self.prefs.ldap_directories.len() >= DIRECTORIES_MAX => return bad(FULL.into()),
            None => LdapDirectory { id: self.new_ldap_id(), ..LdapDirectory::default() },
        };
        let text = |k: &str, max: usize| match p::str(v, k).map(str::trim) {
            Some(t) if t.chars().count() > max || t.contains(char::is_control) => Err(CmdError::Params(format!("`{k}` can't be read"))),
            t => Ok(t.map(str::to_string)),
        };
        if let Some(security) = p::str(v, "security") {
            let security = Security::from_code(security).ok_or_else(|| CmdError::Params(format!("security: unknown `{security}`")))?;
            // The usual port goes with it, unless one is given.
            if security != d.server.security || d.server.port == 0 {
                d.server.port = LdapDirectory::port_for(security);
            }
            d.server.security = security;
        }
        if let Some(port) = p::u64(v, "port") {
            d.server.port = match u16::try_from(port) {
                Ok(p) if p > 0 => p,
                _ => return bad(format!("port: {port} is not a port")),
            };
        } else if d.server.port == 0 {
            d.server.port = LdapDirectory::port_for(d.server.security);
        }
        if let Some(host) = text("host", HOST_MAX)? {
            // One named after its server is named after the new one.
            if d.name == d.server.host {
                d.name.clear();
            }
            d.server.host = host;
        }
        let host = &d.server.host;
        // One colon is a port's (an IPv6 address has more).
        if host.is_empty() || host.contains(|c: char| c.is_whitespace() || matches!(c, '/' | '|')) || host.matches(':').count() == 1 {
            return bad("give the server's name alone, such as ldap.example.org".into());
        }
        if let Some(base) = text("base", PLACE_MAX)? {
            d.base = base;
        }
        if let Some(user) = text("user", PLACE_MAX)? {
            d.user = user;
        }
        if d.secret_name().encode_utf16().count() > SECRET_NAME_MAX {
            return bad(USER_TOO_LONG.into());
        }
        if let Some(name) = text("name", NAME_MAX)? {
            d.name = name;
        }
        if d.name.is_empty() {
            d.name.clone_from(&d.server.host);
        }
        if let Some(why) = self.org_refuses_ldap(&d) {
            return bad(why.into());
        }
        Ok(d)
    }

    /// Add `d` with its password, or put it in the place of the one with its id.
    pub(crate) fn keep_ldap(&mut self, d: LdapDirectory, password: Option<&str>) -> CmdResult {
        let password = password.filter(|p| !p.is_empty() && !d.anonymous());
        let before = self.prefs.ldap_directories.iter().find(|x| x.id == d.id).cloned();
        if password.is_none() && self.ldap_needs_password(&d) {
            return Err(CmdError::Params(LDAP_PASSWORD_NEEDED.into()));
        }
        self.directory.ldap_made = self.directory.ldap_made.max(number(&d.id));
        let all = &mut self.prefs.ldap_directories;
        match all.iter_mut().find(|x| x.id == d.id) {
            Some(x) => *x = d.clone(),
            None => all.push(d.clone()),
        }
        if let Some(old) = before.filter(|b| b.secret_name() != d.secret_name()) {
            self.jobs.push(Job::LdapPassword { directory: old, password: Some(Secret::default()), remember: None });
        }
        if let Some(p) = password {
            self.jobs.push(Job::LdapPassword { directory: d.clone(), password: Some(Secret(p.to_string())), remember: None });
        }
        self.forget_answers(&d.id);
        Ok(serde_json::json!({"directory": d.id}))
    }

    /// Whether `d`, as it would be kept, needs its password typed: it signs in, and none was
    /// given for that server, user name and encryption.
    pub fn ldap_needs_password(&self, d: &LdapDirectory) -> bool {
        let kept = self.prefs.ldap_directories.iter().any(|x| x.id == d.id && !x.anonymous() && x.secret_name() == d.secret_name());
        !d.anonymous() && !kept
    }

    /// Remove a directory, its password forgotten.
    pub(crate) fn remove_ldap(&mut self, which: &str) -> CmdResult {
        let d = self.ldap_directory(which).cloned().ok_or_else(|| no_such(which))?;
        self.prefs.ldap_directories.retain(|x| x.id != d.id);
        // The address book that opened with it opens with everyone.
        if self.prefs.address_book == format!("{SOURCE}{}", d.id) {
            self.prefs.address_book = "all".into();
        }
        self.forget_answers(&d.id);
        self.jobs.push(Job::LdapPassword { directory: d.clone(), password: Some(Secret::default()), remember: None });
        Ok(serde_json::json!({"removed": d.id}))
    }

    /// Check a directory with `password` (`None`: the one kept for it): the number the answer
    /// comes with. An earlier check still under way is no longer heard.
    pub(crate) fn check_ldap(&mut self, d: LdapDirectory, password: Option<&str>) -> CmdResult {
        let password = password.filter(|p| !p.is_empty());
        if password.is_none() && self.ldap_needs_password(&d) {
            return Err(CmdError::Params(LDAP_PASSWORD_NEEDED.into()));
        }
        self.checks = self.checks.wrapping_add(1);
        let check = self.checks;
        self.directory.check = Some(LdapCheck { check, ..LdapCheck::default() });
        self.jobs.push(Job::CheckLdap { check, directory: d, password: password.map(|p| Secret(p.to_string())) });
        Ok(serde_json::json!({"check": check}))
    }

    /// The latest check of a directory.
    pub fn ldap_check(&self) -> Option<&LdapCheck> {
        self.directory.check.as_ref()
    }

    /// How check `check` went, kept when it's the latest.
    pub(crate) fn ldap_checked(&mut self, check: u64, result: Checked, found: bool) {
        if let Some(c) = self.directory.check.as_mut().filter(|c| c.check == check) {
            (c.result, c.found) = (Some(result), found);
        }
    }

    /// An id no directory has, nor one removed since the start had: what that one still answers
    /// isn't the new one's.
    fn new_ldap_id(&self) -> String {
        let last = self.prefs.ldap_directories.iter().map(|d| number(&d.id)).max().unwrap_or(0).max(self.directory.ldap_made);
        format!("ldap-{}", last.saturating_add(1))
    }

    /// Forget what a directory answered as it was, and was still being asked: its people's jobs
    /// too.
    fn forget_answers(&mut self, id: &str) {
        let Directory { answers, details, .. } = &mut self.directory;
        answers.retain(|(d, _), a| {
            if d == id {
                for p in &a.people {
                    details.remove(&p.email.to_lowercase());
                }
            }
            d != id
        });
        self.directory.rev = self.directory.rev.wrapping_add(1);
    }
}

/// The number in a directory's id.
fn number(id: &str) -> u32 {
    id.strip_prefix("ldap-").and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn no_such(which: &str) -> CmdError {
    CmdError::Params(format!("no directory `{}`", which.chars().take(100).collect::<String>()))
}
