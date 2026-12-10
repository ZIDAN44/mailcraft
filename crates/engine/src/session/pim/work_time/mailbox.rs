//! The work time an Exchange or Microsoft 365 mailbox keeps (the one Outlook set, which colleagues
//! see), kept in step with MailCraft's.
//!
//! What wins when they differ: the first time a mailbox's is read, MailCraft's once the work time
//! was set here (it's written to the mailbox); till then the mailbox's (Outlook set it, and
//! colleagues see it), taken when it's the first mailbox met, else each left as it is. After that
//! each side is compared with what it was when the two last agreed: changed in Outlook alone, the
//! mailbox's is taken; changed here (or in both places), MailCraft's is written. A mailbox with
//! none (Outlook never set one) is given MailCraft's once it was set here.
//!
//! There's one work time for all of them: a change made here goes to every mailbox, but one
//! taken from a mailbox doesn't go to the others (their Outlook hours were never set here, and
//! may be another job's).
//!
//! What's written is written only over what was read (`seen`): a mailbox changed in Outlook
//! meanwhile isn't written, and its change, the newer, is taken; the other mailboxes, which may
//! have been given the change made here meanwhile, are read again and given the one taken. What the
//! server keeps after a write is agreed on as it is, so a server that stores hours its own way
//! isn't written again and again. An answer to an ask that's no longer the account's latest is let
//! go.
//!
//! Days with hours of their own are given to a mailbox as the earliest start to the latest end
//! (`work_summary`), and compared as that; one taken from a mailbox has its hours every day.
//!
//! Each keeps its hours in a time zone of its own (Outlook's are the mailbox's). The mailbox's are
//! moved into the work time's (this computer's, unless one was kept), and MailCraft's into the
//! mailbox's to be written; where that takes them past midnight, they're kept in their own zone
//! instead: a mailbox's taken with its zone, which the work time then keeps (until the user puts
//! it back in this computer's), and MailCraft's written with the work time's.

use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};

use super::*;
use crate::session::AgreedWork;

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

    /// The zone the work hours are in, as a mailbox's work time keeps one.
    pub(crate) fn work_zone_now(&self) -> WorkZone {
        self.prefs.work_zone.clone().unwrap_or_else(|| self.local_work_zone())
    }

    /// Seconds east of UTC, at `t`, where the work hours are kept.
    pub(crate) fn work_offset_at(&self, t: i64) -> i64 {
        match &self.prefs.work_zone {
            Some(z) => z.offset_at(t),
            None => self.clock.offset_at(t),
        }
    }

    /// `p`'s hours in `from`'s zone moved into `to`'s (`None`: where the work hours are kept),
    /// now; `None` when that takes them past midnight.
    fn moved(&self, p: WorkPeriod, from: &WorkZone, to: Option<&WorkZone>) -> Option<WorkPeriod> {
        let now = self.clock.now;
        let there = to.map_or_else(|| self.work_offset_at(now), |z| z.offset_at(now));
        shifted(p, (there - from.offset_at(now)).div_euclid(60))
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
        // A write's: the work time it gives the mailbox, agreed on once written.
        let wrote =
            set.as_ref().map(|_| AgreedWork { local: self.work_summary(), zone: self.prefs.work_zone.clone(), mailbox: WorkHours::default() });
        self.work_asked.insert(account.to_string(), (request, wrote));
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
        let Some((_, wrote)) = self.work_asked.get(account).filter(|(r, _)| *r == request).cloned() else { return };
        self.work_asked.remove(account);
        if !self.keeps_work_time(account) {
            return;
        }
        // Asked to write, not written: the mailbox changed since it was read (in Outlook). What
        // it says now is the newer: taken, never written over straight away.
        let refused = wrote.is_some() && !written && error.is_none();
        if let Some(e) = error {
            log::info!("{account}: the mailbox's work time: {e}");
            return;
        }
        // One set of hours for the days, as a mailbox keeps them.
        let local = self.work_summary();
        let zone = self.prefs.work_zone.clone();
        let set_here = self.prefs.work_time_set;
        let Some(h) = work else {
            // None set in Outlook: MailCraft's, in its zone, once it was set here.
            if set_here && !written && !refused {
                let set = WorkHours { periods: vec![local], zone: self.work_zone_now() };
                self.ask_work(account, Some(set), None);
            }
            return;
        };
        let Some(theirs) = h.periods.first().copied() else { return };
        let agree = |s: &mut Self, local: WorkPeriod, zone: Option<WorkZone>, h: WorkHours| {
            s.prefs.mailbox_work.insert(account.to_string(), AgreedWork { local, zone, mailbox: h });
        };
        // MailCraft's, as the server keeps it: agreed, however it reads, as the work time it was
        // given; one changed since (taken from another mailbox, say) is given it in turn.
        if written {
            let given = wrote.map_or((local, zone.clone()), |w| (w.local, w.zone));
            agree(self, given.0, given.1.clone(), h);
            if given != (local, zone) {
                self.read_mailbox_work(account, true);
            }
            return;
        }
        // The mailbox's in the work time's zone; `None` past midnight there.
        let here = self.moved(theirs, &h.zone, None);
        if here == Some(local) {
            agree(self, local, zone, h);
            return;
        }
        let was = self.prefs.mailbox_work.get(account);
        let mailbox_changed = was.is_none_or(|w| w.mailbox != h);
        let local_changed = match was {
            // Met for the first time: MailCraft's goes once it was set here.
            None => set_here,
            Some(w) => w.local != local || w.zone != zone,
        };
        if !local_changed || refused {
            if !mailbox_changed && !refused {
                // Each as it was, though they now differ (a change of clocks in one zone alone).
                return;
            }
            // Met for the first time when another mailbox's was: each keeps its own.
            let others = self.prefs.mailbox_work.keys().any(|a| a != account && self.keeps_work_time(a));
            if was.is_none() && others && !refused {
                agree(self, local, zone, h);
                return;
            }
            // Changed in Outlook alone (or since a write was asked): taken, in its own zone when
            // it can't be moved here.
            let (taken, zone) = match here {
                Some(p) => (p, zone),
                None => (theirs, Some(h.zone.clone())),
            };
            // One set of hours for every day, as the mailbox's are.
            self.prefs.work_time = taken;
            self.prefs.day_hours.clear();
            self.prefs.work_zone = zone.clone();
            if refused {
                // A change made here gave way to one made in Outlook: the other mailboxes, which
                // may have been given it, are read again and given the one taken.
                agree(self, taken, zone, h);
                let others: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).filter(|a| a != account).collect();
                for other in others {
                    self.read_mailbox_work(&other, true);
                }
            } else {
                // The other mailboxes keep theirs: as agreed with the work time taken.
                for (_, w) in self.prefs.mailbox_work.iter_mut().filter(|(a, _)| a.as_str() != account) {
                    (w.local, w.zone) = (taken, zone.clone());
                }
                agree(self, taken, zone, h);
            }
            self.notice("Work time taken from your mailbox", false);
            return;
        }
        // Changed here: MailCraft's, in the mailbox's zone, or in its own when it can't be moved;
        // written over the mailbox's as read.
        let set = match self.moved(local, &self.work_zone_now(), Some(&h.zone)) {
            Some(p) => WorkHours { periods: vec![p], zone: h.zone.clone() },
            None => WorkHours { periods: vec![local], zone: self.work_zone_now() },
        };
        self.ask_work(account, Some(set), Some(h));
    }

    /// The work hours put back in this computer's time zone, as they read (Outlook's Time zone
    /// in its Calendar options): the mailboxes that keep one are written over.
    pub fn work_time_here(&mut self) {
        if self.prefs.work_zone.take().is_some() {
            self.work_time_changed();
        }
    }
}

/// `p`'s hours moved by `minutes`, when they stay within the day.
fn shifted(p: WorkPeriod, minutes: i64) -> Option<WorkPeriod> {
    let at = |m: u16| u16::try_from(i64::from(m).checked_add(minutes)?).ok().filter(|m| *m <= 24 * 60);
    let (start, end) = (at(p.start)?, at(p.end)?);
    (start < end).then_some(WorkPeriod { start, end, ..p })
}
