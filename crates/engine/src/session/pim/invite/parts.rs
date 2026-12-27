//! An event's parts in the calendar (the series and its changed occurrences) taken out or put
//! in, and what the server then has to learn.

use super::*;

/// The most occurrences one message can take out of a series.
pub(super) const MAX_EXDATES: usize = 1000;

/// The occurrences `parts` (each a part's `RECURRENCE-ID`) name, when they name occurrences
/// only (`None`: one is the series, so all of it).
pub(crate) fn occurrences_only(parts: &[Option<i64>]) -> Option<Vec<i64>> {
    (!parts.iter().any(Option::is_none)).then(|| parts.iter().flatten().copied().collect())
}

/// Take a cancelled meeting out of the calendar: the whole of it, or the occurrences `parts`
/// name ([`occurrences_only`]). True when the server has something to learn.
pub(crate) fn cancel_parts(p: &mut Pim, uid: &str, parts: &[Option<i64>]) -> bool {
    match occurrences_only(parts) {
        None => {
            let gone: Vec<StoredEvent> = p.events.iter().filter(|e| e.event.uid == uid).cloned().collect();
            p.events.retain(|e| e.event.uid != uid);
            delete_items(p, &gone)
        }
        Some(at) => at.into_iter().fold(false, |remote, at| drop_occurrence(p, uid, at) | remote),
    }
}

/// Delete these parts of an event on the server: each item once. True when the server has
/// something to learn.
pub(crate) fn delete_items(p: &mut Pim, gone: &[StoredEvent]) -> bool {
    let mut remote = false;
    for g in gone.iter().filter(|g| !g.href.is_empty()) {
        if !p.deleted.iter().any(|t| t.href == g.href) {
            let ours = ical::is_guest_copy(&g.event) || p.guest_copies.contains(&g.event.uid);
            let guest_uid = if ours { g.event.uid.clone() } else { String::new() };
            p.deleted.push(Tombstone { href: g.href.clone(), etag: g.etag.clone(), calendar: g.calendar.clone(), guest_uid });
        }
        remote = true;
    }
    remote
}

/// Take one occurrence out of a series (declined, or cancelled by the organizer): an exception
/// on the series, and a changed copy of it goes. On the server only that copy's own item is
/// deleted; one it shares with the rest of the series (CalDAV keeps a series in one item) is
/// written again without it. True when the server has something to learn.
pub(crate) fn drop_occurrence(p: &mut Pim, uid: &str, at: i64) -> bool {
    // The series' own calendar's: another's copy of it is another item, someone else's maybe.
    let calendar = p.events.iter().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()).map(|m| m.calendar.clone());
    let it = |e: &StoredEvent| e.event.uid == uid && e.event.recurrence_id == Some(at) && calendar.as_ref().is_none_or(|c| *c == e.calendar);
    let gone: Vec<StoredEvent> = p.events.iter().filter(|e| it(e)).cloned().collect();
    p.events.retain(|e| !it(e));
    let mut remote = false;
    for g in gone.iter().filter(|g| !g.href.is_empty()) {
        match p.events.iter_mut().find(|e| e.event.uid == uid && e.href == g.href) {
            Some(rest) => rest.dirty = true,
            None => {
                delete_items(p, std::slice::from_ref(g));
            }
        }
        remote = true;
    }
    if let Some(m) = p.events.iter_mut().find(|e| e.event.uid == uid && e.event.recurrence_id.is_none()) {
        if !m.event.exdates.contains(&at) && m.event.exdates.len() < MAX_EXDATES {
            m.event.exdates.push(at);
        }
        let r = m.calendar != LOCAL;
        m.dirty |= r;
        remote |= r;
    }
    remote
}

/// Whether a series keeps as many occurrences taken out as it can ([`MAX_EXDATES`]), `at` not
/// among them: taking that one out ([`drop_occurrence`]) would leave it in.
pub(crate) fn exceptions_full(p: &Pim, uid: &str, at: i64) -> bool {
    p.events
        .iter()
        .find(|e| e.event.uid == uid && e.event.recurrence_id.is_none())
        .is_some_and(|m| m.event.exdates.len() >= MAX_EXDATES && !m.event.exdates.contains(&at))
}

/// The place among the events of the occurrence `e` in `calendar`, as it was found there
/// ([`current_occurrence`]): its own part, that very one (found in GHSA-j6hp-9m89-5m2c's
/// thirty-seventh review: where a calendar had the meeting twice, the first was taken, not the
/// one asked about), or put in now when it was made from the series, in no item of its own yet:
/// CalDAV keeps it in the series' item, Exchange makes it from the series' own. And whether it
/// was put in now.
pub(in crate::session::pim) fn occurrence_placed(p: &mut Pim, calendar: &str, e: &CalEvent) -> (usize, bool) {
    if let Some(i) = p.events.iter().position(|x| x.calendar == calendar && x.event == *e) {
        return (i, false);
    }
    p.events.push(StoredEvent { calendar: calendar.to_string(), event: e.clone(), ..Default::default() });
    (p.events.len().saturating_sub(1), true)
}

/// Put one changed occurrence of a series in the calendar, replacing an earlier copy of it (and
/// bringing it back if it had been taken out). True when the server has something to learn.
pub(crate) fn put_occurrence(p: &mut Pim, calendar: &str, e: CalEvent) -> bool {
    let at = e.recurrence_id;
    // Not a colleague's copy of the meeting (one they may only read): that one only goes. Where
    // two calendars have it, `calendar`'s is replaced.
    let theirs = p.theirs();
    let copies = p.events.iter().filter(|x| x.event.uid == e.uid && x.event.recurrence_id == at && !theirs.contains(&x.calendar));
    let old = copies.min_by_key(|x| x.calendar != calendar).cloned();
    p.events.retain(|x| !(x.event.uid == e.uid && x.event.recurrence_id == at));
    let calendar = old.as_ref().map_or_else(|| calendar.to_string(), |o| o.calendar.clone());
    // Brought back in the series beside it (found in GHSA-j6hp-9m89-5m2c's thirty-seventh
    // review: in the first there was, another calendar's), or the only one there is.
    let series = p.events.iter_mut().filter(|x| x.event.uid == e.uid && x.event.recurrence_id.is_none() && !theirs.contains(&x.calendar));
    if let Some(at) = at
        && let Some(m) = series.min_by_key(|x| x.calendar != calendar)
        && m.event.exdates.contains(&at)
    {
        m.event.exdates.retain(|x| *x != at);
        m.dirty |= m.calendar != LOCAL;
    }
    let remote = calendar != LOCAL;
    p.events.push(StoredEvent {
        href: old.as_ref().map(|o| o.href.clone()).unwrap_or_default(),
        etag: old.map(|o| o.etag).unwrap_or_default(),
        calendar,
        event: e,
        dirty: remote,
    });
    remote
}
