//! News feeds (issue #543): an RSS, Atom or JSON feed read over HTTP(S) from the address the user
//! gave, asked for only when it changed since the version kept (`If-None-Match`,
//! `If-Modified-Since`), its size and the whole time it takes capped; and a file one of its items
//! comes with, downloaded when the user asks. Nothing says who reads it: no cookies, MailCraft's
//! own name alone, and a sign-in only where the user gave one, to that server and no other.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mailcraft_mime::feed::{Gave, NotAFeed, read_address};
use mailcraft_model::feed::{FeedRead, FeedSource, MAX_FEED_BYTES, MAX_FILE_BYTES};

use crate::http::errand::{Errand, Refused, SignIn};
use crate::http::{Request, exchange_into};
use crate::{NetError, Result};

/// The longest a feed is waited for, all of it, and a file.
const LIMIT: Duration = Duration::from_secs(90);
const FILE_LIMIT: Duration = Duration::from_secs(12 * 3600);

/// A feed whose address leads on to a server that wants a sign-in, which the password isn't for.
const ELSEWHERE: &str = "the feed's address leads to another server that wants a sign-in: follow the feed by its address there";

/// Where reading `feed` may lead: a page's server that the user gave, not the feed's own when
/// that was found on the page.
fn errand<'a>(feed: &'a FeedSource, password: Option<&'a str>, limit: Duration) -> Errand<'a> {
    let given = if feed.page.is_empty() { &feed.url } else { &feed.page };
    let sign_in = SignIn { at: &feed.url, given: password.filter(|_| !feed.user.is_empty()).map(|p| (feed.user.as_str(), p)) };
    Errand { given, end: Instant::now() + limit, stop: None, sign_in }
}

/// Read `feed`, unless it's the version named by `etag` / `modified`, signed in with `password`
/// where its server asks. The address may be on the user's own network, as they gave it; a
/// redirect from it to another server leads to the internet alone, for the feed chose that one.
pub fn fetch(feed: &FeedSource, password: Option<&str>, etag: &str, modified: &str) -> FeedRead {
    fetch_within(feed, password, etag, modified, LIMIT).unwrap_or_else(|e| FeedRead::Failed { error: e.to_string() })
}

fn fetch_within(feed: &FeedSource, password: Option<&str>, etag: &str, modified: &str, limit: Duration) -> Result<FeedRead> {
    let mut req = Request::get(&feed.url, MAX_FEED_BYTES)
        .header("Accept", "application/atom+xml, application/rss+xml, application/feed+json, application/xml;q=0.9, */*;q=0.5");
    let header = |s: &str| !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_ascii() && !c.is_ascii_control());
    if header(etag) {
        req = req.header("If-None-Match", etag);
    }
    if header(modified) {
        req = req.header("If-Modified-Since", modified);
    }
    let (resp, from, refused) = errand(feed, password, limit).send(&req)?;
    if resp.status == 304 {
        return Ok(FeedRead::Unchanged);
    }
    match refused {
        Refused::Wanted => return Ok(FeedRead::SignIn { refused: false }),
        Refused::Wrong => return Ok(FeedRead::SignIn { refused: true }),
        Refused::Elsewhere => return Err(NetError::Refused(ELSEWHERE.into())),
        Refused::No | Refused::Other => {}
    }
    if !resp.ok() {
        return Err(NetError::Refused(FeedRead::refusal(resp.status)));
    }
    let gave = read_address(&resp.body, resp.header("Content-Type").unwrap_or(""), &from).map_err(|e: NotAFeed| NetError::Refused(e.why().into()))?;
    let feed = match gave {
        Gave::Feed(f) => f,
        Gave::Page(found) => return Ok(FeedRead::Page { found }),
    };
    let named = |h: &str| resp.header(h).map(str::trim).filter(|v| header(v)).unwrap_or("").to_string();
    // One that broke off is asked for whole again, not "unless it changed".
    let (etag, modified) = if feed.damaged { Default::default() } else { (named("ETag"), named("Last-Modified")) };
    Ok(FeedRead::Read { feed, etag, modified })
}

/// A file being written beside where it goes, and gone again unless it's [kept](Part::keep).
struct Part(Option<PathBuf>);

impl Part {
    fn beside(path: &Path) -> std::io::Result<(Part, std::fs::File)> {
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut n = 0;
        loop {
            let part = path.with_file_name(if n == 0 { format!("{name}.part") } else { format!("{name}.{n}.part") });
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&part) {
                Ok(f) => return Ok((Part(Some(part)), f)),
                // Another's, or one left: never written over.
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 100 => n += 1,
                Err(e) => return Err(e),
            }
        }
    }

    fn keep(mut self, path: &Path) -> std::io::Result<()> {
        if let Some(part) = &self.0 {
            // Marked before it has its name: it's never there without, whatever ends MailCraft.
            let mut start = Vec::new();
            std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(part)?, 64 << 10), &mut start)?;
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            mailcraft_store::mark_from_internet(part, mailcraft_mime::harmless_to_open(&name, &start));
            std::fs::rename(part, path)?;
        }
        self.0 = None;
        Ok(())
    }
}

impl Drop for Part {
    fn drop(&mut self) {
        if let Some(part) = &self.0 {
            let _ = std::fs::remove_file(part);
        }
    }
}

/// Bytes on their way into a file: counted, till `stop` is set.
struct Counted<'a> {
    file: std::fs::File,
    done: u64,
    total: u64,
    stop: &'a AtomicBool,
    said: &'a mut dyn FnMut(u64, u64),
}

impl Write for Counted<'_> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        (self.said)(self.done, self.total);
        if self.stop.load(Ordering::Relaxed) {
            return Err(std::io::Error::other("stopped"));
        }
        let n = self.file.write(buf)?;
        self.done = self.done.saturating_add(u64::try_from(n).unwrap_or(0));
        Ok(n)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

/// Download the file at `url`, which an item of `feed` comes with, to `path`: written beside it
/// first, in its place once it's whole. `said` hears how many bytes of how many have come (0:
/// not said); setting `stop` ends it, and nothing of it is left. Its server is asked as the feed's is: signed in to
/// only when it's the feed's own, on the user's network only when that's the server they gave.
pub fn download(
    feed: &FeedSource,
    password: Option<&str>,
    url: &str,
    path: &Path,
    stop: &Arc<AtomicBool>,
    said: &mut dyn FnMut(u64, u64),
) -> Result<()> {
    let io = |e: std::io::Error| NetError::Refused(format!("the file couldn't be saved: {e}"));
    let max = usize::try_from(MAX_FILE_BYTES).unwrap_or(usize::MAX);
    // The bytes as they're published.
    let req = Request::get(url, max).header("Accept-Encoding", "identity");
    // Made once there's something to put in it.
    let mut part = None;
    let errand = Errand { stop: Some(stop.clone()), ..errand(feed, password, FILE_LIMIT) };
    let (resp, _, refused) = errand.run(&req, |line, req, url| {
        exchange_into(line, req, url, |head| {
            let total = head.header("Content-Length").and_then(|v| v.trim().parse().ok()).unwrap_or(0);
            if !head.ok() {
                return Ok(None);
            }
            let (made, file) = Part::beside(path).map_err(io)?;
            part = Some(made);
            Ok(Some(Counted { file, done: 0, total, stop, said: &mut *said }))
        })
    })?;
    if refused != Refused::No {
        return Err(NetError::Refused("the file's server wants a sign-in".into()));
    }
    if !resp.ok() {
        return Err(NetError::Refused(match resp.status {
            404 | 410 => "the file isn't there any more".into(),
            s => format!("the file's server answered HTTP {s}"),
        }));
    }
    part.map_or(Ok(()), |p| p.keep(path)).map_err(io)
}

#[cfg(test)]
mod tests;
