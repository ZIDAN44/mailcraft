//! Options' Calendar card (issue #185): the work time, the days worked and the hours between,
//! which the work week shows and the calendar shades outside of; and the day weeks start on
//! (issue #444).

use mailcraft_engine::model::dates;

use super::*;

/// 1970-01-05, a Monday: the weekdays' names are those of the days from it.
const A_MONDAY: i64 = 4;
/// The weekdays, 0 Monday … 6 Sunday.
const WEEKDAYS: [u8; 7] = [0, 1, 2, 3, 4, 5, 6];
/// The latest end of a work day offered.
const LAST_END: u16 = 23 * 60 + 30;

pub(super) fn calendar(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let w = s.work_time();
    card(ui, t, tl!("Calendar"), None, |ui| {
        setting_by(s, "calendar.workTime", ui, t, true, tl!("Work days"), Some(tl!("The work week shows these days")), |ui| {
            // Joined toggles, as the other choices' segments (bare words, lit or not, they were),
            // from the week's first day as the calendar's weeks are (issue #444), from where the
            // interface's text starts (the segments go from the right in a right-to-left one
            // themselves; issue #339: they were turned round for the row laid out from its end,
            // and read Sunday to Monday). Each one's whole name on hover and to a screen reader.
            let order = dates::week_days(s.clock.first_day);
            let names: Vec<&str> = order.iter().map(|d| tl!(dates::weekday_short(A_MONDAY + i64::from(*d)))).collect();
            let whole: Vec<&str> = order.iter().map(|d| tl!(dates::weekday_long(A_MONDAY + i64::from(*d)))).collect();
            let on = |i: usize| order.get(i).is_some_and(|d| w.works_on(*d));
            if let Some(d) = widgets::toggle_segments(ui, t, "work-days", &names, &whole, &on).and_then(|i| order.get(i).copied()) {
                let was = w.works_on(d);
                // The last day worked stays: a week has one at least.
                if !(was && w.days.count_ones() == 1) {
                    let days: Vec<u32> = (0..7).filter(|x| if *x == d { !was } else { w.works_on(*x) }).collect();
                    acts.push(Action::Run("calendar.workTime", json!({"days": days})));
                }
            }
        });
        // Gap 9: one set of hours for all the days worked, or (as new Outlook's) each day's own.
        let each = s.hours_each_day();
        if !each {
            setting_by(s, "calendar.workTime", ui, t, false, tl!("Work hours"), Some(tl!("The calendar shades the hours outside them")), |ui| {
                let (start, end) = hours_choice(s, ui, "work", "", (w.start, w.end));
                if let Some(m) = start {
                    acts.push(Action::Run("calendar.workTime", json!({"start": hhmm(m)})));
                }
                if let Some(m) = end {
                    acts.push(Action::Run("calendar.workTime", json!({"end": hhmm(m)})));
                }
            });
        }
        let label = tl!("Different hours each day");
        // Exchange keeps one set of hours for all its days; a CalDAV server, each day's.
        let about = tl!("Exchange gets the earliest start and the latest end; a calendar server, each day's hours");
        setting_by(s, "calendar.workTime", ui, t, false, label, Some(about), |ui| {
            let mut on = each;
            if widgets::switch(ui, t, &mut on, label).changed() {
                acts.push(Action::Run("calendar.workTime", json!({"eachDay": on})));
            }
        });
        if each {
            // The days worked, from the week's first day as the Work days row.
            for d in dates::week_days(s.clock.first_day).into_iter().filter(|d| w.works_on(*d)) {
                let name = tl!(dates::weekday_long(A_MONDAY + i64::from(d)));
                setting_by(s, "calendar.workTime", ui, t, false, name, None, |ui| {
                    let (start, end) = hours_choice(s, ui, &format!("work-{d}"), name, s.day_hours(d));
                    if let Some(m) = start {
                        acts.push(Action::Run("calendar.workTime", json!({"day": d, "start": hhmm(m)})));
                    }
                    if let Some(m) = end {
                        acts.push(Action::Run("calendar.workTime", json!({"day": d, "end": hhmm(m)})));
                    }
                });
            }
        }
        // Gap 9: hours taken from a server far off keep its time zone (they'd run past midnight
        // in this computer's); a click puts them in this one, as they read.
        if let Some(zone) = &s.prefs.work_zone {
            let about = tl!("Your server's: the hours run past midnight in this computer's");
            setting_by(s, "calendar.workTimeHere", ui, t, false, tl!("Time zone"), Some(about), |ui| {
                ui.horizontal(|ui| {
                    // The offset, then the button, in reading order (the row may be laid out
                    // from its end).
                    let mut here = false;
                    let mut button = |ui: &mut Ui| here = ui.button(tl!("Use this computer's time zone")).clicked();
                    if from_end(ui) {
                        button(ui);
                        ui.label(utc_text(zone.offset_at(s.clock.now)));
                    } else {
                        ui.label(utc_text(zone.offset_at(s.clock.now)));
                        button(ui);
                    }
                    if here {
                        acts.push(Action::Run("calendar.workTimeHere", json!({})));
                    }
                });
            });
        }
        // Issue #444: Outlook's First day of week, Sunday as the USA's calendars start.
        setting_by(
            s,
            "calendar.firstDay",
            ui,
            t,
            false,
            tl!("First day of week"),
            Some(tl!("Weeks start on it in the calendar and the lists")),
            |ui| {
                let now = s.prefs.first_day;
                let name = |d: u8| tl!(dates::weekday_long(A_MONDAY + i64::from(d)));
                let r = egui::ComboBox::from_id_salt("first-day")
                    .width(160.0)
                    .selected_text(name(now))
                    .show_choices(ui, |ui| {
                        for d in WEEKDAYS {
                            if ui.selectable_label(d == now, name(d)).clicked() && d != now {
                                acts.push(Action::Run("calendar.firstDay", json!({"day": d})));
                            }
                        }
                    })
                    .response
                    // The setting's name is beside it in the row, which doesn't hand it on.
                    .accessible_name(tl!("First day of week"));
                let mut day = now;
                crate::drop_down::keys(ui, &r, &mut day, &WEEKDAYS);
                if day != now {
                    acts.push(Action::Run("calendar.firstDay", json!({"day": day})));
                }
            },
        );
        let w = Switch { label: tl!("Show week numbers"), about: None, on: s.prefs.calendar_week_numbers, cmd: "calendar.weekNumbers" };
        switch_row(s, ui, t, false, w, acts);
        // Issue #496.
        let w = Switch {
            label: tl!("Hide empty calendars and contacts on this computer"),
            about: Some(tl!(
                "An account whose server keeps no calendar or contacts lists its own once something is in them, or if no account keeps them on a server."
            )),
            on: s.prefs.hide_empty_local,
            cmd: "calendar.hideEmpty",
        };
        switch_row(s, ui, t, false, w, acts);
        // Issue #506.
        let w = Switch {
            label: tl!("Ask where an opened calendar file goes"),
            about: Some(tl!("Off, its events go to the default calendar of the account you're in.")),
            on: s.prefs.ask_calendar_file,
            cmd: "calendar.askForFiles",
        };
        switch_row(s, ui, t, false, w, acts);
        // Issue #299.
        let w = Switch {
            label: tl!("Reminders over other apps' windows"),
            about: Some(tl!("The Reminders window comes up over the app you're working in, without taking the keyboard from it.")),
            on: s.prefs.reminders_on_top,
            cmd: "view.remindersOnTop",
        };
        switch_row(s, ui, t, false, w, acts);
    });
}

/// Whether a row is laid out from its end: its parts go in the other way round, to read in
/// order.
fn from_end(ui: &Ui) -> bool {
    ui.layout().prefer_right_to_left() != crate::i18n::current().rtl()
}

/// A zone's offset from UTC (seconds east), as `UTC−10:00`, `UTC+05:30` or `UTC`.
fn utc_text(east: i64) -> String {
    let m = east.div_euclid(60);
    if m == 0 {
        return "UTC".into();
    }
    let sign = if m < 0 { '−' } else { '+' };
    format!("UTC{sign}{:02}:{:02}", m.abs() / 60, m.abs() % 60)
}

/// A day's start and end, each picked by the half hour, in reading order; the one picked, when
/// it's another. `day` names them to a screen reader with their day (each day's row has its own).
fn hours_choice(s: &Session, ui: &mut Ui, id: &str, day: &str, (start, end): (u16, u16)) -> (Option<u16>, Option<u16>) {
    let named = |what: &str| if day.is_empty() { what.to_string() } else { format!("{day}, {what}") };
    ui.horizontal(|ui| {
        let first = |ui: &mut Ui| time_choice(s, ui, &format!("{id}-start"), &named(tl!("Start time")), start, 0..=end.saturating_sub(30));
        // The last end in the list is 23:30, so midnight isn't read as the day's start.
        let last = |ui: &mut Ui| time_choice(s, ui, &format!("{id}-end"), &named(tl!("End time")), end, (start + 30)..=LAST_END.max(end));
        if from_end(ui) {
            let e = last(ui);
            ui.label("–");
            (first(ui), e)
        } else {
            let a = first(ui);
            ui.label("–");
            (a, last(ui))
        }
    })
    .inner
}

/// `08:30`, as the command takes a time.
fn hhmm(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// A time of day picked by the half hour within `range` (minutes past midnight): the one
/// picked, when it's another.
fn time_choice(s: &Session, ui: &mut Ui, id: &str, name: &str, now: u16, range: std::ops::RangeInclusive<u16>) -> Option<u16> {
    let shown = |m: u16| crate::i18n::time_box(u32::from(m / 60 % 24), u32::from(m % 60), s.clock.style);
    let mut picked = None;
    let r = egui::ComboBox::from_id_salt(id).selected_text(shown(now)).width(96.0).show_choices(ui, |ui| {
        for m in range.step_by(30) {
            if ui.selectable_label(m == now, shown(m)).clicked() && m != now {
                picked = Some(m);
            }
        }
    });
    widgets::named(ui, &r.response, name, true, None);
    picked
}
