//! The site that serves MailCraft in the browser and signs people in itself, an identity
//! provider in front of it (issue #457): its profile (`mailcraft-profile.json` beside the page,
//! an organisation's profile as the desktop app reads one), who signed in there, and the account
//! that is theirs, set up with nothing to type and signed in to through the site.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::rc::Rc;

use mailcraft_engine::model::AccountConfig;
use mailcraft_engine::policy::{SiteAccount, SiteAuth};
use serde_json::Value;

use crate::origin::origin_of;

#[cfg(target_arch = "wasm32")]
mod reading;
#[cfg(target_arch = "wasm32")]
pub use reading::{read, token};

/// The site's profile, beside the page.
pub const PROFILE: &str = "mailcraft-profile.json";

/// Who signed in to the site.
#[derive(Clone, Debug, PartialEq)]
pub struct Who {
    pub email: String,
    pub name: String,
}

/// The site's account's sign-in, as the backend connects it: the account it's for (by its JMAP
/// address and its address), how it signs in, and the origins the site's cookies go to (the
/// page's, and those of the addresses the profile names).
#[derive(Clone, Debug)]
pub struct SiteSignIn {
    pub jmap: String,
    pub email: String,
    pub auth: SiteAuth,
    pub origins: Rc<[String]>,
}

impl SiteSignIn {
    pub fn new(site: &SiteAccount, who: &Who, origins: Rc<[String]>) -> SiteSignIn {
        SiteSignIn { jmap: site.jmap.clone(), email: who.email.clone(), auth: site.auth.clone(), origins }
    }

    /// Whether `config` is the account it's for: an account of another address with the same
    /// server (someone else who signed in on this browser before) signs in as ever.
    pub fn is_for(&self, config: &AccountConfig) -> bool {
        config.jmap.as_deref().is_some_and(|j| same_address(j, &self.jmap)) && config.email.eq_ignore_ascii_case(&self.email)
    }
}

/// The origins the site's sign-in goes to: the page's (`page`), and those of the addresses the
/// profile names for its account. Nowhere else, whatever the JMAP session names.
pub fn origins(site: &SiteAccount, page: &str) -> Rc<[String]> {
    let token = match &site.auth {
        SiteAuth::Bearer(t) => Some(t.as_str()),
        SiteAuth::Session => None,
    };
    let mut all: Vec<String> = Vec::new();
    for o in [Some(page), Some(site.jmap.as_str()), site.user.as_deref(), token].into_iter().flatten().filter_map(origin_of) {
        if !all.contains(&o) {
            all.push(o);
        }
    }
    all.into()
}

/// Two JMAP addresses for the same session (a slash at the end aside, the case of the scheme
/// and host aside).
fn same_address(a: &str, b: &str) -> bool {
    let a = a.trim().trim_end_matches('/');
    let b = b.trim().trim_end_matches('/');
    a == b || origin_of(a).is_some_and(|o| origin_of(b) == Some(o.clone()) && a.get(o.len()..) == b.get(o.len()..))
}

/// Who the answer of the site's `user` address names (`{"email", "name"}`; `mail` or
/// `preferred_username` taken for the address too, as identity providers name it).
pub fn who_from(v: &Value) -> Option<Who> {
    let email = ["email", "mail", "preferred_username"].iter().find_map(|k| v.get(*k).and_then(Value::as_str).filter(|e| address(e)))?;
    let name = v.get("name").and_then(Value::as_str).unwrap_or_default();
    Some(Who { email: email.trim().to_string(), name: name.trim().chars().filter(|c| !c.is_control()).take(200).collect() })
}

/// Who a JMAP session's user name says, when it's an address.
pub fn who_named(username: &str) -> Option<Who> {
    address(username).then(|| Who { email: username.trim().to_string(), name: String::new() })
}

fn address(s: &str) -> bool {
    s.len() <= 320 && mailcraft_engine::model::addr::is_valid_email(s.trim())
}

/// The access token an answer from the site's `token` address holds (`access_token`, or
/// `token`), when it's one: visible characters only, as a header carries them.
pub fn token_from(v: &Value) -> Option<String> {
    let t = ["access_token", "token"].iter().find_map(|k| v.get(*k).and_then(Value::as_str))?;
    (!t.is_empty() && t.len() <= 16 << 10 && t.bytes().all(|b| b.is_ascii_graphic())).then(|| t.to_string())
}

/// What the site's account is, among the accounts kept here.
#[derive(Debug, PartialEq)]
pub enum Preset {
    /// One of them, by its id.
    Kept(String),
    /// None yet: this one, to add (boxed: an account's settings are many).
    New(Box<AccountConfig>),
}

/// The account `who` signed in to `site` is, among `accounts`.
pub fn preset<'a>(accounts: impl IntoIterator<Item = &'a AccountConfig>, site: &SiteAccount, who: &Who) -> Preset {
    let s = SiteSignIn::new(site, who, Rc::from([]));
    match accounts.into_iter().find(|a| s.is_for(a)) {
        Some(a) => Preset::Kept(a.id.clone()),
        None => Preset::New(Box::new(AccountConfig {
            name: who.name.clone(),
            email: who.email.clone(),
            username: who.email.clone(),
            jmap: Some(site.jmap.clone()),
            ..AccountConfig::default()
        })),
    }
}

#[cfg(test)]
mod tests;
