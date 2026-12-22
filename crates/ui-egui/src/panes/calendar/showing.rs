//! How an event shows (issue #32): its title when a shared calendar gives only its time, and
//! the strip at its left that tells how it shows its time.

use egui::{Color32, Rect, Ui, pos2};
use mailcraft_engine::model::dates;
use mailcraft_engine::model::ical::{Privacy, ShowAs};
use mailcraft_engine::{AgendaItem, Session};

/// How an event shows its time, as the event form's Show as list names it.
pub fn show_as_label(s: ShowAs) -> &'static str {
    match s {
        ShowAs::Free => tl!("Free"),
        ShowAs::WorkingElsewhere => tl!("Working elsewhere"),
        ShowAs::Tentative => tl!("Tentative"),
        ShowAs::Busy => tl!("Busy"),
        ShowAs::OutOfOffice => tl!("Out of office"),
    }
}

/// What an event is called in the calendar: its subject; one a shared calendar gives without
/// it (its time only) is a private appointment, or what its time shows as, never a blank box.
pub fn event_title(summary: &str, privacy: Privacy, show_as: ShowAs) -> String {
    if !summary.trim().is_empty() {
        summary.to_string()
    } else if privacy != Privacy::Public {
        tl!("Private appointment").to_string()
    } else {
        show_as_label(show_as).to_string()
    }
}

/// What a screen reader is told of an event's box, however little of it the box has room for:
/// `Dailies, Wed Dec 9 14:00 – 15:00, Room 2, You haven't answered`; a task's says it's one, and
/// when it's done.
pub(super) fn spoken(s: &Session, it: &AgendaItem) -> String {
    let title = event_title(&it.summary, it.privacy, it.show_as);
    let (first, last) = (s.clock.local_day(it.start), s.clock.local_day(it.end.saturating_sub(1).max(it.start)));
    let short = |d: i64| crate::i18n::date(&dates::day_short(d, &s.clock));
    let mut said = vec![title];
    if it.task {
        said.extend([tl!("Task").to_string(), short(first)]);
        if it.status == "COMPLETED" {
            said.push(tl!("Completed").to_string());
        }
        return said.join(", ");
    }
    // The end's day only when it's another.
    let (from, to) = (super::hm(it.start, s), super::hm(it.end, s));
    match (it.all_day, last > first) {
        (true, false) => said.extend([short(first), tl!("All day").to_string()]),
        (true, true) => said.extend([format!("{} – {}", short(first), short(last)), tl!("All day").to_string()]),
        (false, false) => said.push(format!("{} {from} – {to}", short(first))),
        (false, true) => said.push(format!("{} {from} – {} {to}", short(first), short(last))),
    }
    if !it.location.trim().is_empty() {
        said.push(it.location.trim().to_string());
    }
    if it.needs_reply {
        said.push(tl!("You haven't answered").to_string());
    }
    said.join(", ")
}

/// What a screen reader is told of a day's empty time: `New event, Wed Dec 9`, and in whose
/// calendar where there are several (`whose`).
pub(super) fn spoken_empty(s: &Session, day: i64, whose: Option<&str>) -> String {
    let date = crate::i18n::date(&dates::day_short(day, &s.clock));
    [Some(tl!("New event")), Some(date.as_str()), whose].into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Whether empty time was pressed with no pointer to say when (by a screen reader, or Enter on
/// it): the event is then made at [`at_nine`].
pub(super) fn pressed_without_pointer(resp: &egui::Response) -> bool {
    resp.clicked() && !resp.clicked_by(egui::PointerButton::Primary)
}

/// Nine o'clock on `day`, for an hour: a new event's time where only its day is chosen.
pub(super) fn at_nine(s: &Session, day: i64) -> (i64, i64) {
    let nine = s.local_midnight(day) + 9 * 3600;
    (nine, nine + 3600)
}

/// Out of office's colour, the same in light and dark (as its meaning is).
pub(crate) const AWAY: Color32 = Color32::from_rgb(0x88, 0x4C, 0xC7);

/// The strip at an event's left, telling how it shows its time: its colour (busy), hollow
/// (free), in stripes (tentative), in dots (working elsewhere), out of office's purple.
pub(crate) fn time_strip(ui: &Ui, r: Rect, c: Color32, show_as: ShowAs) {
    let p = ui.painter();
    match show_as {
        ShowAs::Busy => {
            p.rect_filled(r, 2.0, c);
        }
        ShowAs::OutOfOffice => {
            p.rect_filled(r, 2.0, AWAY);
        }
        ShowAs::Free => {
            p.rect_stroke(r, 1.0, egui::Stroke::new(1.0, c), egui::StrokeKind::Inside);
        }
        ShowAs::Tentative | ShowAs::WorkingElsewhere => {
            p.rect_stroke(r, 1.0, egui::Stroke::new(1.0, c), egui::StrokeKind::Inside);
            let step = if show_as == ShowAs::Tentative { 6.0 } else { 4.0 };
            let mut y = r.min.y;
            while y < r.max.y {
                p.rect_filled(Rect::from_min_max(pos2(r.min.x, y), pos2(r.max.x, (y + step / 2.0).min(r.max.y))), 0.0, c);
                y += step;
            }
        }
    }
}
