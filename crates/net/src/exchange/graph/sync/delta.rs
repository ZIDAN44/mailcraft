//! A folder brought up to date by Graph's delta queries (issue #460): its first sync lists its
//! newest window through one, whose link then says what changed since, each sync (nothing, most
//! of the time), where every sync listed the whole window again: minutes at each start on a big
//! mailbox, and a change elsewhere seen only once the sync came round to its folder.

use std::collections::HashMap;

use super::*;
use crate::exchange::window::{Listing, apply_listing};

/// Preferences sent with a delta query's pages: [`PREFER`]'s, and pages as big as a listing's
/// (Graph's own are of 10 messages).
const DELTA_PREFER: &str = "IdType=\"ImmutableId\", outlook.timezone=\"UTC\", odata.maxpagesize=1000";
/// Pages of one delta round, at most (a big window's first, in pages of 10).
pub(super) const DELTA_PAGES: usize = 100_000;
/// Changes one delta round says, at most.
const DELTA_MAX: usize = 200_000;
/// The biggest window a first round brings in: a delta query filtered by when mail came says
/// 5,000 messages at most (Microsoft's documentation). A bigger one is listed whole, as before,
/// but for Keep all messages (no window, [`usize::MAX`]): its first round is the whole folder,
/// unfiltered, which a delta query says however big ([`whole`], issue #499).
const DELTA_WINDOW: usize = 5_000;

/// Whether folders kept with `window` are brought up to date by delta queries.
fn by_delta(window: usize) -> bool {
    window <= DELTA_WINDOW || window == usize::MAX
}

/// How a delta round ended.
#[derive(Debug)]
pub(super) enum Walk {
    /// What it said: the messages new or changed, the ids of those gone, and the link to ask
    /// next.
    Done { items: Vec<Value>, gone: Vec<String>, link: String },
    /// The link is no longer good (Graph forgets them): the folder is listed again.
    Gone,
    /// The server doesn't do delta queries as asked, and why: its folders are listed whole.
    Refused(String),
}

/// [`super::sync_folder_as`]'s work, in the mailbox the folder is in.
pub(super) fn sync(
    c: &Client,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    opts: &SyncOptions,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    categories::give(c, st, store, (account, seen), folder)?;
    let id = st.mailbox(folder)?.to_string();
    if st.delta_refused || !by_delta(opts.window) {
        // (A link of a smaller window's, from before, isn't asked of the list kept now.)
        forget_link(st, store, (account, seen), &id)?;
        st.rounds.remove(&id);
        return window::sync_folder_as(c, st, store, account, folder, opts, seen, midway);
    }
    // What changed is asked of a list filled from this server, as big as is wanted now: a folder
    // asked to keep more is listed again, and one that kept every message and no longer does (its
    // link says what changed in all of it). A link not to be asked goes before the new round:
    // left with the new list's window, should the sync stop after the list is saved, it would be
    // asked next time for what changed in the old window alone.
    let fs = store.load_folder(account, folder)?;
    let current = fs.validity == VALIDITY && fs.window >= opts.window && (fs.window == usize::MAX) == (opts.window == usize::MAX);
    drop(fs);
    if !current {
        forget_link(st, store, (account, seen), &id)?;
    }
    if opts.window != usize::MAX {
        st.rounds.remove(&id);
    }
    let walked = match st.deltas.get(&id).cloned() {
        Some(link) => match walk(c, link)? {
            Walk::Done { mut items, gone, link } => {
                let counts = c.counts(&id)?;
                let mut said = reminders::said(c, st, store, account, (folder, &id), &mut items)?;
                reminders::left(c, st, &id, &mut said)?;
                let r = apply_listing(c, st, store, (account, seen), folder, opts, Listing::Changes(said.flags, items, gone), counts, midway)?;
                reminders::kept(st, &id, &said.had);
                keep_link(st, &id, link);
                return Ok(r);
            }
            other => other,
        },
        None => Walk::Gone,
    };
    // What a whole folder's round listed before it ended otherwise.
    let mut listed = SyncReport::default();
    let walked = match walked {
        Walk::Gone if opts.window == usize::MAX => match whole::sync(c, st, store, (account, seen), (folder, &id), opts, midway)? {
            Ok(r) => return Ok(r),
            // Its newest are listed already: the rest at the next sync, a part at a time.
            Err((Walk::Refused(why), part)) if part.new > 0 => {
                refused(st, account, &why);
                return Ok(SyncReport { more_ahead: true, more_listed: true, ..part });
            }
            Err((stop, part)) => {
                listed = part;
                stop
            }
        },
        // (Every flagged message's reminder is asked again.)
        Walk::Gone => {
            st.reminders_left.remove(&id);
            first_round(c, &id, opts.window)?
        }
        refused => refused,
    };
    let mut report = match walked {
        Walk::Done { mut items, link, .. } => {
            let counts = c.counts(&id)?;
            let said = reminders::said(c, st, store, account, (folder, &id), &mut items)?;
            let r = apply_listing(c, st, store, (account, seen), folder, opts, Listing::Newest(said.flags, items), counts, midway)?;
            keep_link(st, &id, link);
            r
        }
        // (A round just begun said its link was gone: listed whole, asked again next time.)
        Walk::Gone => {
            st.deltas.remove(&id);
            window::sync_folder_as(c, st, store, account, folder, opts, seen, midway)?
        }
        Walk::Refused(why) => {
            refused(st, account, &why);
            window::sync_folder_as(c, st, store, account, folder, opts, seen, midway)?
        }
    };
    whole::add(&mut report, &listed);
    Ok(report)
}

/// The server doesn't do delta queries as asked: its folders are listed whole on this run.
fn refused(st: &mut State, account: &str, why: &str) {
    log::info!("{account}: Microsoft Graph refused a delta query ({why}); folders are listed whole");
    st.delta_refused = true;
    st.deltas.clear();
    st.reminders_left.clear();
}

/// Each message's id and flags.
pub(super) fn said(items: &[Value]) -> Vec<(String, Flags)> {
    items.iter().filter_map(|m| Some((m.get("id")?.as_str()?.to_string(), flags(m)))).collect()
}

/// Folder `id`'s link forgotten, on disk too before anything else is written: the list is saved
/// with its new window without the state when it has no new number ([`State::save_list`]), and
/// MailCraft closed then asked the old link at the next start. Not forgotten when that fails, so
/// the next sync does it again.
fn forget_link(st: &mut State, store: &Store, (account, seen): (&str, u64), id: &str) -> Result<()> {
    let Some(link) = st.deltas.remove(id) else { return Ok(()) };
    let saved = crate::sync::if_kept(store, account, seen, || Ok(st.save(store, account)));
    if !matches!(saved, Ok(Ok(()))) {
        st.deltas.insert(id.to_string(), link);
    }
    Ok(saved??)
}

/// The link to ask folder `id` next, kept; those of folders no longer listed forgotten.
pub(super) fn keep_link(st: &mut State, id: &str, link: String) {
    st.deltas.insert(id.to_string(), link);
    let listed: HashSet<String> = st.mailboxes.values().cloned().collect();
    st.deltas.retain(|folder, _| listed.contains(folder));
    st.reminders_left.retain(|folder, _| listed.contains(folder));
}

/// A folder's first delta round: its newest `window` messages (those received since the
/// `window`th newest came), and the link to ask what changed.
fn first_round(c: &Client, id: &str, window: usize) -> Result<Walk> {
    let oldest = c.get(&format!(
        "/me/mailFolders/{}/messages?$top=1&$skip={}&$orderby=receivedDateTime%20desc&$select=receivedDateTime",
        seg(id),
        window.max(1) - 1
    ))?;
    let since = oldest.get("value").and_then(Value::as_array).and_then(|v| v.first()).and_then(|m| m.get("receivedDateTime")).and_then(Value::as_str);
    let mut url = url_of(c, id);
    // (Its time as Graph wrote it, whatever it is: only what a time holds is sent.)
    if let Some(since) = since.filter(|t| t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-:.+".contains(&b))) {
        url.push_str(&format!("&$filter=receivedDateTime%20ge%20{}", http::pct(since)));
    }
    walk(c, url)
}

/// The address of folder `id`'s first delta round, with no date to filter by: the whole folder.
/// Without the reminders' `$expand`, which Microsoft 365 refuses in a delta query ([`reminders`]).
pub(super) fn url_of(c: &Client, id: &str) -> String {
    c.url(&format!("/me/mailFolders/{}/messages/delta?$select={LIST_FIELDS}", seg(id)))
}

/// A delta round from `url` (a delta link, or a first round's address): its pages followed to
/// the link it ends with.
fn walk(c: &Client, mut url: String) -> Result<Walk> {
    // Each message as the round last said it: changed, or gone (a later page wins).
    let mut last: HashMap<String, Option<Value>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    for _ in 0..DELTA_PAGES {
        let (items, next) = match page(c, &url)? {
            Page::Said(items, next) => (items, next),
            Page::Stop(stop) => return Ok(stop),
        };
        for m in items {
            let Some(id) = m.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            let now = if m.get("@removed").is_some() { None } else { Some(m) };
            if last.insert(id.clone(), now).is_none() {
                order.push(id);
            }
        }
        if last.len() > DELTA_MAX {
            return Ok(Walk::Refused(format!("a round of more than {DELTA_MAX} changes")));
        }
        match next {
            Next::Link(link) => {
                let (mut items, mut gone) = (Vec::new(), Vec::new());
                for id in order {
                    match last.remove(&id) {
                        Some(Some(m)) => items.push(m),
                        Some(None) => gone.push(id),
                        None => {}
                    }
                }
                return Ok(Walk::Done { items, gone, link });
            }
            Next::Page(next) => url = next,
        }
    }
    Ok(Walk::Refused(format!("a round of more than {DELTA_PAGES} pages")))
}

/// A page of a delta round.
pub(super) enum Page {
    /// What it said (messages, and those gone, `@removed`), and what to ask next.
    Said(Vec<Value>, Next),
    /// The round ends otherwise.
    Stop(Walk),
}

/// What a page of a round ends with.
pub(super) enum Next {
    Page(String),
    /// The round is whole: the link that says what changed since.
    Link(String),
}

/// The page of a delta round at `url`, asked of the account's own server only, as is what it
/// says to ask next.
pub(super) fn page(c: &Client, url: &str) -> Result<Page> {
    let origin = http::Url::parse(&c.base)?.origin();
    let same = |link: &str| http::Url::parse(link).is_ok_and(|u| u.origin() == origin);
    if !same(url) {
        return Ok(Page::Stop(Walk::Gone));
    }
    let mut r = Request::get(url, MAX_JSON);
    for (name, value) in [("Authorization", c.auth.as_str()), ("Accept", "application/json"), ("Prefer", DELTA_PREFER)] {
        r = r.header(name, value);
    }
    let resp = c.send_through_limits(&r)?;
    let body: Option<Value> = serde_json::from_slice(&resp.body).ok();
    if let Some(stop) = stopped(resp.status, body.as_ref()) {
        return Ok(Page::Stop(stop));
    }
    status_error_of(resp.status, body.as_ref())?;
    let mut page = body.ok_or_else(|| NetError::Protocol("Graph: a delta page that isn't JSON".into()))?;
    let link = |k: &str| page.get(k).and_then(Value::as_str).map(str::to_string);
    let next = match (link("@odata.deltaLink"), link("@odata.nextLink")) {
        (Some(link), _) if same(&link) => Next::Link(link),
        (Some(_), _) => return Ok(Page::Stop(Walk::Refused("a delta link to another server".into()))),
        (None, Some(next)) if same(&next) => Next::Page(next),
        _ => return Ok(Page::Stop(Walk::Refused("a round that ended without a delta link".into()))),
    };
    let items = match page.get_mut("value").map(Value::take) {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    Ok(Page::Said(items, next))
}

/// How an answer ends a round, other than with its pages: a link Graph no longer knows (410
/// Gone, or a sync state it lost: "a 40X-series error" with a code such as `syncStateNotFound`,
/// Microsoft's documentation says, so a 404 too, which failed the folder at every sync), or a
/// query it doesn't take (400). `None`: go on.
fn stopped(status: u16, body: Option<&Value>) -> Option<Walk> {
    let error = body.and_then(|v| v.get("error"));
    let field = |k: &str| error.and_then(|e| e.get(k)).and_then(Value::as_str).unwrap_or_default().to_ascii_lowercase();
    let code = field("code");
    let lost = ["syncstate", "resyncrequired", "deltatoken", "synctoken"].iter().any(|w| code.contains(w));
    match status {
        410 => Some(Walk::Gone),
        // (Not the sign-in's or the limits' answers, which are the account's.)
        400..=499 if lost && !matches!(status, 401 | 403 | 429) => Some(Walk::Gone),
        400 | 501 => Some(Walk::Refused(format!("HTTP {status} {code} {}", field("message")).trim().to_string())),
        _ => None,
    }
}

impl Client {
    /// A folder's (total, unread).
    pub(super) fn counts(&self, folder: &str) -> Result<(u32, u32)> {
        let f = self.get(&format!("/me/mailFolders/{}?$select=totalItemCount,unreadItemCount", seg(folder)))?;
        let count = |k: &str| f.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        Ok((count("totalItemCount"), count("unreadItemCount")))
    }
}
