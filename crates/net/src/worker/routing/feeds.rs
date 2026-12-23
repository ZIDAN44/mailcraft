//! News feeds read (issue #543), a few at a time on threads of their own: a user with a hundred
//! feeds has them all due at once when MailCraft starts.

use std::collections::VecDeque;

use mailcraft_model::feed::{FeedRead, FeedSource, host_of};
use mailcraft_model::site::origin_of;

use super::*;
use crate::worker::ldap::Keychain;

pub(in crate::worker) mod files;

/// Feeds read at once.
const AT_ONCE: usize = 4;

/// A feed to read ([`Job::FetchFeed`]).
pub(in crate::worker) struct Asked {
    pub(in crate::worker) account: String,
    pub(in crate::worker) feed: FeedSource,
    pub(in crate::worker) etag: String,
    pub(in crate::worker) modified: String,
    /// The number the answer has ([`Event::FeedFetched`]).
    pub(in crate::worker) asked: u64,
}

/// The feeds waiting, and how many threads read them now.
#[derive(Default)]
pub(in crate::worker) struct Waiting(Mutex<(VecDeque<Asked>, usize)>);

impl Waiting {
    /// The next feed for a thread that's done with its last; with none, the thread is over.
    fn next(&self) -> Option<Asked> {
        let mut w = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let next = w.0.pop_front();
        if next.is_none() {
            w.1 = w.1.saturating_sub(1);
        }
        next
    }
}

/// The account a feed's password is kept under. The origin it was given for (scheme, host and
/// port) is in its id, which is all some [`Credentials`] look by: asked for the same feed at
/// another address, none of them has it.
fn keeper(feed: &FeedSource) -> AccountConfig {
    let origin = origin_of(&feed.url).unwrap_or_default();
    AccountConfig { id: format!("feed-{} {origin}", feed.id), username: feed.user.clone(), ..Default::default() }
}

/// The password `feed` is signed in to with, once those given before are kept; not on the
/// window's thread.
fn password(keychain: &Keychain, feed: &FeedSource) -> Option<String> {
    if feed.user.is_empty() {
        return None;
    }
    let (tx, rx) = mpsc::channel();
    let keeper = keeper(feed);
    keychain.work(Box::new(move |creds| {
        let _ = tx.send(creds.get(&keeper));
    }));
    rx.recv().ok().flatten()
}

impl Pool {
    /// Keep a feed's password, or (an empty one) forget it.
    pub(super) fn keep_feed_password(&mut self, feed: &FeedSource, password: Secret, remember: Option<bool>) {
        let (keeper, name, sink) = (keeper(feed), host_of(&feed.url).to_string(), self.sink.clone());
        let id = feed.id.clone();
        self.ldap_keychain().work(Box::new(move |creds| {
            if password.0.is_empty() {
                return creds.delete(&keeper);
            }
            if let Some(on) = remember {
                creds.remember(&keeper, on);
            }
            if let Err(e) = creds.set(&keeper, &password.0) {
                let message = format!("the password could not be saved in the keychain: {e}");
                // The log has its id, the user its server.
                log::warn!("feed {id}: {message}");
                sink.emit(Event::Notice { account: name, message });
            }
        }));
    }

    /// Working offline: those waiting aren't read. (The session asks for them again after.)
    pub(super) fn drop_waiting_feeds(&mut self) {
        self.feeds.0.lock().unwrap_or_else(|e| e.into_inner()).0.clear();
    }

    pub(super) fn fetch_feed(&mut self, asked: Asked) {
        let start = {
            let mut w = self.feeds.0.lock().unwrap_or_else(|e| e.into_inner());
            w.0.push_back(asked);
            let start = w.1 < AT_ONCE;
            w.1 += usize::from(start);
            start
        };
        if !start {
            return;
        }
        let (waiting, sink, keychain) = (self.feeds.clone(), self.sink.clone(), self.ldap_keychain());
        let spawned = spawn("mail-feeds", move || {
            while let Some(a) = waiting.next() {
                // A panic in one is that one's failure: the others are still read.
                let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::web_feed::fetch(&a.feed, password(&keychain, &a.feed).as_deref(), &a.etag, &a.modified)
                }))
                .unwrap_or_else(|_| FeedRead::Failed { error: "the feed couldn't be read".into() });
                sink.emit(Event::FeedFetched { account: a.account, feed: a.feed.id, asked: a.asked, read });
            }
        });
        if let Err(e) = spawned {
            // Those other threads don't get to are answered: none is left waiting.
            let left: Vec<Asked> = {
                let mut w = self.feeds.0.lock().unwrap_or_else(|e| e.into_inner());
                w.1 = w.1.saturating_sub(1);
                if w.1 == 0 { w.0.drain(..).collect() } else { Vec::new() }
            };
            for a in left {
                let read = FeedRead::Failed { error: e.to_string() };
                self.sink.emit(Event::FeedFetched { account: a.account, feed: a.feed.id, asked: a.asked, read });
            }
        }
    }
}
