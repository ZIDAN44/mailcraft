//! News feeds (issue #543): an RSS or Atom feed read over HTTP(S) from the address the user gave,
//! asked for only when it changed since the version kept (`If-None-Match`, `If-Modified-Since`),
//! its size and the whole time it takes capped. Nothing says who reads it: no cookies, no
//! sign-in, MailCraft's own name alone.

use std::time::Duration;

use mailcraft_model::feed::{FeedRead, MAX_FEED_BYTES};

use crate::http::{self, Request};
use crate::{NetError, Result};

/// The longest a feed is waited for, all of it.
const LIMIT: Duration = Duration::from_secs(90);

/// Read the feed at `url`, unless it's the version named by `etag` / `modified`. The address may
/// be on the user's own network, as they gave it; a redirect from it to another server leads to
/// the internet alone, for the feed chose that one.
pub fn fetch(url: &str, etag: &str, modified: &str) -> FeedRead {
    fetch_within(url, etag, modified, LIMIT).unwrap_or_else(|e| FeedRead::Failed { error: e.to_string() })
}

fn fetch_within(url: &str, etag: &str, modified: &str, limit: Duration) -> Result<FeedRead> {
    let mut req = Request::get(url, MAX_FEED_BYTES).header("Accept", "application/atom+xml, application/rss+xml, application/xml;q=0.9, */*;q=0.5");
    let header = |s: &str| !s.is_empty() && s.len() < 200 && s.chars().all(|c| c.is_ascii() && !c.is_ascii_control());
    if header(etag) {
        req = req.header("If-None-Match", etag);
    }
    if header(modified) {
        req = req.header("If-Modified-Since", modified);
    }
    let (resp, from) = http::send_within(&req, limit)?;
    if resp.status == 304 {
        return Ok(FeedRead::Unchanged);
    }
    if !resp.ok() {
        return Err(NetError::Refused(FeedRead::refusal(resp.status)));
    }
    let feed = mailcraft_mime::feed::read_feed(&resp.body, resp.header("Content-Type").unwrap_or(""), &from)
        .map_err(|e| NetError::Refused(e.why().into()))?;
    let named = |h: &str| resp.header(h).map(str::trim).filter(|v| header(v)).unwrap_or("").to_string();
    // One that broke off is asked for whole again, not "unless it changed".
    let (etag, modified) = if feed.damaged { Default::default() } else { (named("ETag"), named("Last-Modified")) };
    Ok(FeedRead::Read { feed: Box::new(feed), etag, modified })
}

#[cfg(test)]
mod tests;
