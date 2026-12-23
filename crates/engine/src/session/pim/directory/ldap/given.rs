//! The directories an organisation's profile adds (issue #245): asked like the user's own, but
//! only the organisation changes them. A profile never has a password, so one that's signed in to
//! waits until the user has done so once, with their own.

use super::*;
use crate::policy::{GivenDirectory, domain_of};
use crate::session::BY_ORGANISATION;

/// `text` as a value in a name in a directory (RFC 4514 §2.4): an address's own characters
/// don't end it.
fn in_a_name(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (i, c) in text.char_indices() {
        if matches!(c, ',' | '+' | '"' | '\\' | '<' | '>' | ';' | '=') || i == 0 && matches!(c, '#' | ' ') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

impl Session {
    /// The organisation's LDAP directories, as they're asked for this user.
    pub fn ldap_given(&self) -> &[LdapDirectory] {
        if self.jmap_only { &[] } else { &self.directory.ldap_given }
    }

    /// Whether directory `id` is the organisation's.
    pub fn ldap_is_given(&self, id: &str) -> bool {
        self.ldap_given().iter().any(|d| d.id == id)
    }

    /// The user signed in to the organisation's directory `id`.
    pub fn ldap_signed_in(&self, id: &str) -> bool {
        self.ldap_is_given(id) && self.prefs.ldap_signed_in.iter().any(|d| d.id == id)
    }

    /// Whether the organisation leaves who signs in to its directory `id` to the user.
    pub fn ldap_user_is_theirs(&self, id: &str) -> bool {
        self.org.directories.iter().any(|g| g.id == id && g.signs_in && g.user.is_empty() && g.sign_in != LdapSignIn::Certificate)
    }

    /// The organisation's directories worked out again: once its profile is set, and as accounts
    /// come and go.
    pub(in crate::session) fn refresh_given_ldap(&mut self) {
        let now: Vec<LdapDirectory> = self.org.directories.iter().filter_map(|g| self.for_the_user(g)).collect();
        let before = std::mem::replace(&mut self.directory.ldap_given, now);
        for old in &before {
            if !self.directory.ldap_given.contains(old) {
                self.forget_answers(&old.id);
            }
        }
        if self.organisation.is_empty() {
            return;
        }
        // Taken out of the profile altogether (not only for want of an account of its domain):
        // its password goes too.
        let still = self.organisation.clone();
        let there = |id: &str| std::iter::once(&still.top).chain(&still.profiles).flat_map(|p| &p.directories).any(|g| g.id == id);
        let (stay, gone) = std::mem::take(&mut self.prefs.ldap_signed_in).into_iter().partition(|d| there(&d.id));
        self.prefs.ldap_signed_in = stay;
        for d in gone {
            self.leave_ldap(d);
        }
    }

    /// The user's account whose address signs in to `g`: in the profile's domains; at the top, in
    /// the organisation's, else their first.
    fn address_for(&self, g: &GivenDirectory) -> Option<&mailcraft_model::AccountConfig> {
        let ours = if g.domains.is_empty() { self.organisation.domains() } else { g.domains.clone() };
        let all: Vec<_> = self.mail_accounts().map(|a| &a.config).filter(|c| !c.email.trim().is_empty()).collect();
        let first = all.first().filter(|_| g.domains.is_empty());
        all.iter().find(|c| ours.contains(&domain_of(c.email.trim()))).or(first).copied()
    }

    /// The organisation's directories as `ldap.list` gives them: to an AI agent, not the address
    /// of an account kept from agents.
    pub(crate) fn ldap_given_listed(&self) -> Vec<LdapDirectory> {
        let listed = |d: &LdapDirectory| {
            let g = self.org.directories.iter().find(|g| g.id == d.id && g.user.contains('{'))?;
            let hidden = self.address_for(g).is_some_and(|c| !self.reaches(&c.id));
            hidden.then(|| LdapDirectory { user: g.user.clone(), ..d.clone() })
        };
        self.ldap_given().iter().map(|d| listed(d).unwrap_or_else(|| d.clone())).collect()
    }

    /// `g` for this user; `None` while it asks for an address of theirs and they have none.
    fn for_the_user(&self, g: &GivenDirectory) -> Option<LdapDirectory> {
        let signed_in = self.prefs.ldap_signed_in.iter().find(|d| d.id == g.id);
        let user = if g.user.is_empty() {
            signed_in.map(|d| d.user.clone()).unwrap_or_default()
        } else if g.user.contains('{') {
            let email = self.address_for(g)?.email.trim();
            let local = email.rsplit_once('@').map_or(email, |(l, _)| l);
            // In the name of an entry, unlike an address or `DOMAIN\\user`, some characters part it.
            let put = |s: &str| if g.user.contains('=') { in_a_name(s) } else { s.to_string() };
            g.user.replace("{email}", &put(email)).replace("{user}", &put(local))
        } else {
            g.user.clone()
        };
        let certificate = signed_in.filter(|_| g.sign_in == LdapSignIn::Certificate).and_then(|d| d.certificate.clone());
        Some(LdapDirectory {
            id: g.id.clone(),
            name: g.name.clone(),
            server: g.server.clone(),
            base: g.base.clone(),
            user,
            sign_in: g.sign_in,
            certificate,
            filter: g.filter.clone(),
            others: g.others.clone(),
        })
    }

    /// Refuse a change to the organisation's directory `d` other than who signs in, where that's
    /// the user's to say.
    pub(super) fn ldap_as_given(&self, d: &LdapDirectory) -> Result<(), CmdError> {
        let Some(given) = self.ldap_given().iter().find(|g| g.id == d.id) else { return Ok(()) };
        let user = if self.ldap_user_is_theirs(&d.id) { &d.user } else { &given.user };
        let theirs = LdapDirectory { user: user.clone(), certificate: d.certificate.clone(), ..given.clone() };
        if theirs != *d {
            return Err(CmdError::Disabled(BY_ORGANISATION.into()));
        }
        // Left to the user, and left out.
        if self.ldap_user_is_theirs(&d.id) && d.user.is_empty() {
            let needed = if d.sign_in == LdapSignIn::Domain { LDAP_USER_NEEDED } else { LDAP_NAME_NEEDED };
            return Err(CmdError::Params(needed.into()));
        }
        Ok(())
    }

    /// Forget how the user signed in to the organisation's directory `id`.
    pub(super) fn sign_out_of_given(&mut self, id: &str) -> CmdResult {
        let Some(at) = self.prefs.ldap_signed_in.iter().position(|d| d.id == id) else {
            return Err(CmdError::Disabled(BY_ORGANISATION.into()));
        };
        let d = self.prefs.ldap_signed_in.remove(at);
        self.forget_answers(&d.id);
        self.leave_ldap(d);
        self.refresh_given_ldap();
        Ok(serde_json::json!({"signedOut": id}))
    }
}
