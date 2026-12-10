//! When someone works (issue #185): their working days and hours, in their own time zone, as
//! Outlook's Work time keeps them and Exchange's availability service gives them for a colleague;
//! and the spans of a window they work in, to shade the hours they don't.

use serde::{Deserialize, Serialize};

use crate::dates::{civil_from_days, days_from_civil, month_len, weekday_index};

const DAY: i64 = 86_400;
/// The most days a window is looked through.
const DAYS_MAX: i64 = 400;
/// The most working periods kept of someone's week.
pub const PERIODS_MAX: usize = 14;

/// The days of the week, Monday first, as `WorkPeriod::days` holds them (bit 0 Monday … bit 6
/// Sunday).
pub const MONDAY_TO_FRIDAY: u8 = 0b001_1111;

/// Some days of the week worked between two times of the day (minutes since midnight, in the
/// worker's zone).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkPeriod {
    /// Bit 0 Monday … bit 6 Sunday.
    pub days: u8,
    pub start: u16,
    pub end: u16,
}

impl Default for WorkPeriod {
    /// Monday to Friday, 08:00 to 17:00, as Outlook starts.
    fn default() -> WorkPeriod {
        WorkPeriod { days: MONDAY_TO_FRIDAY, start: 8 * 60, end: 17 * 60 }
    }
}

impl WorkPeriod {
    /// Whether it's worked on a weekday (0 Monday … 6 Sunday).
    pub fn works_on(&self, weekday: u32) -> bool {
        weekday < 7 && self.days & (1 << weekday) != 0
    }

    /// Whether it's worked on the local `day` (days since 1970-01-01).
    pub fn works(&self, day: i64) -> bool {
        self.works_on(weekday_index(day))
    }
}

/// Where `periods` are worked between `from` and `to` (Unix seconds), each day's span apart, in
/// order: a local day's start and end placed by `offset_at` (seconds east of UTC at an instant).
/// A period that ends before it starts is none; one window is looked through for a year at most.
pub fn work_spans(periods: &[WorkPeriod], from: i64, to: i64, offset_at: impl Fn(i64) -> i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    if to <= from {
        return out;
    }
    let first = (from + offset_at(from)).div_euclid(DAY) - 1;
    let last = (to + offset_at(to)).div_euclid(DAY) + 1;
    for day in first..=last.min(first.saturating_add(DAYS_MAX)) {
        for p in periods.iter().filter(|p| p.works(day) && p.end > p.start) {
            let local = |m: u16| day.saturating_mul(DAY).saturating_add(i64::from(m) * 60);
            let (a, b) = (local(p.start), local(p.end));
            let (a, b) = (a - offset_at(a - offset_at(a)), b - offset_at(b - offset_at(b)));
            let (a, b) = (a.max(from), b.min(to));
            if a < b {
                out.push((a, b));
            }
        }
    }
    out.sort_unstable();
    out
}

/// Where two lists of spans (each in order, apart) both are: when two people both work.
pub fn overlap(a: &[(i64, i64)], b: &[(i64, i64)]) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while let (Some(x), Some(y)) = (a.get(i), b.get(j)) {
        let (from, to) = (x.0.max(y.0), x.1.min(y.1));
        if from < to {
            out.push((from, to));
        }
        if x.1 < y.1 { i += 1 } else { j += 1 }
    }
    out
}

/// Spans in order, those that overlap or touch made one: when anyone is busy.
pub fn merged(mut spans: Vec<(i64, i64)>) -> Vec<(i64, i64)> {
    spans.retain(|(a, b)| a < b);
    spans.sort_unstable();
    let mut out: Vec<(i64, i64)> = Vec::with_capacity(spans.len());
    for (a, b) in spans {
        match out.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}

/// What of `from` to `to` lies outside the spans (in order, apart): the hours not worked.
pub fn outside(spans: &[(i64, i64)], from: i64, to: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut at = from;
    for (a, b) in spans.iter().copied() {
        if a > at {
            out.push((at, a.min(to)));
        }
        at = at.max(b);
        if at >= to {
            break;
        }
    }
    if at < to {
        out.push((at, to));
    }
    out.retain(|(a, b)| a < b);
    out
}

/// A change of clocks in a zone, as Exchange writes one (`SerializableTimeZone`'s `StandardTime`
/// or `DaylightTime`): the bias it adds, and when it comes each year, in local time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClockChange {
    /// Minutes added to the zone's bias while it holds.
    pub bias: i32,
    /// 1 to 12.
    pub month: u32,
    /// Which of the month's `weekday`s: 1 to 4, or 5 for its last.
    pub order: u32,
    /// 0 Monday … 6 Sunday.
    pub weekday: u32,
    /// Minutes past local midnight.
    pub minute: u32,
}

impl ClockChange {
    /// The local time (seconds since 1970, as if UTC) it comes in `year`.
    fn at(&self, year: i64) -> Option<i64> {
        if !(1..=12).contains(&self.month) || self.weekday > 6 {
            return None;
        }
        let first = days_from_civil(year, self.month, 1);
        let to_weekday = (i64::from(self.weekday) - i64::from(weekday_index(first))).rem_euclid(7);
        // Saturating: a year at the far ends of time is a day past what i64 seconds can hold.
        let mut day = first.saturating_add(to_weekday).saturating_add(7 * i64::from(self.order.clamp(1, 5) - 1));
        let past = first.saturating_add(month_len(year, self.month));
        while day >= past && day > i64::MIN + 7 {
            day -= 7;
        }
        Some(day.saturating_mul(DAY).saturating_add(i64::from(self.minute.min(24 * 60)) * 60))
    }
}

/// A zone as Exchange's availability service writes one: minutes west of UTC (UTC = local +
/// `bias`), and its two changes of clocks when it has them; or (Microsoft Graph) its name.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkZone {
    pub bias: i32,
    #[serde(default)]
    pub standard: Option<ClockChange>,
    #[serde(default)]
    pub daylight: Option<ClockChange>,
    /// A zone's name (Windows' or IANA's), which says it all when it's known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl WorkZone {
    /// A zone of the database as Exchange writes one with someone's work hours: its offset and
    /// its two changes of clocks in `year` (none when it has no summer time), and its Windows
    /// name when it has one.
    pub fn of_zone(zone: &crate::dates::zone::Zone, year: i64) -> WorkZone {
        let r = crate::pim::ical::year_rule(zone, year);
        let minutes = |s: i64| i32::try_from(s.div_euclid(60).clamp(-1440, 1440)).unwrap_or(0);
        // Outlook's weekdays run from Sunday (0); a work time's, from Monday.
        let change = |c: Option<crate::pim::ical::ZoneChange>, bias: i32| {
            c.map(|c| ClockChange {
                bias,
                month: c.month,
                order: c.nth,
                weekday: (c.weekday + 6) % 7,
                minute: u32::try_from(c.time.div_euclid(60)).unwrap_or(0),
            })
        };
        WorkZone {
            bias: -minutes(r.standard),
            standard: change(r.to_standard, 0),
            daylight: change(r.to_daylight, -minutes(r.daylight - r.standard)),
            name: zone.windows_name().map(str::to_string),
        }
    }

    /// Seconds east of UTC at the instant `t`.
    pub fn offset_at(&self, t: i64) -> i64 {
        if let Some(zone) = self.name.as_deref().and_then(crate::dates::zone::Zone::named) {
            return zone.offset_at(t);
        }
        let standard = -(i64::from(self.bias) + i64::from(self.standard.map_or(0, |c| c.bias))) * 60;
        let (Some(std), Some(dst)) = (self.standard, self.daylight) else { return standard };
        if std.month == 0 || dst.month == 0 {
            return standard;
        }
        let local = t.saturating_add(standard);
        let (year, _, _) = civil_from_days(local.div_euclid(DAY));
        let (Some(on), Some(off)) = (dst.at(year), std.at(year)) else { return standard };
        // Northern (on before off in the year) or southern (on after off, across the new year).
        let summer = if on < off { local >= on && local < off } else { local >= on || local < off };
        if summer { -(i64::from(self.bias) + i64::from(dst.bias)) * 60 } else { standard }
    }
}

/// Someone's working week, in their zone.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkHours {
    pub periods: Vec<WorkPeriod>,
    pub zone: WorkZone,
}

impl WorkHours {
    /// Where they work between `from` and `to` (Unix seconds).
    pub fn spans(&self, from: i64, to: i64) -> Vec<(i64, i64)> {
        work_spans(&self.periods, from, to, |t| self.zone.offset_at(t))
    }

    /// The same days and hours in the same zone. A zone known by its name is the same zone,
    /// whatever year its changes of clocks were worked out for: a CalDAV server's work time
    /// read on 31 December and again on 1 January is the same.
    pub fn same(&self, other: &WorkHours) -> bool {
        self.periods == other.periods && (self.zone.name.is_some() && self.zone.name == other.zone.name || self.zone == other.zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A zone of a server's own with its clocks' changes, asked of the far ends of time (a
    /// span's end that's open): its offset, never an overflow.
    #[test]
    fn a_zones_offset_at_the_ends_of_time() {
        let change = |month, bias| Some(ClockChange { bias, month, order: 2, weekday: 6, minute: 120 });
        let z = WorkZone { bias: -i32::MAX / 60, standard: change(11, 0), daylight: change(3, -60), name: None };
        for t in [i64::MIN, i64::MAX] {
            assert!(z.offset_at(t) != 0, "{t}");
        }
        // A change of clocks in a year whose seconds are past i64's: the end, not an overflow.
        let c = ClockChange { bias: -60, month: 3, order: 2, weekday: 6, minute: 120 };
        for year in [300_000_000_000, -300_000_000_000, i64::MAX, i64::MIN] {
            assert!(c.at(year).is_some(), "{year}");
        }
    }

    /// 2026-11-16 was a Monday; 00:00 UTC.
    const MONDAY: i64 = 1_794_787_200;

    #[test]
    fn work_spans_follow_the_days_and_hours() {
        let p = WorkPeriod::default();
        let week = work_spans(&[p], MONDAY, MONDAY + 7 * DAY, |_| 0);
        assert_eq!(week.len(), 5, "Monday to Friday: {week:?}");
        assert_eq!(week[0], (MONDAY + 8 * 3600, MONDAY + 17 * 3600));
        // An hour east of UTC: an hour earlier in UTC; cut to the window.
        let east = work_spans(&[p], MONDAY + 10 * 3600, MONDAY + DAY, |_| 3600);
        assert_eq!(east, [(MONDAY + 10 * 3600, MONDAY + 16 * 3600)]);
        let none = work_spans(&[WorkPeriod { start: 600, end: 500, ..p }], MONDAY, MONDAY + DAY, |_| 0);
        assert!(none.is_empty(), "an end before its start: none");
        assert!(WorkPeriod { days: 1 << 6, ..p }.works(MONDAY / DAY + 6), "Sunday");
    }

    #[test]
    fn spans_meet_and_leave_gaps() {
        let a = [(0, 10), (20, 30)];
        let b = [(5, 25)];
        assert_eq!(overlap(&a, &b), [(5, 10), (20, 25)]);
        assert_eq!(overlap(&a, &[]), []);
        assert_eq!(outside(&a, 0, 40), [(10, 20), (30, 40)]);
        assert_eq!(outside(&a, 5, 25), [(10, 20)]);
        assert_eq!(outside(&[], 5, 25), [(5, 25)]);
        assert_eq!(merged(vec![(20, 30), (0, 10), (5, 12), (12, 14), (40, 40)]), [(0, 14), (20, 30)]);
    }

    #[test]
    fn a_zone_s_clocks_change() {
        // Central Europe, as Exchange writes it: UTC+1, +2 from March's last Sunday 02:00 to
        // October's last Sunday 03:00.
        let cet = WorkZone {
            bias: -60,
            standard: Some(ClockChange { bias: 0, month: 10, order: 5, weekday: 6, minute: 180 }),
            daylight: Some(ClockChange { bias: -60, month: 3, order: 5, weekday: 6, minute: 120 }),
            name: None,
        };
        let named = WorkZone { name: Some("W. Europe Standard Time".into()), ..Default::default() };
        assert_eq!((named.offset_at(MONDAY), named.offset_at(MONDAY - 140 * DAY)), (3600, 7200), "by its Windows name");
        assert_eq!(cet.offset_at(MONDAY), 3600, "November: winter");
        assert_eq!(cet.offset_at(MONDAY - 140 * DAY), 7200, "July: summer");
        let hours = WorkHours { periods: vec![WorkPeriod::default()], zone: cet.clone() };
        assert_eq!(hours.spans(MONDAY, MONDAY + DAY), [(MONDAY + 7 * 3600, MONDAY + 16 * 3600)], "08:00 to 17:00 there is 07:00 to 16:00 UTC");
        // The south: on in October, off in April.
        let south = WorkZone {
            bias: -600,
            standard: Some(ClockChange { bias: 0, month: 4, order: 1, weekday: 6, minute: 180 }),
            daylight: Some(ClockChange { bias: -60, month: 10, order: 1, weekday: 6, minute: 120 }),
            name: None,
        };
        assert_eq!(south.offset_at(MONDAY), 11 * 3600, "November there: summer");
        assert_eq!(WorkZone { bias: 300, ..Default::default() }.offset_at(MONDAY), -5 * 3600, "no changes");
    }

    /// A mailbox's work time is written in this computer's zone, as Exchange writes one: Berlin's
    /// is Central Europe's above, with its Windows name; Tokyo's has no changes.
    #[test]
    fn a_zone_is_written_as_exchange_writes_one() {
        let berlin = crate::dates::zone::Zone::named("Europe/Berlin").unwrap();
        let z = WorkZone::of_zone(&berlin, 2026);
        assert_eq!(z.bias, -60);
        assert_eq!(z.standard, Some(ClockChange { bias: 0, month: 10, order: 5, weekday: 6, minute: 180 }));
        assert_eq!(z.daylight, Some(ClockChange { bias: -60, month: 3, order: 5, weekday: 6, minute: 120 }));
        assert_eq!(z.name.as_deref(), Some("W. Europe Standard Time"));
        let unnamed = WorkZone { name: None, ..z };
        assert_eq!((unnamed.offset_at(MONDAY), unnamed.offset_at(MONDAY - 140 * DAY)), (3600, 7200));
        let tokyo = WorkZone::of_zone(&crate::dates::zone::Zone::named("Asia/Tokyo").unwrap(), 2026);
        assert_eq!((tokyo.bias, tokyo.standard, tokyo.daylight), (-540, None, None));
        assert_eq!(WorkZone::of_zone(&crate::dates::zone::Zone::Fixed(-18_000), 2026).bias, 300);
    }
}
