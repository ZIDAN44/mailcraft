//! The sizes the panes were dragged to, kept while the window has no room for them.
//!
//! egui stores a panel's size as it was drawn, so a window made small for a moment (opened before
//! it's maximized, or restored and maximized again) left the list at the size it was squeezed to,
//! and that was saved as the user's (issue #488). [`PaneSizes`] says what the user chose: the panel
//! is given that again before it's drawn, and what it was squeezed to is never taken for it.

use egui::containers::panel::PanelState;

use super::*;

/// The id egui keeps a panel called `name`'s size under, shown in `ui`.
fn panel_id(ui: &Ui, name: &str) -> egui::Id {
    ui.scope_id().with_salt(egui::IdSalt::new(name))
}

/// Before the panel `name` is drawn in `ui`: it's as wide (or as high) as the user had it (`kept`).
/// egui then draws it as large of that as there's room for.
pub(super) fn give(ui: &Ui, name: &str, kept: Option<f32>) {
    let Some(size) = kept else { return };
    let id = panel_id(ui, name);
    // Before its first frame it starts at its default size, which is the one kept.
    let Some(was) = PanelState::load(ui, id) else { return };
    let outer_rect = egui::Rect::from_min_size(was.outer_rect.min, egui::Vec2::splat(size));
    ui.data_mut(|d| d.insert_persisted(id, PanelState { outer_rect }));
}

/// After the panel `name` was drawn `shown` points wide (or high), of `most` there was room for:
/// the size the user has it at. Not while it's being dragged (a drag that closes the folder pane
/// isn't a size for it), nor one it was only squeezed to.
pub(super) fn taken(ui: &Ui, name: &str, kept: Option<f32>, shown: f32, most: f32) -> Option<f32> {
    let dragged = ui.read_response(panel_id(ui, name).with("__resize")).is_some_and(|r| r.dragged());
    let squeezed = kept.is_some_and(|k| k > most && shown >= most - 1.0);
    if dragged || squeezed { kept } else { PaneSizes::kept(shown).or(kept) }
}
