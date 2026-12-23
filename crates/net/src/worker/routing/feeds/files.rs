//! The files news feeds' items come with, each downloaded on a thread of its own when the user
//! asks for it ([`Job::FetchFeedFile`]).

use mailcraft_model::feed::FeedSource;

use super::super::*;

/// How often how far one is is said.
const SAID_EVERY: Duration = Duration::from_millis(250);
/// How long MailCraft closing waits for them to stop: they look whether to every quarter second.
const CLOSING_WAIT: Duration = Duration::from_secs(2);

/// The downloads going on, by the number each was asked for with, and what stops them.
#[derive(Default)]
pub(in crate::worker) struct Downloads {
    going: HashMap<u64, Arc<AtomicBool>>,
    /// Held by each thread.
    alive: Arc<()>,
}

impl Downloads {
    /// MailCraft closing: they stop, and take what came with them, in a moment ([`Pool::shutdown`];
    /// after it the process may end with nothing dropped).
    pub(in crate::worker) fn shutdown(&mut self) {
        self.going.drain().for_each(|(_, stop)| stop.store(true, Ordering::Relaxed));
        let end = Instant::now() + CLOSING_WAIT;
        while Arc::strong_count(&self.alive) > 1 && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Downloads {
    fn drop(&mut self) {
        self.shutdown();
    }
}

impl Pool {
    pub(in crate::worker) fn fetch_feed_file(&mut self, download: u64, feed: FeedSource, url: String, path: String) {
        // Those over are known by their flag, held here alone.
        self.feed_files.going.retain(|_, stop| Arc::strong_count(stop) > 1);
        let stop = Arc::new(AtomicBool::new(false));
        self.feed_files.going.insert(download, stop.clone());
        let (sink, keychain, alive) = (self.sink.clone(), self.ldap_keychain(), self.feed_files.alive.clone());
        let end = move |sink: &Sink, end: std::result::Result<(), String>| sink.emit(Event::FeedFile { download, done: 0, total: 0, end: Some(end) });
        let failed = self.sink.clone();
        let spawned = spawn("feed-file", move || {
            let _alive = alive;
            let run = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let password = super::password(&keychain, &feed);
                let mut said: Option<Instant> = None;
                crate::web_feed::download(&feed, password.as_deref(), &url, std::path::Path::new(&path), &stop, &mut |done, total| {
                    if said.is_none_or(|at| at.elapsed() >= SAID_EVERY) {
                        said = Some(Instant::now());
                        sink.emit(Event::FeedFile { download, done, total, end: None });
                    }
                })
            }));
            let r = run.unwrap_or_else(|_| Err(NetError::Refused("the file couldn't be downloaded".into())));
            end(&sink, r.map_err(|e| e.to_string()));
        });
        if let Err(e) = spawned {
            end(&failed, Err(e.to_string()));
        }
    }

    pub(in crate::worker) fn stop_feed_file(&mut self, download: u64) {
        if let Some(stop) = self.feed_files.going.remove(&download) {
            stop.store(true, Ordering::Relaxed);
        }
    }
}
