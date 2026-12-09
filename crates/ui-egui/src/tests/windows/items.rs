//! UI tests: an item opened (an event, a task, a contact, a person) in a window of its own
//! (issue #370), moved and sized as a message's is, the main window at work beside it.

use super::own_passes::{desktop, main_pass};
use super::*;
use crate::app::item_viewport;
use crate::{Action, SharedApp};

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
    if let Some(Dialog::Event(f)) = MailApp::lock(&app).ui.item.as_mut() {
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
    assert!(a.ui.item.is_none() && a.ui.dialog.is_none(), "and its form put away");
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
        assert!(MailApp::lock(&app).ui.item.is_none(), "closed by its {how}: the form is put away");
        let after = main_pass(&ctx, &app);
        assert!(!after.viewport_output.contains_key(&id), "and its window goes ({how})");
    }
}

/// Esc in the main window, at work beside the form's window, doesn't put away what's being filled
/// in there.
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
    assert!(matches!(MailApp::lock(&app).ui.item, Some(Dialog::Event(_))), "the event is still being filled in");
}

/// The comment on issue #370: the main window waited behind the form's window, as behind a dialog,
/// and nothing read there (an address, a name) could be copied into the form. It's at work beside
/// it: a click there selects a message, and the form stays open as it was; a dialog opened there
/// doesn't put it away.
#[test]
fn the_main_window_is_at_work_beside_an_items_window() {
    let click = |app: &SharedApp, ctx: &egui::Context, at: egui::Pos2| {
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
        }
    };
    let (app, ctx, _) = opened("item-window-beside", |a| {
        a.session.selection.clear();
        Dialog::new_contact()
    });
    if let Some(Dialog::Contact(f)) = MailApp::lock(&app).ui.item.as_mut() {
        f.name = "Ana Silva".into();
    }
    // The list's second row, where a click selects a message.
    ctx.enable_accesskit();
    let rows: Vec<egui::Rect> =
        named_in(&main_pass(&ctx, &app)).into_iter().filter(|n| n.role == egui::accesskit::Role::ListItem).filter_map(|n| n.rect).collect();
    let at = rows.get(1).map(egui::Rect::center).expect("the list's rows");
    click(&app, &ctx, at);
    {
        let a = MailApp::lock(&app);
        assert!(!a.session.selection.is_empty(), "the click selects a message in the main window");
        assert!(matches!(&a.ui.item, Some(Dialog::Contact(f)) if f.name == "Ana Silva"), "and the contact is still being filled in");
    }
    // A dialog of the main window's own opens over it, and the contact stays.
    MailApp::lock(&app).act(Action::Dialog(Dialog::move_to()));
    let out = main_pass(&ctx, &app);
    let a = MailApp::lock(&app);
    assert!(matches!(a.ui.dialog, Some(Dialog::MoveTo { .. })), "Move to is open in the main window");
    assert!(matches!(&a.ui.item, Some(Dialog::Contact(f)) if f.name == "Ana Silva"), "beside the contact");
    assert!(out.viewport_output.contains_key(&item_viewport("contact")), "whose window stays");
    drop(a);
    // What the contact asks for in a dialog doesn't put Move to away: it's said to finish it first.
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Dialog(Dialog::copy_to()))));
    {
        let a = MailApp::lock(&app);
        assert!(matches!(a.ui.dialog, Some(Dialog::MoveTo { copy: false, .. })), "Move to stays as it was");
        assert!(matches!(&a.ui.item, Some(Dialog::Contact(f)) if f.name == "Ana Silva"), "and so does the contact");
        assert!(a.session.notices.iter().any(|n| n.text.contains("dialog open in the main window")), "and it's said why");
    }
    // Move to open for a message being written shows in that message's window: said so.
    MailApp::lock(&app).ui.dialog_for = Some(7);
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Dialog(Dialog::copy_to()))));
    assert!(MailApp::lock(&app).session.notices.last().is_some_and(|n| n.text.contains("window of the message you're writing")));
    MailApp::lock(&app).ui.dialog_for = None;
    // A Save the contact's window asks for that's refused is said there, not on Move to.
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Submit("contact.create", json!({})))));
    let a = MailApp::lock(&app);
    assert!(matches!(&a.ui.item, Some(Dialog::Contact(f)) if f.error.is_some()), "said on the contact's form");
    assert!(matches!(a.ui.dialog, Some(Dialog::MoveTo { .. })), "Move to is left alone");
}

/// An item changed or deleted in the main window while its form is open in its window: Save says
/// so, rather than put back the time it was dragged from, or make the deleted one again; Save
/// again keeps what the form has.
#[test]
fn saving_an_item_changed_meanwhile_says_so() {
    let event = |a: &mut MailApp, summary: &str| {
        let day = mailcraft_engine::model::dates::day_string(a.session.cal_days().0);
        let made = a.session.run("event.create", &json!({"summary": summary, "start": format!("{day}T10:00"), "end": format!("{day}T10:30")}));
        made.unwrap()["uid"].as_str().unwrap().to_string()
    };
    let start = |a: &MailApp, uid: &str| a.session.find_event(uid).map(|(_, e)| e.event.start);
    let save = |app: &SharedApp| {
        let p = match &MailApp::lock(app).ui.item {
            Some(Dialog::Event(f)) => f.params(),
            _ => panic!("the event isn't open in its window"),
        };
        MailApp::lock(app).act(Action::ForItem(Box::new(Action::Submit("event.update", p))));
    };
    let error = |app: &SharedApp| match &MailApp::lock(app).ui.item {
        Some(Dialog::Event(f)) => f.error.clone().unwrap_or_default(),
        _ => String::new(),
    };
    let (app, _ctx, _) = opened("item-window-changed", |a| {
        let uid = event(a, "Review");
        Dialog::open_event(&a.session, &uid, 0).unwrap()
    });
    let uid = match &MailApp::lock(&app).ui.item {
        Some(Dialog::Event(f)) => f.uid.clone().unwrap(),
        _ => panic!("the event isn't open in its window"),
    };
    let was = start(&MailApp::lock(&app), &uid).unwrap();
    // Dragged an hour later in the calendar, then Save in its window: said, and left where it went.
    MailApp::lock(&app).session.run("event.move", &json!({"uid": uid, "by": 3600})).unwrap();
    save(&app);
    assert!(error(&app).contains("changed since you opened it"), "{}", error(&app));
    assert_eq!(start(&MailApp::lock(&app), &uid), Some(was + 3600), "the time it was dragged to stays");
    // Save again: what the form has is kept, as asked.
    save(&app);
    assert!(MailApp::lock(&app).ui.item.is_none(), "saved and closed");
    assert_eq!(start(&MailApp::lock(&app), &uid), Some(was));

    // Deleted in the main window: said, and not made again.
    let (app, _ctx, _) = opened("item-window-deleted", |a| {
        let uid = event(a, "Retro");
        Dialog::open_event(&a.session, &uid, 0).unwrap()
    });
    let uid = match &MailApp::lock(&app).ui.item {
        Some(Dialog::Event(f)) => f.uid.clone().unwrap(),
        _ => panic!("the event isn't open in its window"),
    };
    MailApp::lock(&app).session.run("event.delete", &json!({"uid": uid})).unwrap();
    save(&app);
    assert!(error(&app).contains("deleted since you opened it"), "{}", error(&app));
    assert!(start(&MailApp::lock(&app), &uid).is_none(), "not made again");

    // A contact and a task, the same.
    let (app, _ctx, _) = opened("item-window-contact-changed", |a| {
        let uid = a.session.run("contact.create", &json!({"name": "Ana Silva", "emails": ["ana@vendor.example"]})).unwrap()["uid"].clone();
        Dialog::edit_contact(a.session.find_person(uid.as_str().unwrap()).unwrap().card)
    });
    let (uid, p) = match &MailApp::lock(&app).ui.item {
        Some(Dialog::Contact(f)) => (f.uid.clone().unwrap(), f.params()),
        _ => panic!("the contact isn't open in its window"),
    };
    MailApp::lock(&app).session.run("contact.update", &json!({"uid": uid, "title": "Owner"})).unwrap();
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Submit("contact.update", p))));
    assert!(matches!(&MailApp::lock(&app).ui.item, Some(Dialog::Contact(f)) if f.error.as_ref().is_some_and(|e| e.contains("changed"))));
    let (app, _ctx, _) = opened("item-window-task-deleted", |a| {
        let uid = a.session.run("task.create", &json!({"title": "Book the room"})).unwrap()["uid"].as_str().unwrap().to_string();
        Dialog::open_task(&a.session, &uid).unwrap()
    });
    let (uid, p) = match &MailApp::lock(&app).ui.item {
        Some(Dialog::Task(f)) => (f.uid.clone().unwrap(), f.params()),
        _ => panic!("the task isn't open in its window"),
    };
    MailApp::lock(&app).session.run("task.delete", &json!({"uid": uid})).unwrap();
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Submit("task.update", p))));
    assert!(matches!(&MailApp::lock(&app).ui.item, Some(Dialog::Task(f)) if f.error.as_ref().is_some_and(|e| e.contains("deleted"))));
    assert!(MailApp::lock(&app).session.find_task(&uid).is_none(), "not made again");
}

/// #429: a change made at once from a meeting as it's read (Private here) leaves Save's check
/// alone when the meeting had changed elsewhere first (its organizer's new notes, synced): its
/// form, saved, says so rather than put the old notes back. It took what was stored after the
/// change for what the form was opened from.
#[test]
fn a_change_from_the_view_keeps_saves_check() {
    let uid = "review@sample.mailcraft";
    let (app, _ctx, _) = opened("item-window-view-change", |a| {
        let start = a.session.find_event(uid).map(|(_, e)| e.event.start).unwrap();
        Dialog::open_event(&a.session, uid, start).unwrap()
    });
    // The organizer's new notes come in.
    for e in MailApp::lock(&app).session.pim.values_mut().flat_map(|p| p.events.iter_mut()).filter(|e| e.event.uid == uid) {
        e.event.description = "New agenda".into();
    }
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Run("event.update", json!({"uid": uid, "privacy": "private"})))));
    let p = match &mut MailApp::lock(&app).ui.item {
        Some(Dialog::Event(f)) => {
            f.reading = false;
            f.save_params()
        }
        _ => panic!("the meeting isn't open in its window"),
    };
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Submit("event.update", p))));
    let a = MailApp::lock(&app);
    assert!(matches!(&a.ui.item, Some(Dialog::Event(f)) if f.error.as_ref().is_some_and(|e| e.contains("changed since"))), "said");
    assert_eq!(a.session.find_event(uid).map(|(_, e)| e.event.description.clone()).as_deref(), Some("New agenda"), "the new notes kept");
}

/// One item is open at a time: another opened meanwhile brings the open one's window forward and
/// says it's still open, rather than putting away what's typed there; a person's card, with nothing
/// typed in it, gives way. A form the item's window opens (a contact from a person's card) takes
/// that window's place.
#[test]
fn another_item_waits_for_the_open_one() {
    let (app, ctx, _) = opened("item-window-another", |_| Dialog::new_contact());
    if let Some(Dialog::Contact(f)) = MailApp::lock(&app).ui.item.as_mut() {
        f.name = "Ana Silva".into();
    }
    let task = Dialog::new_task(&MailApp::lock(&app).session, None);
    MailApp::lock(&app).act(Action::Dialog(task));
    let out = main_pass(&ctx, &app);
    let commands = out.viewport_output.get(&item_viewport("contact")).map(|v| v.commands.clone()).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::Focus), "the contact's window comes forward: {commands:?}");
    {
        let a = MailApp::lock(&app);
        assert!(matches!(&a.ui.item, Some(Dialog::Contact(f)) if f.name == "Ana Silva"), "still being filled in");
        assert!(a.ui.dialog.is_none(), "the task isn't opened over it");
        assert!(a.session.notices.iter().any(|n| n.text.contains("“Ana Silva – Contact” is still open")), "and it's said why");
    }
    // A person's card gives way to what's opened next; what the card opens takes its window's place.
    let (app, ctx, _) = opened("item-window-card", |a| {
        let email = someone(a);
        Dialog::person(&mut a.session, &email)
    });
    MailApp::lock(&app).act(Action::ForItem(Box::new(Action::Dialog(Dialog::new_contact()))));
    main_pass(&ctx, &app);
    assert!(matches!(MailApp::lock(&app).ui.item, Some(Dialog::Contact(_))), "the card's contact form opens in its place");
    // Another new contact, titled as the open one is, isn't taken for it: it waits too, saying so.
    MailApp::lock(&app).act(Action::Dialog(Dialog::new_contact()));
    main_pass(&ctx, &app);
    let a = MailApp::lock(&app);
    assert!(a.ui.dialog.is_none() && a.session.notices.iter().any(|n| n.text.contains("is still open")), "said to wait");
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
    if let Some(Dialog::Event(f)) = MailApp::lock(&app).ui.item.as_mut() {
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
