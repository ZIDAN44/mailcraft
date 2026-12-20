//! The first delta round of a folder that keeps every message (issue #499): the whole folder,
//! half an hour of pages for tens of thousands of messages. Its newest are listed first, the
//! pages go into its list as they come, and a round that stops on the way goes on from there at
//! the next sync.

use std::collections::{HashMap, HashSet};

use super::delta::{DELTA_PAGES, Next, Page, Walk, keep_link, page, said, url_of};
use super::*;
use crate::exchange::window::{LIST_FIRST, Listing, apply_listing, kept_numbers};
use crate::jmap::{Round, VALIDITY};

/// Messages such a round says, at most: as many as a folder holds on Exchange Online. Only
/// their ids are held for the length of the round.
const WHOLE_MAX: usize = 1_000_000;

/// The folder `id` brought in whole, and its link kept; or how the round ended otherwise, with
/// what was listed till then. One cancelled on the way has no link yet, and nothing is taken out
/// of the list.
pub(super) fn sync(
    c: &Client,
    st: &mut State,
    store: &Store,
    (account, seen): (&str, u64),
    (folder, id): (&str, &str),
    opts: &SyncOptions,
    midway: &mut dyn Midway,
) -> Result<std::result::Result<SyncReport, (Walk, SyncReport)>> {
    let mut report = SyncReport::default();
    // Nothing is downloaded ahead till the list is whole: the pages' links don't wait for it.
    let listing_only = SyncOptions { ahead_per_sync: 0, ..*opts };
    let mut counts = c.counts(id)?;
    let mut round = match begun(st, store, account, folder, id)? {
        Some(round) => round,
        None => {
            // Graph says a round in no order of its own: a big folder's newest are listed first,
            // to show in seconds. Before the round begins, so that it says them too: what it
            // doesn't say leaves the list at its end.
            if usize::try_from(counts.0).unwrap_or(usize::MAX) > LIST_FIRST {
                let (newest, now) = c.newest(id, LIST_FIRST)?;
                counts = now;
                let listing = Listing::Changes(said(&newest), newest, Vec::new());
                add(&mut report, &apply_listing(c, st, store, (account, seen), folder, &listing_only, listing, counts, midway)?);
                (report.total, report.unread) = counts;
            }
            // (Every flagged message's reminder is asked again.)
            st.reminders_left.remove(id);
            Round { next: url_of(c, id), said: HashSet::new() }
        }
    };
    // What the round said of each message not in the list yet.
    let mut fresh: HashMap<String, Value> = HashMap::new();
    for _ in 0..DELTA_PAGES {
        let (items, next) = match page(c, &round.next)? {
            Page::Said(items, next) => (items, next),
            Page::Stop(stop) => {
                st.rounds.remove(id);
                return Ok(Err((stop, report)));
            }
        };
        for m in items {
            let Some(i) = m.get("id").and_then(Value::as_str).map(str::to_string) else { continue };
            // (A later page wins.)
            if m.get("@removed").is_some() {
                round.said.remove(&i);
                fresh.remove(&i);
            } else {
                round.said.insert(i.clone());
                fresh.insert(i, m);
            }
        }
        if round.said.len() > WHOLE_MAX {
            st.rounds.remove(id);
            return Ok(Err((Walk::Refused(format!("a folder of more than {WHOLE_MAX} messages")), report)));
        }
        match next {
            Next::Link(link) => {
                counts = c.counts(id)?;
                let mut items: Vec<Value> = fresh.into_values().collect();
                let mut said = reminders::said(c, st, store, account, (folder, id), &mut items)?;
                reminders::left(c, st, id, &mut said)?;
                let mut new: HashMap<String, Flags> = said.flags.into_iter().collect();
                // Those in the list already as they are there: what was said of them may be from
                // before a pause, and they've been read since.
                let here = store.load_folder(account, folder)?;
                let kept: HashMap<u32, &Flags> = here.messages.iter().map(|m| (m.key.uid, &m.flags)).collect();
                let mut now = |i: &String| match new.remove(i) {
                    Some(f) => f,
                    None => st.number_of(i).and_then(|n| kept.get(&n)).map(|f| (*f).clone()).unwrap_or_default(),
                };
                let whole = round.said.iter().map(|i| (i.clone(), now(i))).collect();
                let listing = Listing::Newest(whole, items);
                let last = apply_listing(c, st, store, (account, seen), folder, opts, listing, counts, midway)?;
                reminders::kept(st, id, &said.had);
                add(&mut report, &last);
                (report.total, report.unread, report.more_ahead) = (last.total, last.unread, last.more_ahead);
                st.rounds.remove(id);
                keep_link(st, id, link);
                return Ok(Ok(report));
            }
            Next::Page(url) => round.next = url,
        }
        // Into the list as they come: the more it holds, the more at once, as each time the
        // whole list is written.
        let stop = !midway.going_on();
        if stop || fresh.len() >= LIST_FIRST.max(round.said.len() / 4) {
            let mut items: Vec<Value> = std::mem::take(&mut fresh).into_values().collect();
            let said = reminders::said(c, st, store, account, (folder, id), &mut items)?;
            let listing = Listing::Changes(said.flags, items, Vec::new());
            add(&mut report, &apply_listing(c, st, store, (account, seen), folder, &listing_only, listing, counts, midway)?);
            (report.total, report.unread) = counts;
            st.rounds.insert(id.to_string(), round.clone());
        }
        if stop {
            return Ok(Ok(report));
        }
    }
    st.rounds.remove(id);
    Ok(Err((Walk::Refused(format!("a round of more than {DELTA_PAGES} pages")), report)))
}

/// The round of folder `id` that stopped on the way (cancelled, the connection lost, a token
/// that ran out), to go on with: while the list has every message it said. One that has gone
/// from the list since (moved here, the folder's list cleared) wouldn't be said again.
fn begun(st: &mut State, store: &Store, account: &str, folder: &str, id: &str) -> Result<Option<Round>> {
    let Some(round) = st.rounds.get(id) else { return Ok(None) };
    let fs = store.load_folder(account, folder)?;
    let have = kept_numbers(&fs);
    if fs.validity == VALIDITY && round.said.iter().all(|i| st.number_of(i).is_some_and(|n| have.contains(&n))) {
        return Ok(Some(round.clone()));
    }
    st.rounds.remove(id);
    Ok(None)
}

/// What a part of the sync changed, added to what it has so far.
pub(super) fn add(report: &mut SyncReport, part: &SyncReport) {
    report.new += part.new;
    report.changed += part.changed;
    report.removed += part.removed;
    report.fetched += part.fetched;
    report.reset |= part.reset;
}
