//! The work time an Exchange or Microsoft 365 mailbox keeps (the one Outlook set, which colleagues
//! see), kept in step with MailCraft's; and a CalDAV server's (RFC 7953's `calendar-availability`,
//! which Nextcloud's settings set and its and Stalwart's free/busy times follow), alike.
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
//! (`work_summary`), and compared as that; one taken from a mailbox keeps them within its hours
//! (the earliest start and the latest end moved to its). A CalDAV server keeps each day's own
//! (`work_periods`): given and taken as they are. One it keeps that MailCraft can't hold as a
//! work week (a holiday in it) is left as it is.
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
    /// through Graph), or its CalDAV server does (one that schedules: its inbox's).
    fn keeps_work_time(&self, account: &str) -> bool {
        self.is_exchange(account) || self.caldav_schedules(account)
    }

    /// Whether an account's mail is Exchange's (EWS or Graph), whose mailbox keeps one set of
    /// hours for all its days.
    fn is_exchange(&self, account: &str) -> bool {
        self.account(account).is_some_and(|a| a.config.ews.is_some() || a.config.graph.is_some())
    }

    /// MailCraft's days and hours as `account`'s server keeps them: each day's own (CalDAV), or
    /// one set for all (Exchange).
    fn work_as_kept(&self, account: &str) -> Vec<WorkPeriod> {
        if self.is_exchange(account) { vec![self.work_summary()] } else { self.work_periods() }
    }

    /// The zone the work hours are written in: where they're kept; for a server that knows zones
    /// by their IANA names (CalDAV), this computer's by its own.
    fn zone_to_write(&self, account: &str) -> WorkZone {
        match &self.prefs.work_zone {
            None if !self.is_exchange(account) => WorkZone { name: Some(self.clock.local_zone().id()), ..self.local_work_zone() },
            _ => self.work_zone_now(),
        }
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
        let wrote = set.as_ref().map(|_| AgreedWork {
            local: self.work_summary(),
            each_day: self.work_as_kept(account),
            zone: self.prefs.work_zone.clone(),
            mailbox: WorkHours::default(),
        });
        self.work_asked.insert(account.to_string(), (request, wrote));
        self.jobs.push(Job::WorkTime { account: account.to_string(), request, set, seen });
    }

    /// The work time changed here: each server that keeps one is read, to be written over; a
    /// mailbox only when its one set of hours (`work_summary`) changed with it.
    pub(super) fn work_time_changed(&mut self, summary_changed: bool) {
        self.prefs.work_time_set = true;
        let ids: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).collect();
        for id in ids {
            if summary_changed || !self.is_exchange(&id) {
                self.read_mailbox_work(&id, true);
            }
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
        // As the server keeps them: each day's own hours (CalDAV), or one set for all (Exchange).
        let each_day = !self.is_exchange(account);
        let local = self.work_as_kept(account);
        let zone = self.prefs.work_zone.clone();
        let set_here = self.prefs.work_time_set;
        let Some(h) = work else {
            // None set there: MailCraft's, in its zone, once it was set here.
            if set_here && !written && !refused {
                let set = WorkHours { periods: local, zone: self.zone_to_write(account) };
                self.ask_work(account, Some(set), None);
            }
            return;
        };
        // Exchange's one set of hours (its first, should it give more).
        let theirs: Vec<WorkPeriod> = h.periods.iter().take(if each_day { h.periods.len() } else { 1 }).copied().collect();
        if theirs.is_empty() {
            return;
        }
        let agree = |s: &mut Self, each: Vec<WorkPeriod>, zone: Option<WorkZone>, h: WorkHours| {
            let local = s.work_summary();
            s.prefs.mailbox_work.insert(account.to_string(), AgreedWork { local, each_day: each, zone, mailbox: h });
        };
        // MailCraft's, as the server keeps it: agreed, however it reads, as the work time it was
        // given; one changed since (taken from another mailbox, say) is given it in turn.
        if written {
            let given = wrote.map_or_else(|| (local.clone(), zone.clone()), |w| (w.each_day, w.zone));
            agree(self, given.0.clone(), given.1.clone(), h);
            if given != (local, zone) {
                self.read_mailbox_work(account, true);
            }
            return;
        }
        // The server's in the work time's zone; `None` when any goes past midnight there.
        let here: Option<Vec<WorkPeriod>> = theirs.iter().map(|p| self.moved(*p, &h.zone, None)).collect();
        if here.as_ref() == Some(&local) {
            agree(self, local, zone, h);
            return;
        }
        let was = self.prefs.mailbox_work.get(account);
        // A calendar server's zone is known by its name, its changes of clocks worked out for the
        // year it was read in: the same across New Year. Exchange's are its own text, compared as
        // they are.
        let mailbox_changed = was.is_none_or(|w| if each_day { !w.mailbox.same(&h) } else { w.mailbox != h });
        let local_changed = match was {
            // Met for the first time: MailCraft's goes once it was set here.
            None => set_here,
            // One agreed before days had their own hours: as one set for all.
            Some(w) => (if w.each_day.is_empty() { std::slice::from_ref(&w.local) } else { &w.each_day[..] }) != local || w.zone != zone,
        };
        if !local_changed || refused {
            if !mailbox_changed && !refused {
                // Each as it was, though they now differ (a change of clocks in one zone alone).
                return;
            }
            // Met for the first time when another server's was: each keeps its own.
            let others = self.prefs.mailbox_work.keys().any(|a| a != account && self.keeps_work_time(a));
            if was.is_none() && others && !refused {
                agree(self, local, zone, h);
                return;
            }
            // Changed there alone (or since a write was asked): taken, in its own zone when it
            // can't be moved here.
            let (taken, zone) = match here {
                Some(p) => (p, zone),
                None => (theirs, Some(h.zone.clone())),
            };
            self.take_work(&taken, !each_day);
            self.prefs.work_zone = zone.clone();
            // As this server keeps it now (a mailbox's one set of hours: the days' own, moved).
            let kept = self.work_as_kept(account);
            if refused {
                // A change made here gave way to one made there: the other servers, which may
                // have been given it, are read again and given the one taken.
                agree(self, kept, zone, h);
                let others: Vec<String> = self.accounts.iter().map(|a| a.config.id.clone()).filter(|a| a != account).collect();
                for other in others {
                    self.read_mailbox_work(&other, true);
                }
            } else {
                // The other servers keep theirs: as agreed with the work time taken, each as it
                // keeps it.
                let others: Vec<String> = self.prefs.mailbox_work.keys().filter(|a| a.as_str() != account).cloned().collect();
                for other in others {
                    let (summary, kept) = (self.work_summary(), self.work_as_kept(&other));
                    if let Some(w) = self.prefs.mailbox_work.get_mut(&other) {
                        (w.local, w.each_day, w.zone) = (summary, kept, zone.clone());
                    }
                }
                agree(self, kept, zone, h);
            }
            let from = if each_day { "Work time taken from your calendar server" } else { "Work time taken from your mailbox" };
            self.notice(from, false);
            return;
        }
        // Changed here: MailCraft's, in the server's zone, or in its own when it can't be moved;
        // written over the server's as read.
        let moved: Option<Vec<WorkPeriod>> = local.iter().map(|p| self.moved(*p, &self.work_zone_now(), Some(&h.zone))).collect();
        let set = match moved {
            Some(periods) => WorkHours { periods, zone: h.zone.clone() },
            None => WorkHours { periods: local, zone: self.zone_to_write(account) },
        };
        self.ask_work(account, Some(set), Some(h));
    }

    /// The days and hours a server gave, as the work time: one set of hours for all (a mailbox's),
    /// or days with hours of their own when they differ, the work time's those most days have.
    /// A mailbox's one set taken while the days here have their own keeps them, within its
    /// hours: the earliest start and the latest end moved to its, the rest as they were where
    /// they fit, so a calendar server is still given each day's.
    fn take_work(&mut self, periods: &[WorkPeriod], mailbox: bool) {
        let (own, span) = (self.work_periods(), self.work_summary());
        let days = periods.iter().fold(0, |d, p| d | p.days) & 0x7f;
        // The hours most days have (on a tie, those of the day nearest Monday).
        let Some(most) = periods.iter().max_by_key(|p| (p.days.count_ones(), std::cmp::Reverse(p.days.trailing_zeros()))).copied() else { return };
        self.prefs.work_time = WorkPeriod { days, start: most.start, end: most.end };
        self.prefs.day_hours.clear();
        if periods.len() > 1 {
            let own = |d: u8| periods.iter().find(|p| p.days & (1 << d) != 0).copied().unwrap_or(most);
            self.prefs.day_hours = (0..7).map(|d| (d, DayHours { start: own(d).start, end: own(d).end })).collect();
        } else if let [new] = periods
            && mailbox
            && own.len() > 1
            // Hours that end before they start (a server's own) have no within to keep to.
            && new.start < new.end
        {
            let hours = |d: u32| own.iter().find(|p| p.works_on(d)).map_or((new.start, new.end), |p| (p.start, p.end));
            let within = |m: u16, was: u16, to: u16| if m == was { to } else { m.clamp(new.start, new.end) };
            self.prefs.day_hours = (0..7u8)
                .map(|d| {
                    let (start, end) = hours(u32::from(d));
                    let (start, end) = (within(start, span.start, new.start), within(end, span.end, new.end));
                    // A day's that would end before it starts: the hours taken.
                    (d, if start < end { DayHours { start, end } } else { DayHours { start: new.start, end: new.end } })
                })
                .collect();
        }
    }

    /// The work hours put back in this computer's time zone, as they read (Outlook's Time zone
    /// in its Calendar options): the mailboxes that keep one are written over.
    pub fn work_time_here(&mut self) {
        if self.prefs.work_zone.take().is_some() {
            self.work_time_changed(true);
        }
    }
}

/// `p`'s hours moved by `minutes`, when they stay within the day.
fn shifted(p: WorkPeriod, minutes: i64) -> Option<WorkPeriod> {
    let at = |m: u16| u16::try_from(i64::from(m).checked_add(minutes)?).ok().filter(|m| *m <= 24 * 60);
    let (start, end) = (at(p.start)?, at(p.end)?);
    (start < end).then_some(WorkPeriod { start, end, ..p })
}
