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
const DELTA_PAGES: usize = 100_000;
/// Changes one delta round says, at most.
const DELTA_MAX: usize = 200_000;
/// The biggest window a first round brings in: a delta query filtered by when mail came says
/// 5,000 messages at most (Microsoft's documentation), and Keep all messages has no window to
/// filter by. A bigger one is listed whole, as before.
const DELTA_WINDOW: usize = 5_000;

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
pub(super) fn sync(c: &Client, st: &mut State, store: &Store, (account, seen): (&str, u64), folder: &str, opts: &SyncOptions) -> Result<SyncReport> {
    let id = st.mailbox(folder)?.to_string();
    if st.delta_refused || opts.window > DELTA_WINDOW {
        // (A link of a smaller window's, from before, isn't asked of the list kept now.)
        st.deltas.remove(&id);
        return window::sync_folder_as(c, st, store, account, folder, opts, seen);
    }
    // What changed is asked of a list filled from this server, as big as is wanted now (a folder
    // asked to keep more is listed again).
    let fs = store.load_folder(account, folder)?;
    let current = fs.validity == VALIDITY && fs.window >= opts.window;
    let mut flagged: Vec<String> = fs.messages.iter().filter(|m| m.flags.flagged).filter_map(|m| st.id(m.key.uid).map(str::to_string)).collect();
    drop(fs);
    let walked = match st.deltas.get(&id).filter(|_| current).cloned() {
        Some(link) => match walk(c, link)? {
            Walk::Done { items, gone, link } => {
                let mut items = items;
                remember_changed(&mut flagged, &items);
                merge_flagged(c, &id, &mut items, &flagged);
                let counts = c.counts(&id)?;
                let said = said(&items);
                let r = apply_listing(c, st, store, (account, seen), folder, opts, Listing::Changes(said, items, gone), counts)?;
                keep_link(st, &id, link);
                return Ok(r);
            }
            other => other,
        },
        None => Walk::Gone,
    };
    let walked = match walked {
        Walk::Gone => first_round(c, &id, opts.window)?,
        refused => refused,
    };
    match walked {
        Walk::Done { items, link, .. } => {
            let mut items = items;
            remember_changed(&mut flagged, &items);
            merge_flagged(c, &id, &mut items, &flagged);
            let counts = c.counts(&id)?;
            let said = said(&items);
            let r = apply_listing(c, st, store, (account, seen), folder, opts, Listing::Newest(said, items), counts)?;
            keep_link(st, &id, link);
            Ok(r)
        }
        // (A round just begun said its link was gone: listed whole, asked again next time.)
        Walk::Gone => {
            st.deltas.remove(&id);
            window::sync_folder_as(c, st, store, account, folder, opts, seen)
        }
        Walk::Refused(why) => {
            log::info!("{account}: Microsoft Graph refused a delta query ({why}); folders are listed whole");
            st.delta_refused = true;
            st.deltas.clear();
            window::sync_folder_as(c, st, store, account, folder, opts, seen)
        }
    }
}

/// A reminder changed in Microsoft To Do need not change the Graph message's delta state. Add
/// those flagged-email messages to each round so their reminders are read without waiting for
/// another message change.
fn merge_flagged(c: &Client, folder: &str, items: &mut Vec<Value>, flagged: &[String]) {
    for extra in flags::flagged_messages_of(c, folder, Some(flagged)) {
        let Some(id) = extra.get("id").and_then(Value::as_str) else { continue };
        if let Some(old) = items.iter_mut().find(|item| item.get("id").and_then(Value::as_str) == Some(id)) {
            *old = extra;
        } else {
            items.push(extra);
        }
    }
}

fn remember_changed(flagged: &mut Vec<String>, items: &[Value]) {
    for item in items.iter().filter(|item| flags(item).flagged) {
        if let Some(id) = item.get("id").and_then(Value::as_str)
            && !flagged.iter().any(|known| known == id)
        {
            flagged.push(id.to_string());
        }
    }
}

/// Each message's id and flags.
fn said(items: &[Value]) -> Vec<(String, Flags)> {
    items.iter().filter_map(|m| Some((m.get("id")?.as_str()?.to_string(), flags(m)))).collect()
}

/// The link to ask folder `id` next, kept; those of folders no longer listed forgotten.
fn keep_link(st: &mut State, id: &str, link: String) {
    st.deltas.insert(id.to_string(), link);
    let listed: HashSet<String> = st.mailboxes.values().cloned().collect();
    st.deltas.retain(|folder, _| listed.contains(folder));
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
    let mut path = format!("/me/mailFolders/{}/messages/delta?$select={LIST_FIELDS}&{}", seg(id), reminder_expand());
    // (Its time as Graph wrote it, whatever it is: only what a time holds is sent.)
    if let Some(since) = since.filter(|t| t.bytes().all(|b| b.is_ascii_alphanumeric() || b"-:.+".contains(&b))) {
        path.push_str(&format!("&$filter=receivedDateTime%20ge%20{}", http::pct(since)));
    }
    walk(c, c.url(&path))
}

/// A delta round from `url` (a delta link, or a first round's address): its pages followed, on
/// the same server only, to the link it ends with.
fn walk(c: &Client, url: String) -> Result<Walk> {
    let origin = http::Url::parse(&c.base)?.origin();
    let same = |link: &str| http::Url::parse(link).is_ok_and(|u| u.origin() == origin);
    if !same(&url) {
        return Ok(Walk::Gone);
    }
    // Each message as the round last said it: changed, or gone (a later page wins).
    let mut last: HashMap<String, Option<Value>> = HashMap::new();
    let mut order: Vec<String> = Vec::new();
    let mut url = url;
    for _ in 0..DELTA_PAGES {
        let mut r = Request::get(&url, MAX_JSON);
        for (name, value) in [("Authorization", c.auth.as_str()), ("Accept", "application/json"), ("Prefer", DELTA_PREFER)] {
            r = r.header(name, value);
        }
        let resp = send_through_limits(&r)?;
        let body: Option<Value> = serde_json::from_slice(&resp.body).ok();
        if let Some(stop) = stopped(resp.status, body.as_ref()) {
            return Ok(stop);
        }
        status_error_of(resp.status, body.as_ref())?;
        let page = body.ok_or_else(|| NetError::Protocol("Graph: a delta page that isn't JSON".into()))?;
        for m in page.get("value").and_then(Value::as_array).into_iter().flatten() {
            let Some(id) = m.get("id").and_then(Value::as_str) else { continue };
            let now = if m.get("@removed").is_some() { None } else { Some(m.clone()) };
            if last.insert(id.to_string(), now).is_none() {
                order.push(id.to_string());
            }
        }
        if last.len() > DELTA_MAX {
            return Ok(Walk::Refused(format!("a round of more than {DELTA_MAX} changes")));
        }
        if let Some(link) = page.get("@odata.deltaLink").and_then(Value::as_str) {
            if !same(link) {
                return Ok(Walk::Refused("a delta link to another server".into()));
            }
            let (mut items, mut gone) = (Vec::new(), Vec::new());
            for id in order {
                match last.remove(&id) {
                    Some(Some(m)) => items.push(m),
                    Some(None) => gone.push(id),
                    None => {}
                }
            }
            return Ok(Walk::Done { items, gone, link: link.to_string() });
        }
        match page.get("@odata.nextLink").and_then(Value::as_str) {
            Some(next) if same(next) => url = next.to_string(),
            _ => return Ok(Walk::Refused("a round that ended without a delta link".into())),
        }
    }
    Ok(Walk::Refused(format!("a round of more than {DELTA_PAGES} pages")))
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
    fn counts(&self, folder: &str) -> Result<(u32, u32)> {
        let f = self.get(&format!("/me/mailFolders/{}?$select=totalItemCount,unreadItemCount", seg(folder)))?;
        let count = |k: &str| f.get(k).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(0);
        Ok((count("totalItemCount"), count("unreadItemCount")))
    }
}
