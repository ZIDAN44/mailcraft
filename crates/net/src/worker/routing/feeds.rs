//! News feeds read (issue #543), a few at a time on threads of their own: a user with a hundred
//! feeds has them all due at once when MailCraft starts.

use std::collections::VecDeque;

use mailcraft_model::feed::FeedRead;

use super::*;

/// Feeds read at once.
const AT_ONCE: usize = 4;

/// A feed to read ([`Job::FetchFeed`]).
pub(in crate::worker) struct Asked {
    pub(in crate::worker) account: String,
    pub(in crate::worker) feed: String,
    pub(in crate::worker) url: String,
    pub(in crate::worker) etag: String,
    pub(in crate::worker) modified: String,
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

impl Pool {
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
        let (waiting, sink) = (self.feeds.clone(), self.sink.clone());
        let spawned = spawn("mail-feeds", move || {
            while let Some(a) = waiting.next() {
                // A panic in one is that one's failure: the others are still read.
                let read = std::panic::catch_unwind(|| crate::web_feed::fetch(&a.url, &a.etag, &a.modified))
                    .unwrap_or_else(|_| FeedRead::Failed { error: "the feed couldn't be read".into() });
                sink.emit(Event::FeedFetched { account: a.account, feed: a.feed, url: a.url, read });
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
                self.sink.emit(Event::FeedFetched { account: a.account, feed: a.feed, url: a.url, read: FeedRead::Failed { error: e.to_string() } });
            }
        }
    }
}
