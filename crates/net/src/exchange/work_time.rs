//! The mailbox's own work time: the one Outlook keeps for an Exchange mailbox (an item of the
//! calendar's, `IPM.Configuration.WorkHours`, whose document MS-OXOCFG 2.2.5.2.1 sets out, read and
//! written through EWS's `GetUserConfiguration`) or a Microsoft 365 one (Microsoft Graph's
//! `mailboxSettings.workingHours`), read, and written so colleagues see MailCraft's. Both keep the
//! days worked and one set of hours for all of them, in a time zone of their own; neither keeps the
//! day weeks start on.

use mailcraft_model::pim::work_hours::{ClockChange, WorkHours, WorkPeriod, WorkZone};
use serde_json::{Value, json};

use crate::xml::{El, esc, parse};
use crate::{NetError, Result};

/// The weekdays as both name them (Graph in lower case), 0 Monday … 6 Sunday.
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
/// The longest work time document read (Outlook's are under a kilobyte).
const XML_MAX: usize = 64 * 1024;
/// The document's namespace, as Outlook writes it.
const NAMESPACE: &str = "WorkingHours.xsd";

/// The days in a list of weekdays' names (any case), as `WorkPeriod::days` holds them.
fn days_named<'a>(names: impl Iterator<Item = &'a str>) -> u8 {
    names.fold(0u8, |m, d| m | DAYS.iter().position(|x| x.eq_ignore_ascii_case(d.trim())).map_or(0, |i| 1 << i))
}

/// Minutes past midnight of `HH:MM` (with seconds and fractions after, as both write it); the
/// last second of the day (`23:59:59`, as midnight at a day's end is written) is its end.
fn minutes(t: &str) -> Option<u16> {
    let mut parts = t.trim().split(':');
    let h = parts.next()?.parse::<u16>().ok()?;
    let m = parts.next()?.get(..2)?.parse::<u16>().ok()?;
    let s = parts.next().and_then(|s| s.get(..2)).and_then(|s| s.parse::<u16>().ok()).unwrap_or(0);
    if (h, m, s) == (23, 59, 59) {
        return Some(24 * 60);
    }
    (h < 24 && m < 60 || h == 24 && m == 0).then_some(h * 60 + m)
}

/// `08:30:00`; a day's end at midnight as its last second (`23:59:59`): both are `xs:time`s,
/// which end there, and Graph refuses `24:00:00`.
fn clock(m: u16) -> String {
    if m >= 24 * 60 {
        return "23:59:59".into();
    }
    format!("{:02}:{:02}:00", m / 60, m % 60)
}

/// A period that can be worked: some days, and an end after its start.
fn sound(p: WorkPeriod) -> Option<WorkPeriod> {
    (p.days & 0x7f != 0 && p.start < p.end && p.end <= 24 * 60).then_some(p)
}

/// The work time in a work hours document; `None` when it holds none that can be read.
pub fn from_xml(doc: &str) -> Option<WorkHours> {
    if doc.len() > XML_MAX {
        return None;
    }
    let doc = parse(doc);
    let w = doc.find("WorkHoursVersion1")?;
    let slot = w.child("TimeSlot")?;
    let days = days_named(w.text_of("WorkDays").unwrap_or("").split_whitespace());
    let period = sound(WorkPeriod { days, start: minutes(slot.text_of("Start")?)?, end: minutes(slot.text_of("End")?)? })?;
    Some(WorkHours { periods: vec![period], zone: work_zone(w) })
}

/// The zone of a document's work time (UTC when it has none).
fn work_zone(w: &El) -> WorkZone {
    w.child("TimeZone").map_or_else(WorkZone::default, xml_zone)
}

/// The zone a work hours document is in, whether or not its hours can be read.
fn zone_of(doc: &str) -> WorkZone {
    parse(doc).find("WorkHoursVersion1").map_or_else(WorkZone::default, work_zone)
}

/// A time zone as the document writes one: minutes west of UTC, and when its clocks change.
fn xml_zone(z: &El) -> WorkZone {
    let int = |e: &El, name: &str| e.text_of(name).and_then(|v| v.trim().parse::<i32>().ok());
    let change = |e: &El| -> Option<ClockChange> {
        let at = e.child("ChangeDate")?;
        let (year, rest) = at.text_of("Date")?.trim().split_once('/')?;
        let (month, day) = rest.split_once('/')?;
        let (month, order) = (month.parse::<u32>().ok()?, day.parse::<u32>().ok()?);
        // A change on a weekday of a month every year (year 0000); one of a year alone isn't kept.
        if year != "0000" || !(1..=12).contains(&month) || !(1..=5).contains(&order) {
            return None;
        }
        // The document's weekdays run from Sunday (0); MailCraft's from Monday.
        let sunday_first = u32::try_from(int(at, "DayOfWeek")?).ok().filter(|d| *d < 7)?;
        Some(ClockChange {
            bias: int(e, "Bias").unwrap_or(0).clamp(-1440, 1440),
            month,
            order,
            weekday: (sunday_first + 6) % 7,
            minute: u32::from(minutes(at.text_of("Time")?)?),
        })
    };
    let name = z.text_of("Name").map(str::trim).filter(|n| !n.is_empty() && n.len() < 128).map(str::to_string);
    WorkZone {
        bias: int(z, "Bias").unwrap_or(0).clamp(-1440, 1440),
        standard: z.child("Standard").and_then(change),
        daylight: z.child("DaylightSavings").and_then(change),
        name,
    }
}

/// The weekdays' names of `days`, from Monday, apart by spaces.
fn day_names(days: u8) -> Vec<&'static str> {
    DAYS.iter().enumerate().filter(|(i, _)| days & (1 << i) != 0).map(|(_, d)| *d).collect()
}

/// `doc` with `p`'s hours and days in place of its own, all else in it kept as it was (the
/// specification asks what isn't understood to be kept); `None` when it has no time slot, or none
/// that could be changed so.
pub fn with_work(doc: &str, p: WorkPeriod) -> Option<String> {
    if doc.len() > XML_MAX {
        return None;
    }
    let slot = between(doc, "TimeSlot", 0)?;
    // Each place found in the document as it is, then changed from the last back, so those
    // before it stay where they were, whichever comes first.
    let days = day_names(p.days).join(" ");
    let mut edits = vec![(between(doc, "Start", slot.start)?, clock(p.start)), (between(doc, "End", slot.start)?, clock(p.end))];
    match between(doc, "WorkDays", 0) {
        Some(r) => edits.push((r, esc(&days))),
        None => {
            // An empty `<WorkDays/>`, or none at all: one after the time slot.
            let empty = doc.find("<WorkDays/>").map(|i| i..i + "<WorkDays/>".len());
            let tag = format!("<WorkDays>{}</WorkDays>", esc(&days));
            let after = doc.get(slot.end..)?.find("</TimeSlot>")? + slot.end + "</TimeSlot>".len();
            edits.push((empty.unwrap_or(after..after), tag));
        }
    }
    edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
    // Places that overlap (a document whose tags nest oddly): left to be made again.
    if edits.windows(2).any(|w| matches!(w, [later, earlier] if earlier.0.end > later.0.start)) {
        return None;
    }
    let mut out = doc.to_string();
    for (r, text) in edits {
        out.replace_range(r, &text);
    }
    // Found by its text, the time slot changed might not be the one read (one in a comment before
    // it, say): only a document that reads back as `p`, in the zone it had, is written.
    let zone = zone_of(doc);
    from_xml(&out).filter(|h| h.periods == [p] && h.zone == zone).map(|_| out)
}

/// Where the text of the first `<name>…</name>` at or after `from` lies (unprefixed, as Outlook
/// writes the document).
fn between(doc: &str, name: &str, from: usize) -> Option<std::ops::Range<usize>> {
    let open = format!("<{name}>");
    let start = doc.get(from..)?.find(&open)? + from + open.len();
    let end = doc.get(start..)?.find(&format!("</{name}>"))? + start;
    Some(start..end)
}

/// A new document for `p` in `zone` (this computer's), for a mailbox that has none.
pub fn new_xml(p: WorkPeriod, zone: &WorkZone) -> String {
    let change = |name: &str, c: Option<ClockChange>| {
        // None: no change of clocks (month 0, as Windows writes a zone without one). One on no
        // weekday (a hand-edited setting) is none, as reading it takes it.
        let c = c.filter(|c| c.weekday < 7).unwrap_or(ClockChange { bias: 0, month: 0, order: 0, weekday: 6, minute: 0 });
        format!(
            "<{name}><Bias>{}</Bias><ChangeDate><Time>{}</Time><Date>0000/{:02}/{:02}</Date><DayOfWeek>{}</DayOfWeek></ChangeDate></{name}>",
            c.bias,
            clock(u16::try_from(c.minute.min(24 * 60)).unwrap_or(0)),
            c.month,
            c.order,
            (c.weekday + 1) % 7
        )
    };
    let name = zone.name.as_deref().map(|n| format!("<Name>{}</Name>", esc(n))).unwrap_or_default();
    format!(
        "<?xml version=\"1.0\"?><Root xmlns=\"{NAMESPACE}\"><WorkHoursVersion1><TimeZone><Bias>{}</Bias>{}{}{name}</TimeZone>\
         <TimeSlot><Start>{}</Start><End>{}</End></TimeSlot><WorkDays>{}</WorkDays></WorkHoursVersion1></Root>",
        zone.bias,
        change("Standard", zone.standard),
        change("DaylightSavings", zone.daylight),
        clock(p.start),
        clock(p.end),
        day_names(p.days).join(" ")
    )
}

/// The work time in Graph's `workingHours`; `None` when it holds none that can be read.
pub fn from_graph(v: &Value) -> Option<WorkHours> {
    let days = days_named(v.get("daysOfWeek")?.as_array()?.iter().filter_map(Value::as_str));
    let at = |k: &str| v.get(k).and_then(Value::as_str).and_then(minutes);
    let period = sound(WorkPeriod { days, start: at("startTime")?, end: at("endTime")? })?;
    Some(WorkHours { periods: vec![period], zone: v.get("timeZone").map_or_else(WorkZone::default, graph_zone) })
}

/// A `workingHours`' zone as Graph gives one: by its name (Windows'), or one of the user's own
/// making (`customTimeZone`, which Outlook on the web names "Customized Time Zone"): its offset,
/// minutes west of UTC as Windows counts (480 for Pacific time, as Graph's own example of
/// `getSchedule` gives it), and its two changes of clocks each year.
pub(crate) fn graph_zone(z: &Value) -> WorkZone {
    let name = z.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty() && n.len() < 128);
    let int = |v: &Value, k: &str| v.get(k).and_then(Value::as_i64);
    let west = int(z, "bias").map_or(0, |b| i32::try_from(b.clamp(-1440, 1440)).unwrap_or(0));
    // A change on a weekday of a month every year (year 0); one of a year alone isn't kept.
    let change = |k: &str, bias: &str| -> Option<ClockChange> {
        let c = z.get(k)?;
        let month = u32::try_from(int(c, "month")?).ok().filter(|m| (1..=12).contains(m))?;
        let order = u32::try_from(int(c, "dayOccurrence")?).ok().filter(|o| (1..=5).contains(o))?;
        if int(c, "year").unwrap_or(0) != 0 {
            return None;
        }
        let weekday = c.get("dayOfWeek").and_then(Value::as_str).and_then(|d| DAYS.iter().position(|x| x.eq_ignore_ascii_case(d.trim())))?;
        Some(ClockChange {
            bias: if bias.is_empty() { 0 } else { int(c, bias).map_or(0, |b| i32::try_from(b.clamp(-1440, 1440)).unwrap_or(0)) },
            month,
            order,
            weekday: u32::try_from(weekday).unwrap_or(0),
            minute: u32::from(c.get("time").and_then(Value::as_str).and_then(minutes)?),
        })
    };
    // Both or neither: one change alone says nothing of when the other comes.
    let (standard, daylight) = match (change("standardOffset", ""), change("daylightOffset", "daylightBias")) {
        (Some(s), Some(d)) => (Some(s), Some(d)),
        _ => (None, None),
    };
    WorkZone { bias: west, standard, daylight, name: name.map(str::to_string) }
}

/// Graph's `timeZone` for a work time's zone: by its name when it's one Windows knows, else as
/// one of the user's own making, its offset and changes of clocks as [`graph_zone`] reads them.
pub(crate) fn graph_zone_value(z: &WorkZone) -> Value {
    if let Some(name) = z.name.as_deref().filter(|n| mailcraft_model::dates::zone::Zone::named(n).is_some()) {
        return json!({ "name": name });
    }
    let change = |c: &ClockChange| {
        json!({ "time": clock(u16::try_from(c.minute.min(24 * 60 - 1)).unwrap_or(0)), "dayOccurrence": c.order, "month": c.month, "year": 0,
                "dayOfWeek": DAYS.get(c.weekday as usize).map_or("sunday".to_string(), |d| d.to_ascii_lowercase()) })
    };
    let mut v = json!({ "@odata.type": "#microsoft.graph.customTimeZone", "bias": z.bias, "name": "Customized Time Zone" });
    if let (Some(std), Some(dst)) = (&z.standard, &z.daylight) {
        v["standardOffset"] = change(std);
        let mut d = change(dst);
        d["daylightBias"] = json!(dst.bias);
        v["daylightOffset"] = d;
    }
    v
}

/// Graph's `workingHours` for `p`, in `zone` (the mailbox's own, as it gave it).
pub fn graph_hours(p: WorkPeriod, zone: Value) -> Value {
    let days: Vec<String> = day_names(p.days).iter().map(|d| d.to_ascii_lowercase()).collect();
    let mut v = json!({ "daysOfWeek": days, "startTime": format!("{}.0000000", clock(p.start)), "endTime": format!("{}.0000000", clock(p.end)) });
    if !zone.is_null() {
        v["timeZone"] = zone;
    }
    v
}

impl crate::ews::Client {
    /// The work hours document the mailbox keeps, as it is; `None` when it has none (Outlook
    /// never set one).
    fn work_document(&self) -> Result<Option<String>> {
        self.calendar_document("WorkHours", XML_MAX)
    }

    /// The document called `name` that Outlook keeps with the calendar, of `most` bytes at most;
    /// `None` when there's none.
    pub(crate) fn calendar_document(&self, name: &str, most: usize) -> Result<Option<String>> {
        let m = crate::ews::into_messages(self.call(&format!(
            "<m:GetUserConfiguration><m:UserConfigurationName Name=\"{name}\"><t:DistinguishedFolderId Id=\"calendar\"/></m:UserConfigurationName>\
             <m:UserConfigurationProperties>XmlData</m:UserConfigurationProperties></m:GetUserConfiguration>",
        ))?)
        .into_iter()
        .next()
        .ok_or_else(|| NetError::Protocol("an empty answer".into()))?;
        if m.attr("ResponseClass") == Some("Error") && m.text_of("ResponseCode") == Some("ErrorItemNotFound") {
            return Ok(None);
        }
        crate::ews::check_message(&m)?;
        let data = m.find("XmlData").map(|x| x.text.trim()).unwrap_or("");
        if data.len() > most.saturating_mul(2) {
            return Err(NetError::Protocol(format!("the mailbox's {name} is too long to read")));
        }
        let bytes = mailcraft_mime::decode_base64(data).ok_or_else(|| NetError::Protocol(format!("the mailbox's {name} couldn't be read")))?;
        // A byte-order mark before it, as .NET writes UTF-8.
        let text = String::from_utf8_lossy(&bytes);
        Ok(Some(text.trim_start_matches('\u{feff}').to_string()))
    }

    /// The mailbox's work time, first changed to `set` (its hours and days, in its zone: the
    /// mailbox's own, or another the document is then written in) when given; `None` when it
    /// has none.
    pub fn work_time(&self, set: Option<(&WorkHours, Option<&WorkHours>)>) -> Result<(Option<WorkHours>, bool)> {
        let now = self.work_document()?;
        let read = match &now {
            None => None,
            Some(doc) => Some(from_xml(doc).ok_or_else(|| NetError::Protocol("the mailbox's work time couldn't be read".into()))?),
        };
        // Not asked to write, or changed since it was seen (in Outlook, meanwhile): as it is.
        let Some((set, _)) = set.filter(|(_, seen)| *seen == read.as_ref()) else { return Ok((read, false)) };
        let p = set.periods.first().copied().and_then(sound).ok_or_else(|| NetError::Bad("no work time to keep".into()))?;
        // Changed in place when it keeps its zone.
        let same_zone = now.as_deref().is_some_and(|d| zone_of(d) == set.zone);
        let (op, doc) = match now.as_deref().filter(|_| same_zone).and_then(|d| with_work(d, p)) {
            Some(doc) => ("UpdateUserConfiguration", doc),
            // None, one with no time slot, or another zone: made again, in `set`'s.
            None => (if now.is_some() { "UpdateUserConfiguration" } else { "CreateUserConfiguration" }, new_xml(p, &set.zone)),
        };
        self.call_one(&format!(
            "<m:{op}><m:UserConfiguration><t:UserConfigurationName Name=\"WorkHours\"><t:DistinguishedFolderId Id=\"calendar\"/></t:UserConfigurationName>\
             <t:XmlData>{}</t:XmlData></m:UserConfiguration></m:{op}>",
            mailcraft_model::base64::encode(doc.as_bytes())
        ))?;
        Ok((self.work_time(None)?.0, true))
    }
}

impl crate::graph::Client {
    /// The mailbox's work time, first changed to `set` (its hours and days, in its zone: the
    /// mailbox's own, kept as Graph gave it, or another) when given. Graph always has one.
    pub fn work_time(&self, set: Option<(&WorkHours, Option<&WorkHours>)>) -> Result<(Option<WorkHours>, bool)> {
        let now = self.get("/me/mailboxSettings/workingHours")?;
        let read = from_graph(&now).ok_or_else(|| NetError::Protocol("the mailbox's work time couldn't be read".into()))?;
        // Not asked to write, or changed since it was seen (in Outlook, meanwhile): as it is.
        if let Some((set, _)) = set.filter(|(_, seen)| *seen == Some(&read)) {
            let p = set.periods.first().copied().and_then(sound).ok_or_else(|| NetError::Bad("no work time to keep".into()))?;
            let zone = match now.get("timeZone") {
                Some(z) if graph_zone(z) == set.zone => z.clone(),
                _ => graph_zone_value(&set.zone),
            };
            let body = serde_json::to_vec(&json!({ "workingHours": graph_hours(p, zone) })).map_err(|e| NetError::Protocol(e.to_string()))?;
            self.send_raw("PATCH", "/me/mailboxSettings", "application/json", body)?;
            return Ok((self.work_time(None)?.0, true));
        }
        Ok((Some(read), false))
    }
}

#[cfg(test)]
pub(crate) mod tests;
