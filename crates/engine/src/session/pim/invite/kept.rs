//! Answering an invitation the meeting's organizer didn't send: one a guest passed on (forwarded,
//! issue #234; their place handed on, issue #254), or a calendar service sent for the organizer.
//! What the calendar has of the meeting stays as it is, and only the user's answer is set on it.
//! And which of a meeting's copies is answered or changed, where the user has several.

use super::*;

/// What answering an invitation answers when the calendar has its meeting (`parts`, the current
/// copy's first) and `sender` doesn't organize it: the calendar's own parts as they are now, each
/// with its calendar. All of them when the message (its parts `msg`) has the series, else the
/// occurrences it names. Nothing of the message itself (found in GHSA-j6hp-9m89-5m2c's
/// thirty-seventh review: an occurrence the message left out was lost, and one the calendar had
/// alone took the message's time, place and organizer). `None`: the message's own parts are
/// answered, the organizer's or of a meeting not there.
fn answered_as_kept(parts: &[&StoredEvent], msg: &[&CalEvent], sender: &str) -> Option<Vec<(String, CalEvent)>> {
    if parts.is_empty() || organized_by(parts, sender) {
        return None;
    }
    let own = |e: &StoredEvent| (e.calendar.clone(), e.event.clone());
    if msg.iter().any(|m| m.recurrence_id.is_none()) {
        return Some(current_parts(parts).into_iter().map(own).collect());
    }
    let named = msg.iter().filter_map(|m| m.recurrence_id);
    let kept = |at| current_occurrence(parts, at).or_else(|| parts.iter().find(|e| e.event.recurrence_id == Some(at)).map(|e| own(e)));
    Some(named.filter_map(kept).collect())
}

impl Session {
    /// [`answered_as_kept`], of an invitation that came to `account`: the parts answered.
    pub(super) fn kept_for(&self, account: &str, cal: &ICalendar, uid: &str, sender: &str) -> Option<Vec<(String, CalEvent)>> {
        let (_, parts) = self.stored_parts_in(Some(account), uid)?;
        let msg: Vec<&CalEvent> = cal.events.iter().filter(|e| e.uid == uid).collect();
        answered_as_kept(&parts, &msg, sender)
    }

    /// Set the user's answer (`stat`) on what the calendar has of a meeting: `kept`
    /// ([`Session::kept_for`]), of the invitation `key` (`whole`: to the series). Every copy of
    /// those parts takes it, as an answer from the calendar does ([`Session::respond_to_event`]);
    /// the organizer the calendar has is told. Declined whole, the meeting goes.
    pub(super) fn answer_as_kept(&mut self, key: &MessageKey, uid: &str, kept: Vec<(String, CalEvent)>, whole: bool, stat: &str) -> CmdResult {
        let account = key.account.clone();
        let me = self.account(&account).map(|a| a.config.email.clone()).unwrap_or_default();
        let mine = self.my_addresses();
        let existing: Vec<StoredEvent> =
            self.stored_parts_in(Some(&account), uid).map(|(_, parts)| parts.into_iter().cloned().collect()).unwrap_or_default();
        // Declined where the server answers (Exchange), its copy stays for it to decline there.
        let on_server = existing.iter().any(|e| !e.href.is_empty() && self.answers_on_server(&account, &e.calendar));
        let delete = whole && stat == "DECLINED" && !on_server;
        let named: Vec<i64> = kept.iter().filter_map(|(_, e)| e.recurrence_id).collect();
        let p = self.pim_mut(&account);
        let mut remote = false;
        if delete {
            p.events.retain(|e| e.event.uid != uid);
            remote |= delete_items(p, &existing);
        } else {
            if !whole {
                // One with no part of its own yet gets it, as answered from the calendar.
                for (calendar, e) in &kept {
                    occurrence_placed(p, calendar, e);
                }
            }
            let theirs = p.theirs();
            let answered = |e: &StoredEvent| whole || e.event.recurrence_id.is_some_and(|at| named.contains(&at));
            for e in p.events.iter_mut().filter(|e| e.event.uid == uid && !theirs.contains(&e.calendar) && answered(e)) {
                set_answer(&mut e.event, &mine, &me, stat);
                e.dirty |= e.calendar != LOCAL;
                remote |= e.calendar != LOCAL;
            }
        }
        let calendar = kept.first().map(|(c, _)| c.clone()).unwrap_or_default();
        let mut events: Vec<CalEvent> = kept.into_iter().map(|(_, e)| e).collect();
        events.iter_mut().for_each(|e| set_answer(e, &mine, &me, stat));
        // As an invitation from the organizer ([`Session::respond_to_invite`]): an earlier version
        // held isn't to come back, and the mail goes once the server has the answer.
        self.forget_held(&account, uid, &events);
        self.after_pim_change(&account, remote);
        if let Some(first) = events.first().cloned() {
            self.answer_organizer(&account, &calendar, &existing, &first, stat)?;
        }
        let only = (!whole).then_some(named.as_slice());
        let gone = if delete { existing.as_slice() } else { &[] };
        let moved = self.tidy_when_stored(&account, uid, only, &events, Some(key), gone);
        Ok(serde_json::json!({"answer": stat, "uid": uid, "moved": moved}))
    }

    /// The user's own copy of the meeting `uid` to answer or change: in `account` when it has one
    /// with the series, else in the first account that does (an account whose only copy is a
    /// colleague's has none), the current copy's parts first (found in GHSA-j6hp-9m89-5m2c's
    /// thirty-seventh review: the first copy was taken, a colleague's or an older one).
    pub(super) fn own_series(&self, account: Option<&str>, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.pim_in_order(account)
            .into_iter()
            .filter_map(|(a, _)| self.stored_parts_in(Some(a), uid))
            .find(|(_, parts)| parts.first().is_some_and(|e| e.event.recurrence_id.is_none()))
    }

    /// The user's own meeting `uid` that a guest's proposal is for, the current copy's parts first:
    /// the copy of the account it came to (`came_to`) when that one organizes the
    /// meeting, else of whichever of the user's accounts does (it can come to an alias, or another
    /// account). What it's judged by, what its card and an agent's question say, and what's changed
    /// (found in GHSA-j6hp-9m89-5m2c's thirty-eighth review: the first account's, a guest's copy
    /// too). `None`: the user is a guest of it, or it isn't there.
    pub(super) fn organized_copy(&self, came_to: &str, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        let copies = self.pim_in_order(Some(came_to)).into_iter().filter_map(|(a, _)| self.stored_parts_in(Some(a), uid));
        // One with no organizer (a file another program wrote) is no one else's, and a data file's
        // account has no address of its own: after those that organize it by theirs.
        let rank = |account: &str, e: &CalEvent| {
            let Some(o) = &e.organizer else { return Some(1) };
            let data_file = self.account(account).is_some_and(|a| a.is_data_file());
            is_mine(&o.email, &self.addresses_in(account)).then_some(u8::from(data_file))
        };
        let ranked = copies.filter_map(|(a, parts)| Some((rank(a, &parts.first()?.event)?, (a, parts))));
        ranked.min_by_key(|(rank, _)| *rank).map(|(_, copy)| copy)
    }

    /// [`Session::organized_copy`], for a guest's answer; else the copy of an account that's no
    /// guest of the meeting, organized by another of the user's addresses (a calendar account,
    /// issue #61, names the mail account's). An answer is only written down there; a time changed
    /// there would reach no guest ([`Session::guest_in`]), so a proposal isn't taken.
    pub(super) fn answered_copy(&self, came_to: &str, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.organized_copy(came_to, uid).or_else(|| {
            let mut copies = self.pim_in_order(Some(came_to)).into_iter().filter_map(|(a, _)| self.stored_parts_in(Some(a), uid));
            copies.find(|(a, parts)| {
                let own = self.addresses_in(a);
                parts.first().is_some_and(|e| self.organizes(&e.event) && !e.event.attendees.iter().any(|g| is_mine(&g.email, &own)))
            })
        })
    }

    /// The copy of the meeting `uid` that an answer is recorded in when asked: [`Session::answered_copy`],
    /// else the first there is, that of the account it came to before the others', but not where
    /// the user is a guest of a meeting none of their addresses organizes. An organizer MailCraft
    /// doesn't know may be the user all the same (a manager's calendar shared to be changed, an
    /// alias not given here; found in the thirty-ninth review: the button was refused).
    pub(super) fn recorded_copy(&self, came_to: &str, uid: &str) -> Option<(&str, Vec<&StoredEvent>)> {
        self.answered_copy(came_to, uid).or_else(|| {
            let mine = self.my_addresses();
            let mut copies = self.pim_in_order(Some(came_to)).into_iter().filter_map(|(a, _)| self.stored_parts_in(Some(a), uid));
            copies.find(|(_, parts)| {
                let organizes = parts.first().and_then(|e| e.event.organizer.as_ref()).is_some_and(|o| is_mine(&o.email, &mine));
                organizes || !parts.iter().any(|e| e.event.attendees.iter().any(|g| is_mine(&g.email, &mine)))
            })
        })
    }

    /// What `event.respond` answers of the event `uid`: the series, or its occurrence `at`, as the
    /// user's current copy has it, and whose that is. `None` when it would be refused.
    pub fn event_answered(&self, account: Option<&str>, uid: &str, at: Option<i64>) -> Option<(String, CalEvent)> {
        let (a, parts) = self.own_series(account, uid)?;
        let series = &parts.first()?.event;
        let event = match at.filter(|_| series.repeats()) {
            Some(at) => current_occurrence(&parts, at)?.1,
            None => series.clone(),
        };
        Some((a.to_string(), event))
    }

    /// The event `uid` that `command` is about, for an agent's question to name.
    pub fn event_named(&self, command: &str, account: Option<&str>, uid: &str) -> Option<CalEvent> {
        let answered = (command == "event.respond").then(|| self.event_answered(account, uid, None)).flatten().map(|(_, e)| e);
        answered.or_else(|| self.find_event_in(account, uid).map(|(_, e)| e.event.clone()))
    }

    /// The occurrence of the event `uid` at `at` that `command` is about, as [`Session::event_named`].
    pub fn occurrence_named(&self, command: &str, account: Option<&str>, uid: &str, at: i64) -> Option<CalEvent> {
        let answered = (command == "event.respond").then(|| self.event_answered(account, uid, Some(at))).flatten().map(|(_, e)| e);
        answered.or_else(|| self.occurrence_event_in(account, uid, at))
    }
}
