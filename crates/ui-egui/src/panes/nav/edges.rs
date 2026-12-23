//! Something dragged to the folder pane's top or bottom scrolls it (#545, as Outlook does): the
//! folder it's for may be past the end of what's shown, more so as folders open under it.

use super::*;

/// How near the pane's top or bottom: about a row.
const BAND: f32 = 28.0;
/// How far past them it still scrolls: over the buttons under the pane (Mail, Calendar, …), which
/// nothing is dropped on and where a hand in a hurry stops.
const PAST: f32 = 64.0;

/// Mail, a folder or an account held over the pane's top or bottom, or just past it, scrolls the
/// pane that way, faster the nearer the edge, as far as its folders go. In the scroll area, after
/// what it holds.
pub(super) fn scroll(ui: &Ui) {
    let ctx = ui.ctx();
    let carried = egui::DragAndDrop::has_payload_of_type::<DragKeys>(ctx)
        || egui::DragAndDrop::has_payload_of_type::<DragFolder>(ctx)
        || egui::DragAndDrop::has_payload_of_type::<DragAccount>(ctx);
    let (Some(p), true) = (ctx.pointer_latest_pos(), carried) else { return };
    let (view, folders) = (ui.clip_rect(), ui.min_rect());
    if !view.expand2(vec2(0.0, PAST)).contains(p) {
        return;
    }
    // No faster past the edge than a row beyond it.
    let y = p.y.clamp(view.top() - BAND, view.bottom() + BAND);
    let dy = crate::reading::text_selection::edge_delta(y, view, BAND, ui.input(|i| i.stable_dt));
    // At the end of them it stays, and draws nothing more.
    let more = if dy > 0.0 { folders.top() < view.top() - 0.5 } else { folders.bottom() > view.bottom() + 0.5 };
    if dy != 0.0 && more {
        ui.scroll_with_delta_animation(vec2(0.0, dy), egui::style::ScrollAnimation::none());
        ctx.request_repaint();
    }
}
