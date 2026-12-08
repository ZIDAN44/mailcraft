use egui::{Event, Key, Modifiers, RawInput, ViewportCommand};

pub fn window_close_input(raw: &mut RawInput) {
    let modifiers = Modifiers::MAC_CMD | Modifiers::COMMAND;
    let sent = [true, false].map(|pressed| Event::Key { key: Key::W, physical_key: Some(Key::W), pressed, repeat: false, modifiers });
    raw.events.splice(0..0, sent);
}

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
