//! A meeting as it's read (issue #429): what a guest can't change, shown as words rather than
//! fields (its title, when it is, how it repeats, its place), and what's said of the user's own
//! answer.

use super::*;

impl EventForm {
    /// Someone else's meeting the user is a guest of: only what's theirs can be changed (their
    /// answer, reminder, Show as, Private, categories and notes); its time, place and guests are
    /// its organizer's.
    pub fn is_guest(&self) -> bool {
        self.uid.is_some() && self.guest
    }
}

/// When it is, on one line, as the calendar writes a time: `Wed Dec 9 14:00 – 15:00`, the end's
/// day too when it ends on another (`Wed Dec 9 22:00 – Thu Dec 10 01:00`), `All day` for one that
/// takes whole days. A series opened whole says the occurrence it was opened at.
pub(super) fn when_text(f: &EventForm, s: &Session) -> String {
    let (Some(first), Some(last)) = (pattern::form_day(&f.date), pattern::form_day(&f.end_date)) else {
        return String::new();
    };
    // An all-day one's occurrence is named by its day's midnight as written, in no zone.
    let day = match f.occurrence {
        Some(at) if f.recurring && f.all_day => at.div_euclid(86_400),
        Some(at) if f.recurring => s.clock.local_day(at),
        _ => first,
    };
    let end_day = day.saturating_add(last.saturating_sub(first));
    let short = |d: i64| dates::day_short(d, &s.clock);
    if f.all_day {
        let days = if end_day > day { format!("{} – {}", short(day), short(end_day)) } else { short(day) };
        return format!("{days} · {}", tl!("All day"));
    }
    if end_day > day {
        format!("{} {} – {} {}", short(day), f.start.trim(), short(end_day), f.end.trim())
    } else {
        format!("{} {} – {}", short(day), f.start.trim(), f.end.trim())
    }
}

/// What's said of the user's answer to a meeting (`partstat`, their place's).
pub(super) fn answer_text(partstat: &str) -> &'static str {
    match partstat {
        "ACCEPTED" => tl!("You accepted"),
        "TENTATIVE" => tl!("You accepted tentatively"),
        "DECLINED" => tl!("You declined"),
        "DELEGATED" => tl!("You delegated it"),
        _ => tl!("You haven't answered"),
    }
}

/// The user's own answer among a meeting's guests (`""`: they aren't one), `mine` their
/// addresses in lower case.
pub(super) fn my_answer(mine: &[String], e: &mailcraft_engine::model::ical::CalEvent) -> String {
    e.attendees.iter().find(|a| mine.contains(&a.email.to_ascii_lowercase())).map(|a| a.partstat.to_ascii_uppercase()).unwrap_or_default()
}

/// A guest's form's head (issue #429): the title, when it is, how it repeats and the place, read,
/// in the form's rows (they were fields a guest could change, and what became of such a change
/// wasn't said).
pub(super) fn fixed_rows(ui: &mut Ui, s: &Session, t: &Tokens, f: &EventForm) {
    ui.add(egui::Label::new(RichText::new(f.summary.as_str()).font(theme::semibold(crate::sizes::SUBTITLE)).color(t.text)).wrap());
    ui.add_space(12.0);
    fixed_row(ui, t, Some(Icon::Clock), "When", &when_text(f, s));
    if f.recurring {
        fixed_row(ui, t, None, "Repeat", f.repeat.label());
    }
    if !f.location.trim().is_empty() {
        fixed_row(ui, t, Some(Icon::Location), "Location", f.location.trim());
    }
}

/// A row of a form whose value is read, not changed: its words wrap in the field's room.
fn fixed_row(ui: &mut Ui, t: &Tokens, icon: Option<Icon>, label: &str, value: &str) {
    form_row(ui, t, true, icon, label, |ui| {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(value).color(t.text)).wrap());
        });
    });
}
