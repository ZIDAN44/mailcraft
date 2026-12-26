//! A recurring event changed as a whole: its taken-out and changed occurrences go with it. And
//! one occurrence changed on its own (issue #241), as Outlook's "this occurrence": kept as a
//! changed occurrence (`RECURRENCE-ID`) of the same event, the series' others as they are. And an
//! event that's in two calendars ([`Pim::twins`], issue #569): which of its copies is acted on.

use super::*;

/// Once the series `uid` has changed from `old` to `new` (its start or its rule), each occurrence
/// taken out of it (`EXDATE`) and each changed one (`RECURRENCE-ID`) is moved to the occurrence
/// of the same number ([`ical::moved_occurrences`], issue #100): left at the old time, one taken
/// out came back, and a changed one stood beside the series' new occurrence that day. A changed
/// occurrence at its own time moves with it; one moved to a time of its own stays there. One
/// the series no longer has goes (its item too, when it has one of its own). True when the
/// server has something to learn. The series' own event is `new` here; the caller stores it.
/// Only the series' own `calendar` is changed: a colleague's copy of the meeting is theirs. With
/// `own` (the organizer's addresses), an occurrence moved with the series asks its guests to
/// answer again, as the series does (issue #470).
pub(super) fn carry_occurrences(
    p: &mut Pim,
    calendar: &str,
    uid: &str,
    old: &CalEvent,
    new: &mut CalEvent,
    own: Option<&dyn Fn(&str) -> bool>,
) -> bool {
    if old.rrule.is_none() && old.rdates.is_empty() {
        return false;
    }
    let exdates: Vec<i64> = new.exdates.clone();
    let mut kept: Vec<i64> = ical::moved_occurrences(old, new, &exdates).into_iter().flatten().collect();
    kept.sort_unstable();
    kept.dedup();
    let mut remote = kept != new.exdates;
    new.exdates = kept;
    let changed: Vec<usize> = p
        .events
        .iter()
        .enumerate()
        .filter(|(_, e)| e.event.uid == uid && e.calendar == calendar && e.event.recurrence_id.is_some())
        .map(|(i, _)| i)
        .collect();
    let at: Vec<i64> = changed.iter().filter_map(|&i| p.events.get(i).and_then(|e| e.event.recurrence_id)).collect();
    let moved = ical::moved_occurrences(old, new, &at);
    let mut gone = Vec::new();
    for ((&i, was), to) in changed.iter().zip(at).zip(moved) {
        let Some(e) = p.events.get_mut(i) else { continue };
        match to {
            Some(to) if to == was => {}
            Some(to) => {
                // At its occurrence's own time, it keeps to it; moved elsewhere, it stays.
                if e.event.start == was {
                    let len = e.event.end.saturating_sub(e.event.start);
                    e.event.start = to;
                    e.event.end = to.saturating_add(len);
                    if let Some(own) = own {
                        ical::ask_guests_again(&mut e.event, own);
                    }
                }
                e.event.recurrence_id = Some(to);
                e.event.sequence = e.event.sequence.saturating_add(1);
                e.dirty |= e.calendar != LOCAL;
                remote |= e.calendar != LOCAL;
            }
            None => gone.push(i),
        }
    }
    if !gone.is_empty() {
        let master_href = p
            .events
            .iter()
            .find(|e| e.event.uid == uid && e.calendar == calendar && e.event.recurrence_id.is_none())
            .map(|e| e.href.clone())
            .unwrap_or_default();
        let mut removed: Vec<StoredEvent> = Vec::new();
        for &i in gone.iter().rev() {
            if i < p.events.len() {
                removed.push(p.events.remove(i));
            }
        }
        // One kept in the series' own item goes when the series is written again; one with an
        // item of its own is deleted there.
        let own: Vec<StoredEvent> = removed.iter().filter(|e| !e.href.is_empty() && e.href != master_href).cloned().collect();
        remote |= super::invite::delete_items(p, &own) || removed.iter().any(|e| e.calendar != LOCAL);
    }
    remote
}

impl Session {
    /// Change the occurrence `at` of the series `uid` on its own (issue #241): `at` is when it
    /// starts as the series has it, which names it however it's moved. It stays that occurrence
    /// of the same event (its `RECURRENCE-ID`), one occurrence; the series and its others are
    /// left as they are. An event that doesn't repeat is changed whole. Saved unchanged, nothing
    /// is kept for it.
    pub fn update_occurrence(&mut self, uid: &str, at: i64, change: impl FnOnce(&mut CalEvent)) -> CmdResult {
        let (account, calendar, repeats) = self
            .find_event(uid)
            .map(|(a, e)| (a.to_string(), e.calendar.clone(), e.event.repeats()))
            .ok_or_else(|| CmdError::Params(format!("no event `{uid}`")))?;
        if !repeats {
            return self.update_event(uid, change);
        }
        let one = self.occurrence_event(uid, at).ok_or_else(|| CmdError::Params(format!("the series has no occurrence at {at}")))?;
        self.change_occurrence(&account, &calendar, &one, change)
    }

    /// [`Session::update_occurrence`], of the occurrence `one` as it was found in `account`'s
    /// `calendar`.
    pub(super) fn change_occurrence(&mut self, account: &str, calendar: &str, one: &CalEvent, change: impl FnOnce(&mut CalEvent)) -> CmdResult {
        let (uid, at) = (one.uid.as_str(), one.recurrence_id);
        let guest = self.guest_in(account, one);
        let mine = self.addresses_in(account);
        let p = self.pim_mut(account);
        if p.calendars.iter().any(|c| c.id == calendar && c.read_only) {
            return Err(CmdError::Params("this calendar can't be changed".into()));
        }
        let (i, made) = super::invite::occurrence_placed(p, calendar, one);
        let Some(part) = p.events.get_mut(i) else { return Err(CmdError::Params(format!("no event `{uid}`"))) };
        // Only its time came (see `update_event`): nothing of it is the user's to change.
        let hidden = ical::details_hidden(&part.event);
        let old = part.event.clone();
        let mut e = old.clone();
        change(&mut e);
        // Still that one occurrence of the series, whatever the change said.
        e.uid = old.uid.clone();
        e.recurrence_id = at;
        e.rrule = None;
        e.rdates.clear();
        e.exdates.clear();
        let refused =
            if hidden { Some(CmdError::Params("only this event's time can be seen: it can't be changed".into())) } else { check_event(&e).err() };
        if refused.is_some() || e == old {
            if made {
                p.events.remove(i);
            }
            return refused.map_or_else(|| Ok(serde_json::json!({"uid": uid, "occurrence": at})), Err);
        }
        // Only what's the user's own changed (its reminder, how it shows their time): the same
        // version, so the guests aren't asked again; a guest's copy keeps its organizer's (as
        // `update_event`).
        if !ical::same_for_guests(&old, &e) && !guest {
            e.sequence = e.sequence.saturating_add(1);
        }
        // Moved, the occurrence asks its guests to answer again, as the series does (issue #470).
        if !guest && ical::moved_for_guests(&old, &e) {
            ical::ask_guests_again(&mut e, |a| super::invite::is_mine(a, &mine));
        }
        let remote = calendar != LOCAL;
        part.event = e;
        part.dirty |= remote;
        self.after_pim_change(account, remote);
        Ok(serde_json::json!({"uid": uid, "occurrence": at}))
    }

    /// The occurrence `at` of the event `uid` as it is: its own part when it has one, else the
    /// series at that occurrence's time (the event itself, for one that doesn't repeat and
    /// starts then). `None`: no such occurrence.
    pub fn occurrence_event(&self, uid: &str, at: i64) -> Option<CalEvent> {
        self.occurrence_event_in(self.event_account.as_deref(), uid, at)
    }

    /// As `occurrence_event`, of `account`'s copy (`find_event_in`).
    pub fn occurrence_event_in(&self, account: Option<&str>, uid: &str, at: i64) -> Option<CalEvent> {
        let (account, master) = self.find_event_in(account, uid)?;
        let m = &master.event;
        if m.rrule.is_none() && m.rdates.is_empty() {
            return (m.start == at).then(|| m.clone());
        }
        let own =
            self.pim.get(account)?.events.iter().find(|e| e.event.uid == uid && e.calendar == master.calendar && e.event.recurrence_id == Some(at));
        if let Some(e) = own {
            return Some(e.event.clone());
        }
        ical::is_occurrence(m, at).then(|| {
            let len = m.end.saturating_sub(m.start);
            CalEvent {
                recurrence_id: Some(at),
                start: at,
                end: at.saturating_add(len),
                rrule: None,
                rdates: Vec::new(),
                exdates: Vec::new(),
                ..m.clone()
            }
        })
    }
}

/// Of an event in several calendars, the parts of one calendar's copy alone are among the events
/// (the one changed here, else the series' own) and the others' are kept apart ([`Pim::twins`]);
/// where none is left there, another copy is the event now. Whole copies, never part by part: with
/// one calendar's series beside an occurrence another has changed, what's done to the series was
/// done to the other's item too (found in review: deleting it deleted both).
pub(super) fn settle_copies(p: &mut Pim) {
    if p.twins.is_empty() {
        return;
    }
    let web = |e: &StoredEvent| mailcraft_model::pim::is_web_calendar(&e.calendar);
    let rank = |e: &StoredEvent| if e.dirty { 0 } else { 1 + u8::from(e.event.recurrence_id.is_some()) };
    let mut chosen: std::collections::HashMap<String, Option<(u8, String)>> = p.twins.iter().map(|e| (e.event.uid.clone(), None)).collect();
    for e in p.events.iter().filter(|e| !web(e)) {
        if let Some(c) = chosen.get_mut(&e.event.uid)
            && c.as_ref().is_none_or(|(r, _)| rank(e) < *r)
        {
            *c = Some((rank(e), e.calendar.clone()));
        }
    }
    for e in &p.twins {
        if let Some(c) = chosen.get_mut(&e.event.uid)
            && c.as_ref().is_none_or(|(r, _)| rank(e) + 3 < *r)
        {
            *c = Some((rank(e) + 3, e.calendar.clone()));
        }
    }
    let its = |e: &StoredEvent| chosen.get(&e.event.uid).and_then(Option::as_ref).is_none_or(|(_, c)| *c == e.calendar);
    let saved = |e: &StoredEvent| !e.dirty && (!e.href.is_empty() || e.calendar == LOCAL);
    let (stay, apart): (Vec<_>, Vec<_>) = std::mem::take(&mut p.events).into_iter().partition(|e| its(e) || web(e) || !saved(e));
    let (now, twins): (Vec<_>, Vec<_>) = std::mem::take(&mut p.twins).into_iter().partition(its);
    p.events = stay;
    p.twins = twins;
    p.twins.extend(apart);
    let part = |e: &StoredEvent| (e.event.uid.clone(), e.event.recurrence_id, e.calendar.clone());
    let have: std::collections::HashSet<_> = p.events.iter().map(part).collect();
    p.events.extend(now.into_iter().filter(|e| !have.contains(&part(e))));
}

impl Session {
    /// Whether the event `uid` shown in `calendar` is a copy of one that's in another calendar
    /// too, which is the one commands act on until [`Session::act_on_copy`].
    pub fn is_other_copy(&self, account: &str, calendar: &str, uid: &str) -> bool {
        self.pim.get(account).is_some_and(|p| p.twins.iter().any(|e| e.calendar == calendar && e.event.uid == uid))
    }

    /// Have commands act on the copy of the event `uid` in `calendar`: a holiday deleted from
    /// one calendar went from the other (found in review). An error while the other has changes
    /// still to be sent.
    pub fn act_on_copy(&mut self, account: &str, calendar: &str, uid: &str) -> Result<(), CmdError> {
        if !self.is_other_copy(account, calendar, uid) {
            return Ok(());
        }
        let Some(p) = self.pim.get_mut(account) else { return Ok(()) };
        let other = |e: &StoredEvent| e.event.uid == uid && e.calendar != calendar && !mailcraft_model::pim::is_web_calendar(&e.calendar);
        if p.events.iter().any(|e| other(e) && (e.dirty || (e.href.is_empty() && e.calendar != LOCAL))) {
            return Err(CmdError::Failed("the event was changed in another calendar: try again once that is saved".into()));
        }
        let (mut this, twins): (Vec<_>, Vec<_>) =
            std::mem::take(&mut p.twins).into_iter().partition(|e| e.calendar == calendar && e.event.uid == uid);
        p.twins = twins;
        let (others, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut p.events).into_iter().partition(other);
        p.twins.extend(others);
        this.extend(rest);
        p.events = this;
        Ok(())
    }
}

impl Session {
    /// `shownIn`, the window's own word for which calendar the event was opened in. Not an
    /// agent's: it's asked about the copy commands act on.
    pub(crate) fn on_copy_shown(&mut self, params: &serde_json::Value) -> Result<(), CmdError> {
        let text = |k: &str| params.get(k).and_then(serde_json::Value::as_str).map(str::to_string);
        let (Some(calendar), Some(uid), Some(account)) = (text("shownIn"), text("uid"), text("account")) else { return Ok(()) };
        if self.for_agent.get() {
            return Err(CmdError::Params("`shownIn` is MailCraft's own".into()));
        }
        self.act_on_copy(&account, &calendar, &uid)
    }
}
