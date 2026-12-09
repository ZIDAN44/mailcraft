//! A day, a work week or a week printed as the calendar shows it (issue #329): the hours down one
//! side, each event where it falls and as long as it lasts, side by side with those it overlaps
//! as the window lays them out ([`crate::side_by_side`]), the all-day ones in a band over the
//! hours. A month is printed as boxes of days ([`super::pim`]).

use mailcraft_model::dates;
use mailcraft_print as print;

use super::*;
use crate::AgendaItem;

/// The hours always shown (a working day), the rest shown where an event falls in them.
const DAY_STARTS: u32 = 8;
const DAY_ENDS: u32 = 18;
/// The shortest an event is taken to last, to tell those it overlaps (it's drawn that tall).
const SHORTEST: i64 = 20 * 60;

impl Session {
    /// The local days `from` up to `to` (at most a week) as the day and week views show them.
    pub(super) fn days_with_hours<'a>(&self, from: i64, to: i64, on: &dyn Fn(i64) -> Vec<&'a AgendaItem>) -> print::Block {
        let (mut first, mut last) = (DAY_STARTS, DAY_ENDS);
        let mut days = Vec::new();
        for d in from..to {
            let (day0, day1) = (self.local_midnight(d), self.local_midnight(d + 1));
            let items = on(d);
            // A day's own: what starts and ends within a day; longer ones go with the all-day.
            let timed = |i: &&AgendaItem| !i.all_day && i.end.saturating_sub(i.start) < 86_400;
            let mut todays: Vec<&AgendaItem> = items.iter().copied().filter(timed).collect();
            todays.sort_by_key(|i| (i.start, -(i.end - i.start)));
            let minute = |t: i64| u32::try_from(t.clamp(day0, day1).saturating_sub(day0) / 60).unwrap_or(0).min(24 * 60);
            let events: Vec<print::HourEvent> = crate::side_by_side(&todays, SHORTEST)
                .into_iter()
                .map(|(i, lane, lanes)| {
                    let (start, end) = (minute(i.start), minute(i.end.max(i.start)));
                    first = first.min(start / 60);
                    last = last.max(end.div_ceil(60));
                    let mut detail = format!("{} – {}", self.print_hm(i.start), self.print_hm(i.end));
                    if !i.location.trim().is_empty() {
                        detail = format!("{detail} · {}", i.location.trim());
                    }
                    print::HourEvent { start, end, lane, lanes, title: self.event_title(i), detail }
                })
                .collect();
            let all_day = items.iter().filter(|i| !timed(i)).map(|i| self.event_title(i)).collect();
            days.push(print::HoursDay { heading: self.print_day(d), all_day, events });
        }
        let last = last.clamp(first + 1, 24);
        let labels = (first..last).map(|h| (self.mail_words.date)(&dates::hour_label(h, self.clock.style))).collect();
        print::Block::Hours(print::Hours { days, first, last, labels, rtl: self.mail_words.print.rtl })
    }
}
