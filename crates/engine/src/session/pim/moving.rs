//! An event moved to another time or day, as it's dragged in the calendar (issue #192): all of
//! it, as long as it was. One that repeats moves the occurrence dragged, on its own, as Outlook
//! does (issue #241): the series moved for one occurrence went wrong on its days (Monday's moved
//! to Tuesday, the rule still said Mondays). Its start or its end moves alone as its edge is
//! dragged (issue #318), making it longer or shorter.

use super::*;

/// Furthest an event is moved at once: ten years.
const MOVE_MOST: i64 = 10 * 366 * 86_400;

/// The end of an event that a drag of its edge moves alone (issue #318): its start (a box's top,
/// or its left in the Schedule view) or its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

impl Edge {
    /// The edge a command names: `start` or `end`.
    pub fn named(name: &str) -> Option<Edge> {
        match name {
            "start" => Some(Edge::Start),
            "end" => Some(Edge::End),
            _ => None,
        }
    }
}

impl Session {
    /// Why the event `uid` can't be moved, if it can't: one that repeats, one in a calendar that
    /// can't be changed, one whose details are hidden, or a meeting someone else organized (its
    /// time is theirs to change).
    pub fn why_not_movable(&self, uid: &str) -> Option<&'static str> {
        self.why_not_movable_at(uid, None)
    }

    /// [`Session::why_not_movable`] for the occurrence `occurrence` of it on its own, when given:
    /// a repeating event's occurrences move one at a time.
    pub fn why_not_movable_at(&self, uid: &str, occurrence: Option<i64>) -> Option<&'static str> {
        self.why_not_movable_at_in(self.event_account.as_deref(), uid, occurrence)
    }

    /// Why `account`'s copy of the event can't be moved (as `why_not_movable_at`; the first
    /// account's with it when that one hasn't it).
    pub fn why_not_movable_at_in(&self, account: Option<&str>, uid: &str, occurrence: Option<i64>) -> Option<&'static str> {
        let Some((account, stored)) = self.find_event_in(account, uid) else { return Some("no such event") };
        let e = &stored.event;
        if occurrence.is_none()
            && (e.rrule.is_some()
                || !e.rdates.is_empty()
                || self.pim.get(account).is_some_and(|p| p.events.iter().any(|x| x.event.uid == uid && x.event.recurrence_id.is_some())))
        {
            return Some("a repeating event is moved an occurrence at a time, or in its form");
        }
        if self.pim.get(account).is_some_and(|p| p.calendars.iter().any(|c| c.id == stored.calendar && c.read_only)) {
            return Some("this calendar can't be changed");
        }
        if ical::details_hidden(e) {
            return Some("only this event's time can be seen: it can't be changed");
        }
        // A guest's copy (issue #429): this account doesn't organize it, whichever else does.
        if self.guest_in(account, e) {
            return Some("only its organizer moves a meeting");
        }
        None
    }

    /// Whether a calendar item can be dragged to another time: an event (not a task, nor a
    /// colleague's time taken) that [`Session::why_not_movable`] finds nothing against.
    pub fn movable(&self, it: &AgendaItem) -> bool {
        if self.is_other_copy(&it.account, &it.calendar, &it.uid) {
            // The copy in this calendar, the event's own aside (it has no guests).
            let p = self.pim.get(&it.account);
            let copy = p.and_then(|p| p.twins.iter().find(|e| e.calendar == it.calendar && e.event.uid == it.uid));
            let fixed = p.is_some_and(|p| p.calendars.iter().any(|c| c.id == it.calendar && c.read_only));
            return !fixed && copy.is_some_and(|e| !ical::details_hidden(&e.event));
        }
        !it.task && !it.busy_only && self.why_not_movable_at_in(Some(&it.account), &it.uid, it.recurring.then_some(it.occurrence)).is_none()
    }

    /// Whether the user organizes the meeting `e`: one of their accounts is its organizer, by an
    /// address of its (an alias too, issue #429) or its user name.
    pub fn organizes(&self, e: &CalEvent) -> bool {
        e.organizer
            .as_ref()
            .is_some_and(|o| self.accounts.iter().any(|a| a.config.has_address(&o.email) || a.config.username.eq_ignore_ascii_case(o.email.trim())))
    }

    /// Whether the user is a guest of the meeting `e` in `account`'s calendar (issue #429): it has
    /// guests, and that account doesn't organize it (by its addresses or its user name), so its
    /// time, place and guests are its organizer's. Another of the user's accounts may organize
    /// it: that one's copy is the organizer's, this one a guest's. A data file's account (its
    /// address the file's name) goes by every account's, as [`Session::organizes`]. One with no
    /// organizer (a file another program wrote) is no one else's: the user's to change.
    pub fn guest_in(&self, account: &str, e: &CalEvent) -> bool {
        if e.attendees.is_empty() {
            return false;
        }
        let Some(o) = e.organizer.as_ref() else { return false };
        match self.accounts.iter().find(|a| a.config.id == account).filter(|a| !a.is_data_file()) {
            Some(a) => !(a.config.has_address(&o.email) || a.config.username.eq_ignore_ascii_case(o.email.trim())),
            None => !self.organizes(e),
        }
    }

    /// Move the event `uid` by `by` seconds, all of it: an all-day one by whole days. With
    /// `occurrence`, that occurrence of a repeating event alone (issue #241), from where it is now.
    /// With `edge`, that end of it alone (issue #318): it's made longer or shorter, its start kept
    /// before its end.
    pub fn move_event(&mut self, uid: &str, by: i64, occurrence: Option<i64>, edge: Option<Edge>) -> CmdResult {
        if let Some(why) = self.why_not_movable_at(uid, occurrence) {
            return Err(CmdError::Params(why.into()));
        }
        if by.abs() > MOVE_MOST {
            return Err(CmdError::Params("an event is moved ten years at most".into()));
        }
        let all_day = self.find_event(uid).is_some_and(|(_, e)| e.event.all_day);
        if all_day && by % 86_400 != 0 {
            return Err(CmdError::Params("an all-day event is moved by whole days".into()));
        }
        if let Some(edge) = edge {
            let now = match occurrence {
                Some(at) => self.occurrence_event(uid, at),
                None => self.find_event(uid).map(|(_, e)| e.event.clone()),
            };
            let (start, end) = now.map(|e| (e.start, e.end)).ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
            let (start, end) = match edge {
                Edge::Start => (start.saturating_add(by), end),
                Edge::End => (start, end.saturating_add(by)),
            };
            if end <= start {
                return Err(CmdError::Params("an event's start stays before its end".into()));
            }
        }
        let shift = |e: &mut CalEvent| {
            if edge != Some(Edge::End) {
                e.start = e.start.saturating_add(by);
            }
            if edge != Some(Edge::Start) {
                e.end = e.end.saturating_add(by);
            }
        };
        match occurrence {
            Some(at) => self.update_occurrence(uid, at, shift),
            None => self.update_event(uid, shift),
        }
    }
}
