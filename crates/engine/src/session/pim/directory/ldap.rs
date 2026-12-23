//! The user's LDAP directories (issue #536): added, changed, checked and removed here, and asked
//! with the organisation's directory whenever people are looked up ([`super`]). Each password goes
//! to the network layer, which keeps it with the others; none is kept in the settings.

use mailcraft_model::job::Secret;
use mailcraft_model::{Checked, LdapDirectory, LdapFilter, LdapSignIn, Security, ServerConfig};

use super::*;

mod certificate;
mod given;

pub(super) use certificate::Chosen;

/// The most directories there can be.
const DIRECTORIES_MAX: usize = 10;
/// The longest name, server, search base and user name taken, in characters.
const NAME_MAX: usize = 100;
const HOST_MAX: usize = 253;
const PLACE_MAX: usize = 1_000;
/// The longest name a password is kept under (Windows takes 513 characters, the directory's id
/// among them).
const SECRET_NAME_MAX: usize = 500;
/// The most other servers a directory may send MailCraft on to, and the most it's said to name.
pub const LDAP_OTHERS_MAX: usize = 8;
const NAMED_MAX: usize = 16;

/// Why a directory without encryption isn't asked where the organisation requires it.
pub const LDAP_ENCRYPTION_REQUIRED: &str = "your organisation requires encrypted connections: choose SSL/TLS or STARTTLS";
/// Why a directory that's signed in to isn't tried or kept without its password.
pub const LDAP_PASSWORD_NEEDED: &str = "type the directory's password";
/// Why one signed in to with a certificate isn't tried or kept without its key.
pub const LDAP_CERTIFICATE_NEEDED: &str = "choose the certificate the directory is signed in to with";
/// Why a certificate doesn't sign in without encryption: nothing would show it.
pub const LDAP_CERTIFICATE_ENCRYPTED: &str = "a certificate signs in only over an encrypted connection: choose SSL/TLS or STARTTLS";
/// Why a sign-in isn't tried without a name: any directory's, and a Windows account's.
pub const LDAP_NAME_NEEDED: &str = "Type the user name the directory asks for";
pub const LDAP_USER_NEEDED: &str = "type the user name of your Windows account";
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
    /// The servers it named that the user hasn't allowed.
    pub others: Vec<ServerConfig>,
}

impl Session {
    /// The user's LDAP directories, as they were added. None in a browser, which can't connect
    /// to one.
    pub fn ldap_directories(&self) -> &[LdapDirectory] {
        if self.jmap_only { &[] } else { &self.prefs.ldap_directories }
    }

    /// Every one of them, then the organisation's.
    pub(super) fn ldap_all(&self) -> impl Iterator<Item = &LdapDirectory> {
        self.ldap_directories().iter().chain(self.ldap_given())
    }

    /// One of them, by its id, or its name in any letters.
    pub fn ldap_directory(&self, which: &str) -> Option<&LdapDirectory> {
        let w = which.trim();
        self.ldap_all().find(|d| d.id == w).or_else(|| self.ldap_all().find(|d| d.name.eq_ignore_ascii_case(w)))
    }

    /// Why the organisation doesn't let `d` be asked. `None`: it does.
    pub fn org_refuses_ldap(&self, d: &LdapDirectory) -> Option<&'static str> {
        (self.org.require_encryption && d.server.security == Security::None).then_some(LDAP_ENCRYPTION_REQUIRED)
    }

    /// The ids of the LDAP directories asked about people.
    pub(in crate::session) fn ldap_asked(&self) -> Vec<String> {
        // The organisation's wait for the user to sign in; the user's own say what's missing.
        let ready = |d: &&LdapDirectory| self.org_refuses_ldap(d).is_none() && !(self.ldap_is_given(&d.id) && self.ldap_needs_password(d));
        self.ldap_all().filter(ready).map(|d| d.id.clone()).collect()
    }

    /// Whether what directory `id` answers can have been changed on its way: it's asked without
    /// encryption, so who it names isn't taken for someone the user knows. A Windows sign-in seals
    /// what follows it, or isn't made.
    pub(crate) fn directory_in_clear(&self, id: &str) -> bool {
        self.ldap_all().any(|d| d.id == id && d.server.security == Security::None && d.sign_in != LdapSignIn::Domain)
    }

    /// The other servers directory `id` named that the user hasn't allowed.
    pub fn ldap_named(&self, id: &str) -> &[ServerConfig] {
        self.directory.ldap_named.get(id).map_or(&[], Vec::as_slice)
    }

    /// Directory `id` named these: told of where it's set up, for the user to allow or not.
    pub(super) fn ldap_names(&mut self, id: &str, others: Vec<ServerConfig>) {
        if others.is_empty() {
            return;
        }
        let named = self.directory.ldap_named.entry(id.to_string()).or_default();
        for o in others {
            if named.len() < NAMED_MAX && !named.contains(&o) {
                named.push(o);
            }
        }
    }

    /// The LDAP directories as Select Names lists them: (source, name).
    pub fn ldap_books(&self) -> Vec<(String, String)> {
        let asked = self.ldap_asked();
        self.ldap_all().filter(|d| asked.contains(&d.id)).map(|d| (format!("{SOURCE}{}", d.id), d.name.clone())).collect()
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
            // Those the last one sends on to are its own.
            if !d.server.host.eq_ignore_ascii_case(&host) {
                d.others.clear();
            }
            d.server.host = host;
        }
        if !a_host(&d.server.host) {
            return bad("give the server's name alone, such as ldap.example.org".into());
        }
        if let Some(others) = v.get("others").filter(|o| !o.is_null()) {
            let read: Option<Vec<ServerConfig>> = serde_json::from_value(others.clone()).ok();
            d.others = match read {
                Some(all)
                    if all.len() <= LDAP_OTHERS_MAX && all.iter().all(|o| a_host(&o.host) && o.host.chars().count() <= HOST_MAX && o.port > 0) =>
                {
                    all
                }
                _ => return bad(format!("others: at most {LDAP_OTHERS_MAX}, each {{\"host\", \"port\", \"security\"}}")),
            };
        }
        // The sign-in goes to them as it does here: never with less encryption.
        if d.server.security != Security::None {
            d.others.retain(|o| o.security != Security::None);
        }
        if let Some(how) = p::str(v, "signIn") {
            d.sign_in = LdapSignIn::from_code(how).ok_or_else(|| CmdError::Params(format!("signIn: unknown `{how}`")))?;
        }
        if let Some(filter) = text("filter", mailcraft_model::FILTER_MAX)? {
            if !filter.is_empty() {
                LdapFilter::parse(&filter).map_err(|e| CmdError::Params(e.to_string()))?;
            }
            d.filter = filter;
        }
        if let Some(base) = text("base", PLACE_MAX)? {
            d.base = base;
        }
        if let Some(user) = text("user", PLACE_MAX)? {
            d.user = user;
        }
        self.with_certificate(&mut d, p::str(v, "certificate"))?;
        if d.sign_in == LdapSignIn::Domain && d.user.is_empty() && !self.ldap_is_given(&d.id) {
            return bad(LDAP_USER_NEEDED.into());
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
        self.ldap_as_given(&d)?;
        Ok(d)
    }

    /// What signs in to `d`: the password given, or the certificate chosen for it. `None`: what's
    /// kept for it does, or there's no sign-in; an error when it needs one.
    fn ldap_secret(&self, d: &LdapDirectory, password: Option<&str>) -> Result<Option<Secret>, CmdError> {
        let secret = match d.sign_in {
            _ if d.anonymous() => None,
            LdapSignIn::Certificate => self.chosen_key(d),
            _ => password.filter(|p| !p.is_empty()).map(|p| Secret(p.to_string())),
        };
        if secret.is_none() && self.ldap_needs_password(d) {
            let needed = if d.sign_in == LdapSignIn::Certificate { LDAP_CERTIFICATE_NEEDED } else { LDAP_PASSWORD_NEEDED };
            return Err(CmdError::Params(needed.into()));
        }
        Ok(secret)
    }

    /// Add `d` with its password, or put it in the place of the one with its id. `remember`, on
    /// a portable copy: whether the password is kept on this computer past this run (`None`: as
    /// before).
    pub(crate) fn keep_ldap(&mut self, d: LdapDirectory, password: Option<&str>, remember: Option<bool>) -> CmdResult {
        let secret = self.ldap_secret(&d, password)?;
        let remember = remember.filter(|_| self.portable && !d.anonymous());
        self.directory.ldap_made = self.directory.ldap_made.max(number(&d.id));
        let given = self.ldap_is_given(&d.id);
        let all = if given { &mut self.prefs.ldap_signed_in } else { &mut self.prefs.ldap_directories };
        let before = match all.iter_mut().find(|x| x.id == d.id) {
            Some(x) => Some(std::mem::replace(x, d.clone())),
            None => {
                all.push(d.clone());
                None
            }
        };
        if let Some(old) = before.filter(|b| b.secret_name() != d.secret_name()) {
            self.forget_ldap_password(old);
        }
        match remember {
            Some(true) => {
                self.remembered.insert(d.id.clone());
            }
            Some(false) => {
                self.remembered.remove(&d.id);
            }
            None => {}
        }
        if secret.is_some() || remember.is_some() {
            self.jobs.push(Job::LdapPassword { directory: d.clone(), password: secret, remember });
        }
        // Kept now: its key, and its card's PIN, aren't held here any longer.
        if d.certificate.is_some() && d.certificate.as_ref() == self.ldap_chosen() {
            self.directory.ldap_certificate = None;
        }
        self.forget_answers(&d.id);
        if given {
            self.refresh_given_ldap();
        }
        // Someone it knows may be the user, for their organisation's signature.
        self.ask_own_details();
        Ok(serde_json::json!({"directory": d.id}))
    }

    /// Its password is forgotten, another to be given for it.
    fn forget_ldap_password(&mut self, directory: LdapDirectory) {
        self.jobs.push(Job::LdapPassword { directory, password: Some(Secret::default()), remember: None });
    }

    /// Its password is forgotten, and that a portable copy was to keep it: the next one given is
    /// asked about anew.
    fn leave_ldap(&mut self, directory: LdapDirectory) {
        self.remembered.remove(&directory.id);
        let remember = self.portable.then_some(false);
        self.jobs.push(Job::LdapPassword { directory, password: Some(Secret::default()), remember });
    }

    /// Whether `d`, as it would be kept, needs its password typed, or its certificate chosen: it
    /// signs in, and none was given for that server, user name and encryption.
    pub fn ldap_needs_password(&self, d: &LdapDirectory) -> bool {
        // The organisation says it's signed in to: not asked without.
        if d.user.is_empty() && self.ldap_user_is_theirs(&d.id) {
            return true;
        }
        let mut all = self.prefs.ldap_directories.iter().chain(&self.prefs.ldap_signed_in);
        !d.anonymous() && !all.any(|x| x.id == d.id && !x.anonymous() && x.secret_name() == d.secret_name())
    }

    /// Remove a directory, its password forgotten; the organisation's is signed out of.
    pub(crate) fn remove_ldap(&mut self, which: &str) -> CmdResult {
        let d = self.ldap_directory(which).cloned().ok_or_else(|| no_such(which))?;
        if self.ldap_is_given(&d.id) {
            return self.sign_out_of_given(&d.id);
        }
        self.prefs.ldap_directories.retain(|x| x.id != d.id);
        // The address book that opened with it opens with everyone.
        if self.prefs.address_book == format!("{SOURCE}{}", d.id) {
            self.prefs.address_book = "all".into();
        }
        self.forget_answers(&d.id);
        self.leave_ldap(d.clone());
        Ok(serde_json::json!({"removed": d.id}))
    }

    /// Check a directory with `password` (`None`: the one kept for it): the number the answer
    /// comes with. An earlier check still under way is no longer heard.
    pub(crate) fn check_ldap(&mut self, d: LdapDirectory, password: Option<&str>) -> CmdResult {
        let password = self.ldap_secret(&d, password)?;
        self.checks = self.checks.wrapping_add(1);
        let check = self.checks;
        self.directory.check = Some(LdapCheck { check, ..LdapCheck::default() });
        self.jobs.push(Job::CheckLdap { check, directory: d, password });
        Ok(serde_json::json!({"check": check}))
    }

    /// The latest check of a directory.
    pub fn ldap_check(&self) -> Option<&LdapCheck> {
        self.directory.check.as_ref()
    }

    /// How check `check` went, kept when it's the latest.
    pub(crate) fn ldap_checked(&mut self, check: u64, result: Checked, found: bool, others: Vec<ServerConfig>) {
        if let Some(c) = self.directory.check.as_mut().filter(|c| c.check == check) {
            (c.result, c.found, c.others) = (Some(result), found, others);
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
        self.directory.ldap_named.remove(id);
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

/// Whether `host` is a server's name or address alone: with no name and password before it, nor a
/// port after it (one colon; an IPv6 address has more).
fn a_host(host: &str) -> bool {
    !host.is_empty()
        && !host.contains(|c: char| c.is_whitespace() || c.is_control() || matches!(c, '/' | '|' | '@'))
        && host.matches(':').count() != 1
}

/// The number in a directory's id.
fn number(id: &str) -> u32 {
    id.strip_prefix("ldap-").and_then(|n| n.parse().ok()).unwrap_or(0)
}

fn no_such(which: &str) -> CmdError {
    CmdError::Params(format!("no directory `{}`", which.chars().take(100).collect::<String>()))
}
