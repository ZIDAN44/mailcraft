//! An account's worker: the look for new mail between full syncs. The Inbox, and on an Exchange
//! account every folder the server says changed (issue #145): mail an Inbox rule files into a
//! folder of its own came only with the next full sync, a quarter of an hour on. And the mail
//! looked at between the steps of an Exchange account's calendars and contacts, which took
//! minutes and held new mail up, Send / Receive with it.

use super::*;

/// How many times an Exchange account told which folders change asks what did in the time between
/// two looks at its Inbox: every 30 seconds, as the two minutes and the full sync and calendars
/// around them made mail wait four minutes (issue #145). An ask is one small request; what it
/// names is read then, the Inbox with it when mail came there.
const ASKS_PER_LOOK: u32 = 4;

impl Worker {
    /// Look for new mail: the Inbox when its look is due, then (Exchange) the folders the server
    /// says changed.
    pub(crate) fn look_for_mail(&mut self) {
        let inbox_due = self.looked.is_none_or(|t| t.elapsed() >= self.look_every());
        let mut folders: Vec<String> = Vec::new();
        if inbox_due {
            folders.extend(self.inbox());
            self.looked = Some(Instant::now());
            self.look_at_the_calendar();
        }
        for f in self.watched_changes() {
            if !folders.contains(&f) {
                folders.push(f);
            }
        }
        for f in folders {
            if self.closed || self.conn.is_none() {
                break;
            }
            self.sync_one(&f);
        }
    }

    /// Exchange: whether the calendar changed and the server didn't say so (issue #388: no word of
    /// an appointment made in OWA for a quarter of an hour), asked with each look at the Inbox.
    /// Not while the calendars are read, which takes in what came.
    fn look_at_the_calendar(&mut self) {
        let Some(Conn::Ews(c)) = &self.conn else { return };
        if !self.in_pim && !self.pim_changed.contains(&crate::ews::PimFolder::Calendar) && self.pim_known.calendar_changed(c) {
            log::info!("{}: the calendar changed on the server", self.acc.id);
            self.pim_changes(&[crate::ews::PimFolder::Calendar]);
        }
    }

    /// How long between two looks at the Inbox: the account's set times, or two minutes.
    fn look_every(&self) -> Duration {
        self.check_every().unwrap_or_else(|| poll_every(&self.acc.id))
    }

    /// When the next look for new mail is due: the Inbox's time since it was last read (what's
    /// done meanwhile doesn't put it off, issue #145: each job started the two minutes over, and an
    /// account in use waited for its full sync), or sooner the subscription's ask, on an Exchange
    /// account left to itself. Now when the Inbox was never read.
    pub(crate) fn look_due(&self) -> Instant {
        let now = Instant::now();
        let every = self.look_every();
        let inbox = self.looked.and_then(|t| t.checked_add(every)).unwrap_or(now);
        let ask = match (&self.ews_watch, self.asked) {
            (Some(_), Some(at)) if self.check_every().is_none() => at.checked_add(every / ASKS_PER_LOOK),
            _ => None,
        };
        ask.map_or(inbox, |ask| ask.min(inbox))
    }

    /// How long a subscription lasts between looks: three looks' time, half an hour at least.
    fn watch_minutes(&self) -> u32 {
        let every = self.check_every().unwrap_or_else(|| poll_every(&self.acc.id)).as_secs() / 60;
        u32::try_from(every.saturating_mul(3)).unwrap_or(u32::MAX).clamp(30, 1440)
    }

    /// Exchange: a subscription to the mailbox's folders, made when there's none (it says what
    /// changes from then on). One refused isn't asked for again until the next full sync's time.
    pub(crate) fn watch_from_now(&mut self) {
        if self.ews_watch.is_some() || self.watch_refused.is_some_and(|at| at.elapsed() < self.full_sync_every()) {
            return;
        }
        let minutes = self.watch_minutes();
        let Some(Conn::Ews(c)) = &self.conn else { return };
        let ids: Vec<String> = self.jstate.mailboxes.values().cloned().collect();
        match c.watch(minutes, &ids) {
            Ok(w) => {
                self.ews_watch = Some(w);
                self.watch_refused = None;
                self.asked = Some(Instant::now());
            }
            Err(e) => {
                log::info!("{}: the server won't say which folders changed ({e}): the Inbox is looked at alone", self.acc.id);
                self.watch_refused = Some(Instant::now());
            }
        }
    }

    /// Exchange: the folders (their paths) the subscription says changed since it was last asked,
    /// those that can be read. A subscription gone (lapsed while the computer slept, the server
    /// restarted) is made again: it says what changes from then on, and what changed in the
    /// calendars and contacts between the two is read, if it had worked: one lost as soon as it's
    /// made (a load balancer that sends each request to another server) had every folder read
    /// each half minute.
    fn watched_changes(&mut self) -> Vec<String> {
        if !matches!(self.conn, Some(Conn::Ews(_))) {
            return Vec::new();
        }
        if self.ews_watch.is_none() {
            self.watch_from_now();
            return Vec::new();
        }
        self.asked = Some(Instant::now());
        let changed = match (&self.conn, self.ews_watch.as_mut()) {
            (Some(Conn::Ews(c)), Some(w)) => c.changed(w),
            _ => return Vec::new(),
        };
        let ids = match changed {
            Ok(ids) => ids,
            Err(e) => {
                log::info!("{}: the folders' subscription: {e}; a new one is made", self.acc.id);
                let worked = self.ews_watch.take().is_some_and(|w| w.answered);
                self.watch_from_now();
                if worked {
                    self.pim_changes(&crate::ews::PimFolder::ALL);
                }
                return Vec::new();
            }
        };
        // The calendar (or contacts, tasks, notes) changed elsewhere, an appointment made in OWA
        // (issue #388): that folder read next, not at the next full sync, ten minutes and more on;
        // by the pass under way, if it read it already ([`crate::ews_pim::Pass::again`]).
        let pim = self.ews_watch.as_ref().map(|w| w.pim.as_slice()).unwrap_or_default();
        let changed: Vec<crate::ews::PimFolder> = pim.iter().filter(|(_, id)| ids.contains(id)).map(|(f, _)| *f).collect();
        if !changed.is_empty() {
            log::info!("{}: the calendars or contacts changed on the server: {changed:?}", self.acc.id);
            self.pim_changes(&changed);
        }
        let mut paths: Vec<String> = Vec::new();
        for id in ids {
            let Some(path) = self.jstate.mailboxes.iter().find(|(_, v)| **v == id).map(|(p, _)| p.clone()) else { continue };
            if self.folders.iter().any(|f| f.path == path && f.selectable) && !paths.contains(&path) {
                paths.push(path);
            }
        }
        if !paths.is_empty() {
            log::info!("{}: {} folders changed on the server", self.acc.id, paths.len());
        }
        paths
    }

    /// Note that the mailbox's own `folders` changed (issue #388): read by the next pass.
    pub(crate) fn pim_changes(&mut self, folders: &[crate::ews::PimFolder]) {
        for f in folders {
            if !self.pim_changed.contains(f) {
                self.pim_changed.push(*f);
            }
        }
    }

    /// Between two steps of an Exchange account's calendars and contacts: what's opened or
    /// changed here served, a Send / Receive asked meanwhile done for the mail (the calendars go
    /// on after), and the look for new mail when it's due.
    pub(crate) fn between_pim_steps(&mut self, rx: Option<&Receiver<Job>>) {
        if let Some(rx) = rx {
            self.serve_between_folders(rx);
            let asked = self.queue.iter().any(|j| matches!(j, Job::SyncAll { .. }));
            if asked {
                let (send_receive, rest): (VecDeque<Job>, VecDeque<Job>) =
                    std::mem::take(&mut self.queue).into_iter().partition(|j| matches!(j, Job::SyncAll { .. }));
                self.queue = rest;
                for j in send_receive {
                    self.handle(j);
                }
                // Send / Receive reads the calendar and contacts too (issue #388): the pass under
                // way reads again those it read already.
                self.pim_changes(&crate::ews::PimFolder::ALL);
                if self.conn.is_some() && !self.closed {
                    self.sync_all(rx);
                }
                return;
            }
        }
        if self.conn.is_some() && Instant::now() >= self.look_due() {
            self.look_for_mail();
        }
    }
}
