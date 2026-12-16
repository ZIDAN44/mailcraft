//! Deleting for good asks first (File › Options › Mail › Ask before deleting for good), from a
//! row's own Delete button in Deleted Items too: it deleted the message unasked.

use super::*;
use egui::accesskit::Role;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// The first three Inbox messages moved to Deleted Items: its path.
fn three_deleted(a: &mut MailApp) -> String {
    for k in a.session.row_keys().into_iter().take(3) {
        a.run("list.select", json!({"key": k.to_id()}));
        a.run("mail.delete", json!({}));
    }
    a.session.account("sample").and_then(|acc| acc.folder(mailcraft_engine::model::FolderRole::Trash)).map(|f| f.path.clone()).expect("Deleted Items")
}

/// The first row's own Delete button, shown under the pointer.
fn first_rows_delete(ctx: &egui::Context, a: &mut MailApp) -> egui::Pos2 {
    let rows: Vec<egui::Rect> = named(ctx, a, SIZE).into_iter().filter(|n| n.role == Role::ListItem).filter_map(|n| n.rect).collect();
    let first = rows.iter().min_by(|x, y| x.min.y.total_cmp(&y.min.y)).copied().expect("a row");
    frame(ctx, a, vec![Event::PointerMoved(first.center())]);
    let at = named(ctx, a, SIZE)
        .iter()
        .filter(|n| n.role == Role::Button && n.label.as_deref() == Some("Delete"))
        .filter_map(Named::centre)
        .find(|c| first.contains(*c));
    at.expect("its Delete button")
}

#[test]
fn a_rows_delete_in_deleted_items_asks_first() {
    let (mut a, _) = app("delete-row-asks");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let trash = three_deleted(&mut a);
    a.run("folder.open", json!({"account": "sample", "folder": trash}));
    frame(&ctx, &mut a, vec![]);
    let target = a.session.row_keys().first().cloned().expect("in Deleted Items");
    let at = first_rows_delete(&ctx, &mut a);
    click(&ctx, &mut a, at);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ConfirmDelete { count: 1, one: Some(k), .. }) if *k == target), "asked: {:?}", a.ui.dialog);
    assert!(a.session.row_keys().contains(&target), "not deleted yet");
    // Its Delete: that message alone, for good.
    frame(&ctx, &mut a, vec![]);
    // The question's own (not the ribbon's or a row's).
    let id = egui::Id::unique(("dialog", std::mem::discriminant(a.ui.dialog.as_ref().unwrap())));
    let question = ctx.memory(|m| m.area_rect(id)).expect("the question");
    let ok = named(&ctx, &mut a, SIZE)
        .iter()
        .filter(|n| n.role == Role::Button && n.label.as_deref() == Some("Delete"))
        .filter_map(Named::centre)
        .find(|c| question.contains(*c));
    click(&ctx, &mut a, ok.expect("the question's Delete"));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    assert!(!a.session.row_keys().contains(&target), "deleted");
    assert_eq!(a.session.row_keys().len(), 2, "the others stay");
    // Not asked once the setting is off.
    a.run("view.confirmDelete", json!({"on": false}));
    let at = first_rows_delete(&ctx, &mut a);
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none() && a.session.row_keys().len() == 1, "deleted unasked, as set");
}

/// Issue #495: with Shift, Delete deletes for good from any folder, asked first as from Deleted
/// Items (and not once that's off); without it, to Deleted Items.
#[test]
fn shift_deletes_for_good_from_any_folder() {
    let (mut a, _) = app("shift-delete");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let shift = Modifiers::SHIFT;
    let key = |modifiers| Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers };
    let trash = |a: &MailApp| {
        let acc = a.session.account("sample").unwrap();
        acc.folder(mailcraft_engine::model::FolderRole::Trash).map_or(0, |f| f.total)
    };
    let rows = a.session.row_keys();
    a.run("list.select", json!({"key": rows[0].to_id()}));
    frame(&ctx, &mut a, vec![]);
    let before = trash(&a);

    // The key: asked, and nothing gone until it's answered.
    sized_shifted(&ctx, &mut a, shift, vec![key(shift)]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ConfirmDelete { keys, one: None, .. }) if *keys == rows[..1]), "{:?}", a.ui.dialog);
    assert!(a.session.row_keys().contains(&rows[0]));
    a.act(crate::Action::Run("mail.delete", json!({"permanent": true, "keys": [rows[0].to_id()]})));
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(!a.session.row_keys().contains(&rows[0]));
    assert_eq!(trash(&a), before, "not in Deleted Items");

    // A row's own button, clicked with Shift: that message alone, not the one selected.
    let target = a.session.row_keys()[0].clone();
    a.run("list.select", json!({"key": rows[4].to_id()}));
    frame(&ctx, &mut a, vec![]);
    let at = first_rows_delete(&ctx, &mut a);
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: shift };
    sized_shifted(&ctx, &mut a, shift, vec![Event::PointerMoved(at), press(true)]);
    sized_shifted(&ctx, &mut a, shift, vec![press(false)]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ConfirmDelete { one: Some(k), .. }) if *k == target), "{:?}", a.ui.dialog);
    a.ui.dialog = None;

    // Unasked once that's off; and without Shift, to Deleted Items as ever.
    a.run("view.confirmDelete", json!({"on": false}));
    a.run("list.select", json!({"key": target.to_id()}));
    frame(&ctx, &mut a, vec![]);
    sized_shifted(&ctx, &mut a, shift, vec![key(shift)]);
    assert!(a.ui.dialog.is_none() && !a.session.row_keys().contains(&target));
    assert_eq!(trash(&a), before);
    let next = a.session.row_keys()[0].clone();
    a.run("list.select", json!({"key": next.to_id()}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Modifiers::NONE)]);
    assert!(!a.session.row_keys().contains(&next));
    assert_eq!(trash(&a), before + 1);
}

/// In the Outbox nothing goes to Deleted Items: Shift+Delete takes the message out as Delete does,
/// saying first that it's for good.
#[test]
fn shift_delete_takes_a_message_out_of_the_outbox() {
    let (mut a, _) = app("shift-delete-outbox");
    let ctx = egui::Context::default();
    let account = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "imap.example.org", "smtpHost": "smtp.example.org"});
    let id = a.session.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    a.run("options.undoSend", json!({"seconds": 10}));
    a.run("mail.new", json!({"account": id}));
    a.run("compose.update", json!({"to": "sam@studio.example", "subject": "Plans", "body": "Words"}));
    a.run("compose.send", json!({}));
    a.run("folder.outbox", json!({}));
    let key = a.session.list[0].key.to_id();
    a.run("list.select", json!({"key": key}));
    frame(&ctx, &mut a, vec![]);
    let press = Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::SHIFT };
    sized_shifted(&ctx, &mut a, Modifiers::SHIFT, vec![press]);
    assert!(matches!(a.ui.dialog, Some(Dialog::ConfirmDelete { .. })), "{:?}", a.ui.dialog);
    a.run("mail.delete", json!({"permanent": true, "keys": [key]}));
    assert!(a.session.outbox.is_empty());
}

/// Typing, Shift+Delete is the text box's (Cut, on Windows): no mail goes.
#[test]
fn shift_delete_while_typing_deletes_no_mail() {
    struct Nothing;
    impl crate::ClipboardRead for Nothing {
        fn files(&mut self) -> Vec<std::path::PathBuf> {
            Vec::new()
        }
        fn paste(&mut self) -> Option<Event> {
            None
        }
    }
    let (mut a, _) = app("shift-delete-typing");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let first = a.session.row_keys()[0].clone();
    a.run("list.select", json!({"key": first.to_id()}));
    let events = |ctx: &egui::Context| {
        let modifiers = Modifiers::SHIFT;
        let key = Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers };
        let mut input = RawInput { events: vec![key], ..Default::default() };
        crate::clipboard_keys(ctx, &mut input, &mut Nothing);
        input.events
    };
    // In the search box.
    a.ui.focus_search = true;
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let typed = events(&ctx);
    assert_eq!(typed == [Event::Cut], cfg!(windows), "{typed:?}");
    sized_shifted(&ctx, &mut a, Modifiers::SHIFT, typed);
    assert!(a.ui.dialog.is_none() && a.session.row_keys().contains(&first));
    // Nowhere: the key itself.
    ctx.memory_mut(|m| m.focused().into_iter().for_each(|id| m.surrender_focus(id)));
    assert!(matches!(events(&ctx)[..], [Event::Key { key: egui::Key::Delete, .. }]));
}

/// A frame with these keys held, let go after it.
fn sized_shifted(ctx: &egui::Context, a: &mut MailApp, modifiers: Modifiers, events: Vec<Event>) {
    frame(ctx, a, std::iter::once(Event::ModifiersChanged(modifiers)).chain(events).collect());
    frame(ctx, a, vec![Event::ModifiersChanged(Modifiers::NONE)]);
}
