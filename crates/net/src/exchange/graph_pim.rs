//! Exchange Online calendars, contacts, tasks and notes through Microsoft Graph, synced into the same
//! calendars, address books and task lists as CalDAV and CardDAV ([`DavSync`], which the engine
//! merges).
//!
//! Events and contacts are Graph's JSON resources mapped to and from MailCraft's model: times in
//! UTC (`Prefer: outlook.timezone="UTC"`), recurrence patterns as RRULEs (RFC 5545), attendees
//! with their responses. Changes made here go first (new, changed, deleted), then every calendar,
//! the contacts and each task list are read again. A series' occurrences taken out or changed go
//! both ways ([`occurrences`]).

use mailcraft_model::ical::{Attendee, CalEvent, Privacy, ShowAs, personal, privacy, set_personal, set_privacy, set_show_as, show_as};
use mailcraft_model::pim::{BookInfo, CalendarInfo, DavSync, LOCAL, Pim, StoredCard, StoredEvent};
use mailcraft_model::vcard::{Card, PostalAddress, Typed};
use mailcraft_model::zone::Zone;
use serde_json::{Value, json};

use self::answering::Answer;
use crate::graph::{Client, seg};
use crate::{NetError, Result};

/// Most events read from one calendar, and contacts in all.
const MAX_ITEMS: usize = 5000;
/// The address book Graph's contacts go into.
pub const CONTACTS: &str = "graph:contacts";
const EVENT_FIELDS: &str = "id,iCalUId,subject,body,start,end,isAllDay,location,attendees,organizer,recurrence,changeKey,isCancelled,type,categories,onlineMeeting,isReminderOn,reminderMinutesBeforeStart,sensitivity,showAs,responseStatus,originalStartTimeZone";
const CONTACT_FIELDS: &str = "id,changeKey,displayName,givenName,surname,emailAddresses,businessPhones,homePhones,mobilePhone,companyName,jobTitle,personalNotes,businessAddress,homeAddress,otherAddress,birthday";

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_string()
}

/// `{"dateTime": "2026-10-15T09:00:00.0000000", "timeZone": "UTC"}` in Unix seconds.
fn when(v: Option<&Value>) -> Option<i64> {
    mailcraft_jmap::utc_date(v?.get("dateTime")?.as_str()?)
}

fn date_time(t: i64) -> Value {
    json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"})
}

/// An event's start or end, `t`: in its zone, by the Windows name Exchange knows it by (issue
/// #365), so that a series keeps its time of day there when summer time starts or ends; else
/// in UTC.
fn event_time(e: &CalEvent, t: i64) -> Value {
    match windows_zone(e) {
        Some((zone, name)) => json!({"dateTime": mailcraft_model::dates::utc_date_time(zone.local(t)), "timeZone": name}),
        None => date_time(t),
    }
}

/// The zone Exchange names (a Windows name, an IANA one, or Graph's `tzone://Microsoft/Utc`) as
/// an event keeps it: its IANA name, or `UTC`. Empty when it isn't a zone (Graph's
/// `tzone://Microsoft/Custom`): the engine takes the computer's.
pub fn zone_of_name(name: &str) -> String {
    let name = name.trim();
    match Zone::named(name.strip_prefix("tzone://Microsoft/").unwrap_or(name)) {
        Some(Zone::UTC) => "UTC".into(),
        Some(z) => z.name().map_or_else(|| z.id(), str::to_string),
        None => String::new(),
    }
}

/// The zone an event's times are in and the Windows name Exchange knows it by: none for an
/// all-day event, or one in no zone (its times are UTC).
pub fn windows_zone(e: &CalEvent) -> Option<(Zone, &'static str)> {
    if e.all_day || e.tzid.is_empty() {
        return None;
    }
    let zone = Zone::named(&e.tzid)?;
    Some((zone, zone.windows_like(e.start)?))
}

/// Where an event's rule is counted from: its start as the clock shows it in its zone (its day
/// there, not UTC's).
pub fn rule_start(e: &CalEvent) -> i64 {
    windows_zone(e).map_or(e.start, |(zone, _)| zone.local(e.start))
}

fn ymd(t: i64) -> String {
    mailcraft_model::dates::day_string(t.div_euclid(86_400))
}

const DAYS: [(&str, &str); 7] =
    [("sunday", "SU"), ("monday", "MO"), ("tuesday", "TU"), ("wednesday", "WE"), ("thursday", "TH"), ("friday", "FR"), ("saturday", "SA")];
const INDEX: [(&str, i32); 5] = [("first", 1), ("second", 2), ("third", 3), ("fourth", 4), ("last", -1)];

fn day_code(name: &str) -> Option<&'static str> {
    DAYS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, c)| *c)
}

fn day_name(code: &str) -> Option<&'static str> {
    DAYS.iter().find(|(_, c)| c.eq_ignore_ascii_case(code)).map(|(n, _)| *n)
}

/// A Graph recurrence (pattern and range) as an RRULE.
pub fn rrule_of(r: &Value) -> Option<String> {
    let p = r.get("pattern")?;
    let interval = p.get("interval").and_then(Value::as_u64).unwrap_or(1).max(1);
    let days: Vec<&str> =
        p.get("daysOfWeek").and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).filter_map(day_code).collect()).unwrap_or_default();
    let index = INDEX.iter().find(|(n, _)| *n == s(p, "index")).map_or(1, |(_, i)| *i);
    let month = p.get("month").and_then(Value::as_u64).unwrap_or(0);
    let mday = p.get("dayOfMonth").and_then(Value::as_u64).unwrap_or(0);
    // The nth of one weekday is that weekday's nth; of several ("weekday", "weekend day",
    // "day"), the nth day that is one of them, not the nth of each (five days a month).
    let by_index = match days.as_slice() {
        [_] => format!("{index}{}", days.join(",")),
        _ => format!("{};BYSETPOS={index}", days.join(",")),
    };
    // A day past the 28th is the month's last where it has no such day, as Exchange has it.
    let by_mday = if (29..=31).contains(&mday) {
        format!("{};BYSETPOS=-1", (28..=mday).map(|d| d.to_string()).collect::<Vec<_>>().join(","))
    } else {
        mday.to_string()
    };
    // The day weeks start on, for a rule every so many weeks (Monday needn't be said).
    let week_start = day_code(&s(p, "firstDayOfWeek")).filter(|d| *d != "MO" && interval > 1).map(|d| format!(";WKST={d}")).unwrap_or_default();
    let mut rule = match s(p, "type").as_str() {
        "daily" => "FREQ=DAILY".to_string(),
        "weekly" if !days.is_empty() => format!("FREQ=WEEKLY;BYDAY={}{week_start}", days.join(",")),
        "weekly" => "FREQ=WEEKLY".to_string(),
        "absoluteMonthly" => format!("FREQ=MONTHLY;BYMONTHDAY={by_mday}"),
        "relativeMonthly" => format!("FREQ=MONTHLY;BYDAY={by_index}"),
        "absoluteYearly" => format!("FREQ=YEARLY;BYMONTH={month};BYMONTHDAY={mday}"),
        "relativeYearly" => format!("FREQ=YEARLY;BYMONTH={month};BYDAY={by_index}"),
        _ => return None,
    };
    if interval > 1 {
        rule.push_str(&format!(";INTERVAL={interval}"));
    }
    let range = r.get("range").cloned().unwrap_or(Value::Null);
    match s(&range, "type").as_str() {
        "endDate" => {
            let end = s(&range, "endDate").replace('-', "");
            if end.len() == 8 && end.chars().all(|c| c.is_ascii_digit()) {
                rule.push_str(&format!(";UNTIL={end}T235959Z"));
            }
        }
        "numbered" => {
            if let Some(n) = range.get("numberOfOccurrences").and_then(Value::as_u64).filter(|n| *n > 0) {
                rule.push_str(&format!(";COUNT={n}"));
            }
        }
        _ => {}
    }
    Some(rule)
}

/// An RRULE as a Graph recurrence, starting on `start`'s day; `None` for what Graph can't say.
pub fn recurrence_of(rule: &str, start: i64) -> Option<Value> {
    let parts: Vec<(String, String)> =
        rule.split(';').filter_map(|p| p.split_once('=')).map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim().to_ascii_uppercase())).collect();
    let get = |k: &str| parts.iter().find(|(x, _)| x == k).map(|(_, v)| v.as_str());
    let interval: u64 = get("INTERVAL").and_then(|v| v.parse().ok()).unwrap_or(1);
    let byday: Vec<(i32, &str)> = get("BYDAY")
        .map(|v| {
            v.split(',')
                .filter_map(|d| {
                    let code = d.get(d.len().saturating_sub(2)..)?;
                    let n = d.get(..d.len().saturating_sub(2)).and_then(|n| if n.is_empty() { Some(0) } else { n.parse().ok() })?;
                    Some((n, day_name(code)?))
                })
                .collect()
        })
        .unwrap_or_default();
    let (y, m, d) = mailcraft_model::dates::civil_from_days(start.div_euclid(86_400));
    // The nth of several weekdays is said with `BYSETPOS` (its days without a number); the
    // 29th to 31st, or the month's last, as those days and `BYSETPOS=-1`: its largest.
    let set_pos = get("BYSETPOS").and_then(|v| v.parse::<i32>().ok());
    let byday: Vec<(i32, &str)> = match set_pos {
        Some(nth) if byday.iter().all(|(n, _)| *n == 0) => byday.into_iter().map(|(_, d)| (nth, d)).collect(),
        _ => byday,
    };
    let month_day = get("BYMONTHDAY").and_then(|v| v.split(',').filter_map(|d| d.trim().parse::<u32>().ok()).max());
    let index = |n: i32| INDEX.iter().find(|(_, i)| *i == n).map_or("first", |(name, _)| *name);
    let days: Vec<&str> = byday.iter().map(|(_, d)| *d).collect();
    let pattern = match get("FREQ")? {
        "DAILY" => json!({"type": "daily", "interval": interval}),
        "WEEKLY" => {
            let start_day = DAYS.get(usize::try_from((start.div_euclid(86_400) + 4).rem_euclid(7)).unwrap_or(0)).map_or("monday", |(n, _)| *n);
            // Weeks start on the rule's day (Monday when it doesn't say: RFC 5545's).
            let first = get("WKST").and_then(day_name).unwrap_or("monday");
            json!({"type": "weekly", "interval": interval, "daysOfWeek": if days.is_empty() { vec![start_day] } else { days }, "firstDayOfWeek": first})
        }
        "MONTHLY" => match byday.first() {
            Some((n, _)) => json!({"type": "relativeMonthly", "interval": interval, "daysOfWeek": days, "index": index(*n)}),
            None => {
                json!({"type": "absoluteMonthly", "interval": interval, "dayOfMonth": month_day.unwrap_or(d)})
            }
        },
        "YEARLY" => {
            let month = get("BYMONTH").and_then(|v| v.parse::<u32>().ok()).unwrap_or(m);
            match byday.first() {
                Some((n, _)) => json!({"type": "relativeYearly", "interval": interval, "month": month, "daysOfWeek": days, "index": index(*n)}),
                None => {
                    json!({"type": "absoluteYearly", "interval": interval, "month": month, "dayOfMonth": month_day.unwrap_or(d)})
                }
            }
        }
        _ => return None,
    };
    let start_date = format!("{y:04}-{m:02}-{d:02}");
    // Its eight digits (`YYYYMMDD`), read without slicing: the rule is what an invitation or a
    // calendar file said, and one with a letter outside ASCII there (`UNTIL=202é1231`) ended
    // the account's connection at every sync.
    let until = get("UNTIL").and_then(|u| u.get(..8)).filter(|u| u.bytes().all(|b| b.is_ascii_digit()));
    let range = if let Some((y, m, d)) = until.and_then(|u| Some((u.get(..4)?, u.get(4..6)?, u.get(6..8)?))) {
        json!({"type": "endDate", "startDate": start_date, "endDate": format!("{y}-{m}-{d}")})
    } else if let Some(n) = get("COUNT").and_then(|v| v.parse::<u64>().ok()) {
        json!({"type": "numbered", "startDate": start_date, "numberOfOccurrences": n})
    } else {
        json!({"type": "noEnd", "startDate": start_date})
    };
    Some(json!({"pattern": pattern, "range": range}))
}

fn partstat(response: &str) -> &'static str {
    match response {
        "accepted" | "organizer" => "ACCEPTED",
        "declined" => "DECLINED",
        "tentativelyAccepted" => "TENTATIVE",
        _ => "NEEDS-ACTION",
    }
}

fn person(v: &Value) -> Option<Attendee> {
    let e = v.get("emailAddress")?;
    let email = s(e, "address");
    (!email.is_empty()).then(|| Attendee { email, name: s(e, "name"), partstat: String::new(), rsvp: false, ..Default::default() })
}

/// A Graph event as an event.
pub fn event_of(v: &Value) -> Option<CalEvent> {
    let all_day = v.get("isAllDay").and_then(Value::as_bool).unwrap_or(false);
    let start = when(v.get("start"))?;
    let end = when(v.get("end")).unwrap_or(start + 3600).max(start);
    let body = v.get("body").cloned().unwrap_or(Value::Null);
    let content = s(&body, "content");
    let html_body = s(&body, "contentType").eq_ignore_ascii_case("html").then(|| content.clone());
    let description = if html_body.is_some() { mailcraft_mime::html_to_text(&content) } else { content };
    let attendees = v
        .get("attendees")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .take(500)
                .filter_map(|x| {
                    let mut p = person(x)?;
                    p.partstat = partstat(&x.get("status").map(|st| s(st, "response")).unwrap_or_default()).to_string();
                    p.rsvp = true;
                    // A room or equipment (issue #293): Graph names it a resource, room or not.
                    if s(x, "type").eq_ignore_ascii_case("resource") {
                        p.cutype = "RESOURCE".into();
                    }
                    p.optional = s(x, "type").eq_ignore_ascii_case("optional");
                    Some(p)
                })
                .collect()
        })
        .unwrap_or_default();
    let uid = [s(v, "iCalUId"), s(v, "id")].into_iter().find(|u| !u.is_empty())?;
    let mut event = CalEvent {
        uid,
        summary: s(v, "subject"),
        description: description.trim().to_string(),
        location: v.get("location").map(|l| s(l, "displayName")).unwrap_or_default(),
        // A Teams meeting's join address (onlineMeetingUrl is retired for it), else the first
        // meeting link in its HTML body, whole (its text wraps long ones).
        join_url: v
            .get("onlineMeeting")
            .map(|m| s(m, "joinUrl"))
            .filter(|u| u.starts_with("https://") && u.len() <= 8192)
            .or_else(|| {
                html_body.as_deref().and_then(|h| mailcraft_mime::html_links(h).into_iter().find(|l| mailcraft_model::ical::is_meeting_link(l)))
            })
            .unwrap_or_default(),
        start,
        end,
        all_day,
        // The zone it was made in (issue #365): its series repeats at that time of day there.
        tzid: if all_day { String::new() } else { zone_of_name(&s(v, "originalStartTimeZone")) },
        rrule: v.get("recurrence").filter(|r| !r.is_null()).and_then(rrule_of),
        organizer: v.get("organizer").and_then(person),
        attendees,
        status: if v.get("isCancelled").and_then(Value::as_bool).unwrap_or(false) { "CANCELLED".into() } else { String::new() },
        categories: v
            .get("categories")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_str).map(str::trim).filter(|c| !c.is_empty()).take(20).map(str::to_string).collect())
            .unwrap_or_default(),
        ..Default::default()
    };
    // Graph's reminder, kept as the event's alarm.
    if v.get("isReminderOn").and_then(Value::as_bool) == Some(true) {
        let minutes = v.get("reminderMinutesBeforeStart").and_then(Value::as_i64).unwrap_or(15);
        mailcraft_model::ical::set_reminder(&mut event, Some(minutes));
    }
    // Private and Show as (issue #32), as its CLASS and TRANSP (with Outlook's busy status).
    match v.get("sensitivity").and_then(Value::as_str) {
        Some(s) if s.trim().eq_ignore_ascii_case("personal") => set_personal(&mut event),
        Some(s) => {
            if let Some(p) = Privacy::from_code(s) {
                set_privacy(&mut event, p);
            }
        }
        None => {}
    }
    if let Some(st) = v.get("showAs").and_then(Value::as_str).and_then(ShowAs::from_code) {
        set_show_as(&mut event, st);
    }
    Some(event)
}

/// An event as Graph's JSON (for creating or changing it).
pub fn event_json(e: &CalEvent) -> Value {
    let mut v = json!({
        "subject": e.summary,
        "body": {"contentType": "text", "content": e.description},
        "location": {"displayName": e.location},
        "isAllDay": e.all_day,
        "start": if e.all_day { json!({"dateTime": format!("{}T00:00:00", ymd(e.start)), "timeZone": "UTC"}) } else { event_time(e, e.start) },
        "end": if e.all_day { json!({"dateTime": format!("{}T00:00:00", ymd(e.end.max(e.start + 86_400))), "timeZone": "UTC"}) } else { event_time(e, e.end) },
        // A room or equipment as a resource (issue #293): Exchange books it, and it stays one
        // when the meeting is changed here.
        "attendees": e
            .attendees
            .iter()
            .map(|a| json!({"type": if a.is_room() { "resource" } else if a.optional { "optional" } else { "required" }, "emailAddress": {"address": a.email, "name": a.name}}))
            .collect::<Vec<_>>(),
        "categories": e.categories,
    });
    let reminder = mailcraft_model::ical::reminder_minutes(e);
    v["isReminderOn"] = json!(reminder.is_some());
    if let Some(m) = reminder {
        v["reminderMinutesBeforeStart"] = json!(m);
    }
    v["recurrence"] = e.rrule.as_deref().and_then(|r| recurrence_of(r, rule_start(e))).unwrap_or(Value::Null);
    v["sensitivity"] = json!(match privacy(e) {
        _ if personal(e) => "personal",
        Privacy::Public => "normal",
        Privacy::Private => "private",
        Privacy::Confidential => "confidential",
    });
    v["showAs"] = json!(show_as(e).code());
    v
}

/// A Graph contact as a card.
pub fn card_of(v: &Value) -> Option<Card> {
    let id = s(v, "id");
    if id.is_empty() {
        return None;
    }
    let typed = |value: String, kind: &str| Typed { value, kind: kind.to_string() };
    let mut phones: Vec<Typed> = Vec::new();
    for (k, kind) in [("businessPhones", "work"), ("homePhones", "home")] {
        phones.extend(v.get(k).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|p| typed(p.to_string(), kind)));
    }
    if let Some(m) = v.get("mobilePhone").and_then(Value::as_str).filter(|m| !m.is_empty()) {
        phones.push(typed(m.to_string(), "cell"));
    }
    Some(Card {
        uid: id,
        name: s(v, "displayName"),
        given: s(v, "givenName"),
        family: s(v, "surname"),
        emails: v
            .get("emailAddresses")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|e| s(e, "address"))
            .filter(|a| !a.is_empty())
            .map(|a| typed(a, ""))
            .collect(),
        phones,
        org: s(v, "companyName"),
        title: s(v, "jobTitle"),
        note: s(v, "personalNotes"),
        addresses: [("businessAddress", "work"), ("homeAddress", "home"), ("otherAddress", "")]
            .into_iter()
            .filter_map(|(k, kind)| {
                let a = v.get(k)?;
                let a = PostalAddress {
                    kind: kind.into(),
                    street: s(a, "street"),
                    city: s(a, "city"),
                    region: s(a, "state"),
                    postcode: s(a, "postalCode"),
                    country: s(a, "countryOrRegion"),
                };
                (!a.is_empty()).then_some(a)
            })
            .collect(),
        // The start of the day where it was set, in UTC (or noon, as MailCraft writes it).
        birthday: crate::exchange::birthday(&s(v, "birthday")),
        ..Default::default()
    })
}

/// A card as Graph's JSON.
pub fn card_json(c: &Card) -> Value {
    let phones = |kind: &str| c.phones.iter().filter(|p| p.kind.to_ascii_lowercase().contains(kind)).map(|p| p.value.clone()).collect::<Vec<_>>();
    let mut work = phones("work");
    let other: Vec<String> = c.phones.iter().filter(|p| p.kind.is_empty()).map(|p| p.value.clone()).collect();
    work.extend(other);
    let address = |kind: &str| {
        let a = c.addresses.iter().find(|a| if kind.is_empty() { !matches!(a.kind.as_str(), "work" | "home") } else { a.kind == kind });
        a.map_or_else(
            || json!({}),
            |a| json!({"street": a.street, "city": a.city, "state": a.region, "postalCode": a.postcode, "countryOrRegion": a.country}),
        )
    };
    json!({
        "displayName": c.display(),
        "givenName": c.given,
        "surname": c.family,
        "emailAddresses": c.emails.iter().map(|e| json!({"address": e.value, "name": c.display()})).collect::<Vec<_>>(),
        "businessPhones": work,
        "homePhones": phones("home"),
        "mobilePhone": phones("cell").first().cloned().unwrap_or_default(),
        "companyName": c.org,
        "jobTitle": c.title,
        "personalNotes": c.note,
        "businessAddress": address("work"),
        "homeAddress": address("home"),
        "otherAddress": address(""),
        "birthday": mailcraft_model::vcard::birthday_for_exchange(&c.birthday).map(|b| format!("{b}T12:00:00Z")),
    })
}

/// Where a calendar's events live: `/me`, or `/users/<address>` for someone else's.
fn owner_path(calendar: &str) -> String {
    match mailcraft_model::pim::shared_calendar_owner(calendar) {
        Some(email) => format!("/users/{}", seg(email)),
        None => "/me".into(),
    }
}

/// What was deleted here, deleted there: one Graph hasn't any more is deleted too. One whose id
/// Graph can't read as an id (a damaged one, or one kept from another kind of account) is said
/// once and not asked again: it was refused, and said, at every sync. Any other refusal (rights,
/// the service busy) is asked again, as it may be taken later.
fn push_deletions(c: &Client, pim: &Pim, out: &mut DavSync) {
    for t in &pim.deleted {
        if tasks::is_href(&t.href) {
            continue;
        }
        if notes::is_href(&t.href) {
            match notes::delete(c, &t.href) {
                Err(e) if !crate::ews::no_such_id(&e) => out.errors.push(e.to_string()),
                _ => out.deleted.push(t.href.clone()),
            }
            continue;
        }
        let id = t.href.trim_start_matches("contact:");
        // No id at all names nothing on the server (the request would be about the list itself).
        if id.is_empty() {
            out.deleted.push(t.href.clone());
            continue;
        }
        let path = if t.href.starts_with("contact:") {
            format!("/me/contacts/{}", seg(id))
        } else {
            format!("{}/events/{}", owner_path(&t.calendar), seg(id))
        };
        match c.send_raw("DELETE", &path, "application/json", Vec::new()) {
            Ok(_) => out.deleted.push(t.href.clone()),
            Err(e) if crate::ews::gone(&e) => out.deleted.push(t.href.clone()),
            Err(e) => {
                if crate::ews::no_such_id(&e) {
                    out.deleted.push(t.href.clone());
                }
                out.errors.push(e.to_string());
            }
        }
    }
}

/// An event stored there, changed here (`body`, its fields): in the user's own calendar (`me`,
/// their addresses) their answer goes first, as the server's own ([`answering`]); declined, it's
/// gone from the calendar there, and nothing more is sent. Then its fields, and the occurrences
/// taken out of it. The event as Graph gave it back, and what was done with the user's answer.
fn change(c: &Client, e: &StoredEvent, body: &Value, me: Option<&[&str]>) -> Result<(Value, Answer)> {
    let answer = match me {
        Some(me) => answering::answer(c, &e.calendar, &e.href, &e.event, me)?,
        None => Answer::Nothing,
    };
    if answer == Answer::Declined {
        return Ok((json!({"id": e.href, "changeKey": e.etag}), answer));
    }
    let b = serde_json::to_vec(body).map_err(|x| NetError::Protocol(x.to_string()))?;
    let v = c.send_raw("PATCH", &format!("{}/events/{}", owner_path(&e.calendar), seg(&e.href)), "application/json", b)?;
    occurrences::take_out(c, &e.calendar, &e.href, &e.event)?;
    Ok((v, answer))
}

/// Sync an account's calendars, contacts and tasks with Exchange Online; `zone` is the
/// computer's, whose days tasks start and are due on.
pub fn sync(c: &Client, pim: &Pim, now: i64, zone: Zone) -> Result<DavSync> {
    let mut out = DavSync { caldav_home: Some("graph".into()), carddav_home: Some("graph".into()), checked: now, ..Default::default() };
    // The calendars.
    let cals = c.all("/me/calendars?$top=100&$select=id,name,canEdit,hexColor", 200)?;
    let calendars: Vec<CalendarInfo> = cals
        .iter()
        .enumerate()
        .filter_map(|(i, v)| {
            let id = s(v, "id");
            (!id.is_empty()).then(|| CalendarInfo {
                id,
                name: s(v, "name"),
                color: u8::try_from(i % 8).unwrap_or(0),
                // The colour the user gave it in Outlook (issue #337); none until they did.
                server_color: mailcraft_model::pim::server_color(&s(v, "hexColor")),
                read_only: !v.get("canEdit").and_then(Value::as_bool).unwrap_or(true),
                ctag: String::new(),
                foreign: false,
                free_busy: false,
            })
        })
        .collect();
    let default_cal = calendars.iter().find(|x| !x.read_only).map(|x| x.id.clone());
    // What changed here goes first.
    push_deletions(c, pim, &mut out);
    let me = c.own_addresses();
    for e in pim.events.iter().filter(|e| e.dirty) {
        let shared = mailcraft_model::pim::shared_calendar_owner(&e.calendar).is_some();
        // The user's answers are given there in their own calendars ([`answering`]).
        let mine = (!shared).then_some(me.as_slice());
        // One occurrence of a series: changed on its own there.
        if e.event.recurrence_id.is_some() {
            match occurrences::push(c, pim, e, mine) {
                Ok(occurrences::Pushed::Stored(x, answer)) => {
                    if answer == Answer::Unanswerable {
                        out.mail_answers.push((x.event.uid.clone(), x.event.recurrence_id));
                    }
                    out.pushed_events.push(*x);
                }
                Ok(occurrences::Pushed::Gone) => out.refused.push(e.event.uid.clone()),
                Ok(occurrences::Pushed::Waiting) => {}
                Err(x) => out.errors.push(format!("{}: {x}", e.event.summary)),
            }
            continue;
        }
        let body = event_json(&e.event);
        let r = if e.href.is_empty() && shared {
            // Into someone else's calendar (they let this account edit it).
            c.post(&format!("{}/calendar/events", owner_path(&e.calendar)), &body).map(|v| (v, e.calendar.clone(), Answer::Nothing))
        } else if e.href.is_empty() {
            let cal =
                if e.calendar == LOCAL || !calendars.iter().any(|x| x.id == e.calendar) { default_cal.clone() } else { Some(e.calendar.clone()) };
            let Some(cal) = cal else { continue };
            c.post(&format!("/me/calendars/{}/events", seg(&cal)), &body).map(|v| (v, cal, Answer::Nothing))
        } else {
            match change(c, e, &body, mine) {
                // A meeting declined here, gone with it there already: done, not refused at every
                // sync.
                Err(x) if crate::ews::gone(&x) && mine.is_some_and(|me| answering::declined(&e.event, me)) => {
                    Ok((json!({"id": e.href, "changeKey": e.etag}), Answer::Declined))
                }
                r => r,
            }
            .map(|(v, answer)| (v, e.calendar.clone(), answer))
        };
        match r {
            Ok((v, cal, answer)) => {
                if answer == Answer::Unanswerable {
                    out.mail_answers.push((e.event.uid.clone(), None));
                }
                out.pushed_events.push(StoredEvent {
                    calendar: cal,
                    href: s(&v, "id"),
                    etag: s(&v, "changeKey"),
                    event: e.event.clone(),
                    dirty: false,
                });
            }
            Err(x) => out.errors.push(format!("{}: {x}", e.event.summary)),
        }
    }
    // Reminders dismissed or snoozed here (issue #40).
    reminders::answer_all(c, pim, &mut out);
    for k in pim.cards.iter().filter(|k| k.dirty) {
        let body = card_json(&k.card);
        let r = match k.href.strip_prefix("contact:") {
            Some(id) => {
                let b = serde_json::to_vec(&body).map_err(|x| NetError::Protocol(x.to_string()))?;
                c.send_raw("PATCH", &format!("/me/contacts/{}", seg(id)), "application/json", b)
            }
            None => c.post("/me/contacts", &body),
        };
        match r {
            Ok(v) => out.pushed_cards.push(StoredCard {
                book: CONTACTS.into(),
                href: format!("contact:{}", s(&v, "id")),
                etag: s(&v, "changeKey"),
                card: k.card.clone(),
                dirty: false,
            }),
            Err(x) => out.errors.push(format!("{}: {x}", k.card.display())),
        }
    }
    // Then everything, read again.
    for cal in &calendars {
        let list = c.all(&format!("/me/calendars/{}/events?$top=100&$select={EVENT_FIELDS}", seg(&cal.id)), MAX_ITEMS)?;
        for v in &list {
            if let Some(mut event) = event_of(v) {
                answering::own_answer(&mut event, v, &me);
                out.events.push(StoredEvent { calendar: cal.id.clone(), href: s(v, "id"), etag: s(v, "changeKey"), event, dirty: false });
            }
        }
        out.synced_calendars.push(cal.id.clone());
    }
    // Other people's calendars opened here, by their address: editable where their owner let this
    // account edit them (Calendars.ReadWrite.Shared), read-only otherwise.
    let mut calendars = calendars;
    for email in &pim.shared {
        let id = mailcraft_model::pim::shared_calendar_id(email);
        let n = calendars.len();
        let can_edit = c.get(&format!("/users/{}/calendar?$select=canEdit", seg(email))).ok().and_then(|v| v.get("canEdit").and_then(Value::as_bool));
        let mut free_busy = false;
        match c.all(&format!("/users/{}/calendar/events?$top=100&$select={EVENT_FIELDS}", seg(email)), MAX_ITEMS) {
            Ok(list) => {
                for v in &list {
                    if let Some(event) = event_of(v) {
                        out.events.push(StoredEvent { calendar: id.clone(), href: s(v, "id"), etag: s(v, "changeKey"), event, dirty: false });
                    }
                }
                out.synced_calendars.push(id.clone());
            }
            // Not found, or refused: shared for its free/busy time alone, as a company's calendars
            // usually are. Shown by those times, asked for apart, which say why if there are
            // none (issue #140).
            Err(NetError::No(e)) if e.starts_with(crate::ews::GONE) || e.starts_with("HTTP 403") => {
                log::info!("{email}'s calendar: free/busy time alone ({e})");
                free_busy = true;
                out.synced_calendars.push(id.clone());
            }
            Err(e) => out.errors.push(format!("{email}'s calendar: {e}")),
        }
        calendars.push(CalendarInfo {
            id,
            name: email.clone(),
            color: u8::try_from(n % 8).unwrap_or(0),
            server_color: None,
            read_only: can_edit != Some(true) || free_busy,
            ctag: String::new(),
            foreign: false,
            free_busy,
        });
    }
    out.calendars = Some(calendars);
    // The occurrences each series has lost there, taken out here too, and those changed there.
    occurrences::read_series(c, &mut out.events, &me)?;
    let contacts = c.all(&format!("/me/contacts?$top=100&$select={CONTACT_FIELDS}"), MAX_ITEMS)?;
    for v in &contacts {
        if let Some(card) = card_of(v) {
            out.cards.push(StoredCard { book: CONTACTS.into(), href: format!("contact:{}", card.uid), etag: s(v, "changeKey"), card, dirty: false });
        }
    }
    out.books = Some(vec![BookInfo { id: CONTACTS.into(), name: "Contacts".into(), read_only: false, ctag: String::new() }]);
    out.synced_books.push(CONTACTS.into());
    // To Do writes come after every fallible calendar and contact read: if one fails, no task
    // acknowledgement made here is lost by returning Err before the engine can take it in.
    let task_lists = tasks::lists(c, pim, &mut out);
    if let Some(lists) = &task_lists {
        tasks::push_deletions(c, pim, &mut out);
        tasks::push(c, pim, lists, zone, &mut out);
        tasks::read(c, pim, lists, zone, &mut out);
        out.task_lists = Some(lists.clone());
    }
    notes::sync(c, pim, &mut out);
    mailcraft_model::pim::separate_shared_uids(&mut out.events);
    Ok(out)
}

mod answering;
mod notes;
mod occurrences;
mod reminders;
mod tasks;

#[cfg(test)]
mod tests;
