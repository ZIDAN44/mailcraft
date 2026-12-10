//! The work time an Exchange or Microsoft 365 mailbox keeps (the one Outlook set, which colleagues
//! see), kept in step with MailCraft's.
//!
//! What wins when they differ: the first time a mailbox's is read, MailCraft's once the work time
//! was set here (it's written to the mailbox, as it is to one that has none: Outlook never set
//! one); till then the mailbox's (Outlook set it, and colleagues see it), taken when no other
//! mailbox was agreed with, else left as it is. After that each is compared with what the two
//! last agreed on: changed in Outlook alone, the mailbox's is taken; changed here (or in both
//! places), MailCraft's is written, only over what was read (`seen`): a mailbox changed in
//! Outlook meanwhile isn't written, and its change, the newer, is taken. An answer to an ask
//! that's no longer the account's latest is let go. The mailbox's hours are in its own time
//! zone: they're moved to this computer's, and back.

use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};

use super::*;

/// How often a mailbox's work time is read again (with its calendar), to see what Outlook changed.
const READ_EVERY: i64 = 3600;

impl Session {
    /// Whether an account's mailbox keeps a work time (Exchange through EWS, or Microsoft 365
    /// through Graph).
    fn keeps_work_time(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.ews.is_some() || a.config.graph.is_some())
    }

    /// This computer's zone as a work time's is written.
    fn local_work_zone(&self) -> WorkZone {
        let zone = self.clock.local_zone();
        let year = mailcraft_model::dates::civil_from_days(self.clock.now.div_euclid(86_400)).0;
        WorkZone::of_zone(&zone, year)
    }

    /// The minutes to add to a time of day in `zone` for this computer's, now.
    fn zone_shift(&self, zone: &WorkZone) -> i64 {
        let now = self.clock.now;
        (self.clock.offset_at(now) - zone.offset_at(now)).div_euclid(60)
    }

    /// A mailbox's work time in this computer's time: its days, its hours moved from its zone;
    /// `None` when that takes them past midnight (a zone far from this one).
    fn work_here(&self, h: &WorkHours) -> Option<WorkPeriod> {
        let p = h.periods.first().copied()?;
        shifted(p, self.zone_shift(&h.zone))
    }

    /// Read an account's work time from its mailbox, when it keeps one and it wasn't read in
    /// the last hour (or `now`).
    pub(crate) fn read_mailbox_work(&mut self, account: &str, now: bool) {
        if !self.keeps_work_time(account) {
            return;
        }
        let last = self.work_read.get(account).copied();
        if !now && last.is_some_and(|t| self.clock.now.saturating_sub(t) < READ_EVERY) {
            return;
        }
        self.work_read.insert(account.to_string(), self.clock.now);
        self.ask_work(account, None, None);
    }

    /// Ask an account's mailbox for its work time, first writing `set` over `seen` when given:
    /// this ask is then the account's latest, the one whose answer is taken.
    fn ask_work(&mut self, account: &str, set: Option<WorkHours>, seen: Option<WorkHours>) {
        self.work_requests = self.work_requests.wrapping_add(1);
        let request = self.work_requests;
        self.work_asked.insert(account.to_string(), (request, set.is_some()));
        self.jobs.push(Job::WorkTime { account: account.to_string(), request, set, seen });
    }

    /// The work time changed here: each mailbox that keeps one is read, to be written over.
    pub(super) fn work_time_changed(&mut self) {
        self.prefs.work_time_set = true;
        let ids: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).collect();
        for id in ids {
            self.read_mailbox_work(&id, true);
        }
    }

    /// What a mailbox said of its work time ([`Event::WorkTime`], to `request`; `written`: after
    /// MailCraft's was written): taken, or written over with MailCraft's, as the module's comment
    /// says.
    pub(crate) fn mailbox_work_read(&mut self, account: &str, request: u64, work: Option<WorkHours>, error: Option<String>, written: bool) {
        // An answer to an ask since superseded, or for an account since removed (or removed and
        // added again under its id): nothing of it is kept, nothing written.
        let Some((_, wrote)) = self.work_asked.get(account).copied().filter(|(r, _)| *r == request) else { return };
        self.work_asked.remove(account);
        if !self.keeps_work_time(account) {
            return;
        }
        // Asked to write, not written: the mailbox changed since it was read (in Outlook). What
        // it says now is the newer: taken, never written over straight away.
        let refused = wrote && !written && error.is_none();
        if let Some(e) = error {
            log::info!("{account}: the mailbox's work time: {e}");
            return;
        }
        let local = self.work_time();
        let Some(h) = work else {
            // None set in Outlook: MailCraft's, in this computer's zone, once it was set here.
            if self.prefs.work_time_set && !written && !refused {
                let set = WorkHours { periods: vec![local], zone: self.local_work_zone() };
                self.ask_work(account, Some(set), None);
            }
            return;
        };
        // MailCraft's, as the server keeps it: agreed.
        if written {
            self.prefs.mailbox_work.insert(account.to_string(), local);
            return;
        }
        let Some(theirs) = self.work_here(&h) else {
            log::info!("{account}: the mailbox's work hours are in a time zone too far from this computer's to keep");
            return;
        };
        if theirs == local {
            self.prefs.mailbox_work.insert(account.to_string(), local);
            return;
        }
        let agreed = self.prefs.mailbox_work.get(account).copied();
        let taken = refused
            || match agreed {
                // Met for the first time: MailCraft's once it was set here; till then the mailbox's,
                // or each its own when another mailbox's was agreed with.
                None if !self.prefs.work_time_set && self.prefs.mailbox_work.keys().any(|a| a != account && self.keeps_work_time(a)) => return,
                None => !self.prefs.work_time_set,
                // Changed in Outlook alone.
                Some(a) => a == local,
            };
        if taken {
            self.prefs.work_time = theirs;
            self.prefs.mailbox_work.insert(account.to_string(), theirs);
            self.notice("Work time taken from your mailbox", false);
            return;
        }
        // Changed here: MailCraft's, in the mailbox's zone, over the mailbox's as read.
        match shifted(local, -self.zone_shift(&h.zone)) {
            Some(p) => {
                let set = WorkHours { periods: vec![p], zone: h.zone.clone() };
                self.ask_work(account, Some(set), Some(h));
            }
            None => log::info!("{account}: the work hours can't be kept in the mailbox's time zone, too far from this computer's"),
        }
    }
}

/// `p`'s hours moved by `minutes`, when they stay within the day.
fn shifted(p: WorkPeriod, minutes: i64) -> Option<WorkPeriod> {
    let at = |m: u16| u16::try_from(i64::from(m).checked_add(minutes)?).ok().filter(|m| *m <= 24 * 60);
    let (start, end) = (at(p.start)?, at(p.end)?);
    (start < end).then_some(WorkPeriod { start, end, ..p })
}
