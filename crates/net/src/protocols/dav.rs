//! Calendars and address books on the account's server: CalDAV (RFC 4791) and CardDAV
//! (RFC 6352) over WebDAV (RFC 4918), found as RFC 6764 describes (an SRV record and the path
//! its TXT record gives, then the `/.well-known/` addresses), or at an address the user gave
//! (issue #7); signed in with the account's password, or one of its own.
//!
//! A sync first sends what changed here (deletions, then edits and new items, each guarded by
//! the item's etag so a newer copy on the server is never overwritten), then reads every
//! collection whose version (`getctag`) moved: the items' etags, and the data of those that are
//! new or changed (`multiget`). The engine merges the result ([`DavSync`]).
//!
//! Server answers are hostile: sizes are capped and XML is read without entities beyond XML's
//! own.

use std::collections::HashMap;

use mailcraft_model::ical::{self, CalEvent};
use mailcraft_model::pim::{BookInfo, CalendarInfo, DavSync, LOCAL, Pim, StoredCard, StoredEvent, StoredTask, TaskList};
use mailcraft_model::vcard;

use crate::http::{self, Request, Response, Url};
use crate::{NetError, Result};

/// Largest answer read.
const MAX_BODY: usize = 32 << 20;
/// Items fetched per `multiget`.
const BATCH: usize = 50;
const DAV: &str = "DAV:";
const CALDAV: &str = "urn:ietf:params:xml:ns:caldav";
const CARDDAV: &str = "urn:ietf:params:xml:ns:carddav";

/// One `<response>` of a multistatus: the resource and the properties found (200).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    pub href: String,
    /// Text properties by local name (`displayname`, `getetag`, `getctag`, `calendar-data`…).
    pub props: HashMap<String, String>,
    /// Hrefs inside properties (`current-user-principal`, `calendar-home-set`…).
    pub hrefs: HashMap<String, Vec<String>>,
    /// The kinds in `resourcetype` (`collection`, `calendar`, `addressbook`).
    pub kinds: Vec<String>,
    /// `supported-calendar-component-set` (`VEVENT`, `VTODO`…).
    pub comps: Vec<String>,
    /// The user may write to it (a `write` privilege, or `all`); `None` when not said.
    pub writable: Option<bool>,
    /// Someone else's, listed in the user's home ([`Dav::collections`]: its `owner` isn't the
    /// user's).
    pub foreign: bool,
}

/// Where an account's calendars and contacts are looked for: from its address and mail server,
/// or at the addresses the user gave.
#[derive(Clone, Copy, Debug, Default)]
pub struct Where<'a> {
    pub email: &'a str,
    /// The account's user name when it isn't its address (a meeting it organizes may name it).
    pub username: &'a str,
    /// Its other addresses (issue #81): a meeting may name one of them.
    pub others: &'a [mailcraft_model::Identity],
    pub imap_host: &'a str,
    pub caldav: Option<&'a str>,
    pub carddav: Option<&'a str>,
    /// MailCraft mails the account's meeting messages. Not for an account with calendars and
    /// contacts only (issue #61): a server that schedules sends them.
    pub mails: bool,
    /// The user gave a user name for the calendars and contacts (not the mail's).
    pub own_sign_in: bool,
}

impl Where<'_> {
    /// An address of the account's own (an organizer's, say), `mailto:` and case aside.
    pub fn is_me(&self, address: &str) -> bool {
        let a = address.trim();
        let a = a.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).map_or(a, |_| a.get(7..).unwrap_or("")).trim();
        let mine = [self.email, self.username].into_iter().chain(self.others.iter().map(|i| i.email.as_str()));
        !a.is_empty() && mine.into_iter().any(|m| m.contains('@') && m.trim().eq_ignore_ascii_case(a))
    }
}

/// What a collection holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Calendars,
    Contacts,
}

impl Kind {
    fn well_known(self) -> &'static str {
        match self {
            Kind::Calendars => "/.well-known/caldav",
            Kind::Contacts => "/.well-known/carddav",
        }
    }
    fn srv(self) -> &'static str {
        match self {
            Kind::Calendars => "_caldavs._tcp",
            Kind::Contacts => "_carddavs._tcp",
        }
    }
    fn home(self) -> &'static str {
        match self {
            Kind::Calendars => "calendar-home-set",
            Kind::Contacts => "addressbook-home-set",
        }
    }
}

/// How a DAV session signs in.
enum Auth {
    /// Basic or Digest authentication with username and password.
    Password { user: String, password: String, basic: String },
    /// An OAuth access token, and the hosts it may go to.
    Bearer(bearer::Bearer),
}

/// A signed-in DAV session: Basic sign-in, or Digest once the server asks for it, or Bearer token.
pub struct Dav {
    auth: Auth,
    trusted_certificates: Vec<mailcraft_model::TrustedDavCertificate>,
    /// The server's Digest challenge once it gave one (Baïkal's default): every request after
    /// answers it, rather than being refused first. Only for Password auth.
    digest: std::sync::Mutex<Option<digest::Challenge>>,
    /// Set while the account's server is being looked for: who may have the password then.
    /// Only for Password auth.
    guard: std::sync::Mutex<Option<guard::Guard>>,
    /// The account's own hosts (its address's domain, its mail server and those beside it): where
    /// a redirect to another site may still take the password ([`Dav::of_account`]).
    account: Option<guard::Guard>,
}

impl Dav {
    pub fn new(user: &str, password: &str) -> Dav {
        let basic = format!("Basic {}", mailcraft_model::base64::encode(format!("{user}:{password}").as_bytes()));
        Dav {
            auth: Auth::Password { user: user.into(), password: password.into(), basic },
            trusted_certificates: Vec::new(),
            digest: std::sync::Mutex::default(),
            guard: std::sync::Mutex::default(),
            account: None,
        }
    }

    /// A session that signs in with an OAuth access token (Google's CalDAV and CardDAV), sent
    /// over https to `hosts` alone.
    pub fn bearer(token: &str, hosts: &[&str]) -> Dav {
        Dav {
            auth: Auth::Bearer(bearer::Bearer::new(token, hosts)),
            trusted_certificates: Vec::new(),
            digest: Default::default(),
            guard: Default::default(),
            account: None,
        }
    }

    pub(crate) fn with_trusted_certificates(mut self, certificates: &[mailcraft_model::TrustedDavCertificate]) -> Dav {
        self.trusted_certificates = certificates.iter().take(mailcraft_model::MAX_TRUSTED_DAV_CERTIFICATES).cloned().collect();
        self
    }

    /// Whether it signs in with an access token, not a password.
    pub(crate) fn has_token(&self) -> bool {
        matches!(self.auth, Auth::Bearer(_))
    }

    /// Why Google refused this session's access token (a 403 for a permission it lacks, or the
    /// API turned off): `None` for any other answer.
    fn token_refused(&self, resp: &Response) -> Option<String> {
        let Auth::Bearer(b) = &self.auth else { return None };
        let why = (resp.status == 403).then(|| bearer::refusal(&resp.headers, &resp.body)).flatten()?;
        b.note_refused(&why);
        Some(why)
    }

    /// What Google said, when `e` is its refusing this session's token a permission (the
    /// calendars, or the contacts): that part waits for a new sign-in while the rest syncs. `None`
    /// for any other error, a token refused outright (401) among them, which stops the sync.
    pub(crate) fn permission_refused(&self, e: &NetError) -> Option<String> {
        match (&self.auth, e) {
            (Auth::Bearer(b), NetError::Auth(why)) if b.was_refused(why) => Some(why.clone()),
            _ => None,
        }
    }

    /// Answering the Digest challenge an earlier session was given, from its first request.
    pub(crate) fn with_digest(self, challenge: Option<digest::Challenge>) -> Dav {
        *self.digest.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = challenge;
        self
    }

    /// The Digest challenge being answered, to keep for the next session.
    pub(crate) fn digest(&self) -> Option<digest::Challenge> {
        self.digest.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    /// Send a request signed in: with the access token (to its hosts alone), or with Basic or the
    /// server's Digest challenge. Refused with a Digest challenge it can answer, it's sent again
    /// answering it (twice at most: once more for a nonce gone stale, or another realm a redirect
    /// led to); refused again, it's the password.
    fn send(&self, req: &Request) -> Result<Response> {
        match &self.auth {
            Auth::Bearer(b) => match b.for_url(&req.url) {
                Some(token) => self.http_send(&req.clone().header("Authorization", token)),
                None => self.http_send(req),
            },
            Auth::Password { user, password, basic } => self.send_with_password(req, user, password, basic),
        }
    }

    pub(super) fn http_send(&self, req: &Request) -> Result<Response> {
        if self.has_token() { http::send(req) } else { http::send_dav(req, &self.trusted_certificates) }
    }

    /// Send with password auth: check guard, try Basic or Digest.
    fn send_with_password(&self, req: &Request, user: &str, password: &str, basic: &str) -> Result<Response> {
        if let Some(resp) = self.unsigned(req)? {
            return Ok(resp);
        }
        let uri = Url::parse(&req.url).map(|u| u.path).unwrap_or_else(|_| "/".into());
        let mut tries = 0;
        loop {
            let (auth, answered) = {
                let mut held = self.digest.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                match held.as_mut() {
                    Some(c) => (c.authorization(user, password, &req.method, &uri), Some(c.realm.clone())),
                    None => (basic.to_string(), None),
                }
            };
            let resp = self.http_send(&req.clone().header("Authorization", &auth))?;
            if resp.status != 401 || tries >= 2 {
                return Ok(resp);
            }
            let Some(c) = digest::challenge(&resp.headers) else { return Ok(resp) };
            if answered.as_ref().is_some_and(|realm| *realm == c.realm) && !c.stale {
                return Ok(resp);
            }
            *self.digest.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(c);
            tries += 1;
        }
    }

    /// One request, following redirects (WebDAV methods keep their method and body).
    fn request(&self, method: &str, url: &str, depth: Option<&str>, body: &str, extra: &[(&str, &str)]) -> Result<(Response, String)> {
        let first = Url::parse(url)?;
        let mut url = url.to_string();
        for _ in 0..=http::MAX_REDIRECTS {
            // Plain http only to this computer (a test server): the password never crosses the
            // network in the clear, wherever a redirect or a server's href points.
            if Url::parse(&url).is_ok_and(|u| !u.https && !http::is_loopback(&u.host)) {
                return Err(NetError::Tls(format!("{url} isn't https: MailCraft won't send the calendar password there")));
            }
            let mut req = if body.is_empty() {
                Request { method: method.into(), url: url.clone(), max: MAX_BODY, ..Default::default() }
            } else {
                Request {
                    method: method.into(),
                    url: url.clone(),
                    headers: vec![("Content-Type".into(), "application/xml; charset=utf-8".into())],
                    body: body.as_bytes().to_vec(),
                    max: MAX_BODY,
                }
            };
            if let Some(d) = depth {
                req = req.header("Depth", d);
            }
            for (k, v) in extra {
                req = req.header(k, v);
            }
            let resp = self.send(&req)?;
            if let Some(next) = http::next_hop(&Url::parse(&url)?, &resp)? {
                self.may_follow(&first, &next)?;
                url = format!("{}{}", next.origin(), next.path);
                continue;
            }
            // Only 401 is the sign-in refused: a 403 is this request's (a collection the user may
            // not read), and asking for the password again wouldn't change it; unless it's Google
            // refusing the access token itself.
            if resp.status == 401 {
                return Err(self.sign_in_refused(&resp));
            }
            if let Some(why) = self.token_refused(&resp) {
                return Err(NetError::Auth(why));
            }
            return Ok((resp, url));
        }
        Err(NetError::Protocol("too many redirects".into()))
    }

    fn propfind(&self, url: &str, depth: &str, props: &str) -> Result<(Vec<Item>, String)> {
        self.propfind_or(url, depth, &propfind_body(props))?.map_err(|status| NetError::No(format!("PROPFIND answered HTTP {status}")))
    }

    /// A PROPFIND of `body`: what it found and where, or the HTTP status the server answered
    /// instead (`Err` inside), said in the log with what was asked.
    fn propfind_or(&self, url: &str, depth: &str, body: &str) -> Result<std::result::Result<(Vec<Item>, String), u16>> {
        let (resp, at) = self.request("PROPFIND", url, Some(depth), body, &[])?;
        if resp.status != 207 {
            log::info!("calendars and contacts: PROPFIND {at} (Depth: {depth}) answered HTTP {}", resp.status);
            return Ok(Err(resp.status));
        }
        Ok(Ok((multistatus(&String::from_utf8_lossy(&resp.body)), at)))
    }

    /// The home of the user's calendars or address books, found from the account's domain.
    pub fn discover(&self, kind: Kind, email: &str, imap_host: &str) -> Result<Option<String>> {
        let domain = email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default();
        let srv = if domain.is_empty() {
            None
        } else {
            let name = format!("{}.{domain}", kind.srv());
            crate::dns::srv(&name).map(|(host, port)| (host, port, crate::dns::txt_path(&name)))
        };
        let mut starts = srv_starts(kind, srv);
        let service = if kind == Kind::Calendars { "caldav" } else { "carddav" };
        for host in [domain.clone(), format!("{service}.{domain}"), imap_host.replacen("imap.", &format!("{service}."), 1), imap_host.to_string()] {
            if !host.is_empty() && !host.contains(['/', ' ']) {
                let u = format!("https://{host}{}", kind.well_known());
                if !starts.contains(&u) {
                    starts.push(u);
                }
            }
        }
        // A refused sign-in while looking (Google's servers want OAuth) means "not here".
        self.looking_for(email, imap_host);
        let mut refused = None;
        let mut home = None;
        for start in &starts {
            match self.home_from(kind, start) {
                Ok(Some(found)) => {
                    home = Some(found);
                    break;
                }
                Ok(None) => {}
                Err(e @ NetError::Untrusted(_)) => {
                    if refused.is_none() {
                        refused = Some(e);
                    }
                }
                Err(_) => {}
            }
        }
        self.found();
        match home {
            Some(home) => Ok(Some(home)),
            None => match refused {
                Some(error) => Err(error),
                None => Ok(None),
            },
        }
    }

    /// The home at an address the user gave: the server's own address (its principal found from
    /// there or its `/.well-known/` one), the home itself, or one calendar or address book in it
    /// (Posteo's settings give `https://posteo.de:8443/calendars/<user>/default`), whose parent is
    /// the home. A refused sign-in is said; an address that holds none says so too.
    pub fn home_given(&self, kind: Kind, given: &str) -> Result<String> {
        self.home_given_at(kind, given).map(|(home, _)| home)
    }

    /// [`Dav::home_given`], and the host its home was found at when a principal named it there
    /// (where a redirect may have sent MailCraft on): a home on that host's site is kept
    /// ([`crate::dav::stored`]).
    pub fn home_given_at(&self, kind: Kind, given: &str) -> Result<(String, Option<String>)> {
        let start = given_url(given).ok_or_else(|| NetError::No(format!("`{}` isn't an https:// address", given.trim())))?;
        let start = guard::other_kinds_server(kind, &start).unwrap_or(start);
        let mut tries = vec![start.clone()];
        if let Ok(u) = Url::parse(&start)
            && (u.path.is_empty() || u.path == "/")
        {
            tries.push(format!("{}{}", u.origin(), kind.well_known()));
        }
        // A server that answers but has nothing there says `No`; anything else (no connection, a
        // timeout, a certificate refused) is said as it is, and tried again at the next sync.
        // What it answered at the address itself (a 403 or 404 where it didn't let these
        // credentials look) is said with the `No`: "no calendars were found" alone didn't say
        // why (#147).
        let mut failed = None;
        let mut answered: Option<String> = None;
        // A redirect refused, at any of them: said as why (found in review: it was lost).
        let mut sent_on: Option<String> = None;
        // What it names is taken on its own site alone (`caldav.icloud.com` names a principal on
        // `p42-caldav.icloud.com`): the password goes to no other server it names.
        let site = Url::parse(&start).map(|u| u.host).unwrap_or_default();
        for t in &tries {
            match self.home_within(kind, t, Some(&site)) {
                Ok(Some((h, at))) => return Ok((h, Some(at))),
                Err(e @ NetError::Auth(_)) => return Err(e),
                Ok(None) => {}
                Err(NetError::No(e)) => {
                    log::info!("no principal at {t}: {e}");
                    if e.contains(guard::SENT_ON) {
                        sent_on.get_or_insert(e);
                    } else if t == &start {
                        answered.get_or_insert(e);
                    }
                }
                Err(e) => failed = Some(e),
            }
        }
        // The address is a home, or a collection in one.
        let mut holds = |url: &str| match self.collections(kind, url) {
            Ok(c) => !c.is_empty(),
            Err(NetError::No(e)) => {
                log::info!("no collections at {url}: {e}");
                if url == start {
                    answered.get_or_insert(e);
                }
                false
            }
            Err(e) => {
                failed.get_or_insert(e);
                false
            }
        };
        if holds(&start) {
            return Ok((start, None));
        }
        if let Some(parent) = parent_of(&start)
            && holds(&parent)
        {
            return Ok((parent, None));
        }
        if let Some(e) = failed {
            return Err(e);
        }
        let what = if kind == Kind::Calendars { "calendars" } else { "address books" };
        if let Some(e) = sent_on {
            return Err(NetError::No(e));
        }
        Err(NetError::No(match answered {
            Some(a) => format!("no {what} were found at {start} ({a})"),
            None => format!("no {what} were found at {start}"),
        }))
    }

    /// From a starting address: the principal, then its home. While looking, each only as
    /// [`Dav::believed`] allows: none found otherwise.
    pub fn home_from(&self, kind: Kind, start: &str) -> Result<Option<String>> {
        Ok(self.home_within(kind, start, None)?.map(|(home, _)| home))
    }

    /// [`Dav::home_from`], each named only on the same site as the host `site` when there's one
    /// (that of an address the user gave), or as the host that answered there, when a redirect
    /// the password may follow ([`Dav::may_follow`]: to a host of the account's) led to it (found
    /// in review: a domain's `/.well-known/caldav` sending on to its provider's server was
    /// refused). One named elsewhere is said, and not asked.
    fn home_within(&self, kind: Kind, start: &str, site: Option<&str>) -> Result<Option<(String, String)>> {
        let (items, at) = self.propfind(start, "0", "<d:current-user-principal/>")?;
        let Some(principal) = items.iter().find_map(|i| i.hrefs.get("current-user-principal").and_then(|h| h.first())).cloned() else {
            return Ok(None);
        };
        let principal = absolute(&at, &principal)?;
        if !self.believed(&at, &principal, "principal") {
            return Ok(None);
        }
        let answered = Url::parse(&at).map(|u| u.host).unwrap_or_default();
        // Or on a host of the account's own (found in review: `dav.example.edu` typed, naming
        // `cal.example.edu`... on another site of the account's, was refused).
        let own = |named: &str| self.account.as_ref().is_some_and(|a| a.own(&Url::parse(named).map(|u| u.host).unwrap_or_default()));
        let on_site = |named: &str, what: &str| {
            if own(named) {
                return Ok(());
            }
            guard::on_site(site, named, what).or_else(|e| if guard::reached_from(site, &answered, named) { Ok(()) } else { Err(e) })
        };
        on_site(&principal, "principal")?;
        let prop = if kind == Kind::Calendars { "<c:calendar-home-set/>" } else { "<card:addressbook-home-set/>" };
        let (items, at) = self.propfind(&principal, "0", prop)?;
        let Some(home) = items.iter().find_map(|i| i.hrefs.get(kind.home()).and_then(|h| h.first())) else { return Ok(None) };
        let home = absolute(&at, home)?;
        if !self.believed(&at, &home, "home") {
            return Ok(None);
        }
        on_site(&home, "home")?;
        Ok(Some((home, answered)))
    }

    /// The collections in a home (calendars that hold events, or address books). One whose
    /// `owner` is known and is neither the home's owner nor the signed-in user is marked
    /// someone else's (SOGo lists the calendars subscribed to in the user's home, issue #30).
    pub fn collections(&self, kind: Kind, home: &str) -> Result<Vec<Item>> {
        let all = self.all_collections(kind, home)?;
        Ok(all.into_iter().filter(|i| kind != Kind::Calendars || holds_events(i)).collect())
    }

    /// Every collection of a kind in a home: for calendars, those of events and the task lists
    /// alike (issue #201), each to be taken as what it holds ([`holds_events`], [`holds_tasks`]).
    /// Only those on the home's own server (or the one it was found at): one it names on
    /// another would be read, and written to, with the password.
    pub fn all_collections(&self, kind: Kind, home: &str) -> Result<Vec<Item>> {
        let (mut items, at, tagged) = self.listed(home)?;
        let want = if kind == Kind::Calendars { "calendar" } else { "addressbook" };
        mark_foreign(&mut items, &at, home);
        let origins: Vec<String> = [home, at.as_str()].iter().filter_map(|u| Url::parse(u).ok()).map(|u| u.origin()).collect();
        let mut out = Vec::new();
        for mut i in items.into_iter().filter(|i| i.kinds.iter().any(|k| k == want)) {
            i.href = absolute(&at, &i.href)?;
            if !Url::parse(&i.href).is_ok_and(|u| origins.contains(&u.origin())) {
                log::info!("calendars and contacts: the home names a collection on another server: not read");
                continue;
            }
            if !tagged {
                self.tag(&mut i)?;
            }
            out.push(i);
        }
        Ok(out)
    }

    /// What's in a home, where it was found, and whether each came with its tag. A server may fail
    /// the whole listing (5xx) over the tag of one broken collection, as one did over a calendar
    /// subscribed to that was gone, and every calendar of the account's was missing (issue #493):
    /// listed again without the tags, each then asked on its own ([`Dav::tag`]).
    fn listed(&self, home: &str) -> Result<(Vec<Item>, String, bool)> {
        let props = |tags: &str| {
            propfind_body(&format!(
                "<d:resourcetype/><d:displayname/>{tags}<a:calendar-color/><c:supported-calendar-component-set/><d:current-user-privilege-set/><d:owner/><d:current-user-principal/>"
            ))
        };
        let status = match self.propfind_or(home, "1", &props(TAGS))? {
            Ok((items, at)) => return Ok((items, at, true)),
            Err(status) => status,
        };
        if status >= 500
            && let Ok((items, at)) = self.propfind_or(home, "1", &props(""))?
        {
            return Ok((items, at, false));
        }
        Err(NetError::No(format!("PROPFIND answered HTTP {status}")))
    }

    /// The tag of a collection listed without: none when the server doesn't say it, and its items
    /// are then compared by their etags at every sync.
    fn tag(&self, collection: &mut Item) -> Result<()> {
        if let Ok((found, _)) = self.propfind_or(&collection.href, "0", &propfind_body(TAGS))?
            && let Some(own) = found.into_iter().next()
        {
            collection.props.extend(own.props.into_iter().filter(|(k, _)| k == "getctag" || k == "sync-token"));
        }
        Ok(())
    }

    /// Whether the server sends meeting invitations and answers itself as events are stored
    /// (RFC 6638 §2: `calendar-auto-schedule` in the `DAV` header of its `OPTIONS` answer).
    pub fn schedules(&self, url: &str) -> Result<bool> {
        let (resp, _) = self.request("OPTIONS", url, None, "", &[])?;
        Ok(resp.ok() && schedules_in(&resp.headers))
    }

    /// The user's principal, from where their calendars are (`home`); `None` when not said.
    /// Only on the calendars' own server: one named elsewhere is said, never asked (it was then
    /// asked for the outbox, the inbox and the rooms with the password).
    fn principal(&self, home: &str) -> Result<Option<String>> {
        self.own_href(home, home, "<d:current-user-principal/>", "current-user-principal")
    }

    /// The calendar the server takes as the user's default, from where their calendars are
    /// (`home`): their scheduling inbox's `schedule-default-calendar-URL` (RFC 6638 §9.2, issue
    /// #278), as Stalwart says it. `None` when the server names none.
    /// The principal, the inbox and the calendar are each taken only on the calendars' own server.
    pub fn default_calendar(&self, home: &str) -> Result<Option<String>> {
        let Some(inbox) = self.inbox(home)? else { return Ok(None) };
        self.own_href(home, &inbox, "<c:schedule-default-calendar-URL/>", "schedule-default-calendar-url")
    }

    /// The items in a collection and their etags.
    pub fn etags(&self, collection: &str) -> Result<Vec<(String, String)>> {
        let (items, at) = self.propfind(collection, "1", "<d:getetag/><d:resourcetype/>")?;
        let mut out = Vec::new();
        for i in items {
            if i.kinds.iter().any(|k| k == "collection") {
                continue;
            }
            let Some(etag) = i.props.get("getetag") else { continue };
            out.push((absolute(&at, &i.href)?, etag.clone()));
        }
        Ok(out)
    }

    /// The data of items (`calendar-data` or `address-data`), by absolute href.
    pub fn multiget(&self, kind: Kind, collection: &str, hrefs: &[String]) -> Result<Vec<(String, String, String)>> {
        let mut out = Vec::new();
        for chunk in hrefs.chunks(BATCH) {
            let refs: String = chunk.iter().map(|h| format!("<d:href>{}</d:href>", crate::xml::esc(&path_of(h)))).collect();
            let body = match kind {
                Kind::Calendars => format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><c:calendar-multiget xmlns:d=\"{DAV}\" xmlns:c=\"{CALDAV}\"><d:prop><d:getetag/><c:calendar-data/></d:prop>{refs}</c:calendar-multiget>"
                ),
                Kind::Contacts => format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?><card:addressbook-multiget xmlns:d=\"{DAV}\" xmlns:card=\"{CARDDAV}\"><d:prop><d:getetag/><card:address-data/></d:prop>{refs}</card:addressbook-multiget>"
                ),
            };
            let (resp, at) = self.request("REPORT", collection, Some("1"), &body, &[])?;
            if resp.status != 207 {
                return Err(NetError::No(format!("REPORT answered HTTP {}", resp.status)));
            }
            let field = if kind == Kind::Calendars { "calendar-data" } else { "address-data" };
            for i in multistatus(&String::from_utf8_lossy(&resp.body)) {
                if let Some(data) = i.props.get(field) {
                    out.push((absolute(&at, &i.href)?, i.props.get("getetag").cloned().unwrap_or_default(), data.clone()));
                }
            }
        }
        Ok(out)
    }

    /// Store an item: a new one (`etag` `None`) only if nothing is there, else only if it is
    /// unchanged on the server. Returns the new etag (empty when the server doesn't say).
    pub fn put(&self, url: &str, content_type: &str, data: &str, etag: Option<&str>) -> Result<String> {
        self.store(url, content_type, data, etag)?.map_err(|r| NetError::No(r.to_string()))
    }

    /// [`Dav::put`], telling why the server didn't store it (`Err` inside): only a refused
    /// sign-in, or no answer, is an error of the whole sync.
    pub fn store(&self, url: &str, content_type: &str, data: &str, etag: Option<&str>) -> Result<std::result::Result<String, Refused>> {
        let cond = match etag {
            Some(e) if !e.is_empty() => ("If-Match", e.to_string()),
            _ => ("If-None-Match", "*".to_string()),
        };
        let mut req = Request {
            method: "PUT".into(),
            url: url.into(),
            headers: vec![("Content-Type".into(), content_type.into())],
            body: data.as_bytes().to_vec(),
            max: 1 << 20,
        };
        req = req.header(cond.0, &cond.1);
        let resp = self.send(&req)?;
        if let Some(why) = self.token_refused(&resp) {
            return Err(NetError::Auth(why));
        }
        match resp.status {
            200..=299 => Ok(Ok(resp.header("ETag").unwrap_or_default().to_string())),
            401 => Err(self.sign_in_refused(&resp)),
            s => {
                // Where, and on which condition: what tells a wrong address (404, issue #147's
                // Zoho) from a copy the server says changed (412) in the log (never the item).
                log::info!("calendars and contacts: PUT {url} ({}) answered HTTP {s}", cond.0);
                Ok(Err(rejected(s, &resp.body).unwrap_or_else(|| Refused::from_status(s))))
            }
        }
    }

    /// Make a task list at `url` (a collection of to-dos alone, as Nextcloud's Tasks makes one:
    /// `MKCALENDAR`, RFC 4791 §5.3.1) called `name`: the HTTP status when the server didn't
    /// (`Err` inside; 405: something is there already).
    pub fn make_task_list(&self, url: &str, name: &str) -> Result<std::result::Result<(), u16>> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><c:mkcalendar xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:set><d:prop><d:displayname>{}</d:displayname><c:supported-calendar-component-set><c:comp name=\"VTODO\"/></c:supported-calendar-component-set></d:prop></d:set></c:mkcalendar>",
            crate::xml::esc(name)
        );
        let req = Request {
            method: "MKCALENDAR".into(),
            url: url.into(),
            headers: vec![("Content-Type".into(), "application/xml; charset=utf-8".into())],
            body: body.into_bytes(),
            max: 1 << 20,
        };
        let resp = self.send(&req)?;
        if let Some(why) = self.token_refused(&resp) {
            return Err(NetError::Auth(why));
        }
        match resp.status {
            200..=299 => Ok(Ok(())),
            401 => Err(self.sign_in_refused(&resp)),
            s => Ok(Err(s)),
        }
    }

    /// Delete an item (when it still has `etag`, if given): why the server didn't (`Err` inside).
    pub fn remove(&self, url: &str, etag: &str) -> Result<std::result::Result<(), Refused>> {
        self.delete(Request::default(), url, etag)
    }

    /// The same for a guest's copy of a meeting whose organizer the server isn't to tell
    /// (`Schedule-Reply: F`, RFC 6638 §8.1).
    pub fn remove_unanswered(&self, url: &str, etag: &str) -> Result<std::result::Result<(), Refused>> {
        self.delete(Request::default().header("Schedule-Reply", "F"), url, etag)
    }

    fn delete(&self, with: Request, url: &str, etag: &str) -> Result<std::result::Result<(), Refused>> {
        let mut req = Request { method: "DELETE".into(), url: url.into(), max: 1 << 20, ..with };
        if !etag.is_empty() {
            req = req.header("If-Match", etag);
        }
        let resp = self.send(&req)?;
        if let Some(why) = self.token_refused(&resp) {
            return Err(NetError::Auth(why));
        }
        match resp.status {
            200..=299 | 404 | 410 => Ok(Ok(())),
            401 => Err(self.sign_in_refused(&resp)),
            s => Ok(Err(Refused::from_status(s))),
        }
    }

    /// Move an item to `to`, another calendar of the same server (issue #279), when it still has
    /// `etag`: a WebDAV MOVE, which a server that schedules takes as no change to a meeting (RFC
    /// 6638 §3.2.3.4: nothing is sent), never over an item there (`Overwrite: F`). Its etag
    /// there, as the server says it, else as it's read; why it didn't (`Err` inside).
    pub fn relocate(&self, from: &str, to: &str, etag: &str) -> Result<std::result::Result<String, Refused>> {
        let mut req = Request { method: "MOVE".into(), url: from.into(), max: 1 << 20, ..Default::default() };
        req = req.header("Destination", to).header("Overwrite", "F");
        if !etag.is_empty() {
            req = req.header("If-Match", etag);
        }
        let resp = self.send(&req)?;
        if let Some(why) = self.token_refused(&resp) {
            return Err(NetError::Auth(why));
        }
        match resp.status {
            200..=299 => match resp.header("ETag").filter(|t| !t.is_empty()) {
                Some(t) => Ok(Ok(t.to_string())),
                // Not said: read, else none (what's stored there next goes over it unasked).
                None => Ok(Ok(self
                    .propfind(to, "0", "<d:getetag/>")
                    .ok()
                    .and_then(|(items, _)| items.iter().find_map(|i| i.props.get("getetag")).cloned())
                    .unwrap_or_default())),
            },
            401 => Err(self.sign_in_refused(&resp)),
            s => {
                log::info!("calendars and contacts: MOVE {from} answered HTTP {s}");
                Ok(Err(Refused::from_status(s)))
            }
        }
    }

    /// The items of a calendar that may have this uid (a calendar-query, RFC 4791 §7.8; its
    /// text-match finds the uid inside longer ones too, so what's found is to be read to be
    /// sure).
    pub fn find_uid(&self, calendar: &str, uid: &str) -> Result<Vec<String>> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><c:calendar-query xmlns:d=\"{DAV}\" xmlns:c=\"{CALDAV}\"><d:prop><d:getetag/></d:prop><c:filter><c:comp-filter name=\"VCALENDAR\"><c:comp-filter name=\"VEVENT\"><c:prop-filter name=\"UID\"><c:text-match collation=\"i;octet\">{}</c:text-match></c:prop-filter></c:comp-filter></c:comp-filter></c:filter></c:calendar-query>",
            crate::xml::esc(&ical::stored_uid(uid))
        );
        let (resp, at) = self.request("REPORT", calendar, Some("1"), &body, &[])?;
        if resp.status != 207 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for i in multistatus(&String::from_utf8_lossy(&resp.body)) {
            if !i.kinds.iter().any(|k| k == "collection") && out.len() < 20 {
                out.push(absolute(&at, &i.href)?);
            }
        }
        Ok(out)
    }
}

/// What changes when anything in a collection does: CalendarServer's tag, and WebDAV's own.
const TAGS: &str = "<cs:getctag/><d:sync-token/>";

/// A PROPFIND's body, asking for these properties.
fn propfind_body(props: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"{DAV}\" xmlns:c=\"{CALDAV}\" xmlns:card=\"{CARDDAV}\" xmlns:cs=\"http://calendarserver.org/ns/\" xmlns:a=\"http://apple.com/ns/ical/\"><d:prop>{props}</d:prop></d:propfind>"
    )
}

/// Whether `DAV` headers say `calendar-auto-schedule` (each may list several, comma-separated).
pub fn schedules_in(headers: &[(String, String)]) -> bool {
    headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("DAV"))
        .any(|(_, v)| v.split(',').any(|t| t.trim().eq_ignore_ascii_case("calendar-auto-schedule")))
}

/// Why a server didn't store or delete an item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refused {
    /// Not allowed (403): SOGo's roles let a user change some events of a calendar shared with
    /// them (its public ones, say) and not others.
    Forbidden,
    /// The calendar holds an item with this uid already (409): SOGo puts a meeting in the
    /// calendars of its users it invites itself.
    UidTaken,
    /// Changed on the server since it was read (412).
    Changed,
    /// Turned down, in the server's words (issue #293: SOGo refuses a meeting with a room that's
    /// booked at its time, 409 with `{"reject":"…"}`, where other servers have the room decline).
    Rejected(String),
    Other(u16),
}

impl Refused {
    fn from_status(s: u16) -> Refused {
        match s {
            403 => Refused::Forbidden,
            409 => Refused::UidTaken,
            412 => Refused::Changed,
            s => Refused::Other(s),
        }
    }
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Forbidden => write!(f, "the server doesn't allow this change (HTTP 403)"),
            Refused::UidTaken => write!(f, "the calendar has this event already (HTTP 409)"),
            Refused::Changed => write!(f, "changed on the server meanwhile"),
            Refused::Rejected(why) => write!(f, "the server turned it down: {why}"),
            Refused::Other(s) => write!(f, "the server refused it (HTTP {s})"),
        }
    }
}

/// A refusal in the server's own words: SOGo's 409 for a meeting with a room booked at its time,
/// `<D:error>{"reject":"Maximum number of simultaneous bookings (1) reached for resource …"}</D:error>`
/// (issue #293). Its words without controls, at most 300 characters; `None` for any other answer.
fn rejected(status: u16, body: &[u8]) -> Option<Refused> {
    if status != 409 {
        return None;
    }
    let doc = crate::xml::parse(&String::from_utf8_lossy(body));
    let said: serde_json::Value = serde_json::from_str(doc.find("error")?.text.trim()).ok()?;
    let why: String = said.get("reject")?.as_str()?.chars().filter(|c| !c.is_control()).take(300).collect();
    (!why.trim().is_empty()).then(|| Refused::Rejected(why.trim().to_string()))
}

/// Whether a calendar collection holds events: it says it takes `VEVENT`, or says nothing of
/// what it takes (RFC 4791 §5.2.3: then anything).
pub fn holds_events(c: &Item) -> bool {
    c.comps.is_empty() || c.comps.iter().any(|x| x == "VEVENT")
}

/// Whether a calendar collection is a task list (issue #201): it says it takes `VTODO`. One that
/// says nothing isn't taken for one: SOGo lists its calendars' `.ics` and `.xml` views beside
/// them as calendars that say nothing, and tasks would go there.
pub fn holds_tasks(c: &Item) -> bool {
    c.comps.iter().any(|x| x == "VTODO")
}

/// Mark the collections of a home listing (read at `at`) that are someone else's: an `owner`
/// that is neither the home's owner nor the signed-in user (`current-user-principal`). Nothing
/// is marked when the server names neither.
fn mark_foreign(items: &mut [Item], at: &str, home: &str) {
    let path = |h: &str| absolute(at, h).map(|u| path_of(&u).trim_end_matches('/').to_string()).unwrap_or_default();
    let home_path = path(home);
    let mut mine: Vec<String> = items.iter().flat_map(|i| i.hrefs.get("current-user-principal").into_iter().flatten()).map(|h| path(h)).collect();
    mine.extend(items.iter().filter(|i| path(&i.href) == home_path).flat_map(|i| i.hrefs.get("owner").into_iter().flatten()).map(|h| path(h)));
    mine.retain(|m| !m.is_empty());
    for i in items.iter_mut().filter(|i| path(&i.href) != home_path) {
        let owner = i.hrefs.get("owner").and_then(|o| o.first()).map(|h| path(h)).filter(|o| !o.is_empty());
        i.foreign = !mine.is_empty() && owner.is_some_and(|o| !mine.contains(&o));
    }
}

/// An href (absolute, or a path) made absolute against the address it came from.
fn absolute(base: &str, href: &str) -> Result<String> {
    let u = Url::parse(base)?.join(href.trim())?;
    Ok(format!("{}{}", u.origin(), u.path))
}

/// Where to look first for a service its SRV record names (`host`, `port`, and its TXT record's
/// path): that path, its `/.well-known/` address, then the server's own root (Posteo publishes
/// `path=/` on port 8443, where `/.well-known/caldav` isn't found).
fn srv_starts(kind: Kind, srv: Option<(String, u16, Option<String>)>) -> Vec<String> {
    let Some((host, port, path)) = srv else { return Vec::new() };
    let base = if port == 443 { format!("https://{host}") } else { format!("https://{host}:{port}") };
    let mut starts: Vec<String> = Vec::new();
    for p in [path.as_deref(), Some(kind.well_known()), Some("/")].into_iter().flatten() {
        let u = format!("{base}{p}");
        if !starts.contains(&u) {
            starts.push(u);
        }
    }
    starts
}

/// An address the user typed, as one to ask: `posteo.de:8443` and `https://posteo.de:8443/` both
/// read as https; plain http only to this computer (a test server), never a password in the clear
/// across the network.
pub fn given_url(given: &str) -> Option<String> {
    let g = given.trim();
    if g.is_empty() || g.len() > 2048 || g.contains(char::is_whitespace) {
        return None;
    }
    let lower = g.to_ascii_lowercase();
    let full = if lower.starts_with("https://") || lower.starts_with("http://") { g.to_string() } else { format!("https://{g}") };
    let u = Url::parse(&full).ok()?;
    if !u.https && !http::is_loopback(&u.host) {
        return None;
    }
    Some(format!("{}{}", u.origin(), if u.path.is_empty() { "/" } else { &u.path }))
}

/// The collection an address is in (`…/calendars/me/default` → `…/calendars/me/`); none above a
/// server's root.
fn parent_of(url: &str) -> Option<String> {
    let u = Url::parse(url).ok()?;
    let trimmed = u.path.trim_end_matches('/');
    let cut = trimmed.rfind('/')?;
    let parent = trimmed.get(..=cut)?;
    (!parent.is_empty() && parent != u.path).then(|| format!("{}{parent}", u.origin()))
}

/// The path of an absolute address (multiget names items by path).
fn path_of(url: &str) -> String {
    Url::parse(url).map(|u| u.path).unwrap_or_else(|_| url.to_string())
}

mod availability;
mod bearer;
pub(crate) use crate::http::digest;
mod free_busy;
pub use free_busy::schedule_answers;
mod google;
pub(crate) mod guard;
mod multistatus;
pub use multistatus::multistatus;
mod rooms;
mod syncing;
pub(crate) use syncing::stored;
pub use syncing::sync;
pub(crate) use syncing::sync_with_certificate_refused;
#[cfg(test)]
use syncing::{NAME_KEEP, resource_name};

#[cfg(test)]
mod tests;
