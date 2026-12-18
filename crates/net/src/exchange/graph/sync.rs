//! Bringing a folder's cache up to date from Microsoft Graph: what Graph says, for the sync the
//! Exchange transports share (`exchange::window`), asked of its delta queries (`delta`).

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;

use super::*;
use crate::exchange::window::{self, Ahead, Window};
use crate::sync::Midway;

/// Concurrent `$value` download lanes during prefetch. Exchange Online's per-app, per-mailbox
/// concurrency cap is 4 ([`BATCH`]); using 3 leaves one slot free for foreground message opens
/// on the second connection (`mail-a1-quick`) and reduces 429 contention.
const PREFETCH_LANES: usize = 3;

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

    /// Graph says whether it's read, flagged (and done) or a draft, and a flag's day and reminder;
    /// it has no answered flag or categories here, which stay as they are.
    fn merged(&self, kept: &Flags, server: &Flags) -> Flags {
        let mut next = Flags {
            seen: server.seen,
            flagged: server.flagged,
            draft: server.draft,
            follow_up_due: server.follow_up_due,
            reminder: server.reminder,
            ..kept.clone()
        };
        next.set_keyword(mailcraft_model::FOLLOW_UP_COMPLETE, server.follow_up_complete());
        next
    }

    /// A small gap: per-message GETs with internet headers. A big one: the listing's entries.
    fn headers_of(&self, missing: &[String], listed: Vec<Value>) -> Result<Vec<Value>> {
        if missing.len() <= FEW {
            return self.headers(missing);
        }
        let wanted: HashSet<&str> = missing.iter().map(String::as_str).collect();
        Ok(listed.into_iter().filter(|m| m["id"].as_str().is_some_and(|i| wanted.contains(i))).collect())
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

    fn fetch_sources(&self, items: &[(u32, String)], opts: &SyncOptions, mut on_item: impl FnMut(u32, Result<Ahead>) -> Result<bool>) -> Result<()> {
        if items.len() <= 1 {
            for (n, id) in items {
                if !on_item(*n, self.source(id, opts))? {
                    break;
                }
            }
            return Ok(());
        }
        let work: Vec<(u32, Request)> = items.iter().map(|(n, id)| (*n, self.download_request(id))).collect();
        let base = self.base.as_str();
        let lanes = work.len().min(PREFETCH_LANES);
        let next = AtomicUsize::new(0);
        let stop = AtomicBool::new(false);
        let (tx, rx) = mpsc::sync_channel::<(u32, Result<Ahead>)>(lanes * 4);
        let mut spawned = 0usize;
        let outcome = std::thread::scope(|s| {
            for lane in 0..lanes {
                let lane_tx = tx.clone();
                let work = &work;
                let next = &next;
                let stop = &stop;
                let built = std::thread::Builder::new().name(format!("graph-fetch-{lane}")).spawn_scoped(s, move || {
                    let mut keep = conn::KeepAlive::new(base);
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            break;
                        }
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some((uid, req)) = work.get(i) else { break };
                        let res = keep.send_through_limits(req).and_then(|resp| {
                            check(&resp)?;
                            Ok(ahead_of(resp.body, opts))
                        });
                        if lane_tx.send((*uid, res)).is_err() {
                            break;
                        }
                    }
                });
                if built.is_ok() {
                    spawned += 1;
                }
            }
            drop(tx);
            if spawned == 0 {
                return None;
            }
            let mut outcome = Ok(());
            for (uid, res) in rx {
                match on_item(uid, res) {
                    Ok(true) => {}
                    Ok(false) => {
                        stop.store(true, Ordering::Relaxed);
                        break;
                    }
                    Err(e) => {
                        stop.store(true, Ordering::Relaxed);
                        outcome = Err(e);
                        break;
                    }
                }
            }
            Some(outcome)
        });
        if let Some(outcome) = outcome {
            return outcome;
        }
        for (n, id) in items {
            if !on_item(*n, self.source(id, opts))? {
                break;
            }
        }
        Ok(())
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
