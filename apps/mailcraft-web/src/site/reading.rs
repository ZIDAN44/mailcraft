//! What the page asks the site as it starts (issue #457): its profile, its logo, and who signed
//! in there; and the token a bearer sign-in carries.

use std::rc::Rc;

use mailcraft_engine::policy::{Organisation, SiteAccount, SiteAuth};
use mailcraft_jmap::{Client, Error, Http as _, Request, Result};

use super::*;
use crate::fetch::Fetch;

/// The largest profile read (as the desktop app's).
const PROFILE_MAX: usize = mailcraft_engine::policy::PROFILE_MAX;
/// The largest logo read (as the desktop app's).
const LOGO_MAX: usize = 2 << 20;
/// The largest answer of who signed in, or of a token.
const ANSWER_MAX: usize = 64 << 10;

/// What the site gave as the page starts: its profile, its logo's bytes, and the account of who
/// signed in there with its sign-in.
pub struct SiteStart {
    pub org: Organisation,
    pub logo: Option<Vec<u8>>,
    pub sign_in: Option<(SiteSignIn, Who)>,
}

/// The site's profile, when it has one ([`PROFILE`] beside the page); what of it couldn't be
/// taken goes to the browser's console, as the desktop's goes to its log.
pub async fn read() -> Option<SiteStart> {
    let location = web_sys::window()?.location();
    let (page, origin) = (location.href().ok()?, location.origin().ok()?);
    let url = beside(&page, PROFILE)?;
    // The site's sign-in goes with it: a site may make each person's profile.
    let fetch = Fetch::with_cookies(Rc::from([origin.clone()]));
    let answer = match fetch.send(Request::get(&url, PROFILE_MAX)).await {
        Ok(a) => a,
        Err(e) => {
            log::info!("no site profile: {e}");
            return None;
        }
    };
    match answer.status {
        200 => {}
        404 => return None,
        s => {
            log::warn!("the site's profile ({PROFILE}) answered HTTP {s}");
            return None;
        }
    }
    let v: serde_json::Value = match serde_json::from_slice(&answer.body) {
        Ok(v) => v,
        Err(e) => {
            log::warn!("the site's profile ({PROFILE}) isn't JSON: {e}");
            return None;
        }
    };
    let org = Organisation::from_sources(vec![(format!("{PROFILE} on this site"), v, true)]);
    for why in &org.ignored {
        log::warn!("the site's profile: {why}");
    }
    let logo = match org.effective(&[]).logo {
        Some(l) => logo(&page, &l).await,
        None => None,
    };
    let sign_in = match org.top.site.clone() {
        Some(site) => sign_in(&site, &origin).await,
        None => None,
    };
    Some(SiteStart { org, logo, sign_in })
}

/// An address on the site, beside the page (`relative` read as the page's links are).
fn beside(page: &str, relative: &str) -> Option<String> {
    web_sys::Url::new_with_base(relative, page).ok().map(|u| u.href())
}

/// The organisation's logo, from its address on the site (beside the page, or an https one).
async fn logo(page: &str, address: &str) -> Option<Vec<u8>> {
    let url = beside(page, address)?;
    match Fetch::default().send(Request::get(&url, LOGO_MAX)).await {
        Ok(a) if a.status == 200 => Some(a.body),
        Ok(a) => {
            log::warn!("the organisation's logo answered HTTP {}", a.status);
            None
        }
        Err(e) => {
            log::warn!("the organisation's logo: {e}");
            None
        }
    }
}

/// Who signed in to the site (its `user` address says, else the JMAP session), and their
/// account's sign-in; `None`, said, when neither says.
async fn sign_in(site: &SiteAccount, page_origin: &str) -> Option<(SiteSignIn, Who)> {
    let origins = super::origins(site, page_origin);
    let fetch = Fetch::with_cookies(origins.clone());
    let who = match &site.user {
        Some(user) => match fetch.send(Request::get(user, ANSWER_MAX).header("Accept", "application/json")).await {
            Ok(a) if a.status == 200 => serde_json::from_slice(&a.body).ok().as_ref().and_then(who_from),
            Ok(a) => {
                log::warn!("who signed in to the site: {user} answered HTTP {}", a.status);
                None
            }
            Err(e) => {
                log::warn!("who signed in to the site: {e}");
                None
            }
        },
        None => {
            let auth = match &site.auth {
                SiteAuth::Session => Ok(String::new()),
                SiteAuth::Bearer(t) => token(&fetch, t).await.map(|t| format!("Bearer {t}")),
            };
            let session = match auth {
                Ok(auth) => Client::connect_as(fetch, &site.jmap, auth).await,
                Err(e) => Err(e),
            };
            match session {
                Ok(c) => who_named(c.username()),
                Err(e) => {
                    log::warn!("who signed in to the site: the JMAP session: {e}");
                    None
                }
            }
        }
    };
    let Some(who) = who else {
        log::warn!("the site's account wasn't set up: who signed in isn't known");
        return None;
    };
    Some((SiteSignIn::new(site, &who, origins), who))
}

/// A bearer sign-in's access token, asked of the site's `token` address with its sign-in.
pub async fn token(fetch: &Fetch, url: &str) -> Result<String> {
    let a = fetch.send(Request::get(url, ANSWER_MAX).header("Accept", "application/json")).await?;
    match a.status {
        200 => {}
        401 | 403 => return Err(Error::Auth(format!("the site's token address answered HTTP {}", a.status))),
        s => return Err(Error::Protocol(format!("the site's token address answered HTTP {s}"))),
    }
    serde_json::from_slice(&a.body)
        .ok()
        .as_ref()
        .and_then(token_from)
        .ok_or_else(|| Error::Protocol("the site's token address gave no access token".into()))
}
