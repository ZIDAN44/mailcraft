//! UI tests: an item opened (an event, a task, a contact, a person) in a window of its own
//! (issue #370), moved and sized as a message's is, the main window waiting behind it.

use super::own_passes::{desktop, main_pass};
use super::*;
use crate::SharedApp;
use crate::app::item_viewport;

/// A pass of the item window `id` by itself, `size` big, given `events` and what the system says
/// of the window (`info`): what it put out.
fn item_pass(
    ctx: &egui::Context,
    out: &egui::FullOutput,
    id: egui::ViewportId,
    size: egui::Vec2,
    events: Vec<Event>,
    info: egui::ViewportInfo,
) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the item isn't in a window drawn by itself") };
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, info)].into_iter().collect();
    let input =
        RawInput { viewport_id: id, screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, viewports, ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

/// The item window's pass at `size`, nothing happening: its texts, once it has settled (its
/// buttons find their place under the form in a second pass).
fn item_texts(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, size: egui::Vec2) -> Vec<Drawn> {
    item_pass(ctx, out, id, size, vec![], egui::ViewportInfo::default());
    item_pass(ctx, out, id, size, vec![], egui::ViewportInfo::default());
    texts_in(&item_pass(ctx, out, id, size, vec![], egui::ViewportInfo::default()).shapes)
}

/// The app shared as the desktop's is, the item `open` gives opened, after the main window's
/// first passes (what the last gave).
fn opened(name: &str, open: impl FnOnce(&mut MailApp) -> Dialog) -> (SharedApp, egui::Context, egui::FullOutput) {
    let (mut a, _) = app(name);
    let d = open(&mut a);
    a.ui.dialog = Some(d);
    let app = a.shared();
    let (ctx, _) = desktop();
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    (app, ctx, out)
}

/// Someone in the sample mailbox: the first message's sender.
fn someone(a: &MailApp) -> String {
    a.session.list.first().map(|m| m.from.email.clone()).unwrap_or_default()
}

/// Each item opens in a window of its own, which the system lets the user size, drawn by itself;
/// the main window doesn't draw the form.
#[test]
fn an_item_opens_in_a_window_of_its_own() {
    type Open = fn(&mut MailApp) -> Dialog;
    let items: [(&str, &str, Open); 4] = [
        ("event", "New event", |a| Dialog::new_event(&a.session, None)),
        ("task", "New task", |a| Dialog::new_task(&a.session, None)),
        ("contact", "New contact", |_| Dialog::new_contact()),
        ("person", "Search within everything with them", |a| {
            let email = someone(a);
            Dialog::person(&mut a.session, &email)
        }),
    ];
    for (kind, heading, open) in items {
        let (_app, ctx, out) = opened(&format!("item-window-{kind}"), open);
        let id = item_viewport(kind);
        let v = out.viewport_output.get(&id).unwrap_or_else(|| panic!("the {kind} has no window of its own"));
        assert!(v.class == egui::ViewportClass::Deferred, "the {kind}'s window is drawn by itself");
        assert_ne!(v.builder.resizable, Some(false), "the {kind}'s window can be sized");
        assert!(v.builder.min_inner_size.is_some(), "and is never too small for its form");
        let main: Vec<String> = texts_in(&out.shapes).into_iter().map(|d| d.text).collect();
        assert!(!has(&main, heading), "the main window doesn't draw the {kind}'s form: {main:?}");
        let own: Vec<String> = item_texts(&ctx, &out, id, egui::vec2(640.0, 720.0)).into_iter().map(|d| d.text).collect();
        assert!(has(&own, heading), "its own window does: {own:?}");
    }
}

/// The form fills its window as the user sizes it: wider, its fields and buttons reach further;
/// taller, its buttons stay at the bottom.
#[test]
fn an_items_form_fills_its_window() {
    let (_app, ctx, out) = opened("item-window-sized", |a| Dialog::new_event(&a.session, None));
    let id = item_viewport("event");
    let save = |size: egui::Vec2| {
        let texts = item_texts(&ctx, &out, id, size);
        texts.into_iter().filter(|d| d.text == "Save").map(|d| d.rect).next_back().unwrap_or_else(|| panic!("no Save at {size:?}"))
    };
    let small = save(egui::vec2(640.0, 720.0));
    let wide = save(egui::vec2(1000.0, 720.0));
    assert!((wide.right() - small.right() - 360.0).abs() < 2.0, "the buttons follow the window's right edge: {small:?} then {wide:?}");
    let tall = save(egui::vec2(640.0, 1000.0));
    assert!((tall.bottom() - small.bottom() - 280.0).abs() < 2.0, "and its bottom: {small:?} then {tall:?}");
    assert!(tall.bottom() > 1000.0 - 24.0 - 32.0, "against the bottom margin: {tall:?}");
}

/// A contact's fields are scrolled by the window's form, as far as its buttons reach: the part
/// of the form that scrolls over the main window put a second scroll bar inside the window's, and
/// its fields ended short of the buttons.
#[test]
fn a_contacts_fields_reach_as_far_as_its_buttons_in_its_window() {
    let (_app, ctx, out) = opened("item-window-contact-fields", |_| Dialog::new_contact());
    ctx.enable_accesskit();
    let id = item_viewport("contact");
    let size = egui::vec2(640.0, 720.0);
    // What a screen reader is told comes as it changes: every pass's, the last of each.
    let nodes: Vec<Named> = (0..3).flat_map(|_| named_in(&item_pass(&ctx, &out, id, size, vec![], egui::ViewportInfo::default()))).collect();
    // The fields' boxes (the first, Full name, as wide as each) and the Cancel button.
    let field = nodes.iter().filter(|n| n.role == egui::accesskit::Role::TextInput).filter_map(|n| n.rect).min_by(|a, b| a.top().total_cmp(&b.top()));
    let cancel = nodes.iter().rev().find(|n| n.name() == Some("Cancel")).and_then(|n| n.rect);
    let (Some(field), Some(cancel)) = (field, cancel) else { panic!("no text box or Cancel") };
    // As far as the buttons but for the scroll bar beside the fields (its 6 points).
    assert!(cancel.right() - field.right() < 8.0, "the fields end where the buttons do: {field:?} and {cancel:?}");
}

/// At the least size its window can be, nothing of a form is cut at the right: the rows of an
/// event's dates and of a person's parts don't wrap (they were cut in a window 440 points wide).
#[test]
fn nothing_of_an_items_form_is_cut_at_its_windows_least_width() {
    type Open = fn(&mut MailApp) -> Dialog;
    let items: [(&str, Open); 2] = [
        ("event", |a| Dialog::new_event(&a.session, None)),
        ("person", |a| {
            let email = someone(a);
            Dialog::person(&mut a.session, &email)
        }),
    ];
    for (kind, open) in items {
        let (_app, ctx, out) = opened(&format!("item-window-least-{kind}"), open);
        let id = item_viewport(kind);
        let least = out.viewport_output.get(&id).and_then(|v| v.builder.min_inner_size).expect("a least size");
        let texts = item_texts(&ctx, &out, id, least);
        let edge = least.x - crate::sizes::GAP_L + 1.0;
        let cut: Vec<&Drawn> = texts.iter().filter(|d| d.seen() && d.ink.right() > edge).collect();
        assert!(cut.is_empty(), "the {kind}'s form runs past the window's margin at {least:?}: {cut:?}");
    }
}

/// Save in an event's window of its own saves it, in that window's pass, and the window goes.
#[test]
fn an_event_is_saved_from_its_window() {
    let (app, ctx, out) = opened("item-window-save", |a| Dialog::new_event(&a.session, None));
    let id = item_viewport("event");
    if let Some(Dialog::Event(f)) = MailApp::lock(&app).ui.dialog.as_mut() {
        f.summary = "Planning".into();
    }
    let size = egui::vec2(640.0, 720.0);
    let save = item_texts(&ctx, &out, id, size).into_iter().filter(|d| d.text == "Save").map(|d| d.rect.center()).next_back().expect("Save");
    let press = |pressed| Event::PointerButton { pos: save, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for events in [vec![Event::PointerMoved(save)], vec![press(true)], vec![press(false)]] {
        item_pass(&ctx, &out, id, size, events, egui::ViewportInfo::default());
    }
    let a = MailApp::lock(&app);
    assert!(a.session.pim.values().flat_map(|p| p.events.iter()).any(|e| e.event.summary == "Planning"), "the event is saved");
    assert!(a.ui.dialog.is_none(), "and its form put away");
    drop(a);
    assert!(!main_pass(&ctx, &app).viewport_output.contains_key(&id), "its window goes");
}

/// Its window closed by its title bar puts the form away, as Cancel does; so does Esc there. The
/// main window then no longer has it.
#[test]
fn an_items_window_closes_as_its_form_is_put_away() {
    let closing = egui::ViewportInfo { events: vec![egui::ViewportEvent::Close], ..Default::default() };
    for (how, events, info) in [("title bar", vec![], closing), ("Esc", vec![key(Key::Escape, Modifiers::NONE)], egui::ViewportInfo::default())] {
        let (app, ctx, out) = opened("item-window-close", |a| Dialog::new_task(&a.session, None));
        let id = item_viewport("task");
        item_pass(&ctx, &out, id, egui::vec2(640.0, 720.0), vec![], egui::ViewportInfo::default());
        item_pass(&ctx, &out, id, egui::vec2(640.0, 720.0), events, info);
        assert!(MailApp::lock(&app).ui.dialog.is_none(), "closed by its {how}: the form is put away");
        let after = main_pass(&ctx, &app);
        assert!(!after.viewport_output.contains_key(&id), "and its window goes ({how})");
    }
}

/// Esc in the main window, which waits behind the form's window, doesn't put away what's being
/// filled in there.
#[test]
fn esc_in_the_main_window_leaves_an_items_window_open() {
    let (app, ctx, _) = opened("item-window-main-esc", |a| Dialog::new_event(&a.session, None));
    let input = RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))),
        events: vec![key(Key::Escape, Modifiers::NONE)],
        ..Default::default()
    };
    {
        let mut a = MailApp::lock(&app);
        let mut out = ctx.run_ui(input, |ui| {
            a.logic(ui.ctx());
            a.ui(ui);
        });
        out.textures_delta.clear();
    }
    assert!(matches!(MailApp::lock(&app).ui.dialog, Some(Dialog::Event(_))), "the event is still being filled in");
}

/// The main window waits behind the form's window, as behind a dialog: a click there does
/// nothing in it and brings the form's window forward.
#[test]
fn a_click_in_the_main_window_brings_an_items_window_forward() {
    let click = |app: &SharedApp, ctx: &egui::Context, at: egui::Pos2| {
        let mut last = None;
        for events in [
            vec![Event::PointerMoved(at)],
            vec![Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE }],
            vec![Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed: false, modifiers: Modifiers::NONE }],
        ] {
            let input =
                RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), events, ..Default::default() };
            let mut a = MailApp::lock(app);
            let mut out = ctx.run_ui(input, |ui| a.ui(ui));
            out.textures_delta.clear();
            last = Some(out);
        }
        last.expect("a pass")
    };
    let (app, ctx, _) = opened("item-window-unwaited", |a| {
        a.session.selection.clear();
        Dialog::new_contact()
    });
    MailApp::lock(&app).ui.dialog = None;
    // The list's second row, where a click selects a message with nothing open.
    ctx.enable_accesskit();
    let rows: Vec<egui::Rect> =
        named_in(&main_pass(&ctx, &app)).into_iter().filter(|n| n.role == egui::accesskit::Role::ListItem).filter_map(|n| n.rect).collect();
    let at = rows.get(1).map(egui::Rect::center).expect("the list's rows");
    click(&app, &ctx, at);
    assert!(!MailApp::lock(&app).session.selection.is_empty(), "with no form open, the click there selects a message");
    let (app, ctx, _) = opened("item-window-wait", |a| {
        a.session.selection.clear();
        Dialog::new_contact()
    });
    let out = click(&app, &ctx, at);
    let commands = out.viewport_output.get(&item_viewport("contact")).map(|v| v.commands.clone()).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::Focus), "the contact's window comes forward: {commands:?}");
    let a = MailApp::lock(&app);
    assert!(matches!(a.ui.dialog, Some(Dialog::Contact(_))), "and stays open");
    assert!(a.session.selection.is_empty(), "nothing in the main window was clicked: {:?}", a.session.selection);
}

/// Where an item's window was moved, and its size, are kept: the next of its kind opens there.
#[test]
fn an_items_window_opens_where_the_last_was() {
    let (app, ctx, out) = opened("item-window-place", |a| Dialog::new_event(&a.session, None));
    let id = item_viewport("event");
    let moved = egui::ViewportInfo {
        outer_rect: Some(egui::Rect::from_min_size(egui::pos2(300.0, 120.0), egui::vec2(820.0, 640.0))),
        inner_rect: Some(egui::Rect::from_min_size(egui::pos2(300.0, 150.0), egui::vec2(820.0, 610.0))),
        ..Default::default()
    };
    item_pass(&ctx, &out, id, egui::vec2(820.0, 610.0), vec![], moved);
    let closing = egui::ViewportInfo { events: vec![egui::ViewportEvent::Close], ..Default::default() };
    item_pass(&ctx, &out, id, egui::vec2(820.0, 610.0), vec![], closing);
    main_pass(&ctx, &app);
    {
        let mut a = MailApp::lock(&app);
        let d = Dialog::new_event(&a.session, None);
        a.ui.dialog = Some(d);
    }
    let again = main_pass(&ctx, &app);
    let b = &again.viewport_output.get(&id).expect("the event's window again").builder;
    assert_eq!(b.position, Some(egui::pos2(300.0, 120.0)), "where the last was");
    assert_eq!(b.inner_size, Some(egui::vec2(820.0, 610.0)), "as big");
}

/// Its title is the item's name and what it is, following the name as it's typed.
#[test]
fn an_items_window_is_titled_by_its_name() {
    let (app, ctx, out) = opened("item-window-title", |a| Dialog::new_event(&a.session, None));
    let id = item_viewport("event");
    assert_eq!(out.viewport_output.get(&id).and_then(|v| v.builder.title.clone()).as_deref(), Some("New event"));
    item_pass(&ctx, &out, id, egui::vec2(640.0, 720.0), vec![], egui::ViewportInfo::default());
    if let Some(Dialog::Event(f)) = MailApp::lock(&app).ui.dialog.as_mut() {
        f.summary = "Planning".into();
    }
    let later = item_pass(&ctx, &out, id, egui::vec2(640.0, 720.0), vec![], egui::ViewportInfo::default());
    let commands = later.viewport_output.get(&id).map(|v| v.commands.clone()).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::Title("Planning – Event".into())), "{commands:?}");
}

/// In the browser (and wherever the system draws one window only) an item stays a dialog in the
/// page.
#[test]
fn in_the_browser_an_item_is_a_dialog() {
    let (mut a, _) = app("item-window-browser");
    a.ui.dialog = Some(Dialog::new_event(&a.session, None));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    assert!(has(&texts, "New event"), "drawn in the main window: {texts:?}");
}
