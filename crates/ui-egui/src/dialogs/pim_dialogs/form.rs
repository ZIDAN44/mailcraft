//! A form's parts, the event's, the task's and the contact's: its heading, its rows (an icon, a
//! label, the field), fields of one line and of several, notes as they're read with their
//! links, and the rule over its buttons.

use super::*;

/// Height of a one-line field.
pub(super) const FIELD_H: f32 = 30.0;

/// A short choice's width (repeat, reminder, show as, status, priority): one for all of them
/// (they were 133 to 220 points wide, a ragged column).
pub(super) const CHOICE_W: f32 = 200.0;

/// A form's heading: its title, as every dialog's; a person's, their initials before it. (An icon
/// in a teal badge before every form's title took 52 points of a form that already ran past the
/// window, and a dialog's title has no icon.) Its fields, drop-downs and buttons one height.
pub(super) fn form_header(ui: &mut Ui, t: &Tokens, badge: Result<Icon, String>, title: &str) {
    ui.spacing_mut().interact_size.y = FIELD_H;
    match badge {
        Err(initials) if !initials.trim().is_empty() => {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 16.0, t.accent_soft);
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, initials, theme::semibold(crate::sizes::BODY), t.accent);
                crate::dialogs::title(ui, t, title);
            });
        }
        _ => crate::dialogs::title(ui, t, title),
    }
    ui.add_space(6.0);
}

/// [`form_header`] with a person's picture where their initials would be (issue #307).
pub(super) fn form_header_photo(ui: &mut Ui, t: &Tokens, photo: &egui::TextureHandle, title: &str) {
    ui.spacing_mut().interact_size.y = FIELD_H;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
        crate::look::photos::round(ui, photo, r.center(), 16.0);
        crate::dialogs::title(ui, t, title);
    });
    ui.add_space(6.0);
}

/// A labelled row of a form: an optional icon and the label in a column of their own, the
/// field (or fields) after, lined up with the field's first line: from the right in Arabic and
/// Hebrew, as the dialog's rows run there.
/// `icons_used`: the form puts icons before labels, so a row without one is indented to match.
pub(super) fn form_row(ui: &mut Ui, t: &Tokens, icons_used: bool, icon: Option<Icon>, label: &str, add: impl FnOnce(&mut Ui)) {
    let text = ui.painter().layout_no_wrap(tl!(label).to_string(), theme::regular(crate::sizes::BODY), t.dim);
    let indent = if icons_used { ICON_W } else { 0.0 };
    let width = label_column(ui, icons_used);
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(width, FIELD_H), Sense::hover());
        // Placed as for left to right, mirrored right to left: the icon at the label's start.
        let m = crate::bidi::Mirror::new(r);
        if let Some(icon) = icon {
            let at = m.rect(egui::Rect::from_center_size(egui::pos2(r.left() + 8.0, r.center().y), vec2(16.0, 16.0)));
            icons::paint(ui.painter(), at, icon, t.dim);
        }
        let at = egui::pos2(m.start(r.left() + indent, text.size().x), r.center().y - text.size().y / 2.0);
        ui.painter().with_clip_rect(r.intersect(ui.clip_rect())).galley(at, text, t.dim);
        add(ui);
    });
    ui.add_space(8.0);
}

/// A one-line field of a form, `width` wide (the rest of the row when infinite).
pub(super) fn field(ui: &mut Ui, value: &mut String, hint: &str, width: f32) -> egui::Response {
    let w = if width.is_finite() { width } else { ui.available_width() };
    ui.add(crate::widgets::line_edit(value).hint_text(hint).desired_width(w).min_size(vec2(w, FIELD_H)).margin(Margin::symmetric(8, 6)))
}

/// A form's title, in large letters across the form, and the space below it.
pub(super) fn title_field(ui: &mut Ui, value: &mut String) {
    let w = ui.available_width();
    ui.add(
        crate::widgets::line_edit(value)
            .hint_text(tl!("Add a title"))
            .font(theme::semibold(crate::sizes::SUBTITLE))
            .desired_width(w)
            .min_size(vec2(w, 36.0))
            .margin(Margin::symmetric(10, 8)),
    );
    ui.add_space(12.0);
}

/// A field of several lines, the rest of the row wide.
pub(super) fn area(ui: &mut Ui, value: &mut String, hint: &str, rows: usize) -> egui::Response {
    let w = ui.available_width();
    ui.add(crate::widgets::text_area(value).hint_text(hint).desired_width(w).desired_rows(rows).margin(Margin::symmetric(8, 6)))
}

/// The tallest the notes are shown before they scroll.
pub(super) const NOTES_MAX_H: f32 = 320.0;

/// An event's notes to read (issue #1): an invitation reads as it does in Outlook, each link
/// under its words and opened from there, long addresses shortened, the whole scrolling when
/// it's tall.
pub(super) fn notes(ui: &mut Ui, t: &Tokens, text: &str, acts: &mut Vec<Action>) {
    egui::Frame::new()
        .stroke(egui::Stroke::new(1.0, t.border))
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        // Its scroll bar against the box's edge (the margin's on the text's side).
        .inner_margin(Margin { left: 10, right: 2, top: 8, bottom: 8 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            // As wide as the box, its scroll bar at its edge: shrunk to the notes' longest line,
            // the bar was drawn in the middle of the box (#427).
            egui::ScrollArea::vertical().id_salt("event-notes-read").auto_shrink([false, true]).max_height(NOTES_MAX_H).show(ui, |ui| {
                ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
                let mut blank = 0;
                for line in mailcraft_engine::model::ical::note_lines(text) {
                    // Runs of blank lines as one gap.
                    if line.iter().all(|p| matches!(p, mailcraft_engine::model::ical::NotePart::Text(s) if s.trim().is_empty())) {
                        blank += 1;
                        if blank == 1 {
                            ui.add_space(6.0);
                        }
                        continue;
                    }
                    blank = 0;
                    ui.horizontal_wrapped(|ui| {
                        for part in line {
                            match part {
                                mailcraft_engine::model::ical::NotePart::Text(s) => {
                                    ui.label(RichText::new(s).color(t.text));
                                }
                                mailcraft_engine::model::ical::NotePart::Link { label, url } => {
                                    let shown = if label == url { link_label(&url, 56) } else { label };
                                    if ui.link(shown).on_hover_text(&url).clicked() {
                                        acts.push(Action::OpenUrl(url));
                                    }
                                }
                            }
                        }
                    });
                }
            });
        });
}

/// A web address as a link shows it: without its scheme (`meet.example.org/abc`), cut to `max`
/// characters. The notes box's links get the box's width; those on a row after a label, less.
pub(super) fn link_label(url: &str, max: usize) -> String {
    widgets::shorten(url.split_once("://").map_or(url, |(_, r)| r), max)
}

/// The line above a form's buttons.
pub(super) fn footer_rule(ui: &mut Ui, t: &Tokens) {
    ui.add_space(6.0);
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment([r.left_top(), r.right_top()], egui::Stroke::new(1.0, t.border));
    ui.add_space(10.0);
}
