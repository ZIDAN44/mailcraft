//! Meetings the user accepted in another program on the same calendar (SOGo's web calendar,
//! Thunderbird, a phone; issue #541): the copy there has the answer, and still Exchange's mark
//! that the invitation is tentative as it came, by which it showed as Tentative for good. Shown
//! as if it had been accepted here; the server's copy isn't written for it.

use mailcraft_model::pim::{DavSync, Pim};

use super::*;

/// Whether the user (`mine`) accepted this event.
fn accepted(e: &CalEvent, mine: &[String]) -> bool {
    e.attendees.iter().any(|a| is_mine(&a.email, mine) && a.partstat.eq_ignore_ascii_case("ACCEPTED"))
}

impl Session {
    /// A sync with the meetings accepted elsewhere shown as accepted, when there are any: those
    /// whose organizer said how they show then, and those whose answer changed on the server
    /// (with nothing said, one tentative and accepted may be the user's own choice).
    pub(crate) fn with_accepted(&self, account: &str, sync: &DavSync) -> Option<DavSync> {
        // Exchange and Microsoft 365 say themselves how each shows.
        if self.account(account).is_some_and(|a| a.config.graph.is_some() || a.config.ews.is_some()) {
            return None;
        }
        let mine = self.addresses_in(account);
        let before = self.pim.get(account);
        let shown = |x: &StoredEvent| -> Option<CalEvent> {
            if ical::show_as(&x.event) != ical::ShowAs::Tentative || !accepted(&x.event, &mine) {
                return None;
            }
            let mut e = x.event.clone();
            if ical::show_as_accepted(&mut e) {
                return Some(e);
            }
            // Meant to stay tentative, or not said how it's meant.
            let part = |k: &&StoredEvent| k.event.uid == e.uid && k.event.recurrence_id == e.recurrence_id && k.calendar == x.calendar;
            let was = before?.events.iter().find(part)?;
            // Accepted before too: the user's own choice, unless it's shown busy since the
            // answer changed (marked so here; the server's copy, changed again, isn't).
            let shown_busy = ical::intended_show_as(&was.event).is_some() && ical::show_as(&was.event) != ical::ShowAs::Tentative;
            if ical::intended_show_as(&e).is_some() || accepted(&was.event, &mine) && !shown_busy {
                return None;
            }
            ical::intend_show_as(&mut e, ical::ShowAs::Busy);
            ical::show_as_accepted(&mut e).then_some(e)
        };
        let changed: Vec<(usize, CalEvent)> = sync.events.iter().enumerate().filter_map(|(i, x)| Some((i, shown(x)?))).collect();
        if changed.is_empty() {
            return None;
        }
        let mut sync = sync.clone();
        for (i, e) in changed {
            if let Some(x) = sync.events.get_mut(i) {
                x.event = e;
            }
        }
        Some(sync)
    }

    /// The same for the calendars read from this computer as MailCraft starts: those synced
    /// before aren't read from the server again until they change there.
    pub(crate) fn show_accepted(&self, account: &str, p: &mut Pim) {
        let mine = self.addresses_in(account);
        for x in p.events.iter_mut().filter(|x| accepted(&x.event, &mine)) {
            ical::show_as_accepted(&mut x.event);
        }
    }
}
