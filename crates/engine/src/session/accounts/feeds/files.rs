//! The files items come with (a podcast's episodes): listed by their addresses, downloaded when
//! the user asks for one.

use mailcraft_model::feed::{FeedFile, FeedSource};

use super::*;

/// Downloads at once, at most.
const AT_ONCE: usize = 8;

/// A file being downloaded, or done.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeedDownload {
    pub id: u64,
    /// The item it's of, by its Message-ID, which stays with it as it moves or changes; and the
    /// file's address.
    pub item: String,
    pub url: String,
    pub path: String,
    /// To be opened once it's here.
    pub open: bool,
    /// Bytes of how many (0: not said).
    pub done: u64,
    pub total: u64,
    pub end: Option<Result<(), String>>,
}

impl Session {
    /// The files the item `key` comes with.
    pub fn feed_files(&self, key: &MessageKey) -> Vec<FeedFile> {
        if self.is_feed_item(key) { self.body_raw(key).map(|raw| mime::feed::feed_files(&raw)).unwrap_or_default() } else { Vec::new() }
    }

    /// The files being downloaded.
    pub fn feed_downloads(&self) -> &[FeedDownload] {
        &self.feeds.downloads
    }

    /// Download file `index` of the item `key` to `path`, to be opened then (`open`).
    pub(crate) fn save_feed_file(&mut self, key: &MessageKey, index: usize, path: &str, open: bool) -> CmdResult {
        let file = self.feed_files(key).into_iter().nth(index).ok_or_else(|| CmdError::Params(format!("the item has no file {index}")))?;
        if self.feed_in_the_clear(&file.url) {
            return Err(CmdError::Params(crate::session::organisation::ENCRYPTION_REQUIRED.into()));
        }
        if self.feeds.downloads.len() >= AT_ONCE {
            return Err(CmdError::Failed("too many files are being downloaded: wait for one, or stop it".into()));
        }
        if self.feeds.downloads.iter().any(|d| d.path == path) {
            return Err(CmdError::Params("a file is being downloaded there already".into()));
        }
        // Of a feed no longer followed (its item in Deleted Items): only from the internet.
        let feed = self
            .feed_of_item(key)
            .map(FeedSubscription::source)
            .unwrap_or(FeedSource { url: "https://nowhere.invalid/".into(), ..Default::default() });
        let item = self.summary(key).map(|m| m.message_id.clone()).unwrap_or_default();
        self.feeds.last_download += 1;
        let id = self.feeds.last_download;
        self.feeds.downloads.push(FeedDownload { id, item, url: file.url.clone(), path: path.into(), open, done: 0, total: file.size, end: None });
        self.jobs.push(Job::FetchFeedFile { download: id, feed, url: file.url, path: path.into() });
        Ok(serde_json::json!({"download": id, "path": path}))
    }

    /// Stop a download: nothing of the file is left.
    pub(crate) fn stop_feed_file(&mut self, download: u64) -> CmdResult {
        let there = self.feeds.downloads.len();
        self.feeds.downloads.retain(|d| d.id != download);
        if self.feeds.downloads.len() == there {
            return Err(CmdError::Params(format!("no download {download}")));
        }
        self.jobs.push(Job::StopFeedFile { download });
        Ok(serde_json::json!({"stopped": download}))
    }

    /// How a download goes. One that's over is taken, and said, by who asked for it
    /// ([`Session::take_feed_file`]).
    pub(crate) fn feed_file_came(&mut self, download: u64, done: u64, total: u64, end: Option<Result<(), String>>) {
        let Some(at) = self.feeds.downloads.iter().position(|d| d.id == download) else { return };
        let Some(end) = end else {
            if let Some(d) = self.feeds.downloads.get_mut(at) {
                d.done = done;
                // The feed's own word for it, until the server says.
                d.total = if total > 0 { total } else { d.total };
            }
            return;
        };
        let d = FeedDownload { end: Some(end), ..self.feeds.downloads.remove(at) };
        self.feeds.done.push(d);
    }

    /// A download that's over, each once.
    pub fn take_feed_file(&mut self) -> Option<FeedDownload> {
        self.feeds.done.pop()
    }
}
