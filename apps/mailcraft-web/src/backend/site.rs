//! The site's own account (issue #457): signed in to through the site that serves the page, with
//! no password: its cookies go with each request, or a token asked of it does.

use mailcraft_engine::policy::SiteAuth;

use super::*;
use crate::site::SiteSignIn;

/// What the site's account says once the site no longer signs it in.
const SIGNED_OUT: &str = "your sign-in to this site has ended: reload the page to sign in again";
/// The site's sign-in asked again at most this often (a refusal right after is the site's).
const RENEW_MS: f64 = 60_000.0;

impl WebBackend {
    /// The account `s` is for signs in through the site from now on (issue #457).
    pub fn sign_in_through_site(&mut self, s: SiteSignIn) {
        self.shared.borrow_mut().site = Some(s);
    }
}

/// The site's sign-in, when `config` is the site's account.
pub(super) fn sign_in_of(sh: &Rcs, config: &AccountConfig) -> Option<SiteSignIn> {
    sh.borrow().site.clone().filter(|s| s.is_for(config))
}

/// Connect the site's account through the site: its token asked first for a bearer sign-in.
pub(super) async fn connect(sh: &Rcs, id: &str, url: &str, site: SiteSignIn) {
    status(sh, id, SyncStatus::Connecting);
    let fetch = Fetch::with_cookies(site.origins.clone());
    let auth = match &site.auth {
        SiteAuth::Session => Ok(String::new()),
        SiteAuth::Bearer(token) => crate::site::token(&fetch, token).await.map(|t| format!("Bearer {t}")),
    };
    let session = match auth {
        Ok(auth) => Client::connect_as(fetch, url, auth).await,
        Err(e) => Err(e),
    };
    match session {
        Ok(c) => connected(sh, id, c).await,
        Err(Error::Auth(why)) => {
            log::warn!("{id}: the site's sign-in was refused: {why}");
            status(sh, id, SyncStatus::error(SIGNED_OUT));
        }
        Err(e) => failed(sh, id, e),
    }
}

/// The server refused account `id`: the site's account signs in through the site again (a
/// bearer token runs out), once a minute at most, and after that says to sign in to the site
/// again. `false`: it isn't the site's account.
pub(super) fn refused(sh: &Rcs, id: &str) -> bool {
    let again = {
        let mut s = sh.borrow_mut();
        let Some(site) = s.site.clone() else { return false };
        let Some(a) = s.accounts.get_mut(id).filter(|a| site.is_for(&a.config)) else { return false };
        a.client = None;
        let now = js_sys::Date::now();
        let again = now - s.site_renewed >= RENEW_MS;
        if again {
            s.site_renewed = now;
        }
        again
    };
    if again {
        enqueue(sh, id, Task::Connect);
    } else {
        status(sh, id, SyncStatus::error(SIGNED_OUT));
    }
    true
}
