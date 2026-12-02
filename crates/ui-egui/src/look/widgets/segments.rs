//! Joined buttons: one choice among a few (`segmented`), or several on at once
//! (`toggle_segments`).

use egui::{Sense, Stroke, Ui, vec2};

use crate::theme::{self, Tokens};

/// One choice among a few, as joined buttons (Theme: System, Light, Dark), labels translated.
/// The picked one is raised; returns the index clicked, if any.
pub fn segmented(ui: &mut Ui, t: &Tokens, id: &str, options: &[&str], selected: usize) -> Option<usize> {
    segments(ui, t, id, options, &[], &|i| i == selected, egui::Role::RadioButton).filter(|i| *i != selected)
}

/// Several on at once, as joined buttons (the work week's days), each on in the soft accent:
/// the one clicked, on or off (they were bare words, lit or not). Labels translated by the caller;
/// `whole`, each one's whole name where the label is short (Mon for Monday), shown on hover and
/// told to a screen reader.
pub fn toggle_segments(ui: &mut Ui, t: &Tokens, id: &str, options: &[&str], whole: &[&str], on: &dyn Fn(usize) -> bool) -> Option<usize> {
    segments(ui, t, id, options, whole, on, egui::Role::CheckBox)
}

/// Joined buttons, those `on` in the soft accent; the one clicked. The first at the start: the
/// left, or the right in a right-to-left interface (Arabic, Hebrew), as its words read. One with
/// a whole name in `whole` shows it on hover, and is named by it.
fn segments(ui: &mut Ui, t: &Tokens, id: &str, options: &[&str], whole: &[&str], is_on: &dyn Fn(usize) -> bool, role: egui::Role) -> Option<usize> {
    let font = theme::regular(crate::sizes::BODY);
    let labels: Vec<String> = options.iter().map(|o| o.to_string()).collect();
    let widths: Vec<f32> = labels.iter().map(|l| ui.painter().layout_no_wrap(l.clone(), font.clone(), t.text).size().x + 24.0).collect();
    let total: f32 = widths.iter().sum::<f32>() + 4.0;
    let (rect, _) = ui.allocate_exact_size(vec2(total, 28.0), Sense::hover());
    ui.painter().rect(rect, f32::from(crate::sizes::CONTROL_RADIUS), t.bg, Stroke::new(1.0, t.border), egui::StrokeKind::Inside);
    let m = crate::bidi::Mirror::new(rect);
    let mut x = rect.left() + 2.0;
    let mut clicked = None;
    for (i, (label, w)) in labels.iter().zip(&widths).enumerate() {
        let r = m.rect(egui::Rect::from_min_size(egui::pos2(x, rect.top() + 2.0), vec2(*w, 24.0)));
        let resp = ui.interact(r, ui.scope_id().with(("segment", id, i)), Sense::click());
        let on = is_on(i);
        let name = whole.get(i).copied().unwrap_or(label);
        resp.widget_info(|| egui::WidgetInfo::selected(role, ui.is_enabled(), on, name));
        // Its whole name on hover, where it's short: each day said so when it was a widget of its
        // own (0.43 lost it when they were joined).
        let resp = if name == label.as_str() { resp } else { resp.on_hover_text(name) };
        // The chosen one in the soft accent, its words in the accent (white on a light grey track,
        // barely lifted in the dark theme, it was hard to tell).
        if on {
            ui.painter().rect_filled(r, 4.0, t.accent_soft);
        } else if resp.hovered() {
            // A faint look of the chosen one's, never more than it: the hover's own colour was
            // lighter than the chosen segment's in the dark theme, so the one under the pointer
            // looked chosen.
            ui.painter().rect_filled(r, 4.0, t.surface.gamma_multiply(0.5));
        }
        let color = if on {
            t.accent
        } else if resp.hovered() {
            t.text
        } else {
            t.dim
        };
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, label, if on { theme::semibold(crate::sizes::BODY) } else { font.clone() }, color);
        if resp.clicked() {
            clicked = Some(i);
        }
        x += w;
    }
    clicked
}
