//! What an AI agent's change to a note, task, contact or event replaces of what's in it
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-second review, an event's in the twenty-third:
//! cleared or replaced unasked, with nothing to undo it). Every field is compared, by walking
//! the item as it's kept (found in the twenty-sixth: a list of fields left out a series' repeat,
//! and a contact's picture, web pages and nickname), so one added to an item is compared too.

use std::collections::BTreeMap;

use mailcraft_model::dates;
use serde::Serialize;

use super::*;

/// A field of an item that had something in it, as it is and as it would be. `field` is its
/// name as the item is kept (`summary`, `rrule`), or, of what's kept as its file wrote it, the
/// property's (`NICKNAME`, `PHOTO`, `VALARM`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Replaced {
    pub field: String,
    pub was: String,
    pub now: String,
}

/// How a field's value is said, where its JSON wouldn't do: `None` to say that.
type Said<'a> = &'a dyn Fn(&str, &Value) -> Option<String>;

impl Session {
    /// What a `note.update`, `task.update`, `task.regroup`, `contact.update` or `event.update` with `params`
    /// replaces or clears. Empty: it only fills in what's empty, or changes nothing. An event is
    /// the copy in the account named, an occurrence of a series as that occurrence is, as the
    /// run finds them.
    pub fn text_replaced(&self, command: &str, params: &Value) -> Vec<Replaced> {
        let uid = params.get("uid").and_then(Value::as_str).unwrap_or_default();
        // Days are kept as midnight UTC; other times are moments.
        let day = |t: i64| dates::day_text(t.div_euclid(86_400), &self.clock);
        let time = |t: i64| dates::full_time(t, &self.clock);
        match command {
            "note.update" => {
                let Some(was) = self.notes("").into_iter().find(|n| n.note.uid == uid).map(|n| n.note.text.clone()) else { return Vec::new() };
                let Some(now) = params.get("text").and_then(Value::as_str) else { return Vec::new() };
                let differs = !was.trim().is_empty() && was.trim() != now.trim();
                differs.then(|| Replaced { field: "text".into(), was, now: now.to_string() }).into_iter().collect()
            }
            "task.update" => {
                let Some(before) = self.find_task(uid).map(|t| t.task) else { return Vec::new() };
                let Ok(after) = super::tasks::task_from(self, params, before.clone()) else { return Vec::new() };
                changed(&before, &after, &|field, v| match field {
                    "start" | "due" => v.as_i64().map(day),
                    "completed" | "reminder" => v.as_i64().map(time),
                    _ => None,
                })
            }
            // What the heading stands for, as the task's update it is.
            "task.regroup" => {
                let to = params.get("group").and_then(Value::as_str).unwrap_or_default();
                let Ok(Value::Object(mut change)) = self.task_regrouped(uid, params.get("from").and_then(Value::as_str), to) else {
                    return Vec::new();
                };
                change.insert("uid".into(), Value::from(uid));
                self.text_replaced("task.update", &Value::Object(change))
            }
            "event.update" => {
                let account = params.get("account").and_then(Value::as_str);
                let Some((owner, stored)) = self.find_event_in(account, uid) else { return Vec::new() };
                let master = stored.event.clone();
                let repeats = master.rrule.is_some() || !master.rdates.is_empty();
                let before = match params.get("occurrence").and_then(Value::as_i64).filter(|_| repeats) {
                    Some(at) => match self.occurrence_event_in(account, uid, at) {
                        Some(e) => e,
                        None => return Vec::new(),
                    },
                    None => master,
                };
                let Ok(after) = super::event_from(self, params, before.clone()) else { return Vec::new() };
                let days = before.all_day && after.all_day;
                let mut out = changed(&before, &after, &|field, v| match field {
                    "start" if days => v.as_i64().map(day),
                    // The last day it's on: an all-day event ends the day after.
                    "end" if days => v.as_i64().map(|t| day(t.saturating_sub(1))),
                    "start" | "end" => v.as_i64().map(time),
                    "exdates" | "rdates" => v.as_array().map(|l| l.iter().filter_map(Value::as_i64).map(time).collect::<Vec<_>>().join(", ")),
                    _ => None,
                });
                // Its reminders, as minutes before it starts rather than its alarms' lines.
                let minutes = |e| mailcraft_model::ical::reminders_minutes(e).iter().map(i64::to_string).collect::<Vec<_>>().join(", ");
                if let Some(r) = out.iter_mut().find(|r| r.field == "VALARM").filter(|_| !minutes(&before).is_empty()) {
                    (r.was, r.now) = (minutes(&before), minutes(&after));
                }
                // The calendar it's in, kept beside it.
                let calendars = self.pim.get(owner);
                let to = params.get("calendar").and_then(Value::as_str).map(str::trim).filter(|c| !c.is_empty());
                let to = to.and_then(|c| crate::session::pim::calendar_named(calendars?, c).ok().flatten());
                if let Some(to) = to.filter(|c| c.id != stored.calendar) {
                    let was = calendars.and_then(|p| p.calendars.iter().find(|c| c.id == stored.calendar));
                    let was = was.map_or_else(|| stored.calendar.clone(), |c| c.name.clone());
                    out.push(Replaced { field: "calendar".into(), was, now: to.name.clone() });
                }
                out
            }
            "contact.update" => {
                let Some(mut before) = self.find_person(uid).map(|p| p.card.clone()) else { return Vec::new() };
                let Ok(mut after) = card_from(params, before.clone()) else { return Vec::new() };
                // An address in other capitals is the same address.
                for c in [&mut before, &mut after] {
                    c.emails.iter_mut().for_each(|e| e.value = e.value.trim().to_lowercase());
                }
                changed(&before, &after, &|field, v| match field {
                    "addresses" => {
                        let places: Vec<mailcraft_model::vcard::PostalAddress> = serde_json::from_value(v.clone()).ok()?;
                        Some(places.iter().map(|a| a.one_line()).collect::<Vec<_>>().join("; "))
                    }
                    _ => None,
                })
            }
            _ => Vec::new(),
        }
    }
}

/// Each field of `before` that has something in it and is otherwise in `after`. What a new item
/// has there already (`0`, not started, not all day) is nothing: filling it in isn't replacing.
pub(crate) fn changed<T: Serialize + Default>(before: &T, after: &T, said: Said) -> Vec<Replaced> {
    let (was, now, new) = (fields(before), fields(after), fields(&T::default()));
    let text = |field: &str, v: &Value| said(field, v).unwrap_or_else(|| plain(v));
    was.iter()
        .filter(|(field, v)| !plain(v).trim().is_empty() && new.get(*field) != Some(*v))
        .filter_map(|(field, v)| {
            let after = now.get(field).unwrap_or(&Value::Null);
            let same = match (v, after) {
                (Value::String(a), Value::String(b)) => a.trim() == b.trim(),
                (a, b) => a == b,
            };
            (!same).then(|| Replaced { field: field.clone(), was: text(field, v), now: text(field, after) })
        })
        .collect()
}

/// An item's fields as it's kept, by name; those of its `extra` lines (what its file said that
/// has no field of its own) by their property.
fn fields(item: &impl Serialize) -> BTreeMap<String, Value> {
    let Ok(Value::Object(all)) = serde_json::to_value(item) else { return BTreeMap::new() };
    let mut out = BTreeMap::new();
    for (name, v) in all {
        match v {
            Value::Array(lines) if name == "extra" => {
                for (property, line) in properties(lines.iter().filter_map(Value::as_str)) {
                    let slot = out.entry(property).or_insert_with(|| Value::Array(Vec::new()));
                    if let Value::Array(list) = slot {
                        list.push(Value::String(line));
                    }
                }
            }
            v => {
                out.insert(name, v);
            }
        }
    }
    out
}

/// Content lines as (property, value): its group (`item1.`) left off, a part between `BEGIN:X`
/// and `END:X` one property `X`, its lines one after another.
fn properties<'a>(lines: impl Iterator<Item = &'a str>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut part: Option<(String, Vec<&str>)> = None;
    for line in lines {
        let (head, value) = split(line);
        let name = head.split(';').next().unwrap_or_default().rsplit('.').next().unwrap_or_default().trim().to_ascii_uppercase();
        match part.as_mut() {
            Some((of, inside)) => {
                if name == "END" && value.trim().eq_ignore_ascii_case(of) {
                    out.push((of.clone(), inside.join("; ")));
                    part = None;
                } else {
                    inside.push(line);
                }
            }
            None if name == "BEGIN" => part = Some((value.trim().to_ascii_uppercase(), Vec::new())),
            None => out.push((name, unescaped(value))),
        }
    }
    // One never ended: what there is of it.
    out.extend(part.map(|(of, inside)| (of, inside.join("; "))));
    out
}

/// A content line's head and value: at its first `:` outside quotes.
fn split(line: &str) -> (&str, &str) {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            ':' if !quoted => return (line.get(..i).unwrap_or_default(), line.get(i + 1..).unwrap_or_default()),
            _ => {}
        }
    }
    (line, "")
}

/// A value without its escapes (`\,` `\;` `\\` `\n`).
fn unescaped(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n' | 'N') => out.push('\n'),
                Some(c) => out.push(c),
                None => out.push('\\'),
            },
            c => out.push(c),
        }
    }
    out
}

/// A field's value in plain text: a list's one after another, what's in each of them too.
fn plain(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(list) => list.iter().map(plain).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", "),
        Value::Object(of) => {
            // Its value first (an address, then what kind it is).
            let first = of.get("value").or_else(|| of.get("email"));
            let others = of.iter().filter(|(k, v)| first.is_none_or(|_| !matches!(k.as_str(), "value" | "email")) && !matches!(v, Value::Bool(_)));
            first.into_iter().chain(others.map(|(_, v)| v)).map(plain).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
        }
        v => v.to_string(),
    }
}

#[cfg(test)]
mod tests;
