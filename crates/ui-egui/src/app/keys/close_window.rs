//! ⌘W on a Mac: the window it's pressed in closes, as its close button closes it (a message
//! being written asks first, the main window asks its usual questions). AppKit takes the key for
//! the menu bar's File › Close, which gives it back to the window in front as the key
//! ([`window_close_input`]). Elsewhere Ctrl+W is left alone: Alt+F4 closes a window there.

use egui::{Event, Key, Modifiers, RawInput, ViewportCommand};

/// Puts ⌘W (pressed and let go) first in `raw`, the input of the window in front, for File ›
/// Close picked in the Mac's menu bar.
pub fn window_close_input(raw: &mut RawInput) {
    let modifiers = Modifiers::MAC_CMD | Modifiers::COMMAND;
    let sent = [true, false].map(|pressed| Event::Key { key: Key::W, physical_key: Some(Key::W), pressed, repeat: false, modifiers });
    raw.events.splice(0..0, sent);
}

/// Closes the window being drawn when ⌘W alone was pressed in it, taking the key from its input;
/// ⌘⇧W and the others are left to the keys bound to them. Call it once a frame in each window,
/// before its keys are run. Only on a Mac.
pub(crate) fn close_on_cmd_w(ctx: &egui::Context) {
    if !cfg!(target_os = "macos") {
        return;
    }
    let pressed = ctx.input_mut(|i| {
        let mut pressed = false;
        i.events.retain(|event| {
            let close = matches!(
                event,
                Event::Key { key: Key::W, pressed: true, repeat: false, modifiers, .. }
                    if modifiers.command && !modifiers.ctrl && !modifiers.alt && !modifiers.shift
            );
            pressed |= close;
            !close
        });
        pressed
    });
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}
