//! A date field with a month to pick a day from beside it (issue #103): typed, in the order
//! File › Options writes dates in or as `YYYY-MM-DD` (issue #162), or picked.

use super::pattern::form_day;
use super::*;

/// The first day a month's grid shows (`month`: months since year 0): the week's first day
/// (`first_day`, 0 Monday … 6 Sunday, issue #444) on or before its first.
fn grid_start(month: i64, first_day: u32) -> i64 {
    let first = dates::days_from_civil(month.div_euclid(12), u32::try_from(month.rem_euclid(12) + 1).unwrap_or(1), 1);
    dates::week_start(first, first_day)
}

/// Where today is kept for the date boxes' months ([`set_today`]).
const TODAY: &str = "date-pick-today";
/// Where the weekday weeks start on is kept for them ([`set_today`]).
const FIRST_DAY: &str = "date-pick-first-day";

/// The weekday weeks start on (0 Monday … 6 Sunday), as the window last said ([`set_today`]).
pub(super) fn first_day(ctx: &egui::Context) -> u32 {
    ctx.data(|d| d.get_temp(egui::Id::unique(FIRST_DAY))).unwrap_or(0)
}

/// Today (a local day), for a month opened on a box with no date in it to show its own, and the
/// weekday weeks start on (issue #444): the window says them each frame, as the forms holding
/// the boxes don't all know them.
pub(crate) fn set_today(ctx: &egui::Context, day: i64, first_day: u32) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::unique(TODAY), day);
        d.insert_temp(egui::Id::unique(FIRST_DAY), first_day);
    });
}

/// A date box and its month: true when the date changed (typed or picked). `id` tells this
/// form's boxes apart. `text` is the form's (`YYYY-MM-DD` when it's a day, else what was typed,
/// which the form refuses as it did); the box shows and reads it in `order` (issue #162: always
/// `YYYY-MM-DD`, whatever Dates was set to). `hint`: what an empty box says, its pattern when
/// `None`.
pub(crate) fn date_field(ui: &mut Ui, t: &Tokens, id: &str, text: &mut String, order: dates::DateOrder, hint: Option<&str>) -> bool {
    // What the box shows, kept with the form's text it was made from: made again when that
    // changes otherwise (picked, or filled in by the form), as it's typed meanwhile.
    let box_id = egui::Id::unique(("date-pick-box", id));
    let (from, mut shown): (String, String) = ui.ctx().data(|d| d.get_temp(box_id)).unwrap_or_default();
    if from != *text || (shown.is_empty() && !text.is_empty()) {
        shown = form_day(text).map_or_else(|| text.clone(), |d| dates::typed_day(d, order));
    }
    let typed = field(ui, &mut shown, hint.unwrap_or(pattern(order)), 120.0).changed();
    if typed {
        *text = dates::read_day(&shown, order).map_or_else(|| shown.clone(), dates::day_string);
    }
    let button = widgets::tiny_icon_button(ui, Icon::Calendar, "Pick a date", t);
    let shown_id = egui::Id::unique(("date-pick-month", id));
    if button.clicked() {
        // Opened on the date in the box (its month), or the one shown last.
        if let Some(day) = form_day(text) {
            let (y, m, _) = dates::civil_from_days(day);
            ui.ctx().data_mut(|d| d.insert_temp(shown_id, y * 12 + i64::from(m) - 1));
        }
    }
    let mut picked = None;
    // Open while months go by: a click in it (Next month) closed it, as it does a menu (#394).
    let popup = crate::menus::drop_down(&button).id(egui::Id::unique(("date-pick", id)));
    popup.close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
        let chosen = form_day(text);
        // The date's month, or today's with none (#394: a fixed January, far from today).
        let today: Option<i64> = ui.ctx().data(|d| d.get_temp(egui::Id::unique(TODAY)));
        let fallback = chosen.or(today).map_or(2026 * 12, |d| {
            let (y, m, _) = dates::civil_from_days(d);
            y * 12 + i64::from(m) - 1
        });
        let mut month: i64 = ui.ctx().data(|d| d.get_temp(shown_id)).unwrap_or(fallback);
        let w = 30.0;
        // From where the interface's text starts, as the calendar's months: Previous and Monday
        // at the right in Arabic and Hebrew, the days running leftward. Each row as tall as a row
        // of widgets, as it was.
        let row_h = ui.spacing().interact_size.y;
        ui.allocate_ui_with_layout(vec2(w * 7.0, row_h), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            if widgets::tiny_icon_button(ui, crate::bidi::earlier(), "Previous month", t).clicked() {
                month -= 1;
            }
            let m = u32::try_from(month.rem_euclid(12) + 1).unwrap_or(1);
            ui.label(
                RichText::new(tf!("{month} {year}", month = crate::calendar::month_name(m), year = month.div_euclid(12)))
                    .font(theme::semibold(crate::sizes::BODY)),
            );
            if widgets::tiny_icon_button(ui, crate::bidi::later(), "Next month", t).clicked() {
                month += 1;
            }
        });
        ui.ctx().data_mut(|d| d.insert_temp(shown_id, month));
        let (heads, _) = ui.allocate_exact_size(vec2(w * 7.0, row_h.max(18.0)), Sense::hover());
        let mr = crate::bidi::Mirror::new(heads);
        let first_day = first_day(ui.ctx());
        let names = dates::week_days(first_day).map(|w| dates::WEEKDAYS.get(w as usize).copied().unwrap_or(""));
        for (i, d) in names.iter().enumerate() {
            ui.painter().text(
                egui::pos2(mr.x(heads.min.x + w * (i as f32 + 0.5)), heads.center().y),
                egui::Align2::CENTER_CENTER,
                crate::calendar::weekday_letter(d),
                theme::regular(crate::sizes::CAPTION),
                t.faint,
            );
        }
        let start = grid_start(month, first_day);
        let this_month = u32::try_from(month.rem_euclid(12) + 1).unwrap_or(1);
        for week in 0..6 {
            let (row, _) = ui.allocate_exact_size(vec2(w * 7.0, row_h.max(24.0)), Sense::hover());
            let mr = crate::bidi::Mirror::new(row);
            for i in 0..7 {
                let d = start + week * 7 + i;
                let r = mr.rect(egui::Rect::from_min_size(egui::pos2(row.min.x + w * i as f32, row.center().y - 12.0), vec2(w, 24.0)));
                let resp = ui.interact(r, ui.scope_id().with(("date-pick-day", d)), Sense::click());
                let (_, dm, dd) = dates::civil_from_days(d);
                if Some(d) == chosen {
                    ui.painter().circle_filled(r.center(), 11.0, t.accent);
                } else if resp.hovered() {
                    ui.painter().circle_filled(r.center(), 11.0, t.hover);
                }
                let c = if Some(d) == chosen {
                    t.on_accent
                } else if dm == this_month {
                    t.text
                } else {
                    t.faint
                };
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, dd.to_string(), theme::regular(crate::sizes::CAPTION), c);
                let resp = resp.on_hover_text(dates::typed_day(d, order));
                if resp.clicked() {
                    picked = Some(d);
                    ui.close();
                }
            }
        }
    });
    if let Some(d) = picked {
        *text = dates::day_string(d);
        shown = dates::typed_day(d, order);
    }
    ui.ctx().data_mut(|d| d.insert_temp(box_id, (text.clone(), shown)));
    typed || picked.is_some()
}

/// How a day is written in `order`, for an empty box: in the window's language (`JJJJ-MM-TT` in
/// German), as the contact form's birthday says it; it was in English in every language.
pub(crate) fn pattern(order: dates::DateOrder) -> &'static str {
    match order {
        dates::DateOrder::Iso => tl!("YYYY-MM-DD"),
        dates::DateOrder::DayMonthYear => tl!("DD/MM/YYYY"),
        dates::DateOrder::MonthDayYear => tl!("MM/DD/YYYY"),
        dates::DateOrder::DayMonthYearDots => tl!("DD.MM.YYYY"),
        dates::DateOrder::YearMonthDayDots => tl!("YYYY.MM.DD"),
    }
}
