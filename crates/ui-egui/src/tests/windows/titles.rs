//! What the windows are titled.

use super::*;

/// Every title the windows are given in `passes` of the main window, run as the desktop runs
/// them (its windows of their own as windows): as each opens, and as it changes.
fn titles_given(ctx: &egui::Context, app: &crate::SharedApp, passes: usize) -> Vec<String> {
    let mut titles = Vec::new();
    for _ in 0..passes {
        let mut a = MailApp::lock(app);
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            a.logic(ui.ctx());
            a.ui(ui);
        });
        out.textures_delta.clear();
        for v in out.viewport_output.values() {
            titles.extend(v.builder.title.clone());
            titles.extend(v.commands.iter().filter_map(|c| match c {
                egui::ViewportCommand::Title(t) => Some(t.clone()),
                _ => None,
            }));
        }
    }
    titles
}

/// A subject with a NUL in it (a message's `=?utf-8?q?a=00b?=`, or one pasted) titles its window
/// without it: winit's X11 window takes a title as a C string and panicked on one (WordCraft's
/// eb7d54c5). Every title given as the message's window opens.
#[test]
fn a_window_title_never_holds_a_nul() {
    let (mut a, _) = app("nul-title");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({ "subject": "a\u{0}b" }));
    let app = a.shared();
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let titles = titles_given(&ctx, &app, 3);
    assert!(titles.iter().any(|t| t.starts_with("ab")), "the subject titles its window: {titles:?}");
    assert!(titles.iter().all(|t| !t.contains('\0')), "{titles:?}");
}
