//! The site that serves MailCraft in the browser and signs people in itself, an identity
//! provider in front of it (issue #457): its profile (`mailcraft-profile.json` beside the page,
//! an organisation's profile as the desktop app reads one), who signed in there, and the account
//! that is theirs, set up with nothing to type and signed in to through the site.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::rc::Rc;

use mailcraft_engine::Session;
use mailcraft_engine::model::AccountConfig;
use mailcraft_engine::policy::{SiteAccount, SiteAuth};
use mailcraft_engine::store::Store;
use serde_json::Value;

use mailcraft_engine::model::site::origin_of;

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

/// The document of the browser's store that lists the accounts the site added (their ids): only
/// those are ever removed for someone else signing in ([`remove_others`]).
pub const ADDED: &str = "site-accounts.json";

/// The ids of the accounts kept here that the site added: those `added` lists, of those still
/// here. Before that list was kept (`None`: added by an earlier version), each account on the
/// site's server that is as [`preset`] makes one: its user name its address, and no days of
/// keeping POP mail on the server, which adding an account by hand (`account.add`) always sets.
/// That the browser keeps no password tells nothing: it keeps none for any account.
pub fn added_by_site(session: &Session, site: &SiteAccount, added: Option<&[String]>) -> Vec<String> {
    let configs = session.accounts.iter().map(|a| &a.config);
    match added {
        Some(ids) => configs.filter(|c| ids.contains(&c.id)).map(|c| c.id.clone()).collect(),
        None => configs
            .filter(|c| {
                c.jmap.as_deref().is_some_and(|j| same_address(j, &site.jmap))
                    && c.username.eq_ignore_ascii_case(&c.email)
                    && c.pop_keep_days.is_none()
                    && c.pop.is_none()
                    && c.oauth.is_none()
            })
            .map(|c| c.id.clone())
            .collect(),
    }
}

/// Remove the site's accounts of anyone but `who` from `session`, with what each kept in this
/// browser: of those the site added (`added`, [`added_by_site`]), each on its JMAP server of
/// another address, which someone who signed in on this browser before left here. A site
/// account is whoever the site signed in's: kept, it asked for the one before's password, and
/// what of their mail had come down could be opened and read by the next person (issue #457, on
/// a browser people share). An account added by hand stays, on the site's server too (a team's
/// mailbox, say). The ids removed.
pub fn remove_others(session: &mut Session, site: &SiteAccount, who: &Who, added: &[String]) -> Vec<String> {
    let s = SiteSignIn::new(site, who, Rc::from([]));
    let others: Vec<String> = session
        .accounts
        .iter()
        .map(|a| &a.config)
        .filter(|c| added.contains(&c.id) && c.jmap.as_deref().is_some_and(|j| same_address(j, &site.jmap)) && !s.is_for(c))
        .map(|c| c.id.clone())
        .collect();
    let mut removed = Vec::new();
    for id in others {
        match session.remove_account(&id) {
            Ok(_) => removed.push(id),
            Err(e) => log::warn!("{id}, the site's account of someone else, couldn't be removed: {e}"),
        }
    }
    removed
}

/// The account of who signed in to the site (issue #457), added the first time: from then on it
/// signs in through the site (`WebBackend::sign_in_through_site`). The site's account of anyone
/// else, who signed in on this browser before, goes ([`remove_others`]); which accounts the site
/// added is kept in `store` ([`ADDED`]), apart from the accounts' own settings, which are the
/// same on the desktop.
pub fn set_up(session: &mut Session, store: &Store, site: &SiteAccount, who: &Who) {
    let listed: Option<Vec<String>> = store.load_doc(ADDED).unwrap_or_else(|e| {
        log::warn!("{ADDED}: {e}");
        None
    });
    let mut added = added_by_site(session, site, listed.as_deref());
    let removed = remove_others(session, site, who, &added);
    for id in &removed {
        log::info!("{id}, the site's account of someone who signed in before, was removed with what it kept");
    }
    added.retain(|id| !removed.contains(id));
    let kept = session.accounts.iter().map(|a| &a.config);
    match preset(kept, site, who) {
        Preset::Kept(id) => log::info!("the site's account is {id}"),
        Preset::New(config) => match session.add_account(*config, None) {
            Ok(id) => {
                log::info!("the site's account was added as {id}");
                added.push(id);
            }
            Err(e) => log::warn!("the site's account couldn't be added: {e}"),
        },
    }
    if listed.as_deref() != Some(added.as_slice())
        && let Err(e) = store.save_doc(ADDED, &added)
    {
        log::warn!("{ADDED}: {e}");
    }
}

#[cfg(test)]
mod tests;
