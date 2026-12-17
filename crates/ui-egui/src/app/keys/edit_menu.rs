//! Edit items, done by the text box being typed in as their keys are: a menu bar's (the Mac's),
//! and a text box's right-click menu's ([`text_box_menu`]). The system's own Edit items send their
//! selectors to the window, which doesn't answer them (egui's text boxes take keys and egui's
//! events), so they'd stay greyed out; and with the menu's keys (⌘C and the rest) the menu takes
//! the key's press, which never reaches the window. Each item gives the window its key's press,
//! as Craft Anything's do (d2194e5a).

use egui::{Event, Key, Modifiers, RawInput};

/// An Edit item of the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditItem {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
    /// The clipboard's text alone, in a message (issue #464).
    PastePlain,
    SelectAll,
}

/// `item` done in the window whose input `raw` is, about to be drawn: its key's press and release,
/// as egui-winit gives them, put ahead of the window's other events (the key's release, which the
/// menu lets through, may be among them). Call it before [`crate::clipboard_keys`], which runs Cut,
/// Copy and Paste's keys as for a key typed: Paste reads copied files, text or a picture, as ⌘V.
pub fn edit_item_input(raw: &mut RawInput, item: EditItem) {
    let cmd = Modifiers::MAC_CMD | Modifiers::COMMAND;
    let (key, modifiers) = match item {
        EditItem::Undo => (Key::Z, cmd),
        EditItem::Redo => (Key::Z, cmd | Modifiers::SHIFT),
        EditItem::Cut => (Key::X, cmd),
        EditItem::Copy => (Key::C, cmd),
        EditItem::Paste => (Key::V, cmd),
        EditItem::PastePlain => (Key::V, cmd | Modifiers::SHIFT),
        EditItem::SelectAll => (Key::A, cmd),
    };
    let sent = [true, false].map(|pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
    raw.events.splice(0..0, sent);
}

/// Where an item picked in a text box's menu waits for its window's next input.
fn picked_id(viewport: egui::ViewportId) -> egui::Id {
    egui::Id::unique("text box menu: picked").with(viewport)
}

/// `item` done in the window's next input, as its key, by the text box that has the keyboard then.
pub(crate) fn pick(ctx: &egui::Context, item: EditItem) {
    let picked = picked_id(ctx.viewport_id());
    ctx.data_mut(|d| d.insert_temp(picked, item));
    ctx.request_repaint();
}

/// The item picked in a text box's menu ([`text_box_menu`]) given to `raw`, its window's input,
/// as its key. Run first in the window's input, before [`crate::clipboard_keys`].
pub(crate) fn picked_input(ctx: &egui::Context, raw: &mut RawInput) {
    let id = picked_id(raw.viewport_id);
    if let Some(item) = ctx.data_mut(|d| d.get_temp::<EditItem>(id).inspect(|_| d.remove::<EditItem>(id))) {
        edit_item_input(raw, item);
    }
}

/// Says the text box `id` has a right-click menu of its own (the message's text, whose menu has
/// these items and more): [`text_box_menu`] leaves it alone.
pub(crate) fn own_menu(ctx: &egui::Context, id: egui::Id) {
    ctx.data_mut(|d| d.insert_temp(id.with("own text menu"), true));
}

/// Cut, Copy, Paste and Select all on a right-click in any text box (the search box, a dialog's
/// fields, the subject): egui's have no menu, so with the mouse alone nothing could be pasted,
/// as Craft Anything found (32911c2d). Run once a pass, after the window's contents. A choice
/// gives the box the keyboard back and its key in the window's next input ([`picked_input`]),
/// run as a key typed: Paste reads copied files, text or a picture, as Ctrl+V. Not in a page
/// (the browser): there it has its own menu, and no input hook to take the key.
pub(crate) fn text_box_menu(ctx: &egui::Context) {
    use egui::text_edit::TextEditState;
    if cfg!(target_arch = "wasm32") {
        return;
    }
    let (open, kept) = (egui::Id::unique("text box menu: for"), egui::Id::unique("text box menu: selection"));
    // egui moves a box's cursor on any press, the right button's too, so the selection the menu
    // acts on is the one the box being typed in had before: kept from each frame the right
    // button is left alone, with whether the box is for a password (never cut nor copied).
    let right = egui::PointerButton::Secondary;
    if !ctx.input(|i| i.pointer.button_pressed(right) || i.pointer.button_down(right) || i.pointer.button_released(right))
        && let Some(id) = ctx.memory(|m| m.focused())
        && let Some(range) = TextEditState::load(ctx, id).and_then(|s| s.cursor.char_range())
    {
        let password = ctx.output(|o| o.ime.as_ref().is_some_and(|ime| ime.purpose == egui::IMEPurpose::Password));
        ctx.data_mut(|d| d.insert_temp(kept, (id, range, password)));
    }
    if ctx.input(|i| i.pointer.secondary_clicked())
        && let Some(target) = text_box_under_pointer(ctx)
        && !ctx.data(|d| d.get_temp::<bool>(target.with("own text menu"))).unwrap_or(false)
    {
        // Its selection back: what's cut or copied.
        let selection =
            ctx.data(|d| d.get_temp::<(egui::Id, egui::text::CCursorRange, bool)>(kept)).filter(|(id, range, _)| *id == target && !range.is_empty());
        if let (Some((_, range, _)), Some(mut state)) = (selection, TextEditState::load(ctx, target)) {
            state.cursor.set_char_range(Some(range));
            state.store(ctx, target);
        }
        ctx.data_mut(|d| d.insert_temp(open, (target, selection.is_some_and(|(_, _, password)| !password))));
    }
    let Some((target, copies)) = ctx.data(|d| d.get_temp::<(egui::Id, bool)>(open)) else { return };
    let Some(response) = ctx.read_response(target) else {
        ctx.data_mut(|d| d.remove::<(egui::Id, bool)>(open));
        return;
    };
    let shown = crate::menus::right_click(&response, |ui| {
        ui.set_min_width(190.0);
        let items = [
            ("Cut", "Ctrl+X", EditItem::Cut, copies),
            ("Copy", "Ctrl+C", EditItem::Copy, copies),
            ("Paste", "Ctrl+V", EditItem::Paste, true),
            ("Select all", "Ctrl+A", EditItem::SelectAll, true),
        ];
        for (label, keys, item, enabled) in items {
            // As the message's own text menu writes them (`rich_edit::text_menu`).
            let button = egui::Button::new(tl!(label)).shortcut_text(tl!(keys));
            if ui.add_enabled(enabled, button).clicked() {
                let ctx = ui.ctx().clone();
                ctx.memory_mut(|m| m.request_focus(target));
                pick(&ctx, item);
                ui.close();
            }
        }
    });
    if shown.is_none() && !response.secondary_clicked() {
        ctx.data_mut(|d| d.remove::<(egui::Id, bool)>(open));
    }
}

/// The text box under the pointer, on the layer it's over.
fn text_box_under_pointer(ctx: &egui::Context) -> Option<egui::Id> {
    let pos = ctx.pointer_interact_pos()?;
    let layer = ctx.layer_id_at(pos)?;
    let under: Vec<egui::Id> =
        ctx.viewport(|v| v.this_pass.widgets.get_layer(layer).filter(|w| w.enabled && w.interact_rect.contains(pos)).map(|w| w.id).collect());
    // Every text box keeps its state under its own id; nothing else does.
    under.into_iter().rev().find(|id| egui::text_edit::TextEditState::load(ctx, *id).is_some())
}
