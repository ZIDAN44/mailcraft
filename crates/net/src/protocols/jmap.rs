//! JMAP on the desktop: the portable transport in `mailcraft-jmap`, run over this crate's HTTP
//! client (each request waits for its answer, so the transport's futures are ready at once),
//! plus push over the session's EventSource (RFC 8620 §7.3).

use mailcraft_model::{Folder, MessageKey, Op, Summary};
use mailcraft_store::Store;

pub use mailcraft_jmap::{FOUND_MAX, Mailbox, Round, State, VALIDITY, block_on, folders, name_special, session_url, utc_date};

use crate::sync::{Midway, SyncOptions, SyncReport};
use crate::{NetError, Result, http};

impl From<mailcraft_jmap::Error> for NetError {
    fn from(e: mailcraft_jmap::Error) -> NetError {
        use mailcraft_jmap::Error as E;
        match e {
            E::Io(m) => NetError::Io(std::io::Error::other(m)),
            E::Tls(m) => NetError::Tls(m),
            E::Protocol(m) => NetError::Protocol(m),
            E::No(m) => NetError::No(m),
            E::Bad(m) => NetError::Bad(m),
            E::Auth(m) => NetError::Auth(m),
            E::Closed(m) => NetError::Closed(m),
            E::Send(m) => NetError::Smtp(m),
            E::Store(e) => NetError::Store(e),
        }
    }
}

impl From<NetError> for mailcraft_jmap::Error {
    fn from(e: NetError) -> mailcraft_jmap::Error {
        use mailcraft_jmap::Error as E;
        match e {
            NetError::Io(e) => E::Io(e.to_string()),
            NetError::Tls(m) => E::Tls(m),
            NetError::Untrusted(shown) => E::Tls(shown.refusal()),
            NetError::Protocol(m) => E::Protocol(m),
            NetError::No(m) | NetError::NoFolder(m) | NetError::Refused(m) | NetError::Split(m) | NetError::MailboxClosed(m) => E::No(m),
            NetError::Bad(m) => E::Bad(m),
            NetError::Auth(m) => E::Auth(m),
            NetError::Closed(m) => E::Closed(m),
            NetError::Smtp(m) | NetError::Later(m) => E::Send(m),
            e @ NetError::Unconfirmed(_) => E::Send(e.to_string()),
            NetError::Store(e) => E::Store(e),
        }
    }
}

/// This crate's HTTP client, for the portable transport.
pub struct Blocking;

impl mailcraft_jmap::Http for Blocking {
    async fn send(&self, req: mailcraft_jmap::Request) -> mailcraft_jmap::Result<mailcraft_jmap::Response> {
        let r = http::Request { method: req.method, url: req.url, headers: req.headers, body: req.body, max: req.max };
        let (resp, bare) = http::send_noting(&r)?;
        // Sent on to another site, the sign-in left behind: its refusal isn't the password's
        // (found in review: a domain's own /.well-known/jmap sending MailCraft on to its provider
        // was said to have had the password refused).
        if let Some(host) = bare.filter(|_| matches!(resp.status, 401 | 403)) {
            return Err(mailcraft_jmap::Error::Protocol(format!(
                "the address sent MailCraft on to {host}, another site's: MailCraft won't send the password there. To use that server, type the server's address ({host})"
            )));
        }
        Ok(mailcraft_jmap::Response { status: resp.status, body: resp.body })
    }
}

/// A signed-in JMAP session.
pub struct Client(mailcraft_jmap::Client<Blocking>);

impl Client {
    /// Fetch the session and check it offers mail. `bearer` signs in with an OAuth access token.
    pub fn connect(url: &str, user: &str, secret: &str, bearer: bool) -> Result<Client> {
        Ok(Client(block_on(mailcraft_jmap::Client::connect(Blocking, url, user, secret, bearer))?))
    }

    /// Carry a new OAuth access token from now on.
    pub fn set_bearer(&mut self, token: &str) {
        self.0.set_bearer(token);
    }

    /// Listen for changes (`state` events, with `ping`s to keep the line open); `None` when the
    /// server doesn't push.
    pub fn events(&self) -> Result<Option<http::EventStream<crate::stream::Stream>>> {
        let Some(url) = self.0.events_url() else { return Ok(None) };
        http::open_events(&url, &[("Authorization", self.0.authorization())]).map(Some)
    }

    /// Space used and the limit in bytes for the whole account (RFC 9425); `None` without quotas.
    pub fn quota(&self) -> Result<Option<(u64, u64)>> {
        Ok(block_on(self.0.quota())?)
    }

    /// The automatic replies (RFC 8621 §8); an error when the server offers none.
    pub fn vacation(&self) -> Result<mailcraft_model::job::Vacation> {
        Ok(block_on(self.0.vacation())?)
    }

    pub fn set_vacation(&self, v: &mailcraft_model::job::Vacation) -> Result<()> {
        Ok(block_on(self.0.set_vacation(v))?)
    }
}

/// Refresh the folder list (and the mailbox ids behind it).
pub fn list_folders(c: &Client, st: &mut State, account: &str) -> Result<Vec<Folder>> {
    Ok(block_on(mailcraft_jmap::list_folders(&c.0, st, account))?)
}

/// [`sync_folder_as`] for an account as it is now (the tests').
#[cfg(test)]
pub fn sync_folder(c: &Client, st: &mut State, store: &Store, account: &str, folder: &str, opts: &SyncOptions) -> Result<SyncReport> {
    sync_folder_as(c, st, store, account, folder, opts, store.removals(account), &mut || {})
}

/// Bring one folder's cache up to date, for a worker that started when its account had been
/// removed `seen` times: a removal since, while the sync talks to the server, has it write
/// nothing of the account again.
pub fn sync_folder_as(
    c: &Client,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    Ok(block_on(mailcraft_jmap::sync_folder_as(&c.0, st, store, account, folder, opts, seen, midway))?)
}

/// What the server finds in a folder for a search (issue #4), brought into its list (unless the
/// account was removed since it had been removed `seen` times).
pub fn find_on_server(
    c: &Client,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    filter: &serde_json::Value,
    cap: usize,
) -> Result<(Vec<MessageKey>, usize)> {
    Ok(block_on(mailcraft_jmap::find_on_server(&c.0, st, store, (account, seen), folder, filter, cap))?)
}

/// Download one message's source (and cache it, unless the account was removed since it had been
/// removed `seen` times).
pub fn fetch_body(c: &Client, st: &State, store: &Store, key: &MessageKey, seen: u64) -> Result<(Vec<u8>, Option<Summary>)> {
    Ok(block_on(mailcraft_jmap::fetch_body(&c.0, st, store, key, seen))?)
}

/// Apply one change on the server.
pub fn apply_remote(c: &Client, st: &State, op: &Op) -> Result<()> {
    Ok(block_on(mailcraft_jmap::apply_remote(&c.0, st, op))?)
}

/// Give a message a new subject: a copy with it imported, the message destroyed (issue #392).
/// Its key now; `None` when it's gone from the server.
pub fn set_subject(c: &Client, st: &mut State, store: &Store, key: &MessageKey, subject: &str) -> Result<Option<MessageKey>> {
    Ok(block_on(mailcraft_jmap::set_subject(&c.0, st, store, key, subject))?)
}

/// The addresses the account's mail is sent from, as the server keeps them.
pub fn identities(c: &Client) -> Result<Vec<mailcraft_model::Identity>> {
    Ok(block_on(c.0.identities())?)
}

/// Store a message in a folder (a draft, or the copy of a sent message).
pub fn append(c: &Client, st: &State, folder: &str, raw: &[u8], keywords: &[&str]) -> Result<String> {
    Ok(block_on(mailcraft_jmap::append(&c.0, st, folder, raw, keywords))?)
}

/// Store a message in a folder unless it has one of this Message-ID: what was made.
pub fn append_once(
    c: &Client,
    st: &State,
    folder: &str,
    raw: &[u8],
    keywords: &[&str],
    message_id: (&str, usize),
) -> Result<Option<mailcraft_jmap::Made>> {
    Ok(block_on(mailcraft_jmap::append_once(&c.0, st, folder, raw, keywords, message_id))?)
}

/// Take out `made`, which [`append_once`] made, when the folder has another that comes before it:
/// whether one is there then.
pub fn keep_first(c: &Client, st: &State, folder: &str, message_id: &str, made: &mailcraft_jmap::Made) -> Result<bool> {
    Ok(block_on(mailcraft_jmap::keep_first(&c.0, st, folder, message_id, made))?)
}

/// Send a message: stored in the Sent folder, then submitted.
pub fn send(c: &Client, st: &State, sent: Option<&str>, raw: &[u8], from: &str, recipients: &[String]) -> Result<()> {
    Ok(block_on(mailcraft_jmap::send(&c.0, st, sent, raw, from, recipients))?)
}
