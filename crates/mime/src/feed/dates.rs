//! When an item was published, as feeds write it: RFC 822's dates (`Tue, 10 Jun 2003 04:00:00
//! GMT`) and the W3C's (`2003-12-13T18:30:02+01:00`), and the many near misses of both.

use mailcraft_model::dates::{days_from_civil, month_len};

const MONTHS: [&str; 12] = ["jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec"];

/// A date as Unix seconds; `None` when it isn't one this reads, or is before 1970.
pub(super) fn parse(s: &str) -> Option<i64> {
    let s = s.trim();
    // Longer than any date is written.
    if s.len() > 80 {
        return None;
    }
    iso(s).or_else(|| words(s)).filter(|t| *t > 0)
}

fn number(s: &str) -> Option<i64> {
    (!s.is_empty() && s.len() <= 4 && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse().ok()).flatten()
}

fn moment(year: i64, month: i64, day: i64, seconds: i64, zone: i64) -> Option<i64> {
    let month = u32::try_from(month).ok().filter(|m| (1..=12).contains(m))?;
    if !(1..=9999).contains(&year) || day < 1 || day > month_len(year, month) {
        return None;
    }
    Some(days_from_civil(year, month, u32::try_from(day).ok()?) * 86_400 + seconds - zone)
}

/// `hh:mm`, `hh:mm:ss` or `hh:mm:ss.fff`, in seconds (a leap second is the one before it, and
/// 24:00 the day's end).
fn clock(s: &str) -> Option<i64> {
    let mut parts = s.split(':');
    let hour = number(parts.next()?)?;
    let minute = number(parts.next()?)?;
    let second = match parts.next() {
        Some(p) => number(p.split(['.', ',']).next()?)?,
        None => 0,
    };
    (parts.next().is_none() && hour <= 24 && minute < 60 && second <= 60).then(|| hour * 3600 + minute * 60 + second.min(59))
}

/// A zone as an offset from UTC in seconds: `+01:00`, `-0800`, `+01`, `Z`, or one of the names
/// RFC 822 gives and a few feeds use; `None` when it's none of them.
fn zone(s: &str) -> Option<i64> {
    let signed = |sign: i64, rest: &str| {
        let digits: String = rest.chars().filter(|c| *c != ':').collect();
        let hours = number(digits.get(..2)?)?;
        // (`+01` has none; what isn't a number makes it no zone.)
        let minutes = digits.get(2..).filter(|m| !m.is_empty()).map_or(Some(0), |m| number(m.get(..2)?))?;
        (hours <= 14 && minutes <= 59).then_some(sign * (hours * 3600 + minutes * 60))
    };
    if let Some(rest) = s.strip_prefix('+') {
        return signed(1, rest);
    }
    if let Some(rest) = s.strip_prefix(['-', '\u{2212}']) {
        return signed(-1, rest);
    }
    let hours = match s.to_ascii_uppercase().as_str() {
        "UT" | "UTC" | "GMT" | "Z" => 0,
        "EDT" => -4,
        "EST" | "CDT" => -5,
        "CST" | "MDT" => -6,
        "MST" | "PDT" => -7,
        "PST" => -8,
        "BST" | "CET" | "WEST" => 1,
        "CEST" | "EET" => 2,
        "EEST" | "MSK" => 3,
        "JST" | "KST" => 9,
        _ => return None,
    };
    Some(hours * 3600)
}

/// `2003`, `2003-12`, `2003-12-13`, and with a time after `T` or a space.
fn iso(s: &str) -> Option<i64> {
    let (date, time) = s.split_once(['T', 't', ' ']).unwrap_or((s, ""));
    let mut parts = date.split('-');
    let year = number(parts.next().filter(|y| y.len() == 4)?)?;
    let month = parts.next().map_or(Some(1), number)?;
    let day = parts.next().map_or(Some(1), number)?;
    if parts.next().is_some() {
        return None;
    }
    let time = time.trim();
    let end = time.find(|c: char| !(c.is_ascii_digit() || matches!(c, ':' | '.' | ','))).unwrap_or(time.len());
    let (hms, tz) = time.split_at(end);
    let seconds = if hms.is_empty() { 0 } else { clock(hms)? };
    moment(year, month, day, seconds, zone(tz.trim()).unwrap_or(0))
}

/// A date in words, its parts in any order: a month's name, a day, a year, a time and a zone.
fn words(s: &str) -> Option<i64> {
    // The day of the week goes unread, before it's taken for a month (`Mar,` is a Tuesday in French).
    let s = s.split_once(',').filter(|(d, _)| d.chars().all(char::is_alphabetic)).map_or(s, |(_, rest)| rest);
    let (mut day, mut month, mut year, mut seconds) = (None, None, None, 0);
    let signs = ['+', '-', '\u{2212}'];
    // The first of each: one written against the time, an offset in numbers, a name; and those of
    // a comment (`+0000 (EST)`, `EST (GMT+0100)`), which count only where there's no other.
    let mut beside_time = None;
    let (mut in_numbers, mut named) = ([None; 2], [None; 2]);
    // (Each word, and 1 within brackets.)
    let mut depth = 0usize;
    let parts = s.split_inclusive(['(', ')']).map(|part| {
        let within = usize::from(depth > 0);
        depth = if part.ends_with('(') { depth + 1 } else { depth.saturating_sub(usize::from(part.ends_with(')'))) };
        (part, within)
    });
    let split = |c: char| c.is_whitespace() || matches!(c, ',' | '(' | ')');
    for (w, within) in parts.flat_map(|(part, within)| part.split(split).map(move |w| (w, within))).filter(|(w, _)| !w.is_empty()) {
        // `GMT+0100`, as JavaScript writes a date, is the offset.
        let w = ["GMT", "UTC"].iter().find_map(|z| w.strip_prefix(z)).filter(|rest| rest.starts_with(signs)).unwrap_or(w);
        if w.contains(':') && !w.starts_with(signs) {
            // A zone may follow with no space: `04:00:00+0100`.
            let (time, tz) = w.split_at(w.find(['+', '-', '\u{2212}', 'Z']).unwrap_or(w.len()));
            seconds = clock(time)?;
            if !tz.is_empty() {
                beside_time = beside_time.or_else(|| zone(tz));
            }
        } else if let Some(n) = number(w) {
            match (day, year) {
                (None, _) if w.len() <= 2 => day = Some(n),
                (_, None) if w.len() == 4 => year = Some(n),
                // Two digits, as RFC 822 had them (RFC 2822 4.3).
                (_, None) if w.len() == 2 => year = Some(if n < 50 { 2000 + n } else { 1900 + n }),
                _ => return None,
            }
        } else if let Some(m) = w.get(..3).and_then(|m| MONTHS.iter().position(|k| k.eq_ignore_ascii_case(m))).filter(|_| month.is_none()) {
            month = i64::try_from(m + 1).ok();
        } else if day.is_some() && month.is_some() {
            // `PM` after a time of twelve hours; else a zone.
            match w.to_ascii_uppercase().as_str() {
                "PM" if seconds < 12 * 3600 => seconds += 12 * 3600,
                "AM" if seconds >= 12 * 3600 => seconds -= 12 * 3600,
                "AM" | "PM" => {}
                _ => {
                    let of = if w.starts_with(signs) { &mut in_numbers } else { &mut named };
                    if let Some(first) = of.get_mut(within) {
                        *first = first.or_else(|| zone(w));
                    }
                }
            }
        } else if let Some((d, rest)) = w.split_once('-') {
            // `10-Jun-2003`.
            let (m, y) = rest.split_once('-')?;
            day = number(d);
            month = MONTHS.iter().position(|k| m.get(..3).is_some_and(|m| k.eq_ignore_ascii_case(m))).and_then(|m| i64::try_from(m + 1).ok());
            year = number(y).map(|n| if y.len() == 2 { if n < 50 { 2000 + n } else { 1900 + n } } else { n });
        }
    }
    let ([number, number_within], [name, name_within]) = (in_numbers, named);
    moment(year?, month?, day?, seconds, beside_time.or(number).or(name).or(number_within).or(name_within).unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn dates_are_read_as_feeds_write_them() {
        for (s, t) in [
            ("Tue, 10 Jun 2003 04:00:00 GMT", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 +0100", 1_055_214_000),
            ("Tue, 10 Jun 2003 04:00:00 +0000 (EST)", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00+0000 (EST)", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 GMT (EST)", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 (GMT) -0800", 1_055_246_400),
            ("Tue, 10 Jun 2003 04:00:00 (EST) +00:00", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00+0000 (-0800)", 1_055_217_600),
            ("Tue, 10 Jun 2003 (EST) 04:00:00Z", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 (EST) +01:xx", 1_055_235_600),
            ("Tue, 10 Jun 2003 04:00:00 EST (GMT+0100)", 1_055_235_600),
            ("Tue, 10 Jun 2003 04:00:00 (GMT+0100) EST", 1_055_235_600),
            ("Tue, 10 Jun 2003 04:00:00 (near (EST)) GMT", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 (near (Leeds) -0800) GMT", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00 (EST, or GMT+0100)", 1_055_214_000),
            ("Tue, 10 Jun 2003 04:00:00 (EST)", 1_055_235_600),
            ("Tue, 10 Jun 2003 04:00:00 )) EST (GMT", 1_055_235_600),
            ("Tue, 10 Jun 2003 04:00:00 +01", 1_055_214_000),
            ("Tue Jun 10 2003 04:00:00 GMT+0100 (British Summer Time)", 1_055_214_000),
            ("Tue, 10 Jun 2003 04:00:00 GMT+01:00", 1_055_214_000),
            ("Tue, 10 Jun 2003 04:00:00 UTC-0800", 1_055_246_400),
            ("Tue, 10 June 2003 04:00:00 EST", 1_055_235_600),
            ("10 Jun 03 04:00 Z", 1_055_217_600),
            ("Tuesday, 10 Jun 2003 4:00:00 AM GMT", 1_055_217_600),
            ("Jun 10, 2003 4:00 PM", 1_055_260_800),
            ("Tue Jun 10 04:00:00 2003", 1_055_217_600),
            ("Tue, 10 Jun 2003", 1_055_203_200),
            ("10-Jun-2003 04:00:00", 1_055_217_600),
            ("Tue, 10 Jun 2003 04:00:00+0100", 1_055_214_000),
            ("Mar, 10 Jun 2003 04:00:00 GMT", 1_055_217_600),
            ("2003-06-10T04:00:00Z", 1_055_217_600),
            ("2003-06-10T04:00:00.250+01:00", 1_055_214_000),
            ("2003-06-10T04:00-08:00", 1_055_246_400),
            ("2003-06-10 04:00:00", 1_055_217_600),
            ("2003-06-10 04:00:00 +0100", 1_055_214_000),
            ("2003-06-10", 1_055_203_200),
            ("2003-06", 1_054_425_600),
            (" 2003-06-10T04:00:60Z ", 1_055_217_659),
        ] {
            assert_eq!(parse(s).unwrap_or(0), t, "{s}");
        }
    }

    #[test]
    fn what_is_no_date_is_none() {
        for s in [
            "",
            "yesterday",
            "0000-00-00T00:00:00Z",
            "31 Feb 2020",
            "99 99 9999",
            "2003-13-01",
            "1 Jan 1960",
            "10:99",
            "- - -",
            "é é é",
            "2003-06-10T99:00",
        ] {
            assert_eq!(parse(s), None, "{s}");
        }
    }
}
