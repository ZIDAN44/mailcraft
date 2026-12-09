//! UI tests: a window of its own keeps the size it was given (issue #390). A message window
//! sized and closed opened at that size, then went back to its first size: each pass gave egui
//! the size it opens at, and egui takes a size that differs from the last as one to make it.

use super::own_passes::{desktop, main_pass};
use super::*;

/// A pass of window `id` by itself, given what the system says of it (`info`): what it put out.
fn window_pass(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, info: egui::ViewportInfo) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the message isn't in a window drawn by itself") };
    let size = info.inner_rect.map_or(egui::vec2(940.0, 740.0), |r| r.size());
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, info)].into_iter().collect();
    let input = RawInput { viewport_id: id, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), viewports, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

/// A message window made smaller and closed: the next opens at that size, and stays so.
#[test]
fn a_message_window_keeps_the_size_it_was_given() {
    let (a, _) = app("message-window-size");
    let keys: Vec<MessageKey> = a.session.list.iter().take(2).map(|m| m.key.clone()).collect();
    let app = a.shared();
    let (ctx, _) = desktop();
    main_pass(&ctx, &app);
    let id = |k: &MessageKey| egui::ViewportId::from_hash_of(("message-window", k.to_id()));
    MailApp::lock(&app).run("message.popOut", json!({"key": keys[0].to_id()}));
    let out = main_pass(&ctx, &app);
    let sized = egui::ViewportInfo {
        outer_rect: Some(egui::Rect::from_min_size(egui::pos2(200.0, 150.0), egui::vec2(700.0, 550.0))),
        inner_rect: Some(egui::Rect::from_min_size(egui::pos2(200.0, 180.0), egui::vec2(700.0, 520.0))),
        ..Default::default()
    };
    window_pass(&ctx, &out, id(&keys[0]), sized.clone());
    let closing = egui::ViewportInfo { events: vec![egui::ViewportEvent::Close], ..sized.clone() };
    window_pass(&ctx, &out, id(&keys[0]), closing);
    main_pass(&ctx, &app);
    // The next message's window.
    MailApp::lock(&app).run("message.popOut", json!({"key": keys[1].to_id()}));
    let out = main_pass(&ctx, &app);
    // eframe keeps the builder the window was made with, and makes what each pass's differs in.
    let mut made = out.viewport_output.get(&id(&keys[1])).expect("the next message's window").builder.clone();
    assert_eq!(made.inner_size, Some(egui::vec2(700.0, 520.0)), "it opens as big as the last was");
    window_pass(&ctx, &out, id(&keys[1]), sized.clone());
    for _ in 0..2 {
        let later = main_pass(&ctx, &app);
        let builder = later.viewport_output.get(&id(&keys[1])).map(|v| v.builder.clone()).expect("the window, still open");
        let (commands, _) = made.patch(builder);
        assert!(!commands.iter().any(|c| matches!(c, egui::ViewportCommand::InnerSize(_))), "and isn't made another size: {commands:?}");
    }
    // Closed from its toolbar (Reply, Delete, Archive close it), not its title bar, and the
    // same message opened again: where the last was, as big.
    MailApp::lock(&app).act(crate::Action::Run("message.closeWindow", json!({"key": keys[1].to_id()})));
    main_pass(&ctx, &app);
    MailApp::lock(&app).run("message.popOut", json!({"key": keys[1].to_id()}));
    let again = main_pass(&ctx, &app);
    let b = &again.viewport_output.get(&id(&keys[1])).expect("its window again").builder;
    assert_eq!((b.position, b.inner_size), (Some(egui::pos2(200.0, 150.0)), Some(egui::vec2(700.0, 520.0))), "opened again as the last was");
}
