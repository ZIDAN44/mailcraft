//! Bringing a folder's cache up to date from Microsoft Graph: what Graph says, for the sync the
//! Exchange transports share (`exchange::window`), asked of its delta queries (`delta`).

use std::collections::HashSet;
use std::sync::mpsc;

use super::*;
use crate::exchange::categories;
use crate::exchange::window::{self, Ahead, Window};
use crate::sync::Midway;

/// Concurrent `$value` download lanes during prefetch. Exchange Online's per-app, per-mailbox
/// concurrency cap is 4 ([`BATCH`]); using 3 leaves one slot free for foreground message opens
/// on the second connection (`mail-a1-quick`) and reduces 429 contention.
const PREFETCH_LANES: usize = 3;

/// Sources each lane may have waiting to be taken: enough that one big message doesn't hold up
/// the other lanes at once, few enough that little is downloaded for nothing when it stops.
const LANE_AHEAD: usize = 2;

/// Bring one folder's cache up to date.
pub fn sync_folder(c: &Client, st: &mut State, store: &Store, account: &str, folder: &str, opts: &SyncOptions) -> Result<SyncReport> {
    sync_folder_as(c, st, store, account, folder, opts, store.removals(account), &mut || {})
}

/// [`sync_folder`] for a worker that started when its account had been removed `seen` times: a
/// removal since, while the sync talks to the server, has it write nothing of the account again.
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
    // A shared mailbox's folder: read in that mailbox.
    match st.mailbox(folder).map(str::to_string) {
        Ok(id) => c.in_folder(&id, || delta::sync(c, st, store, (account, seen), folder, opts, midway)),
        Err(_) => window::sync_folder_as(c, st, store, account, folder, opts, seen, midway),
    }
}

mod delta;
mod once;
mod reminders;
mod whole;

impl Window for Client {
    type Item = Value;

    fn newest_in(&self, id: &str, window: usize) -> Result<(Vec<(String, Flags)>, (u32, u32), Vec<Value>)> {
        let (listed, counts) = self.newest(id, window)?;
        let newest = listed.iter().filter_map(|m| Some((m.get("id")?.as_str()?.to_string(), flags(m)))).collect();
        Ok((newest, counts, listed))
    }

    fn still_in_folder(&self, id: &str, ids: &[String]) -> Result<Vec<(String, Flags)>> {
        self.still_in(id, ids)
    }

    /// Graph says whether it's read, flagged (and done) or a draft, its categories, and a flag's
    /// day and reminder; it has no answered flag here, which stays as it is.
    fn merged(&self, kept: &Flags, server: &Flags) -> Flags {
        let mut next = Flags {
            seen: server.seen,
            flagged: server.flagged,
            draft: server.draft,
            follow_up_due: server.follow_up_due,
            reminder: server.reminder,
            ..kept.clone()
        };
        categories::merged(&mut next, server);
        next.set_keyword(mailcraft_model::FOLLOW_UP_COMPLETE, server.follow_up_complete());
        next
    }

    fn categories(&self) -> &categories::Categories {
        &self.categories
    }

    fn categorize(&self, ids: &[String], keyword: &str, on: bool) -> Result<()> {
        self.categorize_items(ids, keyword, on)
    }

    /// A small gap: per-message GETs with internet headers (the listing's entry for one not had).
    /// A big one: the listing's entries.
    fn headers_of(&self, missing: &[String], listed: Vec<Value>) -> Result<Vec<Value>> {
        let mut wanted: HashSet<&str> = missing.iter().map(String::as_str).collect();
        let mut came = Vec::new();
        if missing.len() <= FEW {
            // (One the server didn't give, busy past its retries, comes as listed: a delta link
            // past it wouldn't say it again.)
            came = self.headers(missing)?;
            for i in came.iter().filter_map(|m| m["id"].as_str()) {
                wanted.remove(i);
            }
        }
        came.extend(listed.into_iter().filter(|m| m["id"].as_str().is_some_and(|i| wanted.contains(i))));
        Ok(came)
    }

    fn id_of(item: &Value) -> Option<&str> {
        item.get("id").and_then(Value::as_str)
    }

    fn summary(item: &Value, key: MessageKey) -> Summary {
        message_summary(item, key)
    }

    /// Graph lists no sizes: mail with attachments waits until it's opened, unless every message
    /// is kept offline. One too big is left when it comes ([`Window::source`]), with or without
    /// files, its size kept (0 till then) so it isn't downloaded again while the cap is the same.
    fn ahead(&self, m: &Summary, opts: &SyncOptions) -> bool {
        m.size <= opts.prefetch_max_bytes && (!m.has_attachments || opts.keeps_every_message())
    }

    fn source(&self, id: &str, opts: &SyncOptions) -> Result<Ahead> {
        Ok(ahead_of(self.download(id)?, opts))
    }

    /// Over [`PREFETCH_LANES`] connections at once, and still given in their order: failures are
    /// counted running ([`crate::sync::AheadFailures`]), and three messages the server won't give,
    /// each quicker to fail than its neighbours to come, stopped the folder as a lost connection
    /// does.
    fn fetch_sources(&self, items: &[(u32, String)], opts: &SyncOptions, mut on_item: impl FnMut(u32, Result<Ahead>) -> Result<bool>) -> Result<()> {
        // One alone goes on the connection there is.
        let lanes = if items.len() > 1 { items.len().min(PREFETCH_LANES) } else { 0 };
        let work: Vec<Request> = items.iter().map(|(_, id)| self.download_request(id)).collect();
        let (base, work) = (self.base.as_str(), &work);
        std::thread::scope(|s| {
            // Lane 0 takes the first, the fourth, the seventh…: each lane's come in their order.
            // Dropped when this ends, for whatever reason: the lanes' next source has nowhere to
            // go, and they end too.
            let came: Vec<Option<mpsc::Receiver<Result<Ahead>>>> = (0..lanes)
                .map(|lane| {
                    let (tx, rx) = mpsc::sync_channel(LANE_AHEAD);
                    let fetch = move || {
                        let mut keep = conn::KeepAlive::new(base);
                        for req in work.iter().skip(lane).step_by(lanes) {
                            let source = keep.send_through_limits(req).and_then(|resp| {
                                check(&resp)?;
                                Ok(ahead_of(resp.body, opts))
                            });
                            if tx.send(source).is_err() {
                                break;
                            }
                        }
                    };
                    std::thread::Builder::new().name(format!("graph-fetch-{lane}")).spawn_scoped(s, fetch).ok().map(|_| rx)
                })
                .collect();
            for (i, (n, id)) in items.iter().enumerate() {
                let lane = i.checked_rem(lanes).and_then(|lane| came.get(lane)).and_then(Option::as_ref);
                // No lane (its thread couldn't start): downloaded here.
                let source = lane.and_then(|rx| rx.recv().ok()).unwrap_or_else(|| self.source(id, opts));
                if !on_item(*n, source)? {
                    break;
                }
            }
            Ok(())
        })
    }
}

/// A source downloaded ahead, or its size when it's over the cap ([`Window::source`]).
fn ahead_of(raw: Vec<u8>, opts: &SyncOptions) -> Ahead {
    match u32::try_from(raw.len()) {
        Ok(size) if size <= opts.prefetch_max_bytes => Ahead::Came(raw),
        Ok(size) => Ahead::TooBig(size),
        Err(_) => Ahead::TooBig(u32::MAX),
    }
}
