//! A message's subject changed in its own window (issue #392), as Outlook's lets it be: a pencil
//! beside the subject makes it a box; Escape there leaves the subject as it was and the window
//! open. A message the server replaced by a copy with the new subject stays in its window.

use super::own_passes::{desktop, main_pass};
use super::*;

/// A pass of window `id` by itself with `events`: what it put out.
fn window_pass(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, events: Vec<Event>) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the message isn't in a window drawn by itself") };
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, egui::ViewportInfo::default())].into_iter().collect();
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(940.0, 740.0)));
    let mut out = ctx.run_ui(RawInput { viewport_id: id, screen_rect: screen, events, viewports, ..Default::default() }, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

/// Where in a window's pass `out` the control named `label` is.
pub(super) fn at(out: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
    named_in(out).iter().filter(|n| n.label.as_deref() == Some(label)).find_map(Named::centre)
}

/// A click at `pos` in window `id`: the pointer coming, the button down, then up.
pub(super) fn click_in(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, pos: egui::Pos2) {
    let press = |pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    window_pass(ctx, out, id, vec![Event::PointerMoved(pos)]);
    window_pass(ctx, out, id, vec![press(true)]);
    window_pass(ctx, out, id, vec![press(false)]);
}

#[test]
fn the_subject_is_edited_in_the_messages_window() {
    let (mut a, _) = app("window-edit-subject");
    let key = a.session.row_keys()[0].clone();
    let was = a.session.summary(&key).map(|m| m.subject.clone()).unwrap();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let pencil = at(&drawn, "Edit subject").expect("a pencil beside the subject");
    click_in(&ctx, &out, window, pencil);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    assert!(at(&drawn, "Subject").is_some(), "the subject made a box");
    let subject = |app: &crate::SharedApp| MailApp::lock(app).session.summary(&key).map(|m| m.subject.clone()).unwrap_or_default();
    let open = |app: &crate::SharedApp| MailApp::lock(app).session.windows.iter().any(|w| w.key == key);

    // Escape: the subject as it was, the window still open.
    window_pass(&ctx, &out, window, vec![Event::Text("Not this".into())]);
    window_pass(&ctx, &out, window, vec![key_event(Key::Escape)]);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    assert!(open(&app), "Escape in the box closed the window");
    assert_eq!(subject(&app), was);
    assert!(at(&drawn, "Subject").is_none(), "the box gone");

    // Typed and Enter: kept.
    click_in(&ctx, &out, window, pencil);
    // A pass for the box to take the keyboard, as the window draws between a click and a key.
    window_pass(&ctx, &out, window, vec![]);
    window_pass(&ctx, &out, window, vec![Event::Text("Filed: done".into())]);
    window_pass(&ctx, &out, window, vec![key_event(Key::Enter)]);
    main_pass(&ctx, &app);
    assert_eq!(subject(&app), "Filed: done");
    assert!(open(&app));

    // Ctrl+Z (Cmd+Z) there puts the old one back, as in the main window; the window stays.
    window_pass(&ctx, &out, window, vec![]);
    window_pass(&ctx, &out, window, vec![super::key(Key::Z, Modifiers::COMMAND)]);
    main_pass(&ctx, &app);
    assert_eq!(subject(&app), was, "undone in the message's window");
    assert!(open(&app));

    // Replaced on the server by a copy under another key: the same window shows it.
    let to = MessageKey { uid: key.uid + 10_000, ..key.clone() };
    MailApp::lock(&app).session.apply(mailcraft_engine::model::Event::Replaced { from: key.clone(), to: to.clone() });
    let out = main_pass(&ctx, &app);
    assert!(MailApp::lock(&app).session.windows.iter().any(|w| w.key == to), "the window's message followed");
    assert!(out.viewport_output.contains_key(&window), "in the same window");
    assert!(!out.viewport_output.contains_key(&egui::ViewportId::from_hash_of(("message-window", to.to_id()))), "not a new one");
}

fn key_event(k: Key) -> Event {
    key(k, Modifiers::NONE)
}

/// Ctrl+. and Ctrl+, typed in the subject box are the box's: the window stays on the message
/// (it went on, the box left behind holding Escape, and neither Escape closed the box nor the
/// window). Escape then puts the box away, and Escape again closes the window.
#[test]
fn the_windows_keys_wait_for_the_subject_box() {
    let (mut a, _) = app("window-edit-subject-keys");
    let key = a.session.row_keys()[0].clone();
    let was = a.session.summary(&key).map(|m| m.subject.clone()).unwrap();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let pencil = at(&drawn, "Edit subject").expect("a pencil beside the subject");
    click_in(&ctx, &out, window, pencil);
    window_pass(&ctx, &out, window, vec![]);
    window_pass(&ctx, &out, window, vec![Event::Text("Half typed".into())]);
    let shown = |app: &crate::SharedApp| MailApp::lock(app).session.windows.iter().map(|w| w.key.clone()).collect::<Vec<_>>();
    for k in [Key::Period, Key::Comma] {
        window_pass(&ctx, &out, window, vec![super::key(k, Modifiers::COMMAND)]);
        main_pass(&ctx, &app);
        assert_eq!(shown(&app), std::slice::from_ref(&key), "{k:?} in the box isn't a step");
    }
    let out = main_pass(&ctx, &app);
    window_pass(&ctx, &out, window, vec![key_event(Key::Escape)]);
    main_pass(&ctx, &app);
    assert_eq!(shown(&app), std::slice::from_ref(&key), "Escape put the box away, not the window");
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    assert!(at(&drawn, "Subject").is_none(), "the box gone");
    window_pass(&ctx, &out, window, vec![key_event(Key::Escape)]);
    main_pass(&ctx, &app);
    assert!(shown(&app).is_empty(), "Escape again closed the window: {:?}", shown(&app));
    assert_eq!(MailApp::lock(&app).session.summary(&key).map(|m| m.subject.clone()), Some(was), "nothing changed");
}

/// A subject box drawn without the keyboard, none asked for (left behind): put away, so Escape
/// closes the window.
#[test]
fn a_subject_box_left_behind_is_put_away() {
    let (mut a, _) = app("window-edit-subject-left");
    let key = a.session.row_keys()[0].clone();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    window_pass(&ctx, &out, window, vec![]);
    ctx.data_mut(|d| d.insert_temp(crate::reading::subject_edit_id(true, &key), ("Left".to_string(), false)));
    window_pass(&ctx, &out, window, vec![]);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    assert!(at(&drawn, "Subject").is_none(), "the box put away");
    window_pass(&ctx, &out, window, vec![key_event(Key::Escape)]);
    main_pass(&ctx, &app);
    assert!(MailApp::lock(&app).session.windows.is_empty(), "Escape closed the window");
}

/// A pass of window `id` at `time` (seconds): egui's undo in a text box groups what's typed by
/// time.
fn window_pass_at(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, time: f64, events: Vec<Event>) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the message isn't in a window drawn by itself") };
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, egui::ViewportInfo::default())].into_iter().collect();
    let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(940.0, 740.0)));
    let input = RawInput { viewport_id: id, screen_rect: screen, events, viewports, time: Some(time), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

/// Ctrl+Z in the subject box undoes what was typed there: the subject kept and MailCraft's Undo
/// are left alone (a subject changed before stays changed).
#[test]
fn ctrl_z_in_the_subject_box_is_the_boxs() {
    let (mut a, _) = app("window-edit-subject-undo-typing");
    let key = a.session.row_keys()[0].clone();
    a.run("message.popOut", json!({"key": key.to_id()}));
    // A subject changed before: Undo would put it back.
    a.run("mail.editSubject", json!({"key": key.to_id(), "subject": "Kept"}));
    let app = a.shared();
    let undos = MailApp::lock(&app).session.undo.len();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass_at(&ctx, &out, window, 1.0, vec![]);
    let pencil = at(&drawn, "Edit subject").expect("a pencil beside the subject");
    let press = |pressed| Event::PointerButton { pos: pencil, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    window_pass_at(&ctx, &out, window, 1.1, vec![Event::PointerMoved(pencil)]);
    window_pass_at(&ctx, &out, window, 1.2, vec![press(true)]);
    window_pass_at(&ctx, &out, window, 1.3, vec![press(false)]);
    window_pass_at(&ctx, &out, window, 1.4, vec![]);
    window_pass_at(&ctx, &out, window, 5.0, vec![Event::Text("Typed".into())]);
    let typed = || ctx.data(|d| d.get_temp::<(String, bool)>(crate::reading::subject_edit_id(true, &key))).map(|(t, _)| t);
    assert_eq!(typed().as_deref(), Some("Typed"));
    window_pass_at(&ctx, &out, window, 10.0, vec![super::key(Key::Z, Modifiers::COMMAND)]);
    window_pass_at(&ctx, &out, window, 10.1, vec![]);
    main_pass(&ctx, &app);
    assert_eq!(typed().as_deref(), Some("Kept"), "the typing undone in the box");
    assert_eq!(MailApp::lock(&app).session.summary(&key).map(|m| m.subject.clone()).as_deref(), Some("Kept"), "the subject kept");
    assert_eq!(MailApp::lock(&app).session.undo.len(), undos, "MailCraft's Undo left alone");
}

/// The subject box takes no more than a subject keeps (mailcraft_mime::SUBJECT_MAX characters).
#[test]
fn the_subject_box_stops_at_a_subjects_length() {
    let (mut a, _) = app("window-edit-subject-long");
    let key = a.session.row_keys()[0].clone();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let pencil = at(&drawn, "Edit subject").expect("a pencil beside the subject");
    click_in(&ctx, &out, window, pencil);
    window_pass(&ctx, &out, window, vec![]);
    let long = "y".repeat(mailcraft_engine::mime::SUBJECT_MAX + 100);
    window_pass(&ctx, &out, window, vec![Event::Text(long)]);
    let typed = ctx.data(|d| d.get_temp::<(String, bool)>(crate::reading::subject_edit_id(true, &key))).map(|(t, _)| t).unwrap_or_default();
    assert_eq!(typed.chars().count(), mailcraft_engine::mime::SUBJECT_MAX);
}

/// A message window narrower than the pencil beside its subject: drawn, not stopped by a width
/// below nothing (egui's "Negative desired size").
#[test]
fn a_window_narrower_than_the_pencil_is_drawn() {
    let (mut a, _) = app("window-edit-subject-narrow");
    let key = a.session.row_keys()[0].clone();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let Some(draw) = out.viewport_output.get(&window).and_then(|v| v.viewport_ui_cb.clone()) else { panic!("no message window") };
    for width in [5.0, 20.0, 40.0, 60.0] {
        let viewports: egui::ViewportIdMap<egui::ViewportInfo> =
            [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (window, egui::ViewportInfo::default())].into_iter().collect();
        let screen = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(width, 400.0)));
        let mut drawn = ctx.run_ui(RawInput { viewport_id: window, screen_rect: screen, viewports, ..Default::default() }, |ui| draw(ui));
        drawn.textures_delta.clear();
    }
}

/// Enter while an input method is composing (Japanese, Chinese, Korean…) is the input method's: it
/// ends the composition, and the box stays, with nothing changed. Enter after that keeps the
/// subject.
#[test]
fn enter_while_composing_is_the_input_methods() {
    let (mut a, _) = app("window-edit-subject-ime");
    let key = a.session.row_keys()[0].clone();
    let was = a.session.summary(&key).map(|m| m.subject.clone()).unwrap();
    a.run("message.popOut", json!({"key": key.to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", key.to_id()));
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let pencil = at(&drawn, "Edit subject").expect("a pencil beside the subject");
    click_in(&ctx, &out, window, pencil);
    window_pass(&ctx, &out, window, vec![]);
    let preedit = |text: &str| Event::Ime(egui::ImeEvent::Preedit { text: text.into(), active_range_chars: None });
    window_pass(&ctx, &out, window, vec![preedit("\u{304b}")]);
    window_pass(&ctx, &out, window, vec![preedit("\u{4fa1}")]);
    // The input method's Enter: its key, then (some integrations) the commit in the next pass.
    window_pass(&ctx, &out, window, vec![key_event(Key::Enter)]);
    window_pass(&ctx, &out, window, vec![Event::Ime(egui::ImeEvent::Commit("\u{4fa1}".into()))]);
    main_pass(&ctx, &app);
    let subject = |app: &crate::SharedApp| MailApp::lock(app).session.summary(&key).map(|m| m.subject.clone()).unwrap_or_default();
    assert_eq!(subject(&app), was, "nothing kept while composing");
    let typed = || ctx.data(|d| d.get_temp::<(String, bool)>(crate::reading::subject_edit_id(true, &key))).map(|(t, _)| t);
    assert_eq!(typed().as_deref(), Some("\u{4fa1}"), "the box stays, with what was composed");
    window_pass(&ctx, &out, window, vec![key_event(Key::Enter)]);
    main_pass(&ctx, &app);
    assert_eq!(subject(&app), "\u{4fa1}", "Enter then keeps it");
}
