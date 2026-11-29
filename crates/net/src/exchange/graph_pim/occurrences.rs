//! A series' occurrences on Exchange Online, through Graph: one found among the series'
//! `instances` by when the series starts it, one taken out here deleted there as Outlook deletes
//! one, one changed here changed there (its instance), those the series has lost
//! (`cancelledOccurrences`: deleted, declined, or called off by the organizer) read as its
//! occurrences taken out, and those changed there (`exceptionOccurrences`) read as its changed
//! occurrences. Graph lists a series as its master alone, with no word of those; kept here alone,
//! one deleted here came back at the next sync, and Outlook on the web and phones still showed
//! it.

use mailcraft_model::dates::utc_stamp;

use super::*;

/// How far from an occurrence's start its instance is looked for: a day either way, for an
/// all-day occurrence kept as its local day.
const AROUND: i64 = 86_400;
/// How far an instance's start may be from the occurrence's and still be it, when Graph doesn't
/// say when the series started it (`originalStart`): a time zone's offset, less than a day, so a
/// daily series' next or last occurrence is never taken for it.
const ZONE: i64 = 14 * 3600;
/// Occurrences cancelled read of one series at most.
const MAX_CANCELLED: usize = 1000;

/// The instance of the series `series` (in `calendar`) that is its occurrence starting at `at`,
/// with its `fields` besides `id` and its starts; `None` when the series has none then (taken out
/// already, or never one).
pub(super) fn instance(c: &Client, calendar: &str, series: &str, at: i64, fields: &str) -> Result<Option<Value>> {
    let path = format!(
        "{}/events/{}/instances?startDateTime={}&endDateTime={}&$select=id,start,originalStart{fields}&$top=10",
        owner_path(calendar),
        seg(series),
        utc_stamp(at.saturating_sub(AROUND)),
        utc_stamp(at.saturating_add(AROUND))
    );
    let v = c.get(&path)?;
    let list = v.get("value").and_then(Value::as_array).cloned().unwrap_or_default();
    let list: Vec<Value> = list.into_iter().filter(|i| !s(i, "id").is_empty()).collect();
    // Started then by the series (one moved since too), else the one the series started nearest
    // then (an all-day one's start where it's held), or starting nearest then when Graph doesn't
    // say.
    let original = |i: &Value| i.get("originalStart").and_then(Value::as_str).and_then(mailcraft_jmap::utc_date);
    if let Some(i) = list.iter().find(|i| original(i) == Some(at)) {
        return Ok(Some(i.clone()));
    }
    Ok(list
        .into_iter()
        .filter_map(|i| Some((original(&i).or_else(|| when(i.get("start")))?.abs_diff(at), i)))
        .filter(|(off, _)| *off < ZONE.unsigned_abs())
        .min_by_key(|(off, _)| *off)
        .map(|(_, i)| i))
}

/// The occurrences taken out of the series `e` here (its `EXDATE`s, a deleted or declined one)
/// that Graph's copy `href` in `calendar` still has, deleted there as Outlook deletes one
/// occurrence: its instance. One the series has lost already, or that it doesn't have, has
/// nothing left to do.
pub(super) fn take_out(c: &Client, calendar: &str, href: &str, e: &CalEvent) -> Result<()> {
    if e.recurrence_id.is_some() || e.rrule.is_none() || e.exdates.is_empty() {
        return Ok(());
    }
    let master = c.get(&format!("{}/events/{}?$select=cancelledOccurrences,recurrence", owner_path(calendar), seg(href)))?;
    let theirs = cancelled(e, &master);
    for &at in e.exdates.iter().filter(|at| !theirs.contains(at)) {
        let Some(i) = instance(c, calendar, href, at, "")? else { continue };
        match c.send_raw("DELETE", &format!("{}/events/{}", owner_path(calendar), seg(&s(&i, "id"))), "application/json", Vec::new()) {
            Err(x) if !crate::ews::gone(&x) => return Err(x),
            _ => {}
        }
    }
    Ok(())
}

/// The occurrences each series of `events` has lost on the server, read into it as taken out,
/// and those changed there (moved, given a subject, guests or an answer of their own), read with
/// it as its changed occurrences: its master asked for them (Graph says them of no listing), a
/// few at a time. In the user's own calendars, their own answer (`me`, their addresses) is read
/// with each.
pub(super) fn read_series(c: &Client, events: &mut Vec<StoredEvent>, me: &[&str]) -> Result<()> {
    let series: Vec<usize> = (0..events.len())
        .filter(|&i| events.get(i).is_some_and(|e| e.event.rrule.is_some() && e.event.recurrence_id.is_none() && !e.href.is_empty()))
        .collect();
    // The changed occurrences come with the fields asked of their master.
    let asks: Vec<(&str, String, Option<Value>)> = series
        .iter()
        .filter_map(|&i| events.get(i))
        .map(|e| {
            let fields = format!("{EVENT_FIELDS},originalStart,occurrenceId,cancelledOccurrences,exceptionOccurrences");
            ("GET", format!("{}/events/{}?$select={fields}&$expand=exceptionOccurrences", owner_path(&e.calendar), seg(&e.href)), None)
        })
        .collect();
    if asks.is_empty() {
        return Ok(());
    }
    let answers = c.batch(&asks)?;
    let mut parts = Vec::new();
    for (&i, (status, body)) in series.iter().zip(answers) {
        // Gone since it was listed, or someone else's that may be listed but not asked for one
        // by one: nothing to read of it.
        if matches!(status, 403 | 404) {
            continue;
        }
        crate::graph::status_error_of(status, Some(&body))?;
        if let Some(e) = events.get_mut(i) {
            let mut out = cancelled(&e.event, &body);
            out.retain(|at| !e.event.exdates.contains(at));
            e.event.exdates.extend(out);
            let mine = mailcraft_model::pim::shared_calendar_owner(&e.calendar).is_none();
            parts.extend(changed(e, &body, if mine { me } else { &[] }));
        }
    }
    events.extend(parts);
    Ok(())
}

/// The occurrences of the series `e` that Graph's `master` says it has lost, by when `e` starts
/// them. Graph names each by its day (`OID.<id>.YYYY-MM-DD`), that day where the series is held
/// (its recurrence's start day is the day its first occurrence starts there): the occurrence
/// starting on that day, as far off UTC's as the series' first one is. One on no such day isn't
/// said.
pub(super) fn cancelled(e: &CalEvent, master: &Value) -> Vec<i64> {
    let days = Days::of(e, master);
    let mut out: Vec<i64> = Vec::new();
    for oid in master.get("cancelledOccurrences").and_then(Value::as_array).into_iter().flatten().take(MAX_CANCELLED) {
        if let Some(at) = oid.as_str().and_then(|o| days.occurrence(o)).filter(|at| !out.contains(at)) {
            out.push(at);
        }
    }
    out
}

/// The occurrences of a series by the days Graph names them by (`OID.<id>.YYYY-MM-DD`): that
/// day where the series is held (its recurrence's start day is the day its first occurrence
/// starts there).
struct Days {
    /// The series, none of its occurrences taken out.
    series: CalEvent,
    /// How many days UTC's day of an occurrence is past its day where the series is held.
    shift: i64,
}

impl Days {
    fn of(e: &CalEvent, master: &Value) -> Days {
        let held = master.get("recurrence").and_then(|r| r.get("range")).and_then(|r| r.get("startDate")).and_then(Value::as_str).and_then(day_of);
        let shift = held.map_or(0, |h| (e.start.div_euclid(86_400) - h).clamp(-1, 1));
        Days { series: CalEvent { exdates: Vec::new(), ..e.clone() }, shift }
    }

    /// The occurrence `oid` names: the one starting on its day, as far off UTC's as the series'
    /// first one is. `None`: none starts then, or it names no day.
    fn occurrence(&self, oid: &str) -> Option<i64> {
        let day = day_of(oid.rsplit('.').next()?)? + self.shift;
        let from = day.saturating_mul(86_400);
        mailcraft_model::ical::occurrences(std::slice::from_ref(&self.series), from, from.saturating_add(86_400))
            .into_iter()
            .map(|o| o.start)
            .find(|at| at.div_euclid(86_400) == day)
    }
}

/// A day (`YYYY-MM-DD`, what follows ignored) as days since 1970.
fn day_of(d: &str) -> Option<i64> {
    mailcraft_jmap::utc_date(&format!("{}T00:00:00Z", d.get(..10)?)).map(|t| t.div_euclid(86_400))
}

/// The changed occurrences (exceptions) Graph's `master` of the series `series` names
/// (`exceptionOccurrences`), each as that occurrence of it: by when the series started it
/// (`originalStart`, else the day it names it by), with the series' uid (Graph gives each
/// occurrence one of its own) and the user's own answer to it (`me`, their addresses).
fn changed(series: &StoredEvent, master: &Value, me: &[&str]) -> Vec<StoredEvent> {
    let days = Days::of(&series.event, master);
    let list = master.get("exceptionOccurrences").and_then(Value::as_array).into_iter().flatten().take(MAX_CANCELLED);
    list.filter_map(|x| {
        let at = x.get("originalStart").and_then(Value::as_str).and_then(mailcraft_jmap::utc_date);
        let at = at.or_else(|| x.get("occurrenceId").and_then(Value::as_str).and_then(|o| days.occurrence(o)))?;
        let href = s(x, "id");
        let mut event = event_of(x).filter(|_| !href.is_empty())?;
        answering::own_answer(&mut event, x, me);
        event.uid = series.event.uid.clone();
        event.recurrence_id = Some(at);
        event.rrule = None;
        Some(StoredEvent { calendar: series.calendar.clone(), href, etag: s(x, "changeKey"), event, dirty: false })
    })
    .collect()
}

/// What became of an occurrence changed here ([`push`]).
pub(super) enum Pushed {
    /// Changed there: as it's stored now, and what was done with the user's answer.
    Stored(Box<StoredEvent>, Answer),
    /// The series there has no such occurrence any more: its copy, read again, stands.
    Gone,
    /// Not yet: its series isn't stored there, or has a change of its own still to go.
    Waiting,
}

/// One occurrence of a series changed here (moved, given a subject or guests of its own), changed
/// there as Outlook changes one: its instance (the one read as it, else the series' instance
/// starting then), not a new event. Sent as a new event, it was one of its own beside the
/// series, there and here, and the occurrence stayed as it was. In the user's own calendar (`me`,
/// their addresses), their answer to that occurrence goes first, on its instance
/// ([`answering`]); declined, it's gone from the calendar there, and nothing more is sent.
pub(super) fn push(c: &Client, pim: &Pim, e: &StoredEvent, me: Option<&[&str]>) -> Result<Pushed> {
    let Some(at) = e.event.recurrence_id else { return Ok(Pushed::Waiting) };
    let series = pim.events.iter().find(|m| m.event.uid == e.event.uid && m.event.recurrence_id.is_none() && !m.href.is_empty());
    let Some(series) = series else { return Ok(Pushed::Waiting) };
    let gone = if series.dirty { Pushed::Waiting } else { Pushed::Gone };
    let calendar = &series.calendar;
    let id = if e.href.is_empty() || e.href == series.href {
        instance(c, calendar, &series.href, at, "")?.map(|i| s(&i, "id"))
    } else {
        Some(e.href.clone())
    };
    let Some(id) = id else { return Ok(gone) };
    let stored = |href: String, etag: String, answer| {
        Pushed::Stored(Box::new(StoredEvent { calendar: calendar.clone(), href, etag, event: e.event.clone(), dirty: false }), answer)
    };
    let answer = match me.map(|me| answering::answer(c, calendar, &id, &e.event, me)) {
        Some(Err(x)) if crate::ews::gone(&x) => return Ok(gone),
        Some(r) => r?,
        None => Answer::Nothing,
    };
    if answer == Answer::Declined {
        return Ok(stored(id, e.etag.clone(), answer));
    }
    // As the series' other fields: an occurrence has no rule of its own to say.
    let mut body = event_json(&e.event);
    if let Some(fields) = body.as_object_mut() {
        fields.remove("recurrence");
    }
    let b = serde_json::to_vec(&body).map_err(|x| NetError::Protocol(x.to_string()))?;
    let v = match c.send_raw("PATCH", &format!("{}/events/{}", owner_path(calendar), seg(&id)), "application/json", b) {
        Err(x) if crate::ews::gone(&x) => return Ok(gone),
        r => r?,
    };
    let href = Some(s(&v, "id")).filter(|h| !h.is_empty()).unwrap_or(id);
    Ok(stored(href, s(&v, "changeKey"), answer))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A series held ten hours east of UTC, at 09:00 there (23:00 UTC the day before): the day
    /// Graph names a lost occurrence by is its day there, the occurrence the one starting at 23:00
    /// UTC the day before. Names that aren't a day (junk, a letter outside ASCII where its digits
    /// are, a day that isn't one, past the series) are left out, never a panic.
    #[test]
    fn a_lost_occurrence_is_found_by_its_day_where_the_series_is_held() {
        let first = 1_793_660_400; // 2026-11-02 23:00 UTC: 2026-11-03 09:00 ten hours east
        let e = CalEvent { uid: "w".into(), start: first, end: first + 1800, rrule: Some("FREQ=WEEKLY;COUNT=4".into()), ..Default::default() };
        let master = json!({
            "recurrence": {"range": {"type": "numbered", "startDate": "2026-11-03", "numberOfOccurrences": 4}},
            "cancelledOccurrences": [
                "OID.AAMk=.2026-11-10", "OID.AAMk=.2026-11-10", "junk", "", "OID.x.2026-11-1\u{e9}", "OID.x.2026-13-40",
                "OID.x.2027-01-05", "OID.x.2026-11-11", 7
            ],
        });
        assert_eq!(cancelled(&e, &master), [first + 7 * 86_400]);
        // Held where UTC's day is the same: the day itself.
        let utc = json!({"recurrence": {"range": {"startDate": "2026-11-02"}}, "cancelledOccurrences": ["OID.x.2026-11-16"]});
        assert_eq!(cancelled(&e, &utc), [first + 14 * 86_400]);
        assert!(cancelled(&e, &json!({})).is_empty());
        assert!(cancelled(&e, &json!({"cancelledOccurrences": "OID.x.2026-11-16"})).is_empty());
    }
}
