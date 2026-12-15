//! What the Exchange transports (EWS and Graph) do alike, written once. Above all a folder's
//! newest mail brought up to date (both list a folder's newest by id; Graph says what changed
//! since, too): what left the window goes, flags change, new headers come in and the newest
//! sources are brought in ahead, with what differs between them as a [`Window`]. Then a search's finds kept, a source fetched, the ids of
//! a change and the `Bcc:` header Exchange wants. JMAP's sync is the same shape but async, in the
//! portable `mailcraft-jmap`, so not this one.

use std::collections::{HashMap, HashSet};

use mailcraft_mime as mime;
use mailcraft_model::{Flags, MessageKey, SharedSummary, Summary, sort_newest_first};
use mailcraft_store::{FolderState, Store};

use crate::jmap::{State, VALIDITY};
use crate::sync::{AheadFailures, SyncOptions, SyncReport, fill_from_source, if_kept};
use crate::{NetError, Result};

/// What a transport tells [`sync_folder_as`].
pub(crate) trait Window {
    /// A message as the server describes it (an EWS item, a Graph message).
    type Item;
    /// The newest `window` of the folder `id`: each one's id and flags, the folder's total and
    /// unread, and what the listing said of each, when it's enough to make a summary of.
    fn newest_in(&self, id: &str, window: usize) -> Result<(Vec<(String, Flags)>, (u32, u32), Vec<Self::Item>)>;
    /// Of `ids`, those still in the folder `id`, with their flags.
    fn still_in_folder(&self, id: &str, ids: &[String]) -> Result<Vec<(String, Flags)>>;
    /// The flags kept here, with what the server says of them put on (each transport says some).
    fn merged(&self, kept: &Flags, server: &Flags) -> Flags;
    /// The `missing` ones' headers; `listed`: what the listing said.
    fn headers_of(&self, missing: &[String], listed: Vec<Self::Item>) -> Result<Vec<Self::Item>>;
    fn id_of(item: &Self::Item) -> Option<&str>;
    fn summary(item: &Self::Item, key: MessageKey) -> Summary;
    /// Whether a message's source may be brought in ahead (by what's known of its size).
    fn ahead(&self, m: &Summary, opts: &SyncOptions) -> bool;
    /// A message's source; `None` when it turns out too big to keep ahead.
    fn source(&self, id: &str, opts: &SyncOptions) -> Result<Option<Vec<u8>>>;
    /// Fetch `items` (`(uid, server_id)`), passing each completed `(uid, result)` to `on_item`.
    /// Returning `Err` stops early. Transports that can download concurrently override this.
    fn fetch_sources(
        &self,
        items: &[(u32, String)],
        opts: &SyncOptions,
        mut on_item: impl FnMut(u32, Result<Option<Vec<u8>>>) -> Result<()>,
    ) -> Result<()> {
        for (n, id) in items {
            on_item(*n, self.source(id, opts))?;
        }
        Ok(())
    }
}

/// What a folder's server said of its mail: each message's id and flags, with what was said of
/// each (its [`Window::Item`]).
pub(crate) enum Listing<I> {
    /// The newest window, whole: what isn't in it goes.
    Newest(Vec<(String, Flags)>, Vec<I>),
    /// What changed since the last ask (Graph's delta query): those new or changed, then the ids
    /// of those gone; the rest stays as it is.
    Changes(Vec<(String, Flags)>, Vec<I>, Vec<String>),
}

/// Bring the folder's cache up to date, unless `account` was removed since it had been removed
/// `seen` times ([`if_kept`]): a removal while the sync talks to the server has it write nothing
/// of the account again.
pub(crate) fn sync_folder_as<W: Window>(
    c: &W,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
) -> Result<SyncReport> {
    let id = st.mailbox(folder)?.to_string();
    let (newest, counts, listed) = c.newest_in(&id, opts.window)?;
    apply_listing(c, st, store, (account, seen), folder, opts, Listing::Newest(newest, listed), counts)
}

/// The folder's cache brought up to what its server said (`listing`; the folder's `counts`,
/// total and unread), as [`sync_folder_as`] does. [`Listing::Changes`] only over a cache filled
/// from this server before (its validity [`VALIDITY`]): what it doesn't say stays.
#[expect(clippy::too_many_arguments, reason = "the sync's state, store, account, folder and options, and what the server said")]
pub(crate) fn apply_listing<W: Window>(
    c: &W,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    opts: &SyncOptions,
    listing: Listing<W::Item>,
    (total, unread): (u32, u32),
) -> Result<SyncReport> {
    let id = st.mailbox(folder)?.to_string();
    let (newest, listed, gone_ids) = match listing {
        Listing::Newest(newest, listed) => (newest, listed, None),
        Listing::Changes(changed, listed, gone) => (changed, listed, Some(gone)),
    };
    let mut fs = store.load_folder(account, folder)?;
    let mut report = SyncReport::default();
    if fs.validity != VALIDITY && (fs.validity != 0 || !fs.messages.is_empty()) {
        if_kept(store, account, seen, || store.clear_folder(account, folder))?;
        fs = FolderState::default();
        report.reset = true;
    }
    fs.validity = VALIDITY;
    let mut wanted: HashMap<u32, Flags> = newest.iter().map(|(id, f)| (st.number(id), f.clone())).collect();
    // Found by a search of the server past the window: kept while still in the folder.
    let extra = st.found_outside(folder, &fs.messages, &wanted);
    let extra_numbers: Vec<u32> = extra.iter().filter_map(|i| st.number_of(i)).collect();
    for (found, f) in c.still_in_folder(&id, &extra)? {
        wanted.insert(st.number(&found), f);
    }
    // What leaves: all but the window, or what the server said went (and the finds it no longer
    // has there).
    let gone_numbers: Option<HashSet<u32>> = gone_ids.map(|ids| {
        let said = ids.iter().filter_map(|i| st.number_of(i));
        said.chain(extra_numbers.into_iter().filter(|n| !wanted.contains_key(n))).collect()
    });
    let stays = |n: u32| gone_numbers.as_ref().map_or_else(|| wanted.contains_key(&n), |gone| !gone.contains(&n));
    st.keep_found(folder, stays);
    if gone_numbers.is_none() {
        fs.window = opts.window;
    }
    let (kept, gone): (Vec<SharedSummary>, Vec<SharedSummary>) = std::mem::take(&mut fs.messages).into_iter().partition(|m| stays(m.key.uid));
    if_kept(store, account, seen, || {
        gone.iter().for_each(|m| store.remove_body(&m.key));
        Ok(())
    })?;
    report.removed = gone.len();
    fs.messages = kept;
    for m in &mut fs.messages {
        if let Some(f) = wanted.get(&m.key.uid) {
            let next = c.merged(&m.flags, f);
            if next != m.flags {
                SharedSummary::make_mut(m).flags = next;
                report.changed += 1;
            }
        }
    }
    // New. (The numbers kept, in a set: looked up in the list, each of the window's messages was
    // a pass over the folder.)
    let mut have = kept_numbers(&fs);
    let missing: Vec<String> = newest.iter().filter(|(id, _)| !have.contains(&st.number(id))).map(|(id, _)| id.clone()).collect();
    for it in c.headers_of(&missing, listed)? {
        let Some(item_id) = W::id_of(&it) else { continue };
        let key = MessageKey { account: account.to_string(), folder: folder.to_string(), validity: VALIDITY, uid: st.number(item_id) };
        if !have.insert(key.uid) {
            continue;
        }
        fs.messages.push(W::summary(&it, key).into());
        report.new += 1;
    }
    sort_newest_first(&mut fs.messages);
    fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
    if_kept(store, account, seen, || store.save_folder(account, folder, &fs))?;
    report.fetched = prefetch(c, st, store, (account, seen), folder, &mut fs, opts)?;
    report.total = total;
    report.unread = unread;
    Ok(report)
}

/// Messages written in one data-file transaction during prefetch (or sooner once
/// [`mailcraft_store::BACKGROUND_COMMIT`] bytes accumulate).
const PREFETCH_BATCH: usize = 16;
/// Save the folder list every this many prefetched messages during a long sync so progress lasts.
const SAVE_EVERY: usize = 128;

/// The newest messages' sources brought into the cache, unless `account` was removed since it
/// had been removed `seen` times ([`if_kept`]).
fn prefetch<W: Window>(
    c: &W,
    st: &State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    fs: &mut FolderState,
    opts: &SyncOptions,
) -> Result<usize> {
    let wanted: Vec<(u32, String)> = fs
        .messages
        .iter()
        .take(opts.prefetch)
        .filter(|m| c.ahead(m, opts) && !store.has_body(&m.key))
        .filter_map(|m| Some((m.key.uid, st.id(m.key.uid)?.to_string())))
        .collect();
    if wanted.is_empty() {
        return Ok(0);
    }
    let at = places(fs);
    let mut fetched = 0usize;
    let mut saved_at = 0usize;
    let mut failures = AheadFailures::new();
    let mut pending: Vec<(MessageKey, Vec<u8>)> = Vec::new();
    let mut pending_bytes = 0usize;
    let stopped = c.fetch_sources(&wanted, opts, |n, raw| {
        let raw = match raw {
            Ok(raw) => {
                failures.ok();
                raw
            }
            Err(e) => {
                failures.failed(&format!("{account}/{folder}: message {n}"), e)?;
                return Ok(());
            }
        };
        let Some(raw) = raw else { return Ok(()) };
        let Some(m) = at.get(&n).and_then(|&i| fs.messages.get_mut(i)).map(SharedSummary::make_mut) else {
            return Ok(());
        };
        fill_from_source(m, &raw);
        pending_bytes = pending_bytes.saturating_add(raw.len());
        pending.push((m.key.clone(), raw));
        fetched += 1;
        if pending.len() >= PREFETCH_BATCH || pending_bytes >= mailcraft_store::BACKGROUND_COMMIT {
            let batch = std::mem::take(&mut pending);
            pending_bytes = 0;
            if_kept(store, account, seen, || store.write_bodies(batch))?;
            if fetched.saturating_sub(saved_at) >= SAVE_EVERY {
                if_kept(store, account, seen, || store.save_folder(account, folder, fs))?;
                saved_at = fetched;
            }
        }
        Ok(())
    });
    // Those downloaded before a stop (a refused sign-in, failures running) are kept all the same,
    // not downloaded again; the stop's error is said once they are.
    if !pending.is_empty() {
        if_kept(store, account, seen, || store.write_bodies(pending))?;
    }
    if_kept(store, account, seen, || store.save_folder(account, folder, fs))?;
    stopped?;
    Ok(fetched)
}

/// The numbers a folder's list holds.
pub(crate) fn kept_numbers(fs: &FolderState) -> HashSet<u32> {
    fs.messages.iter().map(|m| m.key.uid).collect()
}

/// Each message's place in a folder's list by its number: the first under it, as
/// [`FolderState::find`] finds (looked for there, each was a pass over the folder).
pub(crate) fn places(fs: &FolderState) -> HashMap<u32, usize> {
    fs.messages.iter().enumerate().rev().map(|(i, m)| (m.key.uid, i)).collect()
}

/// What a search of the server found in `folder` brought into its list `fs`: `numbers`, all it
/// found, are kept there past the window while the folder has them, and `new`, the summaries of
/// those not kept yet, go in. Their keys, and how many came in. Nothing written once `account`
/// was removed since it had been removed `seen` times ([`if_kept`]): an error then.
pub(crate) fn found(
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    mut fs: FolderState,
    numbers: &[u32],
    new: Vec<Summary>,
) -> Result<(Vec<MessageKey>, usize)> {
    st.add_found(folder, numbers);
    let came = new.len();
    if came > 0 {
        fs.messages.extend(new.into_iter().map(Into::into));
        sort_newest_first(&mut fs.messages);
        fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
        if_kept(store, account, seen, || store.save_folder(account, folder, &fs))?;
    }
    // (The first kept under a number, as a search of the list found it.)
    let keys: HashMap<u32, &MessageKey> = fs.messages.iter().rev().map(|m| (m.key.uid, &m.key)).collect();
    Ok((numbers.iter().filter_map(|n| keys.get(n).map(|k| (*k).clone())).collect(), came))
}

/// The server's ids of `keys` (those numbered for it), with their folders.
pub(crate) fn server_ids(st: &State, keys: &[MessageKey]) -> Vec<(String, String)> {
    keys.iter().filter(|k| k.validity == VALIDITY).filter_map(|k| Some((st.id(k.uid)?.to_string(), k.folder.clone()))).collect()
}

/// A message's source, from the cache or else downloaded and kept, with its summary as its
/// folder now has it when it was downloaded. Not kept once the account was removed since it had
/// been removed `seen` times ([`if_kept`]): an error then.
pub(crate) fn fetch_body(
    st: &State,
    store: &Store,
    key: &MessageKey,
    seen: u64,
    download: impl FnOnce(&str) -> Result<Vec<u8>>,
) -> Result<(Vec<u8>, Option<Summary>)> {
    if let Some(raw) = store.read_body(key) {
        return Ok((raw, None));
    }
    let id = st.id(key.uid).filter(|_| key.validity == VALIDITY).ok_or_else(|| NetError::No("the message is no longer on the server".into()))?;
    let raw = download(id)?;
    let filled = if_kept(store, &key.account, seen, || crate::sync::keep_source(store, key, &raw))?;
    Ok((raw, filled))
}

/// A message as it goes to Exchange, which reads the recipients from the MIME source: anyone
/// only on the envelope (Bcc) in a `Bcc:` header, which Exchange removes before delivery. `None`
/// when there's no one.
pub(crate) fn with_bcc(raw: &[u8], recipients: &[String]) -> Option<Vec<u8>> {
    let shown: Vec<String> = mime::parse(raw).map(|p| p.to.iter().chain(&p.cc).map(|a| a.email.to_ascii_lowercase()).collect()).unwrap_or_default();
    let bcc: Vec<&str> = recipients.iter().map(String::as_str).filter(|r| !shown.contains(&r.to_ascii_lowercase())).collect();
    if bcc.is_empty() {
        return None;
    }
    let mut with = format!("Bcc: {}\r\n", bcc.join(", ")).into_bytes();
    with.extend_from_slice(raw);
    Some(with)
}
