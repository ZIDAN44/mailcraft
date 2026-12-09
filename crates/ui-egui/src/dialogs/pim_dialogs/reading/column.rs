//! A meeting's guests in a column of their own as it's read (issue #429): the organizer first,
//! then by their answers, each group with how many, each guest a line with their photo or
//! initials, their name, and whether they're required or optional.

use super::*;

/// How wide the column is beside the details (under them, the whole width).
pub(super) const COLUMN_W: f32 = 240.0;
/// A guest's line: a photo, their name over their place.
const LINE_H: f32 = 36.0;
const PHOTO: f32 = 28.0;

/// The column: "Guests", the organizer, and each answer's group.
pub(super) fn column(ui: &mut Ui, s: &Session, t: &Tokens, f: &EventForm) {
    let (host, groups) = guests::grouped(f);
    if host.is_none() && groups.is_empty() {
        return;
    }
    ui.spacing_mut().item_spacing.y = 4.0;
    ui.label(RichText::new(tl!("Guests")).font(theme::semibold(crate::sizes::BODY)).color(t.text));
    ui.add_space(4.0);
    if let Some(h) = &host {
        heading(ui, t, tl!("Organizer"));
        line(ui, s, t, h.display(), h, None);
    }
    for (head, these) in &groups {
        ui.add_space(8.0);
        heading(ui, t, head);
        for g in these {
            line(ui, s, t, &g.shown, &g.who, Some(g.role));
        }
    }
}

/// A group's heading: its answer and how many gave it.
fn heading(ui: &mut Ui, t: &Tokens, text: &str) {
    ui.label(RichText::new(text).font(theme::semibold(crate::sizes::CAPTION)).color(t.dim));
}

/// A guest's line, from where the interface's text starts: their photo or initials, their name
/// (cut short with … where it doesn't fit, whole on hover with their address) and under it their
/// place (`role`: Required, Optional…).
fn line(ui: &mut Ui, s: &Session, t: &Tokens, shown: &str, who: &mailcraft_engine::model::EmailAddress, role: Option<&str>) {
    let width = ui.available_width();
    let (r, resp) = ui.allocate_exact_size(vec2(width, LINE_H), Sense::hover());
    let m = crate::bidi::Mirror::new(r);
    let photo = m.rect(egui::Rect::from_min_size(egui::pos2(r.left(), r.center().y - PHOTO / 2.0), vec2(PHOTO, PHOTO)));
    crate::photos::avatar(ui, s, photo.center(), PHOTO / 2.0, &who.email, &who.initials(), theme::avatar_color(&who.email, t.dark));
    let room = (width - PHOTO - 8.0).max(20.0);
    let one_line = |text: &str, font: egui::FontId, color: Color32| {
        let mut job = egui::text::LayoutJob::simple_singleline(text.to_string(), font, color);
        job.wrap = egui::text::TextWrapping { max_width: room, max_rows: 1, break_anywhere: true, overflow_character: Some('…') };
        ui.painter().layout_job(job)
    };
    let name = one_line(shown, theme::regular(crate::sizes::BODY), t.text);
    let place = role.map(|r| one_line(r, theme::regular(crate::sizes::CAPTION), t.dim));
    let tall = name.size().y + place.as_ref().map_or(0.0, |p| p.size().y);
    let top = r.center().y - tall / 2.0;
    let x = |w: f32| m.start(r.left() + PHOTO + 8.0, w);
    let name_h = name.size().y;
    ui.painter().galley(egui::pos2(x(name.size().x), top), name, t.text);
    if let Some(p) = place {
        ui.painter().galley(egui::pos2(x(p.size().x), top + name_h), p, t.dim);
    }
    // To a screen reader: their name and place.
    let said = role.map_or_else(|| shown.to_string(), |r| format!("{shown}, {r}"));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
    let hover = if who.name.is_empty() || who.email.is_empty() { shown.to_string() } else { format!("{shown} <{}>", who.email) };
    resp.on_hover_text(hover);
}
