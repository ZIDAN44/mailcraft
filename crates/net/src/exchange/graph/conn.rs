//! Persistent HTTP/1.1 connections for Microsoft Graph, and 429 retry back-off.
//!
//! Each Graph session (and each prefetch lane) keeps one TLS connection open to the API origin,
//! avoiding a fresh TCP and TLS handshake on every message. Idle connections are refreshed before
//! Azure Front Door closes them, and one the server has closed isn't used; a safe request
//! (`GET` / `HEAD`) that still hits a closed reused connection retries once on a fresh one, while
//! the others (`POST`, `PATCH`, `DELETE`) are never sent twice: the server may have done them.

use std::time::{Duration, Instant};

use super::*;
use crate::http::{Conn, Url};

/// Drop a kept connection after this much idle time so requests do not hit a server-side idle close.
const IDLE_MAX: Duration = Duration::from_secs(45);

/// A single kept-alive HTTP/1.1 connection scoped to one origin.
pub(super) struct KeepAlive {
    origin: String,
    conn: Option<(Conn, Instant)>,
}

impl KeepAlive {
    pub(super) fn new(base: &str) -> KeepAlive {
        let origin = Url::parse(base).map(|u| u.origin()).unwrap_or_default();
        KeepAlive { origin, conn: None }
    }

    /// Whether a connection is kept and the server hasn't closed it.
    #[cfg(test)]
    fn open(&mut self) -> bool {
        self.conn.as_mut().is_some_and(|(c, _)| c.still_open())
    }

    /// Send `req`, retrying on HTTP 429 up to [`BUSY_ROUNDS`] attempts.
    pub(super) fn send_through_limits(&mut self, req: &Request) -> Result<Response> {
        let mut round = 0;
        loop {
            round += 1;
            let resp = self.send(req)?;
            if resp.status != 429 || round >= BUSY_ROUNDS {
                return Ok(resp);
            }
            std::thread::sleep(Duration::from_secs(backoff_secs(resp.header("Retry-After"), round)));
        }
    }

    /// Send `req` on the kept connection, following up to [`http::MAX_REDIRECTS`] redirects on
    /// `GET` and `HEAD` (stripping credentials across sites and refusing HTTPS downgrades).
    pub(super) fn send(&mut self, req: &Request) -> Result<Response> {
        let mut url = Url::parse(&req.url)?;
        let mut bare: Option<Request> = None;
        let follows = req.method == "GET" || req.method == "HEAD";
        for _ in 0..=http::MAX_REDIRECTS {
            let now = bare.as_ref().unwrap_or(req);
            let resp = self.exchange(now, &url)?;
            let Some(next) = (if follows { http::next_hop(&url, &resp)? } else { None }) else {
                return Ok(resp);
            };
            if let Some(without) = http::redirected(now, &url, &next) {
                bare = Some(without);
            }
            url = next;
        }
        Err(NetError::Protocol("too many redirects".into()))
    }

    fn exchange(&mut self, req: &Request, url: &Url) -> Result<Response> {
        let hop_url = format!("{}{}", url.origin(), url.path);
        let hop_req = Request { url: hop_url.clone(), ..req.clone() };
        if url.origin() != self.origin {
            let mut c = Conn::open(&hop_url)?;
            return c.send(&hop_req);
        }
        let kept = self.conn.take().map(|(c, at)| (c, at.elapsed()));
        if let Some((mut c, idle)) = kept
            && idle < IDLE_MAX
            && c.reaches(&hop_url)
            && c.still_open()
        {
            match c.send(&hop_req) {
                Ok(resp) => {
                    if c.usable() {
                        self.conn = Some((c, Instant::now()));
                    }
                    return Ok(resp);
                }
                Err(NetError::Closed(_) | NetError::Io(_)) if matches!(req.method.as_str(), "GET" | "HEAD") => {
                    // The server closed the idle kept-alive socket; retry once on a fresh connection.
                }
                Err(e) => return Err(e),
            }
        }
        let mut c = Conn::open(&hop_url)?;
        let resp = c.send(&hop_req)?;
        if c.usable() {
            self.conn = Some((c, Instant::now()));
        }
        Ok(resp)
    }
}

#[cfg(test)]
impl Client {
    pub(crate) fn conn_open(&self) -> bool {
        self.conn.borrow_mut().open()
    }
}

/// `r` sent on a connection of its own, with the same back-off (for callers without a [`Client`],
/// such as directory search).
pub(super) fn send_through_limits(r: &Request) -> Result<Response> {
    KeepAlive::new(&r.url).send_through_limits(r)
}

/// Seconds to pause before attempt `round + 1`: a numeric `Retry-After` hint if present,
/// otherwise 2 s per round so far; clamped to 1..=[`BUSY_WAIT_CAP`].
pub(super) fn backoff_secs(hint: Option<&str>, round: u32) -> u64 {
    let fallback = 2 * u64::from(round.max(1));
    hint.and_then(|h| h.trim().parse().ok()).unwrap_or(fallback).clamp(1, BUSY_WAIT_CAP)
}
