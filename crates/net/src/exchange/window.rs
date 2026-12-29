//! What the Exchange transports (EWS and Graph) do alike, written once. Above all a folder's
//! newest mail brought up to date (both list a folder's newest by id; Graph says what changed
//! since, too): what left the window goes, flags change, new headers come in and the newest
//! sources are brought in ahead, with what differs between them as a [`Window`]. Then a search's finds kept, a source fetched, the ids of
//! a change and the `Bcc:` header Exchange wants. JMAP's sync is the same shape but async, in the
//! portable `mailcraft-jmap`, so not this one.

use std::collections::{HashMap, HashSet};

use mailcraft_mime as mime;
use mailcraft_model::{Flags, MessageKey, SharedSummary, Summary, SyncProgress, sort_newest_first};
use mailcraft_store::{FolderState, Store};

use super::categories::Categories;
use crate::jmap::{State, VALIDITY};
use crate::sync::{AheadFailures, Midway, SyncOptions, SyncReport, fill_from_source, if_kept};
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
    /// What's known of categories, by which the server's are named here.
    fn categories(&self) -> &Categories;
    /// Put the category marked `keyword` on these messages, or take it off.
    fn categorize(&self, ids: &[String], keyword: &str, on: bool) -> Result<()>;
    /// The `missing` ones' headers; `listed`: what the listing said.
    fn headers_of(&self, missing: &[String], listed: Vec<Self::Item>) -> Result<Vec<Self::Item>>;
    fn id_of(item: &Self::Item) -> Option<&str>;
    fn summary(item: &Self::Item, key: MessageKey) -> Summary;
    /// Whether a message's source may be brought in ahead (by what's known of its size).
    fn ahead(&self, m: &Summary, opts: &SyncOptions) -> bool;
    /// A message's source, or its size when it turns out too big to keep ahead.
    fn source(&self, id: &str, opts: &SyncOptions) -> Result<Ahead>;
    /// Each of `items` (`(number, server id)`) downloaded ahead, passed to `on_item` as it comes,
    /// in their order: one at a time here; a transport able to download several at once
    /// overrides it. `on_item` returning `Ok(false)` stops it, and an error stops it with that.
    fn fetch_sources(&self, items: &[(u32, String)], opts: &SyncOptions, mut on_item: impl FnMut(u32, Result<Ahead>) -> Result<bool>) -> Result<()> {
        for (n, id) in items {
            if !on_item(*n, self.source(id, opts))? {
                break;
            }
        }
        Ok(())
    }
}

/// A source downloaded ahead ([`Window::source`]).
pub(crate) enum Ahead {
    Came(Vec<u8>),
    /// Too big to keep ahead: its size, in bytes.
    TooBig(u32),
}

impl Ahead {
    /// The bytes downloaded.
    fn size(&self) -> u64 {
        match self {
            Ahead::Came(raw) => u64::try_from(raw.len()).unwrap_or(u64::MAX),
            Ahead::TooBig(size) => u64::from(*size),
        }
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
#[allow(clippy::too_many_arguments)]
pub(crate) fn sync_folder_as<W: Window>(
    c: &W,
    st: &mut State,
    store: &Store,
    account: &str,
    folder: &str,
    opts: &SyncOptions,
    seen: u64,
    midway: &mut dyn Midway,
) -> Result<SyncReport> {
    let id = st.mailbox(folder)?.to_string();
    // The list here as it stands (one from elsewhere is cleared as the listing is applied).
    let here = store.load_folder(account, folder)?;
    let here = if here.validity == VALIDITY { here } else { FolderState::default() };
    let have = kept_numbers(&here);
    // How far it has come said before the listing, which takes minutes in a big folder (the
    // server's total is the folder list's till the listing says it).
    midway.progress(crate::sync::progress_of(store, &here, opts, |m| c.ahead(m, opts)));
    drop(here);
    // Only the newest when the list is whole already and this sync is for the next downloads.
    let window = if opts.newest_only { LIST_FIRST.min(opts.window) } else { listed_now(opts.window, have.len()) };
    let (newest, counts, listed) = c.newest_in(&id, window)?;
    // The window only partly listed, and the folder holds more: the next part after this one.
    // Measured against the server's total, not the part asked for: a listing can come a few
    // short of it (on a real mailbox, 15,991 of 16,000), and the rest was never listed. Once
    // the part asked for is past the total, it's done, whatever the listing left out.
    let total_here = usize::try_from(counts.0).unwrap_or(usize::MAX);
    // One that brings nothing new is done too: the same part was asked for again at once, for ever,
    // of a folder whose total counts more than its listing gives.
    let unseen = newest.iter().filter(|(id, _)| st.number_of(id).is_none_or(|n| !have.contains(&n))).count();
    let part = !opts.newest_only && window < opts.window && window < total_here && newest.len() < total_here && unseen > 0;
    // Only the newest asked, the oldest of them new, with more in the folder: more mail came
    // since the list was whole than the newest take, and what's between them and the list here
    // was never listed. The next sync lists the folder again (found in review: 1,001 new
    // messages left one out till the next whole listing; the newest come newest first, and one
    // kept here among them, newer than what came, left 999 out). A listing can come short of
    // the newest asked for (Graph's entries with no id), so not only when it's a full thousand.
    let oldest_new = newest.last().is_some_and(|(id, _)| st.number_of(id).is_none_or(|n| !have.contains(&n)));
    let overrun = opts.newest_only && oldest_new && newest.len() < total_here;
    let more_listed = part || overrun;
    // Only the newest, or a part: what they don't say stays, as what changed. A part took out the
    // older mail kept here that it didn't reach, and its sources with it (thousands of new
    // messages in a folder that kept a few hundred): only the listing that ends it takes any out.
    let listing = if opts.newest_only || part { Listing::Changes(newest, listed, Vec::new()) } else { Listing::Newest(newest, listed) };
    // How far it has come against the folder's whole, not the part listed now (found on a real
    // server: a thousand listed of 1,253 said 1,000 of 1,000, the listing never shown).
    let mut whole = Whole { midway, total: crate::sync::to_list(counts.0, opts) };
    let mut report = apply_listing(c, st, store, (account, seen), folder, &SyncOptions { window, ..*opts }, listing, counts, &mut whole)?;
    report.more_ahead |= more_listed;
    report.more_listed = more_listed;
    Ok(report)
}

/// A [`Midway`] whose progress counts against the folder's whole `total`, for a listing of a
/// part of it.
struct Whole<'a> {
    midway: &'a mut dyn Midway,
    total: u32,
}

impl Midway for Whole<'_> {
    fn waiting(&mut self, fs: &mut FolderState) {
        self.midway.waiting(fs);
    }

    fn saved(&mut self) {
        self.midway.saved();
    }

    fn shown(&mut self) {
        self.midway.shown();
    }

    fn progress(&mut self, p: SyncProgress) {
        self.midway.progress(SyncProgress { total: self.total, ..p });
    }

    fn going_on(&self) -> bool {
        self.midway.going_on()
    }
}

/// The folder's cache brought up to what its server said (`listing`; the folder's `counts`,
/// total and unread), as [`sync_folder_as`] does. [`Listing::Changes`] only over a cache filled
/// from this server before (its validity [`VALIDITY`]): what it doesn't say stays.
#[expect(clippy::too_many_arguments, reason = "the sync's state, store, account, folder and options, what the server said, and who's told")]
pub(crate) fn apply_listing<W: Window>(
    c: &W,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    opts: &SyncOptions,
    listing: Listing<W::Item>,
    (total, unread): (u32, u32),
    midway: &mut dyn Midway,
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
    wanted.values_mut().for_each(|f| c.categories().settle(f));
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
    gone.iter().for_each(|m| {
        st.categories_here.remove(&m.key.uid);
    });
    fs.messages = kept;
    for m in &mut fs.messages {
        if let Some(f) = wanted.get(&m.key.uid) {
            let mut next = c.merged(&m.flags, f);
            // Categories the server wouldn't take, while they're on it here.
            for k in st.categories_here.get(&m.key.uid).into_iter().flatten().filter(|k| m.flags.has(k)) {
                next.set_keyword(k, true);
            }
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
        let mut m = W::summary(&it, key);
        c.categories().settle(&mut m.flags);
        fs.messages.push(m.into());
        report.new += 1;
    }
    sort_newest_first(&mut fs.messages);
    fs.uid_next = fs.messages.iter().map(|m| m.key.uid).max().unwrap_or(0).saturating_add(1);
    midway.waiting(&mut fs);
    if_kept(store, account, seen, || st.save_list(store, account, folder, &fs))?;
    midway.saved();
    if report.new + report.changed + report.removed > 0 || report.reset {
        midway.shown();
    }
    let mut so_far = SyncProgress { total: crate::sync::to_list(total, opts), ..crate::sync::progress_of(store, &fs, opts, |m| c.ahead(m, opts)) };
    midway.progress(so_far);
    (report.fetched, report.more_ahead) = prefetch(c, st, store, (account, seen), folder, &mut fs, opts, (midway, &mut so_far))?;
    report.total = total;
    report.unread = unread;
    Ok(report)
}

/// The first sync of a big window lists this many (newest first), so the list shows in seconds
/// rather than once every header of a folder of tens of thousands has come.
pub(crate) const LIST_FIRST: usize = 1000;

/// Sources downloaded ahead written in one data-file transaction (or fewer, once
/// [`mailcraft_store::BACKGROUND_COMMIT`] bytes have come).
const PREFETCH_BATCH: usize = 16;

/// How many of a folder's newest to list this sync when `kept` are in its list: four times as
/// many each sync ([`SyncReport::more_ahead`] asks for the next at once), up to `window`. Each
/// sync lists again what the last one did (the newest come first), so the steps grow: a folder
/// of 60,000 is listed in four syncs, about 81,000 entries in all.
pub(crate) fn listed_now(window: usize, kept: usize) -> usize {
    window.min(kept.saturating_mul(4).max(LIST_FIRST))
}

/// The newest messages' sources brought into the cache, unless `account` was removed since it
/// had been removed `seen` times ([`if_kept`]).
#[allow(clippy::too_many_arguments)]
fn prefetch<W: Window>(
    c: &W,
    st: &State,
    store: &Store,
    (account, seen): (&str, u64),
    folder: &str,
    fs: &mut FolderState,
    opts: &SyncOptions,
    (midway, so_far): (&mut dyn Midway, &mut SyncProgress),
) -> Result<(usize, bool)> {
    let wanted: Vec<(u32, String)> = fs
        .messages
        .iter()
        .take(opts.prefetch)
        .filter(|m| c.ahead(m, opts) && !store.has_body(&m.key))
        .take(opts.ahead_per_sync)
        .filter_map(|m| Some((m.key.uid, st.id(m.key.uid)?.to_string())))
        .collect();
    let full = wanted.len() >= opts.ahead_per_sync;
    // Cancelled while the folder was listed: none is begun (several are, at once).
    if wanted.is_empty() || !midway.going_on() {
        return Ok((0, false));
    }
    let mut at = places(fs);
    let mut fetched = 0;
    // Too big when they came: put off till they're opened, a batch's progress all the same.
    let mut put_off = 0;
    // A size found so: shown once kept, as the sync may have nothing else to show.
    let mut resized = false;
    let mut failures = AheadFailures::new();
    // The bytes downloaded, and whether the batch stopped at the sync's cap with more to come.
    let (mut bytes, mut cut) = (0u64, false);
    // Sources come and not yet written: written in batches, one transaction each.
    let mut pending: Vec<(MessageKey, Vec<u8>)> = Vec::new();
    let mut pending_bytes = 0usize;
    let mut handled = 0usize;
    let stopped = c.fetch_sources(&wanted, opts, |n, raw| {
        handled += 1;
        let came = match raw {
            Ok(raw) => {
                failures.ok();
                bytes = bytes.saturating_add(raw.size());
                Some(raw)
            }
            Err(e) => {
                failures.failed(&format!("{account}/{folder}: message {n}"), e)?;
                None
            }
        };
        let m = at.get(&n).and_then(|&i| fs.messages.get_mut(i)).map(SharedSummary::make_mut);
        match (m, came) {
            (Some(m), Some(Ahead::Came(raw))) => {
                fill_from_source(m, &raw);
                pending_bytes = pending_bytes.saturating_add(raw.len());
                pending.push((m.key.clone(), raw));
                fetched += 1;
                so_far.downloaded = so_far.downloaded.saturating_add(1);
                if pending.len() >= PREFETCH_BATCH || pending_bytes >= mailcraft_store::BACKGROUND_COMMIT || fetched % opts.shown_every() == 0 {
                    pending_bytes = 0;
                    let batch = std::mem::take(&mut pending);
                    if_kept(store, account, seen, || store.write_bodies(batch))?;
                }
                if fetched % opts.shown_every() == 0 {
                    midway.waiting(fs);
                    // Places again: a message moved here meanwhile is out of the list.
                    at = places(fs);
                    if_kept(store, account, seen, || st.save_same(store, account, folder, fs))?;
                    midway.saved();
                    midway.shown();
                    crate::sync::progress_again(store, fs, opts, |m| c.ahead(m, opts), so_far);
                    midway.progress(*so_far);
                }
            }
            // Its size kept (Graph lists none), so it isn't downloaded again every sync to be
            // dropped again ([`Window::ahead`]), until the cap is raised.
            (Some(m), Some(Ahead::TooBig(size))) => {
                resized |= m.size != size;
                m.size = size;
                put_off += 1;
            }
            _ => {}
        }
        if handled < wanted.len() && (bytes >= opts.ahead_bytes_per_sync || !midway.going_on()) {
            cut = true;
            return Ok(false);
        }
        Ok(true)
    });
    // Those downloaded before a stop (a refused sign-in, failures running) are kept all the same,
    // not downloaded again; the stop's error is said once they are.
    if !pending.is_empty() {
        if_kept(store, account, seen, || store.write_bodies(pending))?;
    }
    midway.waiting(fs);
    if_kept(store, account, seen, || st.save_same(store, account, folder, fs))?;
    midway.saved();
    // After a stop too: the sync ends with its error, and nothing shows the folder then.
    if resized || stopped.is_err() {
        midway.shown();
    }
    stopped?;
    Ok((fetched, (full || cut) && fetched + put_off > 0))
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
        if_kept(store, account, seen, || st.save_list(store, account, folder, &fs))?;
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
