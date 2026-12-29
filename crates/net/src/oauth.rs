//! OAuth 2.0 sign-in for providers that no longer take passwords over IMAP and SMTP (Gmail,
//! Microsoft 365).
//!
//! The authorization-code flow for native apps (RFC 8252): the system browser opens the
//! provider's sign-in page, which redirects to a one-shot listener on `127.0.0.1`; the code is
//! exchanged for tokens with PKCE (RFC 7636), so a stolen code is useless. The refresh token is
//! what the keychain keeps (in place of a password); access tokens are fetched from it as needed
//! and never stored. IMAP and SMTP then sign in with SASL XOAUTH2.
//!
//! Providers only issue tokens to registered apps. The registration (a client id, and for
//! Google a client "secret" that isn't secret for installed apps) belongs to whoever ships
//! MailCraft: it is read from `MAILCRAFT_GOOGLE_CLIENT_ID` / `MAILCRAFT_GOOGLE_CLIENT_SECRET` and
//! `MAILCRAFT_MICROSOFT_CLIENT_ID`, at run time or baked in at build time. Without one, a
//! provider isn't offered.

use std::io::{ErrorKind, Write};
use std::net::{TcpListener, TcpStream};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ring::rand::SecureRandom;
use serde_json::Value;

use crate::http::{Request, form, pct};
use crate::{NetError, Result};

/// An OAuth provider's endpoints and the app's registration with it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Provider {
    /// `google`, `microsoft`.
    pub id: String,
    pub name: String,
    pub auth_url: String,
    pub token_url: String,
    pub scope: String,
    pub client_id: String,
    pub client_secret: Option<String>,
}

fn setting(name: &str, built_in: Option<&'static str>) -> Option<String> {
    std::env::var(name).ok().or_else(|| built_in.map(str::to_string)).map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
}

/// An organisation's own Microsoft 365 app registration (issue #245): its client id, its
/// directory (tenant; `None`: any work or school account's), and the mail domains whose
/// accounts sign in through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OrganisationApp {
    pub domains: Vec<String>,
    pub client_id: String,
    pub tenant: Option<String>,
}

/// The organisation's registrations. Set once, as MailCraft starts.
static ORGANISATION_APPS: std::sync::OnceLock<Vec<OrganisationApp>> = std::sync::OnceLock::new();

/// Sign in with Microsoft through the organisation's own app registrations, each for the
/// accounts of its domains (those of others, a personal one among them, sign in through
/// MailCraft's own). Kept to an id's and a domain's characters; taken once.
pub fn set_organisation_apps(apps: Vec<OrganisationApp>) {
    let name_ok = |t: &str| t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-.".contains(&b));
    let apps: Vec<OrganisationApp> = apps
        .into_iter()
        .map(|a| OrganisationApp { tenant: a.tenant.map(|t| t.trim().to_string()).filter(|t| !t.is_empty()), ..a })
        .filter(|a| !a.client_id.is_empty() && a.client_id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'))
        .filter(|a| a.tenant.as_deref().is_none_or(name_ok) && !a.domains.is_empty())
        .collect();
    if !apps.is_empty() {
        let _ = ORGANISATION_APPS.set(apps);
    }
}

/// The registration account `email` signs in with Microsoft through: its domain's
/// organisation's, else MailCraft's own. With no address (sign-in offered, no account yet),
/// MailCraft's own, else the first organisation's.
fn microsoft_for(apps: &[OrganisationApp], email: &str) -> Option<Provider> {
    let domain = email.rsplit_once('@').map(|(_, d)| d.trim().trim_end_matches('.').to_ascii_lowercase()).unwrap_or_default();
    match apps.iter().find(|a| !domain.is_empty() && a.domains.contains(&domain)) {
        Some(app) => microsoft(Some(app)),
        None if email.is_empty() => microsoft(None).or_else(|| microsoft(apps.first())),
        None => microsoft(None),
    }
}

/// Microsoft's provider: through an organisation's registration (`org`, with its directory,
/// else any work or school account's), else MailCraft's own.
fn microsoft(org: Option<&OrganisationApp>) -> Option<Provider> {
    let (client_id, tenant) = match org {
        Some(app) => (app.client_id.clone(), app.tenant.clone().unwrap_or_else(|| "organizations".into())),
        None => (setting("MAILCRAFT_MICROSOFT_CLIENT_ID", option_env!("MAILCRAFT_MICROSOFT_CLIENT_ID"))?, "common".into()),
    };
    Some(Provider {
        id: "microsoft".into(),
        name: "Microsoft".into(),
        auth_url: format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/authorize"),
        token_url: format!("https://login.microsoftonline.com/{tenant}/oauth2/v2.0/token"),
        scope: "https://outlook.office.com/IMAP.AccessAsUser.All https://outlook.office.com/SMTP.Send offline_access".into(),
        client_id,
        client_secret: None,
    })
}

/// A provider by id, when MailCraft has a registration for it.
pub fn provider(id: &str) -> Option<Provider> {
    provider_of(id, "")
}

/// What a Google sign-in asks for: the mail (IMAP and SMTP), the calendars (CalDAV, issue #262)
/// and the contacts (CardDAV, issue #263).
const GOOGLE_SCOPE: &str = "https://mail.google.com/ https://www.googleapis.com/auth/calendar https://www.googleapis.com/auth/carddav";

/// What a Google Calendar & Contacts-only sign-in asks for: explicitly excludes Gmail
/// (`https://mail.google.com/`).
pub const GOOGLE_PIM_SCOPE: &str = mailcraft_model::GOOGLE_PIM_SCOPE;

/// A provider by id, for the account of address `email` (empty: no account yet).
fn provider_of(id: &str, email: &str) -> Option<Provider> {
    match id {
        "google" => Some(Provider {
            id: "google".into(),
            name: "Google".into(),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            scope: GOOGLE_SCOPE.into(),
            client_id: setting("MAILCRAFT_GOOGLE_CLIENT_ID", option_env!("MAILCRAFT_GOOGLE_CLIENT_ID"))?,
            client_secret: setting("MAILCRAFT_GOOGLE_CLIENT_SECRET", option_env!("MAILCRAFT_GOOGLE_CLIENT_SECRET")),
        }),
        "microsoft" => microsoft_for(ORGANISATION_APPS.get().map_or(&[], Vec::as_slice), email),
        other => test_provider(other),
    }
}

#[cfg(not(test))]
fn test_provider(_id: &str) -> Option<Provider> {
    None
}

/// Providers the tests register, with local token endpoints.
#[cfg(test)]
pub(crate) static TEST_PROVIDERS: std::sync::Mutex<Vec<Provider>> = std::sync::Mutex::new(Vec::new());

#[cfg(test)]
fn test_provider(id: &str) -> Option<Provider> {
    TEST_PROVIDERS.lock().ok()?.iter().find(|p| p.id == id).cloned()
}

pub use mailcraft_model::oauth_provider_for as provider_for_host;

/// The provider an account signs in with: Graph accounts ask Microsoft for Graph's mail
/// permissions instead of IMAP's and SMTP's (a token is for one service). Calendar-only Google
/// accounts ask only for Calendar and Contacts permissions (never Gmail), and may supply a
/// custom `oauth_client_id` when the build has no baked-in Google client id.
pub fn provider_for_account(account: &mailcraft_model::AccountConfig) -> Option<Provider> {
    let custom_id = account.oauth_client_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let mut p = if account.oauth.as_deref() == Some("google")
        && let Some(cid) = custom_id
    {
        Provider {
            id: "google".into(),
            name: "Google".into(),
            auth_url: "https://accounts.google.com/o/oauth2/v2/auth".into(),
            token_url: "https://oauth2.googleapis.com/token".into(),
            scope: if account.is_calendar_only() { GOOGLE_PIM_SCOPE } else { GOOGLE_SCOPE }.into(),
            client_id: cid.into(),
            client_secret: setting("MAILCRAFT_GOOGLE_CLIENT_SECRET", option_env!("MAILCRAFT_GOOGLE_CLIENT_SECRET")),
        }
    } else {
        provider_of(account.oauth.as_deref()?, &account.email)?
    };
    if p.id == "google" && account.is_calendar_only() {
        p.scope = GOOGLE_PIM_SCOPE.into();
    }
    if account.graph.is_some() && p.id == "microsoft" {
        p.scope = GRAPH_SCOPE.into();
        // Shared mailboxes the account has added: Microsoft's delegate access takes the .Shared
        // permissions, and the sign-in carried so far doesn't cover them; asked for from the
        // next sign-in on (adding the first one signs in for them, `account.addSharedMailbox`).
        if !account.shared_mailboxes.is_empty() {
            p.scope = format!("{} {GRAPH_SHARED_SCOPE}", p.scope);
        }
    }
    Some(p)
}

/// What searching the organisation's directory asks for (issue #9): the directory's people as a
/// people picker sees them (name, address, photo) and the people relevant to the user, both
/// granted by users themselves where their organisation lets them (Microsoft's default leaves
/// `People.Read` to an administrator). Asked for in a sign-in of its own, when the user first
/// wants it, never with the mail permissions: a tenant that lets users consent only to some
/// permissions would otherwise block the mail sign-in itself, and an account signed in before
/// couldn't refresh a token naming permissions it never granted.
pub const DIRECTORY_SCOPE: &str = "https://graph.microsoft.com/User.ReadBasic.All https://graph.microsoft.com/People.Read offline_access";

/// The provider an Exchange Online account asks for the directory's permissions with (its own
/// sign-in, [`DIRECTORY_SCOPE`]).
pub fn directory_provider(account: &mailcraft_model::AccountConfig) -> Option<Provider> {
    account.graph.as_ref()?;
    let mut p = provider_of(account.oauth.as_deref()?, &account.email)?;
    p.scope = DIRECTORY_SCOPE.into();
    Some(p)
}

const GRAPH_SCOPE: &str = "https://graph.microsoft.com/Mail.ReadWrite https://graph.microsoft.com/Mail.Send https://graph.microsoft.com/MailboxSettings.ReadWrite https://graph.microsoft.com/Calendars.ReadWrite https://graph.microsoft.com/Calendars.ReadWrite.Shared https://graph.microsoft.com/Contacts.ReadWrite https://graph.microsoft.com/Tasks.ReadWrite offline_access";

/// What reading and sending from the shared mailboxes the account was given Full Access to takes,
/// on top of [`GRAPH_SCOPE`]: asked for only when the account has shared mailboxes, never with
/// a plain sign-in. Work and school accounts only: Microsoft refuses the permissions for a
/// personal one, which has no shared mailboxes.
const GRAPH_SHARED_SCOPE: &str = "https://graph.microsoft.com/Mail.ReadWrite.Shared https://graph.microsoft.com/Mail.Send.Shared";

/// The providers with a registration, so sign-in can be offered.
pub fn available() -> Vec<String> {
    ["google", "microsoft"].into_iter().filter(|id| provider(id).is_some()).map(str::to_string).collect()
}

/// Base64url without padding (RFC 4648 §5), as PKCE wants.
pub fn b64url(data: &[u8]) -> String {
    mailcraft_model::base64::encode(data).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

fn random(n: usize) -> Result<Vec<u8>> {
    let mut v = vec![0u8; n];
    ring::rand::SystemRandom::new().fill(&mut v).map_err(|_| NetError::Protocol("no randomness available".into()))?;
    Ok(v)
}

/// 32 bytes from the system's secure random source, base64url: a key nobody can guess (the
/// app's single-instance socket asks it of every request).
pub fn secret_token() -> Result<String> {
    Ok(b64url(&random(32)?))
}

/// A PKCE verifier and its S256 challenge.
pub fn pkce() -> Result<(String, String)> {
    let verifier = b64url(&random(32)?);
    let challenge = b64url(ring::digest::digest(&ring::digest::SHA256, verifier.as_bytes()).as_ref());
    Ok((verifier, challenge))
}

/// Tokens from the provider.
#[derive(Clone, PartialEq, Eq)]
pub struct Tokens {
    pub access: String,
    pub refresh: Option<String>,
    /// When the access token runs out, in Unix seconds: wall-clock time, which goes on while
    /// the computer sleeps (an `Instant` doesn't on Linux and macOS, so a token taken before a
    /// night's sleep still looked fresh in the morning).
    pub expires_at: i64,
    /// The permissions the provider says it granted (Microsoft lists them; empty when not said).
    pub granted: String,
    /// Who signed in, from the ID token (its `email`, else `preferred_username`): only after a
    /// browser sign-in that asked for it.
    pub user: Option<String>,
}

/// What the browser sign-in asks for besides the mail permissions: who signed in (an ID token),
/// so a mailbox that won't open can be told apart from another account picked on the page.
/// Microsoft only: refreshing asks for the mail permissions alone, as tokens granted before
/// this was asked for still have them.
fn identity_scope(p: &Provider) -> &'static str {
    if p.id == "microsoft" { " openid email" } else { "" }
}

/// The address in an ID token (a JWT: its middle part is base64url JSON). It came straight from
/// the provider over TLS, so it isn't checked further; it's only ever compared with the account.
pub fn id_token_user(id_token: &str) -> Option<String> {
    let claims = crate::ews::unb64(id_token.split('.').nth(1)?)?;
    let v: Value = serde_json::from_slice(&claims).ok()?;
    ["email", "preferred_username"]
        .iter()
        .filter_map(|k| v.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .find(|a| a.contains('@') && a.len() < 320)
        .map(str::to_string)
}

impl std::fmt::Debug for Tokens {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Tokens(<redacted>)")
    }
}

fn token_request(p: &Provider, mut fields: Vec<(&str, String)>, extra_scope: &str) -> Result<Tokens> {
    fields.push(("client_id", p.client_id.clone()));
    // The permissions wanted, each time: without them a personal Microsoft account's token
    // covered reading (IMAP) but not sending (SMTP refused it, 535 5.7.3). Google takes none here.
    if p.id != "google" {
        fields.push(("scope", format!("{}{extra_scope}", p.scope)));
    }
    if let Some(s) = &p.client_secret {
        fields.push(("client_secret", s.clone()));
    }
    let pairs: Vec<(&str, &str)> = fields.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let r = crate::http::send(
        &Request::post(&p.token_url, "application/x-www-form-urlencoded", form(&pairs), 1 << 20).header("Accept", "application/json"),
    )?;
    let v: Value =
        serde_json::from_slice(&r.body).map_err(|_| NetError::Protocol(format!("the sign-in service answered HTTP {} without JSON", r.status)))?;
    if !r.ok() || v.get("error").is_some() {
        let what = v.get("error_description").or_else(|| v.get("error")).and_then(Value::as_str).unwrap_or("refused");
        // The service failing, busy or throttling refused nothing: the connection is dropped and
        // tried again later (taken for a refusal, it asked to sign in again).
        let code = v.get("error").and_then(Value::as_str).unwrap_or_default();
        if r.status >= 500 || r.status == 429 || matches!(code, "server_error" | "temporarily_unavailable") {
            return Err(NetError::Protocol(format!("{} couldn't answer now (HTTP {}): {what}", p.name, r.status)));
        }
        // A revoked or expired grant means signing in again.
        return Err(NetError::Auth(format!("{}: {what}", p.name)));
    }
    let access = v
        .get("access_token")
        .and_then(Value::as_str)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| NetError::Protocol("no access token in the answer".into()))?;
    let expires = v.get("expires_in").and_then(Value::as_u64).unwrap_or(3600).clamp(60, 86_400);
    Ok(Tokens {
        access: access.to_string(),
        refresh: v.get("refresh_token").and_then(Value::as_str).map(str::to_string),
        granted: v.get("scope").and_then(Value::as_str).unwrap_or_default().to_string(),
        user: v.get("id_token").and_then(Value::as_str).and_then(id_token_user),
        // A minute early, so a token never runs out mid-command.
        expires_at: now_unix().saturating_add(i64::try_from(expires - 60).unwrap_or(0)),
    })
}

/// The wall-clock time in Unix seconds.
pub fn now_unix() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

impl Tokens {
    /// Whether the access token has run out (or is about to: see `expires_at`).
    pub fn expired(&self) -> bool {
        now_unix() >= self.expires_at
    }
}

/// Microsoft To Do's permission (issue #476), among [`GRAPH_SCOPE`]'s.
const TASKS_PERMISSION: &str = "https://graph.microsoft.com/Tasks.ReadWrite";

/// A fresh access token from a refresh token. A Graph account signed in before Microsoft To Do
/// was asked for (issue #476) can't be given it so: Microsoft refreshes only what the sign-in
/// asked for, and refused the whole refresh, which stopped its mail until it signed in again
/// (where its organisation lets no one consent, until an administrator approved it). Refused,
/// it's asked again without To Do: the mail, calendars and contacts go on, and its tasks are
/// said to wait for a sign-in. A refresh token refused that way too is refused as it was.
pub fn refresh(p: &Provider, refresh_token: &str) -> Result<Tokens> {
    let fields = || vec![("grant_type", "refresh_token".into()), ("refresh_token", refresh_token.to_string())];
    match (token_request(p, fields(), ""), without_to_do(p)) {
        (Err(NetError::Auth(why)), Some(before)) => {
            token_request(&before, fields(), "").map_err(|e| if matches!(e, NetError::Auth(_)) { NetError::Auth(why) } else { e })
        }
        (r, _) => r,
    }
}

/// `p` without Microsoft To Do's permission, when it asks for it.
fn without_to_do(p: &Provider) -> Option<Provider> {
    p.scope
        .split(' ')
        .any(|s| s == TASKS_PERMISSION)
        .then(|| Provider { scope: p.scope.split(' ').filter(|s| *s != TASKS_PERMISSION).collect::<Vec<_>>().join(" "), ..p.clone() })
}

/// The query parameters of a request target (`/?code=…&state=…`).
fn query_params(target: &str) -> Vec<(String, String)> {
    let q = target.split_once('?').map_or("", |(_, q)| q);
    q.split('&').filter_map(|kv| kv.split_once('=')).map(|(k, v)| (unpct(k), unpct(&v.replace('+', " ")))).collect()
}

pub(crate) fn unpct(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match (b.get(i), b.get(i + 1..i + 3)) {
            (Some(b'%'), Some(h)) if std::str::from_utf8(h).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).is_some() => {
                out.push(std::str::from_utf8(h).ok().and_then(|h| u8::from_str_radix(h, 16).ok()).unwrap_or(b'?'));
                i += 3;
            }
            (Some(c), _) => {
                out.push(*c);
                i += 1;
            }
            (None, _) => break,
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Run the browser sign-in: `open` shows the provider's page (the system browser), the
/// redirect comes back to a listener on 127.0.0.1, and the code becomes tokens.
///
/// A Graph sign-in refused with Microsoft To Do's permission asks again at once without it
/// (issue #476): an organisation that approved MailCraft before To Do was asked for, and lets
/// no one else approve an app, showed **Need admin approval** to every new sign-in, and the mail
/// waited on an administrator. Its tasks then wait for To Do's permission, as a sign-in from
/// before it does.
pub fn authorize(p: &Provider, login_hint: &str, open: &mut dyn FnMut(&str) -> std::result::Result<(), String>, timeout: Duration) -> Result<Tokens> {
    let without = without_to_do(p);
    match (authorize_with(p, login_hint, open, timeout, REQUEST_LINE_WAIT, without.is_some())?, without) {
        (Signed::In(t), _) => Ok(t),
        (Signed::Refused(_), Some(without)) => match authorize_with(&without, login_hint, open, timeout, REQUEST_LINE_WAIT, false)? {
            Signed::In(t) => Ok(t),
            Signed::Refused(why) => Err(why),
        },
        (Signed::Refused(why), None) => Err(why),
    }
}

/// How a browser sign-in came back: signed in, or refused (cancelled, or not approved).
enum Signed {
    In(Tokens),
    Refused(NetError),
}

/// How long one connection to the redirect listener has to send its request line. A browser
/// sends it at once; one that sends nothing (a speculative connection) is let go after this,
/// so the redirect waiting behind it isn't held up for long.
const REQUEST_LINE_WAIT: Duration = Duration::from_secs(2);

/// The longest request line read from the redirect listener.
const REQUEST_LINE_MAX: usize = 8192;

/// The most read of one request to the redirect listener: its line and its headers.
const REQUEST_MAX: usize = 64 * 1024;

/// The first line of a request on `sock`, or `None` when the connection doesn't send a whole
/// one (at most [`REQUEST_LINE_MAX`] bytes) within `wait`, or fails.
///
/// The request's headers are read to their end too (within `wait`, at most [`REQUEST_MAX`]
/// bytes in all): a connection closed with part of the request unread can be reset, and the
/// browser then shows an error instead of the page written to it.
fn request_line(sock: &TcpStream, wait: Duration) -> Option<String> {
    sock.set_nonblocking(false).ok()?;
    let until = Instant::now().checked_add(wait)?;
    let mut got: Vec<u8> = Vec::new();
    // Where the line ends in `got`, once it has.
    let mut line_end: Option<usize> = None;
    let mut buf = [0u8; 1024];
    loop {
        let chunk = until
            .checked_duration_since(Instant::now())
            .filter(|d| !d.is_zero())
            .and_then(|left| sock.set_read_timeout(Some(left)).ok())
            .and_then(|()| (&*sock).read(&mut buf).ok())
            .and_then(|n| buf.get(..n))
            .filter(|c| !c.is_empty());
        // Out of time, closed or failed: the line counts if it came whole.
        let Some(chunk) = chunk else {
            break;
        };
        // An empty line ends the headers; it may have begun in the read before.
        let from = got.len().saturating_sub(2);
        got.extend_from_slice(chunk);
        if line_end.is_none() {
            line_end = got.iter().position(|&b| b == b'\n');
            if line_end.unwrap_or(got.len()) > REQUEST_LINE_MAX {
                return None;
            }
        }
        let tail = got.get(from..).unwrap_or_default();
        let ended = tail.windows(2).any(|w| w == b"\n\n") || tail.windows(3).any(|w| w == b"\n\r\n");
        if line_end.is_some() && (ended || got.len() >= REQUEST_MAX) {
            break;
        }
    }
    let line = got.get(..line_end?)?;
    Some(String::from_utf8_lossy(line).into_owned())
}

/// The page after a refusal by an account that may be an organisation's: what its administrator
/// can do, as that's who the page before may have asked for (issue #582).
const NOT_APPROVED: &str = "MailCraft wasn't allowed to sign in. If Microsoft said <b>Need admin approval</b>, your organisation's administrator has to approve MailCraft first: <a href=\"https://github.com/ZIDAN44/mailcraft/blob/main/docs/oauth.md#your-organisation-needs-to-approve-mailcraft\">what to ask for</a>. Otherwise, close this window and try again.";

/// Microsoft gave an account that may be an organisation's no access, and `why`.
fn access_refused(why: &str) -> String {
    format!("{} ({why})", mailcraft_model::MICROSOFT_ACCESS_REFUSED)
}

/// [`authorize`], with how long each connection to the listener may take to send its request
/// line, and whether a refusal is asked again (the page then says so).
fn authorize_with(
    p: &Provider,
    login_hint: &str,
    open: &mut dyn FnMut(&str) -> std::result::Result<(), String>,
    timeout: Duration,
    line_wait: Duration,
    again: bool,
) -> Result<Signed> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let redirect = format!("http://127.0.0.1:{}/", listener.local_addr()?.port());
    let state = b64url(&random(16)?);
    let (verifier, challenge) = pkce()?;
    let mut url = format!(
        "{}?response_type=code&client_id={}&redirect_uri={}&scope={}&state={state}&code_challenge={challenge}&code_challenge_method=S256",
        p.auth_url,
        pct(&p.client_id),
        pct(&redirect),
        pct(&format!("{}{}", p.scope, identity_scope(p)))
    );
    if !login_hint.is_empty() {
        url.push_str(&format!("&login_hint={}", pct(login_hint)));
    }
    if p.id == "google" {
        // A refresh token, every time.
        url.push_str("&access_type=offline&prompt=consent");
    }
    open(&url).map_err(|e| NetError::Protocol(format!("the browser couldn't be opened: {e}")))?;
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + timeout;
    // An account that may be an organisation's, whose administrator may have to approve MailCraft.
    let organisations = p.id == "microsoft" && !mailcraft_model::microsoft_consumer(login_hint);
    let code = loop {
        if Instant::now() > deadline {
            // Its page closed at **Need admin approval** never comes back here.
            let why = "the sign-in wasn't finished in time";
            return Err(NetError::Auth(if organisations { access_refused(why) } else { why.into() }));
        }
        let (sock, _) = match listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            // A connection that went away before it was taken.
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset | ErrorKind::Interrupted) => continue,
            Err(e) => return Err(e.into()),
        };
        // One connection that sends nothing, half a line or fails is that connection's
        // trouble: the redirect may be waiting behind it.
        let Some(line) = request_line(&sock, line_wait) else {
            continue;
        };
        let target = line.split_whitespace().nth(1).unwrap_or("");
        let params = query_params(target);
        let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone());
        // Stray requests (a favicon) are ignored; only the redirect with our state counts.
        if get("state").as_deref() != Some(state.as_str()) {
            let _ = (&sock).write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        // Going back from Microsoft's **Need admin approval** comes as a refusal like any other.
        let approval = organisations && matches!(get("error").as_deref(), Some("access_denied" | "consent_required"));
        let (status, page) = match (get("code"), get("error")) {
            (Some(_), _) => ("200 OK", "You're signed in to MailCraft. You can close this window."),
            _ if again => ("400 Bad Request", "MailCraft asks again, without Microsoft To Do. You can close this window."),
            _ if approval => ("400 Bad Request", NOT_APPROVED),
            _ => ("400 Bad Request", "MailCraft wasn't allowed to sign in. You can close this window and try again."),
        };
        let body = format!("<!doctype html><meta charset=utf-8><title>MailCraft</title><p style=\"font:16px sans-serif;margin:3em\">{page}</p>");
        let _ = (&sock).write_all(
            format!(
                "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        );
        match (get("code"), get("error")) {
            (Some(c), _) => break c,
            (None, e) => {
                let e = e.unwrap_or_default();
                let why = if approval { access_refused(&e) } else { format!("{} sign-in was cancelled ({e})", p.name) };
                return Ok(Signed::Refused(NetError::Auth(why)));
            }
        }
    };
    token_request(
        p,
        vec![("grant_type", "authorization_code".into()), ("code", code), ("redirect_uri", redirect), ("code_verifier", verifier)],
        identity_scope(p),
    )
    .map(Signed::In)
}

/// The SASL XOAUTH2 initial response (base64 of `user=…^Aauth=Bearer …^A^A`).
pub fn xoauth2(user: &str, token: &str) -> String {
    mailcraft_model::base64::encode(format!("user={user}\x01auth=Bearer {token}\x01\x01").as_bytes())
}

use std::io::Read as _;

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The organisation's own registration (issue #245): its client id, and sign-in at its
    /// directory, else at any work or school account's; only for the accounts of its domains.
    #[test]
    fn microsoft_through_the_organisations_registration() {
        let app = |domains: &[&str], id: &str, tenant: Option<&str>| OrganisationApp {
            domains: domains.iter().map(|d| d.to_string()).collect(),
            client_id: id.into(),
            tenant: tenant.map(str::to_string),
        };
        let apps =
            [app(&["contoso.example"], "0f1e2d3c-aaaa-bbbb-cccc-111122223333", Some("contoso.example")), app(&["fabrikam.example"], "0f1e", None)];
        let p = microsoft_for(&apps, "Riley@Contoso.example").unwrap();
        assert_eq!(p.client_id, "0f1e2d3c-aaaa-bbbb-cccc-111122223333");
        assert_eq!(p.auth_url, "https://login.microsoftonline.com/contoso.example/oauth2/v2.0/authorize");
        assert!(p.token_url.starts_with("https://login.microsoftonline.com/contoso.example/"));
        let any = microsoft_for(&apps, "zoe@fabrikam.example").unwrap();
        assert!(any.client_id == "0f1e" && any.auth_url.contains("/organizations/"));
        // Another domain's account, a personal one among them: MailCraft's own registration,
        // where this build has one (none in a test build), never the organisation's.
        assert!(microsoft_for(&apps, "me@outlook.example").is_none_or(|p| p.auth_url.contains("/common/") && !p.client_id.starts_with("0f1e")));
        // No account yet: MailCraft's own, else the organisation's, so sign-in is offered.
        assert!(microsoft_for(&apps, "").is_some());
    }

    /// A Graph account's scope takes the .Shared permissions when (and only when) it has shared
    /// mailboxes: Microsoft's delegate access refuses the mailbox without them.
    #[test]
    fn graph_scope_takes_the_shared_permissions_with_shared_mailboxes() {
        // A registration through the organisation's app (issue #245), as no build of the tests
        // carries MailCraft's own.
        set_organisation_apps(vec![OrganisationApp {
            domains: vec!["contoso.example".into()],
            client_id: "0f1e2d3c-aaaa-bbbb-cccc-111122223333".into(),
            tenant: Some("contoso.example".into()),
        }]);
        let mut a = mailcraft_model::AccountConfig {
            email: "riley@contoso.example".into(),
            oauth: Some("microsoft".into()),
            graph: Some(mailcraft_model::GRAPH_URL.into()),
            ..Default::default()
        };
        let plain = provider_for_account(&a).unwrap();
        assert!(
            plain.scope.contains("Mail.ReadWrite ") && !plain.scope.contains("Mail.ReadWrite.Shared") && !plain.scope.contains("Mail.Send.Shared"),
            "no shared mailboxes, no .Shared mail permissions: {}",
            plain.scope
        );
        a.shared_mailboxes = vec!["help@contoso.example".into()];
        let shared = provider_for_account(&a).unwrap();
        assert!(shared.scope.contains("Mail.ReadWrite.Shared"), "{}", shared.scope);
        assert!(shared.scope.contains("Mail.Send.Shared"), "{}", shared.scope);
        assert!(shared.scope.contains("Tasks.ReadWrite"), "{}", shared.scope);
        assert!(shared.scope.contains("offline_access"), "{}", shared.scope);
    }

    /// Issue #476: a Graph account signed in before Microsoft To Do was asked for keeps its mail.
    /// Its refresh, refused with To Do's permission, is asked again without it; a refresh token
    /// refused both ways is refused as before, and another account's refresh is asked once.
    #[test]
    fn a_sign_in_from_before_to_do_still_refreshes() {
        assert!(GRAPH_SCOPE.split(' ').any(|s| s == TASKS_PERMISSION), "{GRAPH_SCOPE}");
        let json = |status: &str, body: &str| {
            format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
        };
        let not_consented = r#"{"error":"invalid_grant","error_description":"AADSTS65001: The user or administrator has not consented"}"#;
        let (base, seen) = crate::http::tests::serve(vec![
            json("400 Bad Request", not_consented),
            json("200 OK", r#"{"access_token":"mail-only","expires_in":3600}"#),
            json("400 Bad Request", not_consented),
            json("400 Bad Request", r#"{"error":"invalid_grant","error_description":"AADSTS70008: expired"}"#),
            json("400 Bad Request", r#"{"error":"invalid_grant"}"#),
        ]);
        let graph = Provider { scope: GRAPH_SCOPE.into(), ..local(&format!("{base}/token")) };
        assert_eq!(refresh(&graph, "r1").unwrap().access, "mail-only");
        assert!(matches!(refresh(&graph, "r2"), Err(NetError::Auth(m)) if m.contains("AADSTS65001")));
        assert!(matches!(refresh(&local(&format!("{base}/token")), "r3"), Err(NetError::Auth(_))));
        let seen = seen.join().unwrap();
        let tasks = crate::http::pct(TASKS_PERMISSION);
        let asked: Vec<bool> = seen.iter().map(|r| r.contains(&tasks)).collect();
        assert_eq!(asked, [true, false, true, false, false], "{seen:?}");
        assert!(seen[1].contains(&crate::http::pct("https://graph.microsoft.com/Mail.ReadWrite")), "{}", seen[1]);
    }

    /// Issue #582: going back from Microsoft's **Need admin approval** said the user had cancelled.
    /// It says who can approve, in the browser (with where that's explained) and in the window; a
    /// personal account, another provider and any other error are said as before.
    #[test]
    fn a_refusal_says_an_administrator_may_have_to_approve() {
        let microsoft = Provider { id: "microsoft".into(), name: "Microsoft".into(), ..local("http://127.0.0.1:1/token") };
        let google = Provider { id: "google".into(), name: "Google".into(), ..microsoft.clone() };
        let refused = |p: &Provider, hint: &str, error: &'static str| {
            let (tx, page) = std::sync::mpsc::channel();
            let mut back = |url: &str| -> std::result::Result<(), String> {
                let params = query_params(url);
                let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
                let (redirect, state, tx) = (get("redirect_uri"), get("state"), tx.clone());
                std::thread::spawn(move || {
                    let r = crate::http::get(&format!("{redirect}?error={error}&state={state}"), 10_000);
                    let _ = tx.send(r.map(|r| String::from_utf8_lossy(&r.body).into_owned()).unwrap_or_default());
                });
                Ok(())
            };
            let Err(NetError::Auth(said)) = authorize(p, hint, &mut back, Duration::from_secs(10)) else { panic!("{error}: signed in") };
            (said, page.recv_timeout(Duration::from_secs(10)).unwrap())
        };
        for (hint, error) in [("zoe@studio.example", "access_denied"), ("zoe@studio.example", "consent_required"), ("", "access_denied")] {
            let (said, page) = refused(&microsoft, hint, error);
            assert!(said.starts_with(mailcraft_model::MICROSOFT_ACCESS_REFUSED) && said.contains(error), "{said}");
            assert!(page.contains("Need admin approval") && page.contains("#your-organisation-needs-to-approve-mailcraft"), "{page}");
        }
        for (p, hint, error) in [
            (&microsoft, "zoe@outlook.com", "access_denied"),
            (&google, "zoe@studio.example", "access_denied"),
            (&microsoft, "zoe@studio.example", "server_error"),
        ] {
            let (said, page) = refused(p, hint, error);
            assert!(said.contains("was cancelled") && !page.contains("admin approval"), "{hint} {error}: {said} {page}");
        }
        // The page closed there: nothing comes back, and it's said once the wait is over.
        let closed = |hint: &str| authorize(&microsoft, hint, &mut |_: &str| Ok(()), Duration::ZERO).err().unwrap().to_string();
        assert!(closed("zoe@studio.example").contains(mailcraft_model::MICROSOFT_ACCESS_REFUSED), "{}", closed("zoe@studio.example"));
        assert!(!closed("zoe@outlook.com").contains("administrator"), "{}", closed("zoe@outlook.com"));
    }

    /// Issue #476: a Graph sign-in refused with To Do's permission (an organisation that approved
    /// MailCraft before it and lets no one else approve it) is asked again without it, and signs
    /// in; refused again, it's refused. A sign-in that asks for no To Do is asked once.
    #[test]
    fn a_sign_in_refused_with_to_do_is_asked_again_without_it() {
        let json =
            |body: &str| format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes();
        let (base, seen) = crate::http::tests::serve(vec![json(r#"{"access_token":"mail-only","refresh_token":"r1","expires_in":3600}"#)]);
        let graph = Provider { scope: GRAPH_SCOPE.into(), ..local(&format!("{base}/token")) };
        let tasks = crate::http::pct(TASKS_PERMISSION);
        // The "browser": refused while To Do is asked for (or always), signed in otherwise.
        fn browser(opened: &mut Vec<String>, always: bool) -> impl FnMut(&str) -> std::result::Result<(), String> + '_ {
            move |url: &str| {
                opened.push(url.to_string());
                let params = query_params(url);
                let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
                let (redirect, state) = (get("redirect_uri"), get("state"));
                let refused = always || url.contains(&crate::http::pct(TASKS_PERMISSION));
                let answer = if refused { "error=access_denied" } else { "code=the-code" };
                std::thread::spawn(move || {
                    let _ = crate::http::get(&format!("{redirect}?{answer}&state={state}"), 10_000);
                });
                Ok(())
            }
        }
        let mut opened = Vec::new();
        let t = authorize(&graph, "", &mut browser(&mut opened, false), Duration::from_secs(10)).unwrap();
        assert_eq!(t.access, "mail-only");
        assert_eq!(opened.iter().map(|u| u.contains(&tasks)).collect::<Vec<_>>(), [true, false], "{opened:?}");
        assert!(opened[1].contains(&crate::http::pct("https://graph.microsoft.com/Mail.ReadWrite")), "{}", opened[1]);
        let mut opened = Vec::new();
        assert!(
            matches!(authorize(&graph, "", &mut browser(&mut opened, true), Duration::from_secs(10)), Err(NetError::Auth(m)) if m.contains("access_denied"))
        );
        assert_eq!(opened.len(), 2);
        let mut opened = Vec::new();
        assert!(authorize(&local(&format!("{base}/token")), "", &mut browser(&mut opened, true), Duration::from_secs(10)).is_err());
        assert_eq!(opened.len(), 1);
        assert_eq!(seen.join().unwrap().len(), 1);
    }

    /// A provider whose endpoints are local test servers.
    pub(crate) fn local(token_url: &str) -> Provider {
        Provider {
            id: "test".into(),
            name: "Test".into(),
            auth_url: "http://127.0.0.1:9/auth".into(),
            token_url: token_url.into(),
            scope: "mail".into(),
            client_id: "mailcraft-test".into(),
            client_secret: None,
        }
    }

    #[test]
    fn pkce_and_helpers() {
        let (v, c) = pkce().unwrap();
        assert!(v.len() >= 43 && !v.contains(['+', '/', '=']));
        assert_eq!(c, b64url(ring::digest::digest(&ring::digest::SHA256, v.as_bytes()).as_ref()));
        // RFC 7636 appendix B.
        assert_eq!(
            b64url(ring::digest::digest(&ring::digest::SHA256, b"dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk").as_ref()),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
        assert_eq!(xoauth2("a@b.c", "tok"), mailcraft_model::base64::encode(b"user=a@b.c\x01auth=Bearer tok\x01\x01"));
        assert_eq!(query_params("/?code=4%2F0A&state=s+1"), vec![("code".to_string(), "4/0A".to_string()), ("state".into(), "s 1".into())]);
        assert_eq!(provider_for_host("IMAP.gmail.com"), Some("google"));
        assert_eq!(provider_for_host("outlook.office365.com"), Some("microsoft"));
        assert_eq!(provider_for_host("mail.example.org"), None);
        assert!(provider("nope").is_none());
        // A Google sign-in asks for the mail, the calendars and the contacts.
        let asked: Vec<&str> = GOOGLE_SCOPE.split(' ').collect();
        assert_eq!(asked, ["https://mail.google.com/", "https://www.googleapis.com/auth/calendar", "https://www.googleapis.com/auth/carddav"]);
        // Who signed in, from an ID token's claims.
        let token = |claims: &str| format!("e30.{}.sig", b64url(claims.as_bytes()));
        assert_eq!(
            id_token_user(&token(r#"{"preferred_username":"Zoe@Live.example","email":"zoe@outlook.example"}"#)).as_deref(),
            Some("zoe@outlook.example")
        );
        assert_eq!(id_token_user(&token(r#"{"preferred_username":"zoe@live.example"}"#)).as_deref(), Some("zoe@live.example"));
        assert_eq!(id_token_user(&token(r#"{"name":"Zoe"}"#)), None);
        for junk in ["", "a", "a.b.c", "a.!!!.c", "a.e30"] {
            assert_eq!(id_token_user(junk), None, "{junk}");
        }
    }

    #[test]
    fn browser_sign_in_then_refresh() {
        let json = |status: &str, body: &str| {
            format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
        };
        let (base, seen) = crate::http::tests::serve(vec![
            json("200 OK", r#"{"access_token":"good-token","refresh_token":"r1","expires_in":3600}"#),
            json("200 OK", r#"{"access_token":"fresh","expires_in":3600}"#),
            json("400 Bad Request", r#"{"error":"invalid_grant"}"#),
        ]);
        let p = local(&format!("{base}/token"));
        // The "browser": follow the redirect with a code, after a stray request.
        let mut opened = String::new();
        let mut browser = |url: &str| -> std::result::Result<(), String> {
            opened = url.to_string();
            let params = query_params(url);
            let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let redirect = get("redirect_uri");
            let state = get("state");
            std::thread::spawn(move || {
                let _ = crate::http::get(&format!("{redirect}favicon.ico"), 100);
                let _ = crate::http::get(&format!("{redirect}?code=the-code&state={state}"), 10_000);
            });
            Ok(())
        };
        let t = authorize(&p, "zoe@x.example", &mut browser, Duration::from_secs(10)).unwrap();
        assert_eq!((t.access.as_str(), t.refresh.as_deref()), ("good-token", Some("r1")));
        assert!(opened.contains("code_challenge_method=S256") && opened.contains("login_hint=zoe%40x.example"), "{opened}");
        let t = refresh(&p, "r1").unwrap();
        // Expiry is wall-clock time (it goes on while the computer sleeps), a minute early.
        assert!((now_unix() + 3500..=now_unix() + 3540).contains(&t.expires_at), "{}", t.expires_at);
        assert!(!t.expired() && Tokens { expires_at: now_unix() - 1, ..t.clone() }.expired());
        assert_eq!((t.access.as_str(), t.refresh), ("fresh", None));
        assert!(matches!(refresh(&p, "revoked"), Err(NetError::Auth(m)) if m.contains("invalid_grant")));
        let seen = seen.join().unwrap();
        assert!(
            seen[0].contains("grant_type=authorization_code") && seen[0].contains("code=the-code") && seen[0].contains("code_verifier="),
            "{}",
            seen[0]
        );
        assert!(seen[1].contains("grant_type=refresh_token&refresh_token=r1"));
        // Both ask for the permissions again (a Microsoft token for IMAP alone can't send).
        assert!(seen[0].contains("scope=mail") && seen[1].contains("scope=mail"), "{}", seen[1]);
        // A denied sign-in is an error, not a hang.
        let mut deny = |url: &str| -> std::result::Result<(), String> {
            let params = query_params(url);
            let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let (redirect, state) = (get("redirect_uri"), get("state"));
            std::thread::spawn(move || {
                let _ = crate::http::get(&format!("{redirect}?error=access_denied&state={state}"), 10_000);
            });
            Ok(())
        };
        assert!(matches!(authorize(&p, "", &mut deny, Duration::from_secs(10)), Err(NetError::Auth(m)) if m.contains("access_denied")));
    }

    /// A connection that sends nothing (a browser's speculative one) or half a line and goes
    /// away is passed over: the redirect waiting behind it still signs in, and only its code counts.
    #[test]
    fn stray_connections_dont_fail_the_sign_in() {
        let json = r#"{"access_token":"good-token","refresh_token":"r1","expires_in":3600}"#;
        let reply = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{json}", json.len());
        let (base, seen) = crate::http::tests::serve(vec![reply.into_bytes()]);
        let p = local(&format!("{base}/token"));
        let mut held = Vec::new();
        let mut browser = |url: &str| -> std::result::Result<(), String> {
            let params = query_params(url);
            let get = |k: &str| params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone()).unwrap_or_default();
            let (redirect, state) = (get("redirect_uri"), get("state"));
            let addr = redirect.trim_start_matches("http://").trim_end_matches('/').to_string();
            // Silent, and kept open until the sign-in is over.
            held.push(std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?);
            // Half a request line (with a code of its own), then gone.
            let mut half = std::net::TcpStream::connect(&addr).map_err(|e| e.to_string())?;
            half.write_all(b"GET /?code=stray-code&sta").map_err(|e| e.to_string())?;
            drop(half);
            std::thread::spawn(move || {
                let _ = crate::http::get(&format!("{redirect}?code=the-code&state={state}"), 10_000);
            });
            Ok(())
        };
        let started = Instant::now();
        let Signed::In(t) = authorize_with(&p, "", &mut browser, Duration::from_secs(10), Duration::from_millis(300), false).unwrap() else {
            panic!("refused")
        };
        assert_eq!(t.access, "good-token");
        assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
        let seen = seen.join().unwrap();
        assert!(seen[0].contains("code=the-code") && !seen[0].contains("stray-code"), "{}", seen[0]);
        drop(held);
    }

    /// A browser's request is read to the end of its headers before it is answered (they come
    /// in more than one read): answered and closed with part of it unread, the connection can
    /// be reset and the page lost. Headers that never end don't hold the answer back for good.
    #[test]
    fn a_request_is_read_to_the_end_of_its_headers() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let serve = |wait: Duration| {
            let listener = listener.try_clone().unwrap();
            std::thread::spawn(move || {
                let (sock, _) = listener.accept().unwrap();
                let line = request_line(&sock, wait);
                (&sock).write_all(b"answered").unwrap();
                line
            })
        };
        let server = serve(Duration::from_secs(30));
        let mut browser = TcpStream::connect(addr).unwrap();
        browser.write_all(b"GET /?code=c&state=s HTTP/1.1\r\nHost: 127.0.0.1\r\n").unwrap();
        // Nothing is answered while headers are still to come.
        browser.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
        let mut early = [0u8; 8];
        let e = browser.read(&mut early).unwrap_err();
        assert!(matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut), "{e}");
        // The rest, several reads long, its empty line split in two.
        browser.write_all(format!("Cookie: {}\r\n\r", "c".repeat(5000)).as_bytes()).unwrap();
        browser.write_all(b"\n").unwrap();
        browser.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
        let mut answer = String::new();
        browser.read_to_string(&mut answer).unwrap();
        assert_eq!(answer, "answered");
        assert_eq!(server.join().unwrap().as_deref(), Some("GET /?code=c&state=s HTTP/1.1\r"));
        // Headers with no end: the line still counts, at the cap or when the time is up.
        for (wait, headers) in [(Duration::from_secs(30), "h".repeat(REQUEST_MAX)), (Duration::from_millis(200), "Host: x\r\n".to_string())] {
            let server = serve(wait);
            let mut browser = TcpStream::connect(addr).unwrap();
            browser.write_all(format!("GET / HTTP/1.1\n{headers}").as_bytes()).unwrap();
            assert_eq!(server.join().unwrap().as_deref(), Some("GET / HTTP/1.1"));
        }
        // And a line that is too long, or never whole, is still no request.
        for sent in ["G".repeat(REQUEST_LINE_MAX + 2) + "\n\n", "GET /?code=c".to_string()] {
            let server = serve(Duration::from_millis(200));
            let mut browser = TcpStream::connect(addr).unwrap();
            let _ = browser.write_all(sent.as_bytes());
            assert_eq!(server.join().unwrap(), None);
        }
    }

    /// Test hang, and what it brought to light: the sign-in service failing (HTTP 5xx or 429, or
    /// RFC 6749's `server_error` and `temporarily_unavailable`) was taken for a refusal, which
    /// asks to sign in again. It refused nothing: the connection is dropped and tried again
    /// later. Its refusals (`invalid_grant`, `invalid_client`) still ask to sign in.
    #[test]
    fn a_failing_sign_in_service_refuses_nothing() {
        let answers = [
            ("503 Service Unavailable", r#"{"error":"temporarily_unavailable"}"#, false),
            ("500 Internal Server Error", r#"{"error":"server_error","error_description":"oops"}"#, false),
            ("502 Bad Gateway", "<html>down</html>", false),
            ("429 Too Many Requests", r#"{"error":"throttled"}"#, false),
            ("400 Bad Request", r#"{"error":"temporarily_unavailable"}"#, false),
            ("200 OK", r#"{"error":"server_error"}"#, false),
            ("400 Bad Request", r#"{"error":"invalid_grant","error_description":"revoked"}"#, true),
            ("401 Unauthorized", r#"{"error":"invalid_client"}"#, true),
        ];
        let reply = |status: &str, body: &str| {
            format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).into_bytes()
        };
        let (base, seen) = crate::http::tests::serve(answers.iter().map(|(status, body, _)| reply(status, body)).collect());
        let p = local(&format!("{base}/token"));
        for (status, body, refused) in answers {
            let e = refresh(&p, "r1").unwrap_err();
            assert_eq!(matches!(e, NetError::Auth(_)), refused, "{status} {body}: {e}");
            assert!(refused || e.is_fatal(), "dropped and tried again: {status} {body}: {e}");
        }
        assert_eq!(seen.join().unwrap().len(), answers.len());
    }
}
