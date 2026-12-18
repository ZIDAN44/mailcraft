//! An account's worker: waiting for new mail between syncs (IDLE, and NOTIFY where the server
//! offers it; else the set time), and how often it looks.

use super::*;

/// Every folder is read at most this often when an account looks at set times, however often it
/// looks at the Inbox: as often as an account left to itself reads them.
pub(super) const FULL_SYNC_MINUTES: u32 = 15;
/// How long an account that looks only when asked waits to look by itself: never, near enough
/// (a year; a longer wait overflows the clock's sums).
pub(super) const BY_HAND: Duration = Duration::from_secs(365 * 24 * 3600);
/// How long an IMAP connection stays quiet between looks. A server may drop one after 30 minutes
/// of nothing (RFC 3501 5.4), which would come back as an error on the next thing asked of it.
pub(super) const QUIET_MINUTES: u32 = 10;

impl Worker {
    /// The next batch of `folder`'s messages downloaded ahead (or the next part of its list),
    /// with nothing else waiting: queued with what's asked, it went before what came during the
    /// batch before it. A download of hours doesn't hold new mail back either: it's looked for
    /// when that's due, as while waiting.
    pub(crate) fn go_on_ahead(&mut self, folder: &str) {
        if self.cancel_asked() {
            self.more_ahead.clear();
            return;
        }
        if self.soon.iter().any(|(at, _)| *at <= Instant::now()) {
            self.sync_soon_folders();
        }
        // (Asked before the time is: one never looked at is due as it's asked.)
        let due = self.look_due();
        if self.conn.is_some() && Instant::now() >= due {
            self.look_for_mail();
        }
        if self.conn.is_some() && self.folders.iter().any(|f| f.path == folder) {
            self.sync_one(folder);
        }
    }

    /// Wait for new mail: IDLE on the Inbox when the server supports it, told of the other folders
    /// too where it offers NOTIFY; else poll.
    pub(crate) fn wait_for_mail(&mut self, rx: &Receiver<Job>) {
        self.working(false);
        // Whatever was asked to stop has stopped.
        self.cancel.store(false, Ordering::Relaxed);
        // Looking only when asked (issue #104): once it's been quiet a while, signed out until
        // it's asked again, not kept awake for good.
        if self.acc.check_by_hand {
            let wait = MINUTE.saturating_mul(QUIET_MINUTES);
            let Some(got) = self.recv_unless_set_aside(rx, wait) else { return };
            match got {
                Ok(j) => push_job(&mut self.queue, j),
                Err(RecvTimeoutError::Disconnected) => self.closed = true,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(Conn::Imap(c)) = self.conn.as_mut() {
                        c.logout();
                    }
                    self.conn = None;
                }
            }
            return;
        }
        if let Some(every) = self.check_every() {
            self.wait_for_set_time(rx, every);
            return;
        }
        let inbox = self.inbox();
        if matches!(self.conn, Some(Conn::Jmap(_))) && !self.no_push && inbox.is_some() && self.wait_for_push(rx) {
            return;
        }
        let idle = matches!(&self.conn, Some(Conn::Imap(c)) if c.has("IDLE"));
        if !idle || inbox.is_none() {
            let next_soon = self.soon.iter().map(|(at, _)| *at).min();
            // The look's time counts from the last (issue #145): a job done meanwhile doesn't put
            // it off, and one that's due goes ahead of the next job.
            let due = self.look_due();
            let wait = next_soon.map_or(due, |at| at.min(due)).saturating_duration_since(Instant::now());
            let got = if wait.is_zero() { Some(Err(RecvTimeoutError::Timeout)) } else { self.recv_unless_set_aside(rx, wait) };
            let Some(got) = got else { return };
            match got {
                Ok(j) => push_job(&mut self.queue, j),
                Err(RecvTimeoutError::Disconnected) => self.closed = true,
                Err(RecvTimeoutError::Timeout) => {
                    if next_soon.is_some_and(|at| at <= Instant::now()) {
                        self.sync_soon_folders();
                    }
                    if Instant::now() >= self.look_due() {
                        self.look_for_mail();
                    }
                }
            }
            return;
        }
        let Some(inbox) = inbox else { return };
        let poll = poll_every(&self.acc.id);
        let mut notifying = false;
        let result = (|| -> Result<bool> {
            let Some(Conn::Imap(c)) = self.conn.as_mut() else { return Err(NetError::Closed("not connected".into())) };
            // Told of every folder where the server can (NOTIFY, issue #232): mail its own rules
            // filed elsewhere is read as it comes, not at the next look.
            notifying = c.notify()?;
            // Mail that came after the Inbox was synced and before IDLE starts is never pushed
            // during IDLE: the server already said it (or will only say it to a command). Look
            // now: the Inbox grew since the sync's SELECT, or a command's answer said it did.
            if c.selected() != Some(inbox.as_str()) {
                let synced = c.seen(&inbox).cloned();
                let now = c.select(&inbox, false)?;
                if synced.is_some_and(|s| (s.validity, s.uid_next, s.exists) != (now.validity, now.uid_next, now.exists)) {
                    return Ok(true);
                }
            } else if c.take_news() {
                return Ok(true);
            }
            let queue = &mut self.queue;
            let closed = &mut self.closed;
            let (aside, filing) = (&self.kept.aside, &self.filing);
            c.idle(if notifying { IDLE_FOR } else { poll.min(IDLE_FOR) }, || {
                loop {
                    match rx.try_recv() {
                        Ok(j) => push_job(queue, j),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            *closed = true;
                            break;
                        }
                    }
                }
                !queue.is_empty() || *closed || aside.ended(filing)
            })
        })();
        match result {
            Ok(changed) => {
                if changed {
                    self.sync_one(&inbox);
                }
                let others = match self.conn.as_mut() {
                    Some(Conn::Imap(c)) => c.take_notified(),
                    _ => Vec::new(),
                };
                // No NOTIFY (Zimbra, issue #232): the other folders looked at with STATUS at each
                // look's time, as a server's rules file mail there that IDLE on the Inbox never
                // tells of; they were read only at the next full sync, twenty minutes or more
                // apart. The account is said to be up to date as of that look.
                let mut others = others;
                if !notifying && self.looked.is_none_or(|t| t.elapsed() >= poll) {
                    others.extend(self.grown_elsewhere(&inbox));
                    self.looked = Some(Instant::now());
                    if self.last_full.is_some() {
                        self.status(SyncStatus::Online { at: now() });
                    }
                }
                let known: Vec<String> =
                    others.into_iter().filter(|f| *f != inbox && self.folders.iter().any(|k| k.path == *f && k.selectable)).collect();
                for f in known {
                    self.sync_one(&f);
                }
            }
            Err(e) => self.failed(e),
        }
    }

    /// The folders but the Inbox whose STATUS differs from what their last SELECT said.
    pub(super) fn grown_elsewhere(&mut self, inbox: &str) -> Vec<String> {
        let paths: Vec<String> = self.folders.iter().filter(|f| f.selectable && f.path != inbox).map(|f| f.path.clone()).collect();
        let Some(Conn::Imap(c)) = self.conn.as_mut() else { return Vec::new() };
        let mut grown = Vec::new();
        for f in paths {
            match c.status_next(&f) {
                Ok((v, next, n)) => {
                    if c.seen(&f).is_none_or(|s| (s.validity, s.uid_next, s.exists) != (v, next, n)) {
                        grown.push(f);
                    }
                }
                Err(NetError::No(_) | NetError::Bad(_)) => {}
                Err(_) => break,
            }
        }
        grown
    }

    /// How often the account was asked to look for new mail (issue #58); `None`: left to itself.
    pub(crate) fn check_every(&self) -> Option<Duration> {
        // Only when asked (issue #104): never by itself.
        if self.acc.check_by_hand {
            return Some(BY_HAND);
        }
        self.acc.check_every.filter(|m| *m > 0).map(|m| MINUTE.saturating_mul(m.min(mailcraft_model::MAX_CHECK_MINUTES)))
    }

    /// How long between reading every folder: an account looking less often than that reads them
    /// when it looks, and nothing in between.
    pub(crate) fn full_sync_every(&self) -> Duration {
        self.check_every().map_or(FULL_SYNC_EVERY, |every| every.max(MINUTE.saturating_mul(FULL_SYNC_MINUTES)))
    }

    /// Folders that were to be read again by now ([`Worker::soon`]).
    pub(super) fn sync_soon_folders(&mut self) {
        let now = Instant::now();
        let (due, later): (Vec<_>, Vec<_>) = std::mem::take(&mut self.soon).into_iter().partition(|(at, _)| *at <= now);
        self.soon = later;
        let mut folders: Vec<String> = due.into_iter().map(|(_, f)| f).collect();
        folders.dedup();
        for f in folders {
            self.sync_one(&f);
        }
    }

    /// Wait for the account's next set time (issue #58), with no IDLE or push: not being told is
    /// what was asked for. Jobs are done as they come, and don't put the time off: it counts from
    /// when the Inbox was last looked at, or an account in use would never get to it.
    pub(super) fn wait_for_set_time(&mut self, rx: &Receiver<Job>, every: Duration) {
        let now = Instant::now();
        let due = self.looked.unwrap_or(now).checked_add(every).unwrap_or(now);
        let full = self.last_full.and_then(|t| t.checked_add(self.full_sync_every())).unwrap_or(now);
        let soon = self.soon.iter().map(|(at, _)| *at).min().unwrap_or(due);
        let wait = due.min(full).min(soon).saturating_duration_since(now).min(MINUTE.saturating_mul(QUIET_MINUTES));
        let Some(got) = self.recv_unless_set_aside(rx, wait) else { return };
        match got {
            Ok(j) => {
                // What it was asked to do finds the connection good, or makes one.
                if now.elapsed() >= MINUTE {
                    self.dropped_while_quiet(due);
                }
                push_job(&mut self.queue, j);
            }
            Err(RecvTimeoutError::Disconnected) => self.closed = true,
            Err(RecvTimeoutError::Timeout) => {
                self.sync_soon_folders();
                // Every folder's turn: the Inbox with them, in the loop that called this.
                if self.last_full.is_none_or(|t| t.elapsed() >= self.full_sync_every()) {
                    return;
                }
                if Instant::now() < due {
                    self.dropped_while_quiet(due);
                    return;
                }
                if self.dropped_while_quiet(Instant::now()) {
                    return;
                }
                self.look_for_mail();
            }
        }
    }

    /// Whether the server dropped an IMAP connection left quiet between looks, as servers do, some
    /// within a minute. Found out here it's nothing to report: the connection is let go, to be made
    /// again at `back_at` or by whatever needs it first, instead of failing what's asked of it next.
    pub(crate) fn dropped_while_quiet(&mut self, back_at: Instant) -> bool {
        let Some(Conn::Imap(c)) = self.conn.as_mut() else { return false };
        let Err(e) = c.noop() else { return false };
        log::info!("{}: the server let a quiet connection go: {e}", self.acc.id);
        self.conn = None;
        self.next_attempt = back_at;
        true
    }

    /// A job, waiting for one up to `wait` ([`Receiver::recv_timeout`]); `None` sooner, once
    /// another worker's filing of a draft kept on this computer and set aside ends, for it to be
    /// filed ([`Self::queue_kept_drafts`]).
    pub(super) fn recv_unless_set_aside(&self, rx: &Receiver<Job>, wait: Duration) -> Option<std::result::Result<Job, RecvTimeoutError>> {
        if self.kept.aside.is_empty() {
            return Some(rx.recv_timeout(wait));
        }
        let end = Instant::now().checked_add(wait);
        loop {
            let left = end.map_or(wait, |end| end.saturating_duration_since(Instant::now()));
            let step = left.min(changes::LOOK_ASIDE_EVERY);
            match rx.recv_timeout(step) {
                Err(RecvTimeoutError::Timeout) if step < left => {
                    if self.kept.aside.ended(&self.filing) {
                        return None;
                    }
                }
                got => return Some(got),
            }
        }
    }

    /// JMAP push: hold the server's event stream open (as IMAP holds IDLE), checking for jobs
    /// between short reads; a `state` event means something changed. `false` when the server
    /// can't push (the caller polls instead).
    pub(crate) fn wait_for_push(&mut self, rx: &Receiver<Job>) -> bool {
        let Some(Conn::Jmap(c)) = &self.conn else { return false };
        let mut es = match c.events() {
            Ok(Some(es)) => es,
            Ok(None) => {
                self.no_push = true;
                return false;
            }
            Err(e @ NetError::Auth(_)) => {
                self.failed(e);
                return true;
            }
            Err(e) => {
                // Push not working (a proxy, an old server): poll from now on.
                log::info!("{}: no JMAP push: {e}", self.acc.id);
                self.no_push = true;
                return false;
            }
        };
        // Mail that came between the last sync and this stream opening sends no event (unless
        // the server replays it, RFC 8620 §7.3): check once now that nothing will be missed.
        if !std::mem::take(&mut self.pushed)
            && let Some(f) = self.inbox()
        {
            self.sync_one(&f);
        }
        self.working(false);
        let end = Instant::now() + IDLE_FOR;
        let mut changed = false;
        while Instant::now() < end && !changed {
            self.drain(rx);
            if self.closed || !self.queue.is_empty() || self.kept.aside.ended(&self.filing) {
                return true;
            }
            match es.next(Duration::from_millis(500)) {
                Ok(Some(e)) => changed = e.event == "state",
                Ok(None) => {}
                Err(e) => {
                    // Dropped: reopened on the next wait.
                    log::info!("{}: JMAP push ended: {e}", self.acc.id);
                    break;
                }
            }
        }
        if changed && let Some(f) = self.inbox() {
            self.sync_one(&f);
            self.pushed = true;
        }
        true
    }
}
