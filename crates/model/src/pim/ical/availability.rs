//! A work time as a CalDAV server keeps it (RFC 7953): a `VAVAILABILITY` in the scheduling
//! inbox's `calendar-availability`, its `AVAILABLE` times repeating each week, which Nextcloud's
//! Availability settings write and Stalwart's keep, and which both give colleagues as free/busy
//! time (outside them, unavailable). Unlike Exchange's, each day may have hours of its own.

use super::*;
use crate::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};
use crate::zone::Zone;

/// The most `AVAILABLE` times read from one value.
const AVAILABLE_MAX: usize = 100;
/// A Monday (2024-01-01): the week the times written start in.
const MONDAY: i64 = 19_723;
const DAY_MINUTES: u16 = 24 * 60;

/// The work time a `calendar-availability` value gives: each weekday's hours, the days with the
/// same hours one period, in the zone of its first time (the others moved into it as they stand
/// at `now`). `Ok(None)` only when it holds nothing at all: no text, or a calendar with nothing
/// in it (a time zone's definition alone).
///
/// Anything else MailCraft can't hold as a work week is an error, saying why, so what the server
/// has is left as it is and never written over: a time that isn't every week with no end (a
/// holiday, every other week, a rule that ends, a numbered weekday), two times on one day (a
/// lunch break), hours that run past midnight in their zone, a time in no zone or one not
/// known, availability bounded in time or in several parts, time outside it other than
/// unavailable (tentative, say), what a write wouldn't keep (a time's summary or place, other
/// parts of the calendar), text that isn't a calendar, is cut short or is too long to read whole.
pub fn read_availability(text: &str, now: i64) -> Result<Option<WorkHours>, String> {
    // Read whole or not at all: `lines` stops at the limit.
    if text.len() > MAX_INPUT {
        return Err("its work time is too long to read".into());
    }
    let lines = lines(text);
    if lines.is_empty() && text.trim().is_empty() {
        return Ok(None);
    }
    let begins = |what: &str| lines.iter().filter(|l| l.name == "BEGIN" && l.value.trim().eq_ignore_ascii_case(what)).count();
    if begins("VCALENDAR") != 1 {
        return Err("its work time isn't a calendar MailCraft can read".into());
    }
    // Anything else in the calendar (an event, a to-do) would go with a write.
    let kept = ["VCALENDAR", "VTIMEZONE", "STANDARD", "DAYLIGHT", "VAVAILABILITY", "AVAILABLE"];
    if let Some(other) = lines.iter().find(|l| l.name == "BEGIN" && !kept.iter().any(|k| l.value.trim().eq_ignore_ascii_case(k))) {
        return Err(format!("its work time holds a {}", other.value.trim().to_ascii_uppercase()));
    }
    // The calendar's own properties (a METHOD, a calendar's name): a write gives only its
    // version, maker and calendar system.
    let mut depth = 0usize;
    for l in &lines {
        match l.name.as_str() {
            "BEGIN" => depth = depth.saturating_add(1),
            "END" => depth = depth.saturating_sub(1),
            "VERSION" | "PRODID" | "CALSCALE" => {}
            name if depth <= 1 => return Err(format!("its work time's calendar holds a {name} MailCraft wouldn't keep")),
            _ => {}
        }
    }
    match begins("VAVAILABILITY") {
        0 => return Ok(None),
        1 => {}
        _ => return Err("its work time is in several parts".into()),
    }
    let Some(start) = lines.iter().position(|l| l.name == "BEGIN" && l.value.trim().eq_ignore_ascii_case("VAVAILABILITY")) else {
        return Ok(None);
    };
    let mut days: [Option<(u16, u16)>; 7] = [None; 7];
    let mut zone: Option<Zone> = None;
    let mut seen = 0;
    let mut block: Option<Vec<&Line>> = None;
    let mut ended = false;
    for l in lines.iter().skip(start + 1) {
        let what = l.value.trim().to_ascii_uppercase();
        match (l.name.as_str(), what.as_str()) {
            // A time still open at the end: not one to drop, the rest read as all there is.
            ("END", "VAVAILABILITY") if block.is_none() => {
                ended = true;
                break;
            }
            ("BEGIN", "AVAILABLE") if block.is_none() => block = Some(Vec::new()),
            ("BEGIN", "AVAILABLE") => return Err(CUT.into()),
            ("BEGIN", _) => return Err(format!("its work time holds a {what}")),
            ("END", "AVAILABLE") => {
                let Some(b) = block.take() else { return Err(CUT.into()) };
                seen += 1;
                if seen > AVAILABLE_MAX {
                    return Err("its work time has too many times".into());
                }
                let a = available(&b)?;
                let z = *zone.get_or_insert(a.zone);
                // Into the first time's zone, as the clocks stand now.
                let shift = (z.offset_at(now) - a.zone.offset_at(now)).div_euclid(60);
                let (s, e) = (i64::from(a.start) + shift, i64::from(a.end) + shift);
                let (Ok(s), Ok(e)) = (u16::try_from(s), u16::try_from(e)) else { return Err(PAST_MIDNIGHT.into()) };
                if e > DAY_MINUTES {
                    return Err(PAST_MIDNIGHT.into());
                }
                for d in a.days {
                    let Some(slot) = usize::try_from(d).ok().and_then(|d| days.get_mut(d)) else { continue };
                    // Two times on one day (09:00 to 12:00 and 13:00 to 17:00): one span would
                    // lose the break between them.
                    if slot.is_some() {
                        return Err("its work time has two times on one day".into());
                    }
                    *slot = Some((s, e));
                }
            }
            ("END", _) => return Err(CUT.into()),
            _ => match block.as_mut() {
                Some(b) => b.push(l),
                // Time other than unavailable outside the hours (tentative, say) isn't a work
                // time MailCraft writes back as it is.
                None if l.name == "BUSYTYPE" && what != "BUSY-UNAVAILABLE" => {
                    return Err(format!("its work time marks the time outside it {}", what.to_ascii_lowercase()));
                }
                // The availability's own bounds: from, to, for how long.
                None if ["DTSTART", "DTEND", "DURATION"].contains(&l.name.as_str()) => {
                    return Err("its work time holds from or until a date".into());
                }
                None if !KEPT.contains(&l.name.as_str()) && l.name != "BUSYTYPE" => return Err(not_kept(&l.name)),
                None => {}
            },
        }
    }
    if !ended {
        return Err(CUT.into());
    }
    let Some(zone) = zone else { return Err("its work time has no working hours (unavailable all week)".into()) };
    let mut periods: Vec<WorkPeriod> = Vec::new();
    for (d, h) in days.iter().enumerate() {
        let Some((start, end)) = *h else { continue };
        match periods.iter_mut().find(|p| p.start == start && p.end == end) {
            Some(p) => p.days |= 1 << d,
            None => periods.push(WorkPeriod { days: 1 << d, start, end }),
        }
    }
    let year = civil_from_days(now.div_euclid(86_400)).0;
    Ok(Some(WorkHours { periods, zone: work_zone(zone, year) }))
}

/// What a write may go without, besides a time's own: the `UID` (written again), and when it
/// was stamped, made and last changed and how often (`DTSTAMP` written new; `CREATED`,
/// `LAST-MODIFIED` and `SEQUENCE` not written: a server's own record of the value, which a new
/// value starts again). Anything else (a summary, a place, a description, a property of a
/// server's own) a write would lose.
const KEPT: [&str; 5] = ["UID", "DTSTAMP", "CREATED", "LAST-MODIFIED", "SEQUENCE"];

fn not_kept(name: &str) -> String {
    format!("its work time holds a {name} MailCraft wouldn't keep")
}

/// The `UID` of the availability a value holds, to write it again under.
pub fn availability_uid(text: &str) -> Option<String> {
    let lines = lines(text);
    let start = lines.iter().position(|l| l.name == "BEGIN" && l.value.trim().eq_ignore_ascii_case("VAVAILABILITY"))?;
    let mut depth = 0usize;
    for l in lines.iter().skip(start + 1) {
        match l.name.as_str() {
            "BEGIN" => depth = depth.saturating_add(1),
            "END" if depth == 0 => return None,
            "END" => depth = depth.saturating_sub(1),
            "UID" if depth == 0 => return Some(l.value.trim().to_string()).filter(|u| !u.is_empty()),
            _ => {}
        }
    }
    None
}

const CUT: &str = "its work time is cut short (a part opened and never closed)";
const PAST_MIDNIGHT: &str = "its work time has hours that run past midnight in its time zone";

/// A zone as a work time keeps it, named so it reads back as itself.
fn work_zone(zone: Zone, year: i64) -> WorkZone {
    WorkZone { name: Some(zone.id()), ..WorkZone::of_zone(&zone, year) }
}

/// One `AVAILABLE`'s weekly times: the weekdays (0 Monday), the hours, its zone.
struct Available {
    days: Vec<u32>,
    start: u16,
    end: u16,
    zone: Zone,
}

/// A date-time's zone: UTC, its `TZID`'s, or (floating) `None`.
fn zone_of(l: &Line, utc: bool) -> Result<Option<Zone>, String> {
    match (utc, l.param("TZID")) {
        (true, _) => Ok(Some(Zone::UTC)),
        (false, Some(id)) => {
            Zone::named(id).map(Some).ok_or_else(|| format!("its work time is in a time zone MailCraft doesn't know ({})", id.trim()))
        }
        (false, None) => Ok(None),
    }
}

/// An `AVAILABLE`'s lines as weekly hours, or why they aren't.
fn available(lines: &[&Line]) -> Result<Available, String> {
    const NOT_WEEKLY: &str = "its work time has times that aren't every week";
    let get = |n: &str| lines.iter().find(|l| l.name == n).copied();
    let own = ["DTSTART", "DTEND", "DURATION", "RRULE", "RDATE", "EXDATE", "RECURRENCE-ID"];
    if let Some(l) = lines.iter().find(|l| !own.contains(&l.name.as_str()) && !KEPT.contains(&l.name.as_str())) {
        return Err(not_kept(&l.name));
    }
    if ["RDATE", "EXDATE", "RECURRENCE-ID"].iter().any(|n| get(n).is_some()) || lines.iter().filter(|l| l.name == "RRULE").count() != 1 {
        return Err(NOT_WEEKLY.into());
    }
    let Some(rule) = get("RRULE") else { return Err(NOT_WEEKLY.into()) };
    let parts: Vec<(String, String)> = rule
        .value
        .split(';')
        .filter_map(|p| p.split_once('=').map(|(k, v)| (k.trim().to_ascii_uppercase(), v.trim().to_ascii_uppercase())))
        .collect();
    let part = |k: &str| parts.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
    // Every week, on some weekdays, for good: FREQ, BYDAY, WKST and an INTERVAL of 1 alone.
    let plain = parts.iter().all(|(k, v)| matches!(k.as_str(), "FREQ" | "BYDAY" | "WKST") || (k == "INTERVAL" && v == "1"));
    if part("FREQ") != Some("WEEKLY") || !plain {
        return Err(NOT_WEEKLY.into());
    }
    let Some(dtstart) = get("DTSTART") else { return Err(NOT_WEEKLY.into()) };
    let Some((t, false, utc)) = date_time(&dtstart.value) else { return Err(NOT_WEEKLY.into()) };
    let Some(zone) = zone_of(dtstart, utc)? else { return Err("its work time is in no time zone".into()) };
    let length = match get("DTEND") {
        Some(l) => {
            let Some((end, false, end_utc)) = date_time(&l.value) else { return Err(NOT_WEEKLY.into()) };
            // Each in its own zone (a UTC end to a start in a zone, say), as instants.
            let end_zone = zone_of(l, end_utc)?.unwrap_or(zone);
            end_zone.to_utc(end) - zone.to_utc(t)
        }
        None => match get("DURATION").and_then(|l| duration(&l.value)) {
            Some(d) => d,
            None => return Err(NOT_WEEKLY.into()),
        },
    };
    let start = t.rem_euclid(86_400) / 60;
    let end = start + length / 60;
    if end > i64::from(DAY_MINUTES) {
        return Err(PAST_MIDNIGHT.into());
    }
    let (Ok(start), Ok(end)) = (u16::try_from(start), u16::try_from(end)) else { return Err(NOT_WEEKLY.into()) };
    if end <= start {
        return Err(NOT_WEEKLY.into());
    }
    let mut days: Vec<u32> = match part("BYDAY") {
        // Plain weekdays: a numbered one (`1MO`) isn't every week.
        Some(list) => list.split(',').map(|d| weekday_code(d.trim()).ok_or_else(|| NOT_WEEKLY.to_string())).collect::<Result<_, _>>()?,
        None => vec![crate::dates::weekday_index(t.div_euclid(86_400))],
    };
    days.sort_unstable();
    days.dedup();
    Ok(Available { days, start, end, zone })
}

/// A `calendar-availability` value for `work`: its zone's definition, and one `AVAILABLE` for
/// each set of hours, repeating every week on its days, as Nextcloud writes them. A zone not
/// known by name is written as its offset `now`.
pub fn write_availability(work: &WorkHours, uid: &str, now: i64) -> String {
    let zone = work.zone.name.as_deref().and_then(Zone::named).unwrap_or_else(|| {
        let offset = i32::try_from(work.zone.offset_at(now)).unwrap_or(0);
        if offset == 0 { Zone::UTC } else { Zone::Fixed(offset) }
    });
    let id = zone.id();
    let utc = zone == Zone::UTC;
    let year = civil_from_days(now.div_euclid(86_400)).0;
    let uid = uid.replace(['\r', '\n'], "");
    let mut out = vec!["BEGIN:VCALENDAR".to_string(), "VERSION:2.0".into(), "PRODID:-//MailCraft//EN".into()];
    if !utc {
        out.extend(zone_definition(&id, zone, year));
    }
    out.push("BEGIN:VAVAILABILITY".into());
    out.push(format!("UID:{uid}"));
    out.push(format!("DTSTAMP:{}", stamp(now)));
    let codes = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"];
    let at = |day: i64, minutes: u16| {
        let t = day * 86_400 + i64::from(minutes.min(DAY_MINUTES)) * 60;
        if utc { format!(":{}", stamp(t)) } else { format!(";TZID={}:{}", tzid_param(&id), local_stamp(t)) }
    };
    for (i, p) in work.periods.iter().filter(|p| p.days & 0x7f != 0 && p.start < p.end).enumerate() {
        let days: Vec<u32> = (0..7).filter(|d| p.works_on(*d)).collect();
        let Some(first) = days.first() else { continue };
        let byday: Vec<&str> = days.iter().filter_map(|d| usize::try_from(*d).ok().and_then(|d| codes.get(d)).copied()).collect();
        let day = MONDAY + i64::from(*first);
        out.push("BEGIN:AVAILABLE".into());
        out.push(format!("UID:{uid}-{i}"));
        out.push(format!("DTSTAMP:{}", stamp(now)));
        out.push(format!("DTSTART{}", at(day, p.start)));
        out.push(format!("DTEND{}", at(day, p.end)));
        out.push(format!("RRULE:FREQ=WEEKLY;BYDAY={}", byday.join(",")));
        out.push("END:AVAILABLE".into());
    }
    out.push("END:VAVAILABILITY".into());
    out.push("END:VCALENDAR".into());
    let mut text = String::new();
    for l in out {
        fold(&l, &mut text);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-12-10, 00:00 UTC.
    const NOW: i64 = 1_796_860_800;

    fn hours(p: &[WorkPeriod]) -> Vec<(u8, u16, u16)> {
        p.iter().map(|p| (p.days, p.start / 60, p.end / 60)).collect()
    }

    /// As Nextcloud 31's Availability settings wrote it: no VERSION, no DTSTAMP, its start on a
    /// day not in its rule (today).
    const NEXTCLOUD: &str = "BEGIN:VCALENDAR\nPRODID:Nextcloud DAV app\nBEGIN:VTIMEZONE\nTZID:Asia/Dhaka\nBEGIN:STANDARD\nTZNAME:+06\n\
TZOFFSETFROM:+0600\nTZOFFSETTO:+0600\nDTSTART:19700101T000000\nEND:STANDARD\nEND:VTIMEZONE\nBEGIN:VAVAILABILITY\nBEGIN:AVAILABLE\n\
DTSTART;TZID=Asia/Dhaka:20261210T090000\nDTEND;TZID=Asia/Dhaka:20261210T170000\nUID:f5d5bf0e\nRRULE:FREQ=WEEKLY;BYDAY=MO,FR\n\
END:AVAILABLE\nEND:VAVAILABILITY\nEND:VCALENDAR";

    #[test]
    fn a_servers_week_is_read() {
        let h = read_availability(NEXTCLOUD, NOW).unwrap().unwrap();
        assert_eq!(hours(&h.periods), [(0b001_0001, 9, 17)]);
        assert_eq!(h.zone.name.as_deref(), Some("Asia/Dhaka"));
        assert_eq!(h.zone.offset_at(NOW), 6 * 3600);
        // As Stalwart keeps one: its UIDs and stamps, a day of its own hours, a time's length,
        // times in UTC.
        let stalwart = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VAVAILABILITY\r\nUID:working-hours-2\r\nDTSTAMP:20240101T000000Z\r\n\
BUSYTYPE:BUSY-UNAVAILABLE\r\nBEGIN:AVAILABLE\r\nUID:working-hours-2-0\r\nDTSTAMP:20240101T000000Z\r\nDTSTART:20240101T090000Z\r\n\
DURATION:PT8H\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH\r\nEND:AVAILABLE\r\n\
BEGIN:AVAILABLE\r\nDTSTART:20240105T080000Z\r\nDTEND:20240105T130000Z\r\nRRULE:FREQ=WEEKLY\r\nEND:AVAILABLE\r\n\
END:VAVAILABILITY\r\nEND:VCALENDAR\r\n";
        let h = read_availability(stalwart, NOW).unwrap().unwrap();
        assert_eq!(hours(&h.periods), [(0b000_1111, 9, 17), (0b001_0000, 8, 13)], "Friday from its start's day");
        assert_eq!(h.zone.offset_at(NOW), 0);
        assert_eq!(availability_uid(stalwart).as_deref(), Some("working-hours-2"), "its own, not a time's");
        assert_eq!(availability_uid(NEXTCLOUD), None);
    }

    /// Review: what a write would lose is left as it is. Two times on one day (a lunch break)
    /// aren't one span from the first's start to the second's end; a calendar holding anything
    /// besides is not "none"; a time's summary or place, the availability's own description, a
    /// server's own property; a value too long to read whole.
    #[test]
    fn what_a_write_would_lose_is_left_as_it_is() {
        let cal = |inside: &str, outside: &str| format!("BEGIN:VCALENDAR\n{outside}BEGIN:VAVAILABILITY\n{inside}END:VAVAILABILITY\nEND:VCALENDAR\n");
        let time = |extra: &str, start: &str, end: &str| {
            format!("BEGIN:AVAILABLE\nDTSTART:20240101T{start}00Z\nDTEND:20240101T{end}00Z\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU\n{extra}END:AVAILABLE\n")
        };
        let day = time("", "0900", "1700");
        assert!(read_availability(&cal(&day, ""), NOW).unwrap().is_some());
        let kept = |text: &str| read_availability(text, NOW).expect_err(text);
        let lunch = format!("{}{}", time("", "0900", "1200"), time("", "1300", "1700"));
        assert!(kept(&cal(&lunch, "")).contains("two times on one day"));
        // A calendar with an event in it, beside the availability or instead of it.
        let event = "BEGIN:VEVENT\nUID:e\nDTSTART:20240101T090000Z\nEND:VEVENT\n";
        assert!(kept(&cal(&day, event)).contains("VEVENT"));
        assert!(kept(&format!("BEGIN:VCALENDAR\n{event}END:VCALENDAR\n")).contains("VEVENT"));
        let zone_alone = "BEGIN:VCALENDAR\nBEGIN:VTIMEZONE\nTZID:UTC\nBEGIN:STANDARD\nTZOFFSETFROM:+0000\nTZOFFSETTO:+0000\n\
DTSTART:19700101T000000\nEND:STANDARD\nEND:VTIMEZONE\nEND:VCALENDAR\n";
        assert_eq!(read_availability(zone_alone, NOW), Ok(None), "nothing but a zone's definition");
        for extra in ["SUMMARY:Office\n", "LOCATION:Head office\n", "X-SERVER-OWN:1\n"] {
            assert!(kept(&cal(&time(extra, "0900", "1700"), "")).contains("wouldn't keep"), "{extra}");
        }
        assert!(kept(&cal(&format!("SUMMARY:Office hours\n{day}"), "")).contains("SUMMARY"));
        assert!(read_availability(&cal(&format!("UID:u\nSEQUENCE:2\n{day}"), ""), NOW).unwrap().is_some());
        // Longer than is read: an error, not the part before the limit.
        let long = cal(&day, &format!("X-PAD:{}\n", "a".repeat(MAX_INPUT)));
        assert!(kept(&long).contains("too long"));
    }

    /// Only an empty value is "none": anything MailCraft can't hold as a work week is said, so
    /// the server's (a holiday blocked out, say) is left as it is, never written over.
    #[test]
    fn what_isnt_a_week_is_left_as_it_is() {
        let cal = |available: &str| format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{available}END:VAVAILABILITY\nEND:VCALENDAR\n");
        let one = |rule: &str, start: &str| format!("BEGIN:AVAILABLE\nDTSTART{start}\nDTEND{}\n{rule}END:AVAILABLE\n", start.replace("09", "17"));
        let utc = ":20240101T090000Z";
        let weekly = "RRULE:FREQ=WEEKLY\n";
        assert_eq!(read_availability("", NOW), Ok(None));
        assert_eq!(read_availability(" \r\n", NOW), Ok(None));
        assert_eq!(read_availability("BEGIN:VCALENDAR\nEND:VCALENDAR\n", NOW), Ok(None), "a calendar with none");
        let kept = |text: &str| read_availability(text, NOW).expect_err(text);
        // Unavailable all week, a holiday, every other week, ones that end, a numbered weekday,
        // more rules than one, a day's exceptions.
        assert!(kept(&cal("")).contains("no working hours"));
        for rule in [
            "",
            "RRULE:FREQ=WEEKLY;INTERVAL=2\n",
            "RRULE:FREQ=WEEKLY;COUNT=3\n",
            "RRULE:FREQ=WEEKLY;UNTIL=20250101T000000Z\n",
            "RRULE:FREQ=DAILY\n",
            "RRULE:FREQ=WEEKLY;BYDAY=1MO\n",
            "RRULE:FREQ=WEEKLY;BYDAY=XX\n",
            "RRULE:FREQ=WEEKLY;BYHOUR=9\n",
            "RRULE:FREQ=WEEKLY\nRRULE:FREQ=WEEKLY;BYDAY=TU\n",
            "RRULE:FREQ=WEEKLY\nEXDATE:20240108T090000Z\n",
        ] {
            assert!(kept(&cal(&one(rule, utc))).contains("aren't every week"), "{rule}");
        }
        // A week with a holiday blocked out beside it.
        let holiday = format!("{}BEGIN:AVAILABLE\nDTSTART:20261224T000000Z\nDTEND:20261227T000000Z\nEND:AVAILABLE\n", one(weekly, utc));
        assert!(kept(&cal(&holiday)).contains("aren't every week"));
        // Bounded in time, or in several parts (by priority), or not a calendar at all.
        let bounded =
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\nDTSTART:20270101T000000Z\n{}END:VAVAILABILITY\nEND:VCALENDAR\n", one(weekly, utc));
        assert!(kept(&bounded).contains("until a date"));
        let part = |p: u8| format!("BEGIN:VAVAILABILITY\nPRIORITY:{p}\n{}END:VAVAILABILITY\n", one(weekly, utc));
        assert!(kept(&format!("BEGIN:VCALENDAR\n{}{}END:VCALENDAR\n", part(1), part(2))).contains("several parts"));
        assert!(kept("not a calendar").contains("isn't a calendar"));
        assert!(kept(&cal("BEGIN:AVAILABLE\nDTSTART:x\nRRULE:FREQ=WEEKLY\nEND:AVAILABLE\n")).contains("aren't every week"));
        // Times it can't place.
        assert!(kept(&cal(&one(weekly, ";TZID=Mars/Olympus:20240101T090000"))).contains("Mars/Olympus"));
        assert!(kept(&cal(&one(weekly, ":20240101T090000"))).contains("no time zone"), "floating");
    }

    /// A value cut short (a time opened and never closed, text cut at the input limit) isn't
    /// read as the times before the cut: that would write over the rest.
    #[test]
    fn a_value_cut_short_is_left_as_it_is() {
        let monday = "BEGIN:AVAILABLE\nDTSTART:20240101T090000Z\nDTEND:20240101T170000Z\nRRULE:FREQ=WEEKLY;BYDAY=MO\nEND:AVAILABLE\n";
        let open = "BEGIN:AVAILABLE\nDTSTART:20240102T090000Z\nDTEND:20240102T170000Z\nRRULE:FREQ=WEEKLY;BYDAY=TU\n";
        let whole = format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}END:VAVAILABILITY\nEND:VCALENDAR\n");
        assert!(read_availability(&whole, NOW).unwrap().is_some());
        for cut in [
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}{open}"),
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}{open}END:VAVAILABILITY\nEND:VCALENDAR\n"),
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}{open}END:VCALENDAR\n"),
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}{open}{monday}END:VAVAILABILITY\nEND:VCALENDAR\n"),
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}"),
            format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{monday}END:AVAILABLE\nEND:VAVAILABILITY\nEND:VCALENDAR\n"),
        ] {
            assert!(read_availability(&cut, NOW).expect_err(&cut).contains("cut short"), "{cut}");
        }
    }

    /// Time outside the hours marked other than unavailable (tentative, say) isn't dropped by
    /// a write: the value is left as it is.
    #[test]
    fn time_outside_marked_otherwise_is_left_as_it_is() {
        let with = |busy: &str| {
            format!(
                "BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{busy}BEGIN:AVAILABLE\nDTSTART:20240101T090000Z\nDTEND:20240101T170000Z\n\
RRULE:FREQ=WEEKLY\nEND:AVAILABLE\nEND:VAVAILABILITY\nEND:VCALENDAR\n"
            )
        };
        assert!(read_availability(&with(""), NOW).unwrap().is_some());
        assert!(read_availability(&with("BUSYTYPE:BUSY-UNAVAILABLE\n"), NOW).unwrap().is_some());
        assert!(read_availability(&with("BUSYTYPE:BUSY-TENTATIVE\n"), NOW).unwrap_err().contains("busy-tentative"));
        assert!(read_availability(&with("BUSYTYPE:BUSY\n"), NOW).unwrap_err().contains("busy"));
    }

    /// Review: the calendar's own properties (a METHOD, a calendar's name, a server's own) aren't
    /// dropped by a write: the value is left as it is. Its version, maker and calendar system
    /// are written again.
    #[test]
    fn the_calendars_own_properties_are_left_as_they_are() {
        let with = |props: &str| {
            format!(
                "BEGIN:VCALENDAR\n{props}BEGIN:VAVAILABILITY\nBEGIN:AVAILABLE\nDTSTART:20240101T090000Z\nDTEND:20240101T170000Z\n\
RRULE:FREQ=WEEKLY\nEND:AVAILABLE\nEND:VAVAILABILITY\nEND:VCALENDAR\n"
            )
        };
        assert!(read_availability(&with("VERSION:2.0\nPRODID:-//x//EN\nCALSCALE:GREGORIAN\n"), NOW).unwrap().is_some());
        for prop in ["METHOD:PUBLISH\n", "X-WR-CALNAME:Work\n", "X-SERVER-OWN:1\n"] {
            assert!(read_availability(&with(prop), NOW).unwrap_err().contains("wouldn't keep"), "{prop}");
        }
        // After the availability, too.
        let after = with("").replace("END:VAVAILABILITY\n", "END:VAVAILABILITY\nX-WR-CALNAME:Work\n");
        assert!(read_availability(&after, NOW).unwrap_err().contains("X-WR-CALNAME"));
    }

    /// Review: a work time read on 31 December and again on 1 January is the same one, though
    /// its zone's changes of clocks are worked out for each year (Mexico City's summer time ended
    /// with 2022): compared as its zone's name.
    #[test]
    fn a_work_time_read_across_new_year_is_the_same() {
        let text = "BEGIN:VCALENDAR\r\nBEGIN:VAVAILABILITY\r\nBEGIN:AVAILABLE\r\nDTSTART;TZID=America/Mexico_City:20240101T090000\r\n\
DTEND;TZID=America/Mexico_City:20240101T170000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY\r\nEND:VCALENDAR\r\n";
        // 31 December 2022 and 1 January 2023, at noon UTC.
        let read = |t: i64| read_availability(text, t).unwrap().unwrap();
        let (before, after) = (read(1_672_488_000), read(1_672_574_400));
        assert_ne!(before.zone, after.zone, "each year's clocks");
        assert!(after.same(&before));
        assert!(!after.same(&WorkHours { periods: vec![], ..before.clone() }));
        // A zone known by its offsets alone: as they are.
        let bare = |bias: i32| WorkHours { periods: before.periods.clone(), zone: WorkZone { bias, ..Default::default() } };
        assert!(bare(60).same(&bare(60)) && !bare(60).same(&bare(120)));
    }

    /// Hours past midnight in the zone they're kept in (Sydney's 09:00 to 17:00 kept in UTC, as
    /// Stalwart may: 23:00 to 07:00) aren't cut at midnight to a Sunday hour: left as they are.
    /// Nor are two times whose zones put one past midnight in the other's.
    #[test]
    fn hours_past_midnight_are_left_as_they_are() {
        let cal = |available: &str| format!("BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\n{available}END:VAVAILABILITY\nEND:VCALENDAR\n");
        let sydney = "BEGIN:AVAILABLE\nDTSTART:20240107T230000Z\nDTEND:20240108T070000Z\nRRULE:FREQ=WEEKLY;BYDAY=SU,MO,TU,WE,TH\nEND:AVAILABLE\n";
        assert!(read_availability(&cal(sydney), NOW).unwrap_err().contains("past midnight"));
        let lasting = "BEGIN:AVAILABLE\nDTSTART:20240101T230000Z\nDURATION:PT5H\nRRULE:FREQ=WEEKLY\nEND:AVAILABLE\n";
        assert!(read_availability(&cal(lasting), NOW).unwrap_err().contains("past midnight"));
        let two = "BEGIN:AVAILABLE\nDTSTART:20240101T090000Z\nDTEND:20240101T170000Z\nRRULE:FREQ=WEEKLY\nEND:AVAILABLE\n\
BEGIN:AVAILABLE\nDTSTART;TZID=Australia/Sydney:20240102T090000\nDTEND;TZID=Australia/Sydney:20240102T170000\nRRULE:FREQ=WEEKLY\nEND:AVAILABLE\n";
        assert!(read_availability(&cal(two), NOW).unwrap_err().contains("past midnight"));
    }

    /// An end in UTC to a start in a zone: as long as the instants between them, not the clock
    /// times' difference.
    #[test]
    fn an_end_in_another_zone_is_taken_as_the_instant_it_is() {
        let text = "BEGIN:VCALENDAR\nBEGIN:VAVAILABILITY\nBEGIN:AVAILABLE\nDTSTART;TZID=Europe/Berlin:20240101T090000\n\
DTEND:20240101T160000Z\nRRULE:FREQ=WEEKLY;BYDAY=MO\nEND:AVAILABLE\nEND:VAVAILABILITY\nEND:VCALENDAR\n";
        let h = read_availability(text, NOW).unwrap().unwrap();
        assert_eq!(hours(&h.periods), [(1, 9, 17)], "16:00 UTC is 17:00 in Berlin in January");
    }

    #[test]
    fn a_week_written_reads_back_as_itself() {
        let berlin = Zone::named("Europe/Berlin").unwrap();
        let work = WorkHours {
            periods: vec![
                WorkPeriod { days: 0b000_1111, start: 8 * 60, end: 17 * 60 },
                WorkPeriod { days: 0b001_0000, start: 9 * 60, end: 13 * 60 + 30 },
            ],
            zone: work_zone(berlin, 2026),
        };
        let text = write_availability(&work, "mailcraft-work-time", NOW);
        assert!(text.contains("BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\n"), "{text}");
        assert!(
            text.contains(
                "DTSTART;TZID=Europe/Berlin:20240101T080000\r\nDTEND;TZID=Europe/Berlin:20240101T170000\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE,TH\r\n"
            ),
            "{text}"
        );
        assert!(
            text.contains("DTSTART;TZID=Europe/Berlin:20240105T090000\r\nDTEND;TZID=Europe/Berlin:20240105T133000\r\nRRULE:FREQ=WEEKLY;BYDAY=FR\r\n"),
            "{text}"
        );
        assert_eq!(read_availability(&text, NOW), Ok(Some(work.clone())));
        // A zone by its Windows name (as Exchange's) is written by its IANA one; one known by
        // its offsets alone, as that offset.
        let windows = WorkHours { zone: WorkZone::of_zone(&berlin, 2026), ..work.clone() };
        assert!(write_availability(&windows, "u", NOW).contains("TZID=Europe/Berlin:"));
        let bare = WorkHours { zone: WorkZone { bias: -330, ..Default::default() }, ..work.clone() };
        let text = write_availability(&bare, "u", NOW);
        assert!(text.contains("DTSTART;TZID=+0530:20240101T080000"), "{text}");
        assert_eq!(read_availability(&text, NOW).unwrap().unwrap().periods, work.periods);
        let utc = WorkHours { zone: WorkZone::default(), ..work };
        let text = write_availability(&utc, "u", NOW);
        assert!(text.contains("DTSTART:20240101T080000Z\r\n") && !text.contains("VTIMEZONE"), "{text}");
    }
}
