//! A menu bar's Edit items (the Mac's), done by the text box being typed in, as their keys are.
//! The system's own Edit items send their selectors to the window, which doesn't answer them
//! (egui's text boxes take keys and egui's events), so they'd stay greyed out; and with the
//! menu's keys (⌘C and the rest) the menu takes the key's press, which never reaches the window.
//! Each item gives the window its key's press, as Craft Anything's do (d2194e5a).

use egui::{Event, Key, Modifiers, RawInput};

/// An Edit item of the menu bar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditItem {
    Undo,
    Redo,
    Cut,
    Copy,
    Paste,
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
        EditItem::SelectAll => (Key::A, cmd),
    };
    let sent = [true, false].map(|pressed| Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
    raw.events.splice(0..0, sent);
}
