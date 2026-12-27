//! The fake's Microsoft To Do: what the service does with a task's days and its repeat, as found
//! on live accounts (two public projects' probe logs, issue #534), none of it in Graph's docs:
//!
//! - a due or start day keeps its date alone, midnight in the zone sent, given back in UTC;
//! - a start day sent alone is the due day too, and a due day cleared takes the start day and the
//!   repeat with it;
//! - a repeating task's day is its repeat's first (`range.startDate`), whatever due day is sent,
//!   and one repeat later when a daily one's zone isn't its due day's; with a start day, that one
//!   is the first, and the due day comes as long after it as it was;
//! - a due day sent to a repeating task moves it on, and makes a second one on the day sent.

use mailcraft_model::zone::Zone;

use super::calendars::merge;
use super::*;

const DAY: i64 = 86_400;

fn instant(v: &Value) -> Option<i64> {
    v.get("dateTime").and_then(Value::as_str).and_then(mailcraft_jmap::utc_date)
}

fn in_utc(at: i64) -> Value {
    json!({"dateTime": format!("{}.0000000", mailcraft_model::dates::utc_date_time(at)), "timeZone": "UTC"})
}

/// A day as it's kept: midnight of its date in the zone it was sent in.
fn kept(v: &Value) -> Value {
    let zone = v.get("timeZone").and_then(Value::as_str).and_then(Zone::named).unwrap_or(Zone::UTC);
    instant(v).map_or(Value::Null, |wall| in_utc(zone.to_utc(wall.div_euclid(DAY) * DAY)))
}

fn repeats(task: &Value) -> bool {
    task.get("recurrence").is_some_and(|r| !r.is_null())
}

fn every(task: &Value) -> i64 {
    let n = task["recurrence"]["pattern"]["interval"].as_i64().unwrap_or(1);
    if task["recurrence"]["pattern"]["type"] == "weekly" { 7 * n } else { n }
}

/// Whether a weekly or monthly pattern has a day.
fn on(pattern: &Value, day: i64) -> bool {
    const DAYS: [&str; 7] = ["thursday", "friday", "saturday", "sunday", "monday", "tuesday", "wednesday"];
    match pattern["type"].as_str() {
        Some("weekly") => {
            pattern["daysOfWeek"].as_array().is_some_and(|d| d.contains(&json!(DAYS[usize::try_from(day.div_euclid(DAY).rem_euclid(7)).unwrap()])))
        }
        // Its day, or the last of a month without it.
        Some("absoluteMonthly") => {
            let date = |day: i64| i64::from(mailcraft_model::dates::civil_from_days(day / DAY).2);
            pattern["dayOfMonth"].as_i64().is_some_and(|d| date(day) == d || (date(day) < d && date(day + DAY) == 1))
        }
        _ => true,
    }
}

/// A repeating task on its first day.
fn start_repeating(task: &mut Value) {
    let range = &task["recurrence"]["range"];
    let zone = range.get("recurrenceTimeZone").and_then(Value::as_str).and_then(Zone::named).unwrap_or(Zone::UTC);
    let Some(mut first) = range["startDate"].as_str().and_then(|d| mailcraft_jmap::utc_date(&format!("{d}T00:00:00Z"))) else { return };
    let (start, due) = (instant(&task["startDateTime"]), instant(&task["dueDateTime"]));
    let pattern = &task["recurrence"]["pattern"];
    if pattern["type"] != "daily" {
        // The first day the pattern has.
        first = (0..366).map(|n| first + n * DAY).find(|t| on(pattern, *t)).unwrap_or(first);
    } else if due.is_some_and(|d| zone.local(d).rem_euclid(DAY) != 0) {
        first += every(task) * DAY;
    }
    let apart = start.zip(due).map_or(0, |(s, d)| d - s);
    if start.is_some() {
        task["startDateTime"] = in_utc(zone.to_utc(first));
    }
    task["dueDateTime"] = in_utc(zone.to_utc(first) + apart);
    task["recurrence"]["range"]["startDate"] = json!(mailcraft_model::dates::day_string(first / DAY));
    task["recurrence"]["range"]["recurrenceTimeZone"] = json!("UTC");
}

/// Days as sent, made what's kept of them.
fn days_kept(sent: &mut Value) {
    for day in ["startDateTime", "dueDateTime"] {
        if sent.get(day).is_some_and(|v| !v.is_null()) {
            sent[day] = kept(&sent[day]);
        }
    }
    if sent.get("startDateTime").is_some_and(|v| !v.is_null()) && sent.get("dueDateTime").is_none_or(Value::is_null) {
        sent["dueDateTime"] = sent["startDateTime"].clone();
    }
}

/// A new task as it's kept.
pub(super) fn made(input: &Value) -> Value {
    let mut task = input.clone();
    days_kept(&mut task);
    if repeats(&task) {
        start_repeating(&mut task);
    }
    task
}

/// A task changed, and the second one a due day sent to a repeating one makes.
pub(super) fn changed(task: &mut Value, input: &Value) -> Option<Value> {
    let mut input = input.clone();
    let cleared = input.get("dueDateTime").is_some_and(Value::is_null) && input.get("startDateTime").is_none_or(Value::is_null);
    days_kept(&mut input);
    let stops = input.get("recurrence").is_some_and(Value::is_null);
    let moved = input.get("dueDateTime").filter(|v| !v.is_null()).cloned();
    let second = if repeats(task) && !stops { moved } else { None }.map(|due| {
        let mut second = task.clone();
        second["dueDateTime"] = due;
        let on = instant(&task["dueDateTime"]).unwrap_or(0) + every(task) * DAY;
        input["dueDateTime"] = in_utc(on);
        if let Some(sent) = input.as_object_mut() {
            sent.remove("recurrence");
        }
        second
    });
    merge(task, &input);
    if cleared {
        for gone in ["startDateTime", "dueDateTime", "recurrence"] {
            task[gone] = Value::Null;
        }
    } else if second.is_none() && input.get("recurrence").is_some() && repeats(task) {
        start_repeating(task);
    }
    second
}
