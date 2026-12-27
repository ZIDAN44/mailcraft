//! A task's start and due days, and its repeat, as Microsoft To Do keeps them (issue #534).
//!
//! Graph's docs don't say what To Do does with them; this is what it was found to do on live
//! accounts:
//!
//! - A day keeps its date alone, as midnight in the zone it was sent in, and is given back in UTC.
//!   To Do's own repeating tasks have theirs at midnight UTC, whatever the user's zone.
//! - A start day sent alone is the due day too. A due day cleared takes the start day and the
//!   repeat with it.
//! - A repeating task is due when its repeat starts (`range.startDate`), whatever due day is
//!   sent. When the repeat's zone isn't its due day's, a daily one moves on a day; when it has a
//!   start day, the repeat starts there and the due day moves on by the days between.
//! - A due day sent to a task that repeats there already moves it to its next time, and makes a
//!   second open task on the day sent, even with the repeat beside it. With the repeat taken
//!   off, and put back by a request of its own, it stays one task.

use mailcraft_model::pim::{Task, task_day};

use super::*;

const DAY: i64 = 86_400;

/// The zone a `dateTimeTimeZone` names; `None` for one not known.
pub(super) fn zone_named(v: &Value) -> Option<Zone> {
    let name = v.get("timeZone").and_then(Value::as_str).unwrap_or("UTC");
    Zone::named(name.strip_prefix("tzone://Microsoft/").unwrap_or(name))
}

/// The day To Do gives, on a computer in `zone`: its date when it's at midnight, in UTC (To Do's
/// own) or in `zone` (set here, or in To Do by its user), else the nearest midnight in UTC (set
/// in another zone). The nearest alone was the day before in zones more than 12 hours ahead.
pub(super) fn day(v: Option<&Value>, zone: Zone) -> Option<i64> {
    let at = when(v)?;
    let here = zone.local(at);
    let in_utc = v.and_then(zone_named).is_none_or(|z| z == Zone::UTC);
    Some(if in_utc && at.rem_euclid(DAY) != 0 && here.rem_euclid(DAY) == 0 { here } else { task_day(at) })
}

/// A day as To Do takes it: midnight in `zone`, by its Windows name; in UTC when no such name
/// keeps the zone's time, or the day has no midnight there (the clocks go forward at it).
fn midnight(day: i64, zone: Zone) -> Value {
    let name = if zone.local(zone.to_utc(day)) == day { zone.windows_like(day) } else { None };
    json!({"dateTime": mailcraft_model::dates::utc_date_time(day), "timeZone": name.unwrap_or("UTC")})
}

/// A rule without its days: "every month" for "every month on the 21st".
fn plain(rule: &str) -> String {
    rule.split(';').filter(|part| !part.starts_with("BY")).collect::<Vec<_>>().join(";")
}

/// The first day a rule has from `from` on, where To Do puts a task given that day.
fn lands(rule: &str, from: i64) -> Option<i64> {
    let repeat = CalEvent {
        uid: "task".into(),
        start: from,
        end: from.saturating_add(DAY),
        all_day: true,
        rrule: Some(rule.to_string()),
        ..Default::default()
    };
    // Far enough for 29 February.
    mailcraft_model::ical::occurrences(&[repeat], from, from.saturating_add(3_000 * DAY)).first().map(|o| o.start)
}

/// The repeat of a task To Do has, due on `due`. Graph has no "every week": it's "every week on
/// Wednesday" there, which stayed on Wednesdays when the task was moved to a Friday. A rule for
/// the due day alone comes without its day, so that it goes where the task does.
pub(super) fn rule(there: &Value, due: Option<i64>) -> Option<String> {
    let rule = rrule_of(there.get("recurrence").filter(|r| !r.is_null())?)?;
    // The 29th to 31st say more than their day: the last one, in a month without it.
    let Some(due) = due.filter(|_| !rule.contains("BYSETPOS")) else { return Some(rule) };
    let plain = plain(&rule);
    Some(if recurrence_of(&plain, due) == recurrence_of(&rule, due) { plain } else { rule })
}

/// A rule from `first` as To Do can keep it; a refusal for one it can't, or that ends before the
/// task's day.
fn repeat_from(rule: &str, first: i64) -> Result<Value> {
    let ends = |r: &Value| r["range"]["endDate"].as_str().map(|end| mailcraft_jmap::utc_date(&format!("{end}T00:00:00Z")));
    recurrence_of_task(rule, first)
        .filter(|r| ends(r).is_none_or(|end| end.is_some() && lands(rule, first).is_some()))
        .ok_or_else(|| NetError::No(format!("Microsoft To Do can't keep this task's repeat rule: {rule}")))
}

/// Put a task's days and repeat into `sent`, its other fields for To Do: a new task, or one To Do
/// has as `there`, whose days and repeat are left out when they're the same. What's returned is
/// the repeat, to be sent after it by a request of its own. `changed`: the task there isn't the
/// version last read here, as when its repeat, sent last, failed.
pub(super) fn put_days(sent: &mut Value, task: &Task, there: Option<&Value>, changed: bool, zone: Zone) -> Result<Option<Value>> {
    let (start, due) = (task.start.map(task_day), task.due.map(task_day));
    let mut repeat = task.rrule.clone();
    let day_there = there.and_then(|t| day(t.get("dueDateTime"), zone));
    // With no day, a repeat stays on the day it has there, or is from the day the task was last
    // changed: To Do has none without.
    let first = due.or(start).or(day_there.filter(|_| repeat.is_some()));
    let first = first.unwrap_or_else(|| zone.local(task.modified).div_euclid(DAY).saturating_mul(DAY));
    if let Some(t) = there {
        let (theirs, ours) = (rule(t, day_there), task.rrule.as_deref());
        // The same rule, however it's written; one To Do can't keep isn't the same as what it kept.
        let same = theirs.as_deref() == ours
            || theirs.as_deref().zip(ours).is_some_and(|(t, o)| recurrence_of_task(o, first).is_some_and(|o| recurrence_of(t, first) == Some(o)));
        // A start day alone is the due day there too.
        if (day(t.get("startDateTime"), zone), day_there) == (start, due.or(start)) && same {
            return Ok(None);
        }
        // Every month on the 29th to 31st goes with the task to its new day too; so it does when
        // the day went there and its repeat, sent after it, failed: there's none there then. Not a
        // repeat just given to the task, nor one To Do can't keep, which is refused as it is.
        let follows = |r: &str| same || (changed && theirs.is_none() && recurrence_of_task(r, first).is_some());
        repeat = repeat.map(|r| if follows(&r) && r.contains("BYMONTHDAY") && lands(&r, first) != Some(first) { plain(&r) } else { r });
    }
    // No day is said of a task To Do has, to take off the one there.
    let mut put = |name: &str, day: Option<i64>, zone: Zone| {
        if day.is_some() || there.is_some() {
            sent[name] = day.map_or(Value::Null, |d| midnight(d, zone));
        }
    };
    let Some(rule) = repeat.as_deref() else {
        put("startDateTime", start, zone);
        put("dueDateTime", due.or(start), zone);
        if there.and_then(|t| t.get("recurrence")).is_some_and(|r| !r.is_null()) {
            sent["recurrence"] = Value::Null;
        }
        return Ok(None);
    };
    let mut repeat = repeat_from(rule, first)?;
    repeat["range"]["recurrenceTimeZone"] = json!("UTC");
    // All in UTC, as To Do writes its own: a rule and a day in two zones move the day.
    put("startDateTime", start.map(|_| first), Zone::UTC);
    put("dueDateTime", Some(first), Zone::UTC);
    if there.is_none() {
        sent["recurrence"] = repeat;
        return Ok(None);
    }
    sent["recurrence"] = Value::Null;
    Ok(Some(repeat))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sent(task: &Task, there: Option<&Value>, zone: &str) -> (Value, Option<Value>) {
        let mut sent = json!({});
        let repeat = put_days(&mut sent, task, there, false, Zone::named(zone).unwrap()).unwrap();
        (sent, repeat)
    }

    /// 21 October 2026, a Wednesday.
    const WEDNESDAY: i64 = 20_747 * DAY;

    #[test]
    fn a_day_is_midnight_in_a_zone_graph_knows() {
        let due = Task { due: Some(WEDNESDAY), ..Default::default() };
        // Amsterdam has no Windows name of its own: one that keeps its time.
        for (zone, name) in
            [("Europe/Amsterdam", "Central Europe Standard Time"), ("America/New_York", "Eastern Standard Time"), ("UTC", "UTC"), ("+0123", "UTC")]
        {
            assert_eq!(sent(&due, None, zone).0, json!({"dueDateTime": {"dateTime": "2026-10-21T00:00:00", "timeZone": name}}), "{zone}");
        }
        // Chile's clocks go forward at midnight: 6 September 2026 starts at one o'clock.
        let no_midnight = Task { due: Some(20_702 * DAY), ..Default::default() };
        assert_eq!(sent(&no_midnight, None, "America/Santiago").0["dueDateTime"], json!({"dateTime": "2026-09-06T00:00:00", "timeZone": "UTC"}));
        assert_eq!(sent(&Task::default(), None, "UTC").0, json!({}), "no days, none said");
    }

    #[test]
    fn a_start_day_alone_goes_with_a_due_day() {
        let (body, _) = sent(&Task { start: Some(WEDNESDAY), ..Default::default() }, None, "Europe/Berlin");
        assert_eq!(body["dueDateTime"], json!({"dateTime": "2026-10-21T00:00:00", "timeZone": "W. Europe Standard Time"}));
        assert_eq!(body["dueDateTime"], body["startDateTime"]);
    }

    /// A repeat goes with its zone, its day in the same one; to a task To Do has, after the
    /// request that takes the one there off. Sent again after that request alone went through
    /// (the task there no longer repeats), it's sent whole.
    #[test]
    fn a_repeat_and_its_day_are_in_one_zone() {
        let at = json!({"dateTime": "2026-10-21T00:00:00", "timeZone": "UTC"});
        let task = Task { due: Some(WEDNESDAY), rrule: Some("FREQ=DAILY".into()), ..Default::default() };
        let (body, after) = sent(&task, None, "Europe/Berlin");
        assert_eq!((&body["dueDateTime"], after), (&at, None));
        let repeat = body["recurrence"].clone();
        assert_eq!(repeat["range"], json!({"type": "noEnd", "startDate": "2026-10-21", "recurrenceTimeZone": "UTC"}));
        let mut there = json!({"dueDateTime": {"dateTime": "2026-10-19T22:00:00.0000000", "timeZone": "UTC"}, "recurrence": repeat});
        for _ in 0..2 {
            let (body, after) = sent(&task, Some(&there), "Europe/Berlin");
            assert_eq!(body, json!({"startDateTime": null, "dueDateTime": at, "recurrence": null}));
            assert_eq!(after.as_ref(), Some(&repeat));
            there = json!({"dueDateTime": at, "recurrence": null});
        }
        there["recurrence"] = repeat;
        assert_eq!(sent(&task, Some(&there), "Europe/Berlin"), (json!({}), None), "the same there");
    }

    /// To Do gives a task with a start day alone the same due day: unchanged, neither is sent.
    #[test]
    fn a_start_day_alone_isnt_sent_unchanged() {
        let the_day = json!({"dateTime": "2026-10-21T00:00:00", "timeZone": "UTC"});
        let there = json!({"startDateTime": the_day, "dueDateTime": the_day});
        let task = Task { start: Some(WEDNESDAY), ..Default::default() };
        assert_eq!(sent(&task, Some(&there), "UTC"), (json!({}), None));
    }

    /// A repeat To Do can't keep, or that ends before the task's new day, is refused before
    /// anything is sent; it isn't taken for the rule To Do kept of it.
    #[test]
    fn a_repeat_to_do_cant_keep_is_refused() {
        let there = |pattern: Value| {
            let range = json!({"type": "noEnd", "startDate": "2026-10-21"});
            json!({"dueDateTime": {"dateTime": "2026-10-21T00:00:00", "timeZone": "UTC"}, "recurrence": {"pattern": pattern, "range": range}})
        };
        let daily = there(json!({"type": "daily", "interval": 1}));
        let monthly = there(json!({"type": "absoluteMonthly", "interval": 1, "dayOfMonth": 15}));
        for (rule, there) in [
            ("FREQ=DAILY;BYDAY=MO", &daily),
            ("FREQ=MONTHLY;BYMONTHDAY=1,15", &monthly),
            ("FREQ=DAILY;UNTIL=20261020", &daily),
            ("FREQ=DAILY;UNTIL=20261399", &daily),
            ("FREQ=WEEKLY;BYDAY=MO,FR;UNTIL=20261022", &daily),
        ] {
            let task = Task { due: Some(WEDNESDAY), rrule: Some(rule.into()), ..Default::default() };
            assert!(put_days(&mut json!({}), &task, Some(there), false, Zone::UTC).is_err(), "{rule}");
        }
        let last = Task { due: Some(WEDNESDAY), rrule: Some("FREQ=DAILY;UNTIL=20261021".into()), ..Default::default() };
        assert!(put_days(&mut json!({}), &last, Some(&daily), false, Zone::UTC).unwrap().is_some(), "it ends on its day");
    }

    /// A rule To Do has and MailCraft can't write is left as it is while it isn't changed.
    #[test]
    fn a_rule_that_cant_be_written_is_left_alone() {
        let there = json!({"dueDateTime": {"dateTime": "2026-10-21T00:00:00", "timeZone": "UTC"}, "recurrence": {"pattern": {"type": "someday"}}});
        assert_eq!(sent(&Task { due: Some(WEDNESDAY), ..Default::default() }, Some(&there), "Europe/Berlin"), (json!({}), None));
    }
}
