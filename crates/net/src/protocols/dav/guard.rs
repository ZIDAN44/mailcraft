//! Who is given the password while a calendar or contacts server is being looked for. The
//! places asked come from the account's address, a DNS answer and redirects, not from the user:
//! the mail password went with the first request to each of them (the domain's web site, a host
//! a forged DNS answer named, wherever a redirect led), every day for an account whose provider
//! has no calendars. While looking, a request goes without it; it's given only to a server
//! that asks for one (401 with a Basic or Digest challenge) and is the account's own, and what
//! it names is taken only from such a server, and only on the account's own hosts. Once found,
//! a redirect takes the password only to the same site, or to a host of the account's.

use super::{Auth, Dav, digest};
use crate::http::{self, Request, Response, Url};
use crate::{NetError, Result};

/// The account a server is being looked for, and the hosts that asked for its password.
#[derive(Debug, Default)]
pub(crate) struct Guard {
    /// The domain of the account's address, lower case.
    domain: String,
    /// The account's mail server, lower case.
    mail_host: String,
    /// Hosts that asked for the password and may have it: signed in to from their first request.
    asked: Vec<String>,
}

impl Guard {
    pub(crate) fn new(email: &str, mail_host: &str) -> Guard {
        let domain = email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default();
        Guard { domain, mail_host: mail_host.trim().trim_end_matches('.').to_ascii_lowercase(), asked: Vec::new() }
    }

    /// Whether `host` is the account's own: its address's domain or a host under it, its mail
    /// server, or a host beside the mail server (`caldav.provider.example` for
    /// `imap.provider.example`, where an address at one's own domain is hosted).
    pub(crate) fn own(&self, host: &str) -> bool {
        mailcraft_model::site::accounts_own(&format!("@{}", self.domain), &self.mail_host, host)
    }

    /// Whether `host` has asked for the password before, and is signed in to straight away.
    pub(super) fn asked(&self, host: &str) -> bool {
        self.asked.iter().any(|h| h.eq_ignore_ascii_case(host))
    }

    pub(super) fn note_asked(&mut self, host: &str) {
        if !self.asked(host) && self.asked.len() < 32 {
            self.asked.push(host.to_ascii_lowercase());
        }
    }
}

/// What a redirect refused says ([`Dav::may_follow`]): said as the reason no calendars or
/// contacts were found at an address given, rather than what the address itself answered.
pub(super) const SENT_ON: &str = "another server's: MailCraft won't send the calendar password there. To use that server, type its address in the account's calendar and contacts settings";

/// Whether a refusal asks for a password MailCraft can give (Basic or Digest).
pub(super) fn asks_for_password(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("WWW-Authenticate"))
        .flat_map(|(_, v)| digest::challenges(v))
        .any(|(scheme, _)| scheme == "basic" || scheme == "digest")
}

/// Where a service keeps the other kind when the address given is only one kind's own server:
/// iCloud's calendars are at `caldav.icloud.com` and its contacts at `contacts.icloud.com`, and
/// either address asked for the other kind answers HTTP 400 (issue #535).
pub(super) fn other_kinds_server(kind: super::Kind, start: &str) -> Option<String> {
    let u = Url::parse(start).ok()?;
    let host = match (kind, u.host.to_ascii_lowercase().as_str()) {
        (super::Kind::Contacts, "caldav.icloud.com") => "contacts.icloud.com",
        (super::Kind::Calendars, "contacts.icloud.com") => "caldav.icloud.com",
        _ => return None,
    };
    (u.path.is_empty() || u.path == "/").then(|| format!("https://{host}/"))
}

/// Whether `named`, the `what` (a principal, a home) a server named, is on the same site as
/// `site`, the host of the address the user gave (none: anywhere). Elsewhere it's said, and the
/// password isn't sent there.
pub(super) fn on_site(site: Option<&str>, named: &str, what: &str) -> Result<()> {
    let Some(site) = site else { return Ok(()) };
    let host = Url::parse(named).map(|u| u.host).unwrap_or_default();
    if http::same_site(&host, site) {
        return Ok(());
    }
    Err(NetError::No(format!("the server named a {what} at {host}, another site than the address given: the password isn't sent there")))
}

/// Whether `named` is on the site of `answered`, the host a redirect from the address the user
/// gave (`site`) sent MailCraft on to, when that host is on that address's site itself (found
/// in the tenth review: one only of the account's own, `caldav.ovh.net`, took its neighbours,
/// anyone's `vps123456.ovh.net`, for the typed address's; the account's own hosts are taken as
/// its own, by the caller).
pub(super) fn reached_from(site: Option<&str>, answered: &str, named: &str) -> bool {
    let host = Url::parse(named).map(|u| u.host).unwrap_or_default();
    site.is_some_and(|s| http::same_site(answered, s)) && http::same_site(&host, answered)
}

impl Dav {
    /// What a 401 means: the password refused, or a server asking to be signed in to in none of
    /// the ways MailCraft can, which another password wouldn't change (issue #535).
    pub(super) fn sign_in_refused(&self, resp: &Response) -> NetError {
        let mut offered: Vec<String> = resp
            .headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case("WWW-Authenticate"))
            .flat_map(|(_, v)| digest::challenges(v))
            .map(|(scheme, _)| scheme.chars().filter(|c| c.is_ascii_graphic()).take(40).collect())
            .collect();
        offered.dedup();
        offered.truncate(5);
        if self.has_token() || offered.is_empty() || asks_for_password(&resp.headers) {
            return NetError::Auth("the calendar server refused the user name or password".into());
        }
        NetError::Auth(format!("the calendar server offers no way to sign in that MailCraft has (it offers {})", offered.join(", ")))
    }

    /// Looking for the server of the account `email` (its mail server `mail_host`) from here on,
    /// until [`Dav::found`]: the password goes only to a server of the account's that asks for it.
    pub(crate) fn looking_for(&self, email: &str, mail_host: &str) {
        *self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Guard::new(email, mail_host));
    }

    /// The looking is over: the servers asked from here on are the ones found, or given.
    pub(crate) fn found(&self) {
        *self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }

    /// While looking: the answer to `req` sent without the password, when that's all this host
    /// gets (it isn't the account's, or it didn't ask for one). `None` when the password goes.
    pub(super) fn unsigned(&self, req: &Request) -> Result<Option<Response>> {
        let host = Url::parse(&req.url).map(|u| u.host).unwrap_or_default();
        {
            let held = self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            match held.as_ref() {
                None => return Ok(None),
                Some(g) if g.own(&host) && g.asked(&host) => return Ok(None),
                Some(_) => {}
            }
        }
        let resp = self.http_send(req)?;
        let mut held = self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        match held.as_mut() {
            Some(g) if resp.status == 401 && g.own(&host) && asks_for_password(&resp.headers) => {
                g.note_asked(&host);
                // Asked for Digest: answered with that from the first, not Basic (the password
                // itself) to a server that takes only Digest.
                if let Some(c) = digest::challenge(&resp.headers) {
                    *self.digest.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(c);
                }
                Ok(None)
            }
            _ => Ok(Some(resp)),
        }
    }

    /// The session of the account `email`, whose mail server is `mail_host`: a redirect may take
    /// its password to a host of the account's own (`example.com`'s `/.well-known/caldav` sent on
    /// to its provider's server), not only to the site the request was for.
    pub(crate) fn of_account(mut self, email: &str, mail_host: &str) -> Dav {
        self.account = Some(Guard::new(email, mail_host));
        self
    }

    /// While looking: whether the `what` (a principal, a home) at `named`, which the answer read
    /// at `at` gives, is taken. Only from an answer the password went with (its host is the
    /// account's and asked for it), and only on a host of the account's: a host that answered
    /// without asking, or one a forged DNS answer named, isn't believed, or the password went
    /// wherever it pointed once the looking was over.
    pub(super) fn believed(&self, at: &str, named: &str, what: &str) -> bool {
        let held = self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(g) = held.as_ref() else { return true };
        let host = |u: &str| Url::parse(u).map(|u| u.host).unwrap_or_default();
        let answered = host(at);
        let believed = g.own(&answered) && g.asked(&answered) && g.own(&host(named));
        if !believed {
            log::info!("calendars and contacts: {answered} named a {what} unasked, or on a host not the account's: not taken");
        }
        believed
    }

    /// A redirect from `first` (where the request was sent) to `next`, refused when it would take
    /// the password to another site that isn't one of the account's: the server sending it there
    /// would hand on a password that isn't its to give.
    pub(super) fn may_follow(&self, first: &Url, next: &Url) -> Result<()> {
        if !matches!(self.auth, Auth::Password { .. }) || http::same_site(&first.host, &next.host) {
            return Ok(());
        }
        let looking = self.guard.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref().is_some_and(|g| g.own(&next.host));
        if looking || self.account.as_ref().is_some_and(|a| a.own(&next.host)) {
            return Ok(());
        }
        // Refused as a server's answer, not a broken one: the rest of the sync goes on (found
        // in review: the calendars and contacts stopped).
        Err(NetError::No(format!("{} sent MailCraft on to {}, {SENT_ON}", first.origin(), next.origin())))
    }
}
