//! UI tests: a message window going on to the next message in the list, or back (issue #391),
//! by its toolbar's arrows or Ctrl+. and Ctrl+, as Outlook's has them, staying the same window.

use super::own_passes::{desktop, main_pass};
use super::*;

/// A pass of window `id` by itself with `events`: what it put out.
pub(super) fn window_pass(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, events: Vec<Event>) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the message isn't in a window drawn by itself") };
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, egui::ViewportInfo::default())].into_iter().collect();
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(940.0, 740.0)));
    let mut out = ctx.run_ui(RawInput { viewport_id: id, screen_rect: screen, events, viewports, ..Default::default() }, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

fn ctrl(key: Key) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: egui::Modifiers::COMMAND }
}

/// Ctrl+. shows the next message in the same window, Ctrl+, the one before; the window's
/// toolbar has both, the one with nothing to go to dimmed.
#[test]
fn a_message_window_goes_on_to_the_next_message_and_back() {
    let (mut a, _) = app("message-window-step");
    let rows = a.session.row_keys();
    a.run("message.popOut", json!({"key": rows[0].to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", rows[0].to_id()));
    // The first pass loads the fonts alone.
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let mut buttons: Vec<(String, bool)> = named_in(&drawn)
        .into_iter()
        .filter(|n| matches!(n.label.as_deref(), Some("Previous message" | "Next message")))
        .map(|n| (n.label.clone().unwrap_or_default(), n.disabled))
        .collect();
    buttons.sort();
    assert_eq!(buttons, [("Next message".to_string(), false), ("Previous message".to_string(), true)], "at the top of the list");
    window_pass(&ctx, &out, window, vec![ctrl(Key::Period)]);
    let shown = |app: &crate::SharedApp| MailApp::lock(app).session.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>();
    assert_eq!(shown(&app), [rows[1].clone()], "the next message");
    let out = main_pass(&ctx, &app);
    assert!(out.viewport_output.contains_key(&window), "in the same window");
    assert!(!out.viewport_output.contains_key(&egui::ViewportId::from_hash_of(("message-window", rows[1].to_id()))), "not a new one");
    window_pass(&ctx, &out, window, vec![ctrl(Key::Comma)]);
    assert_eq!(shown(&app), [rows[0].clone()], "and back");
    // Nothing before the first: the key does nothing, and says nothing. (Each window pass is
    // the one the main window's last pass gave, as eframe's is: it draws the message shown now.)
    let out = main_pass(&ctx, &app);
    window_pass(&ctx, &out, window, vec![ctrl(Key::Comma)]);
    assert_eq!(shown(&app), [rows[0].clone()]);
    assert_eq!(MailApp::lock(&app).ui.toast, None, "no error said");
    // Gone on to the next, and the first opened again from the list: two windows, not one
    // drawn twice (the first's own window was the one that went on).
    let out = main_pass(&ctx, &app);
    window_pass(&ctx, &out, window, vec![ctrl(Key::Period)]);
    assert_eq!(shown(&app), [rows[1].clone()]);
    MailApp::lock(&app).run("message.popOut", json!({"key": rows[0].to_id()}));
    let both = main_pass(&ctx, &app);
    let windows = both.viewport_output.keys().filter(|v| **v != egui::ViewportId::ROOT).count();
    assert_eq!(windows, 2, "{:?}", both.viewport_output.keys().collect::<Vec<_>>());
    assert_eq!(shown(&app).len(), 2);
}
