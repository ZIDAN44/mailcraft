//! Edit items, done by the text box being typed in (the search box here): the Mac menu bar's,
//! and a text box's right-click menu's; and pasting as plain text into a message.

use super::*;
use crate::{EditItem, edit_item_input};

/// A clipboard holding text.
struct Board(Option<String>);

impl crate::ClipboardRead for Board {
    fn files(&mut self) -> Vec<std::path::PathBuf> {
        Vec::new()
    }
    fn paste(&mut self) -> Option<Event> {
        self.0.clone().map(Event::Paste)
    }
}

/// A frame `t` seconds in, its input `events` and then `item` done in it, then MailCraft's
/// clipboard keys, as a Mac window's input hooks run them; what it copied. Seconds apart, so the
/// text box's undo keeps each change apart.
fn at(ctx: &egui::Context, a: &mut MailApp, board: &mut Board, t: f64, events: Vec<Event>, item: Option<EditItem>) -> Option<String> {
    let mut input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        time: Some(t),
        events,
        ..Default::default()
    };
    if let Some(item) = item {
        edit_item_input(&mut input, item);
    }
    crate::clipboard_keys(ctx, &mut input, board);
    let mut out = ctx.run_ui(input, |ui| a.ui(ui));
    out.textures_delta.clear();
    out.platform_output.commands.iter().find_map(|c| match c {
        egui::OutputCommand::CopyText(t) => Some(t.clone()),
        _ => None,
    })
}

/// Select all, Copy, Cut, Undo, Redo and Paste do in the search box what ⌘A, ⌘C, ⌘X, ⌘Z, ⇧⌘Z
/// and ⌘V do.
#[test]
fn the_edit_items_act_on_the_text_box_being_typed_in() {
    let (mut a, _) = app("edit-menu");
    let ctx = egui::Context::default();
    let mut board = Board(Some("pasted".into()));
    let mut t = 0.0;
    let mut step = |a: &mut MailApp, events: Vec<Event>, item: Option<EditItem>| {
        t += 2.0;
        let copied = at(&ctx, a, &mut board, t, events, item);
        t += 2.0;
        at(&ctx, a, &mut board, t, vec![], None);
        copied
    };
    step(&mut a, vec![], None);
    step(&mut a, vec![key(Key::E, Modifiers::COMMAND)], None);
    step(&mut a, vec![Event::Text("budget".into())], None);
    assert_eq!(a.ui.search_text, "budget");
    step(&mut a, vec![], Some(EditItem::SelectAll));
    assert_eq!(step(&mut a, vec![], Some(EditItem::Copy)).as_deref(), Some("budget"));
    assert_eq!(a.ui.search_text, "budget", "copying leaves the text");
    assert_eq!(step(&mut a, vec![], Some(EditItem::Cut)).as_deref(), Some("budget"));
    assert_eq!(a.ui.search_text, "");
    step(&mut a, vec![], Some(EditItem::Undo));
    assert_eq!(a.ui.search_text, "budget");
    step(&mut a, vec![], Some(EditItem::Redo));
    assert_eq!(a.ui.search_text, "");
    step(&mut a, vec![], Some(EditItem::Paste));
    assert_eq!(a.ui.search_text, "pasted");
}

/// A right-click on a text box (the search box) offers Cut, Copy, Paste and Select all, run as
/// their keys in the window's next input: Copy copies what was selected before the right-click
/// (the right press moves the cursor), Paste puts the clipboard's text in. Elsewhere it offers
/// none of them, and the message's text keeps its own menu.
#[test]
fn a_right_click_on_a_text_box_offers_cut_copy_and_paste() {
    let (mut a, _) = app("text-box-menu");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut board = Board(Some("pasted".into()));
    let mut t = 0.0;
    let mut step = |a: &mut MailApp, events: Vec<Event>| {
        t += 2.0;
        let copied = at(&ctx, a, &mut board, t, events, None);
        t += 2.0;
        at(&ctx, a, &mut board, t, vec![], None);
        copied
    };
    step(&mut a, vec![]);
    step(&mut a, vec![key(Key::E, Modifiers::COMMAND)]);
    step(&mut a, vec![Event::Text("budget".into())]);
    let search = ctx.memory(|m| m.focused()).unwrap();
    let rect = ctx.read_response(search).unwrap().rect;
    step(&mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    let right = |pressed| Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    step(&mut a, vec![Event::PointerMoved(rect.center())]);
    step(&mut a, vec![right(true), right(false)]);
    let names: Vec<String> = named(&ctx, &mut a, egui::vec2(1280.0, 800.0)).iter().filter_map(|n| n.label.clone()).collect();
    // Named with their keys, as the message's own text menu's.
    for item in ["Cut Ctrl+X", "Copy Ctrl+C", "Paste Ctrl+V", "Select all Ctrl+A"] {
        assert!(names.iter().any(|n| n == item), "{item} in {names:?}");
    }
    click_named(&ctx, &mut a, "Copy Ctrl+C");
    assert_eq!(step(&mut a, vec![]).as_deref(), Some("budget"), "what was selected is copied");
    assert_eq!(a.ui.search_text, "budget");
    step(&mut a, vec![right(true), right(false)]);
    click_named(&ctx, &mut a, "Paste Ctrl+V");
    step(&mut a, vec![]);
    assert_eq!(a.ui.search_text, "pasted", "the clipboard's text in place of what was selected");
    // Elsewhere (the folder pane's ground): none of them.
    let ground = egui::pos2(40.0, 700.0);
    step(&mut a, vec![Event::PointerMoved(ground)]);
    step(&mut a, vec![Event::PointerButton { pos: ground, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
    step(&mut a, vec![Event::PointerButton { pos: ground, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
    let names: Vec<String> = named(&ctx, &mut a, egui::vec2(1280.0, 800.0)).iter().filter_map(|n| n.label.clone()).collect();
    assert!(!names.iter().any(|n| n.starts_with("Paste")), "{names:?}");
}

/// A password field's menu offers Paste and Select all, never Cut or Copy, its text selected or
/// not; a field beside it offers them for what's selected.
#[test]
fn a_password_is_never_cut_or_copied() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let (mut text, mut secret) = ("hello world".to_string(), "hunter2".to_string());
    let (text_id, secret_id) = (egui::Id::unique("text"), egui::Id::unique("secret"));
    let mut run = |events: Vec<Event>| -> Vec<(String, bool)> {
        let input =
            RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(600.0, 400.0))), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| {
            ui.add(egui::TextEdit::singleline(&mut text).id(text_id));
            ui.add(egui::TextEdit::singleline(&mut secret).id(secret_id).password(true));
            crate::app::text_box_menu(ui.ctx());
        });
        out.textures_delta.clear();
        named_in(&out).into_iter().filter_map(|n| Some((n.label?, n.disabled))).collect()
    };
    run(vec![]);
    for (id, copies) in [(text_id, true), (secret_id, false)] {
        ctx.memory_mut(|m| m.request_focus(id));
        run(vec![]);
        let mut state = egui::text_edit::TextEditState::load(&ctx, id).unwrap();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(5))));
        state.store(&ctx, id);
        run(vec![]);
        let at = ctx.read_response(id).unwrap().rect.center();
        run(vec![Event::PointerMoved(at)]);
        run(vec![Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: true, modifiers: Modifiers::NONE }]);
        run(vec![Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed: false, modifiers: Modifiers::NONE }]);
        let items = run(vec![]);
        let on = |name: &str| items.iter().any(|(n, disabled)| n == name && !disabled);
        assert_eq!(on("Copy Ctrl+C"), copies, "{id:?}: {items:?}");
        assert_eq!(on("Cut Ctrl+X"), copies, "{id:?}: {items:?}");
        assert!(on("Paste Ctrl+V"), "{id:?}: {items:?}");
        run(vec![Event::Key { key: Key::Escape, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE }]);
        run(vec![]);
    }
}

/// Issue #464: text copied from a web page, pasted into a message with Ctrl+Shift+V or the text's
/// **Paste as plain text**, is its text alone, written as the text where it goes; Ctrl+V keeps
/// its look. Where no text is typed in, Ctrl+Shift+V is still Move to a folder.
#[test]
fn ctrl_shift_v_pastes_the_text_alone() {
    let (mut a, _) = app("paste-plain");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut board = Board(Some("Big news".into()));
    let mut t = 0.0;
    let mut step = |a: &mut MailApp, events: Vec<Event>| {
        t += 2.0;
        at(&ctx, a, &mut board, t, events, None);
    };
    let cs = Modifiers::COMMAND | Modifiers::SHIFT;
    // Not typing: Move to a folder, as ever.
    step(&mut a, vec![]);
    step(&mut a, vec![key(Key::V, cs)]);
    assert!(matches!(a.ui.dialog, Some(crate::Dialog::MoveTo { .. })), "Move to a folder");
    a.ui.dialog = None;

    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "News", "body": "Read: "}));
    step(&mut a, vec![]);
    let id = crate::rich_edit::body_id(a.session.compose.as_ref().expect("a message is written"));
    ctx.memory_mut(|m| m.request_focus(id));
    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(6))));
    state.store(&ctx, id);
    step(&mut a, vec![]);
    crate::TEST_CLIPBOARD_HTML.with(|h| *h.borrow_mut() = Some("<p><b>Big news</b></p>".to_string()));
    let body = |a: &MailApp| a.session.compose.as_ref().map(|c| (c.body.clone(), c.styles.style(7).bold, c.styles.style(15).bold));
    step(&mut a, vec![key(Key::V, cs)]);
    assert_eq!(body(&a).map(|b| (b.0, b.1)), Some(("Read: Big news".to_string(), false)), "its text alone");
    assert!(a.ui.dialog.is_none(), "not Move to a folder");
    step(&mut a, vec![key(Key::V, Modifiers::COMMAND)]);
    assert_eq!(body(&a), Some(("Read: Big newsBig news".to_string(), false, true)), "Ctrl+V keeps its look");

    // From the text's right-click menu, copied in italics this time: written as the bold text
    // before it.
    crate::TEST_CLIPBOARD_HTML.with(|h| *h.borrow_mut() = Some("<p><i>Big news</i></p>".to_string()));
    step(&mut a, vec![]);
    let rect = ctx.read_response(id).unwrap().rect;
    let right = |pressed| Event::PointerButton { pos: rect.center(), button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE };
    step(&mut a, vec![Event::PointerMoved(rect.center())]);
    step(&mut a, vec![right(true), right(false)]);
    click_named(&ctx, &mut a, "Paste as plain text Ctrl+Shift+V");
    for _ in 0..3 {
        step(&mut a, vec![]);
    }
    crate::TEST_CLIPBOARD_HTML.with(|h| *h.borrow_mut() = None);
    let c = a.session.compose.clone().expect("a message is written");
    assert_eq!(c.body.matches("Big news").count(), 3, "{:?}", c.body);
    let last = c.styles.style(c.body.chars().count() - 1);
    assert!(last.bold && !last.italic, "its text alone, as the text before it: {last:?}");
}

/// Issue #464 in the browser, which runs none of MailCraft's clipboard keys: Ctrl+Shift+V is the
/// browser's own paste of the text alone, not held back from it, and in a text box it pastes
/// there; it was held back, and in a box other than the message's it was Move to a folder.
#[test]
fn in_the_browser_ctrl_shift_v_pastes_where_text_is_typed() {
    assert!(!crate::browser_claims_key("V", true, false, true, false), "Ctrl+Shift+V is the browser's");
    let (mut a, _) = app("paste-plain-web");
    let ctx = egui::Context::default();
    let mut t = 0.0;
    let mut step = |a: &mut MailApp, events: Vec<Event>| {
        t += 2.0;
        let screen_rect = Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0)));
        let mut out = ctx.run_ui(RawInput { screen_rect, time: Some(t), events, ..Default::default() }, |ui| a.ui(ui));
        out.textures_delta.clear();
    };
    step(&mut a, vec![]);
    step(&mut a, vec![key(Key::E, Modifiers::COMMAND)]);
    step(&mut a, vec![]);
    // The browser's paste comes with the key.
    step(&mut a, vec![key(Key::V, Modifiers::COMMAND | Modifiers::SHIFT), Event::Paste("budget".into())]);
    step(&mut a, vec![]);
    assert_eq!(a.ui.search_text, "budget");
    assert!(a.ui.dialog.is_none(), "not Move to a folder");
}
