//! Issue #106: All Inboxes says which account each message came to, by its address up to the @
//! (the whole address when two accounts' addresses start the same). Every row's folder is an
//! Inbox there, so each said "Inbox".

use super::*;
use mailcraft_engine::model::FolderRole;

/// An account of this address with one message in its Inbox, of this subject; its id.
fn another_account(a: &mut MailApp, email: &str, subject: &str) -> String {
    let s = &mut a.session;
    let id = s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let inbox = mailcraft_engine::model::Folder {
        account: id.clone(),
        path: "INBOX".into(),
        role: mailcraft_engine::model::FolderRole::Inbox,
        selectable: true,
        ..Default::default()
    };
    let store = s.store.clone().unwrap();
    store.save_folders(&id, std::slice::from_ref(&inbox)).unwrap();
    s.apply(MailEvent::Folders { account: id.clone(), folders: vec![inbox] });
    let d = mailcraft_engine::mime::Draft { subject: subject.into(), body: "See you there.".into(), ..Default::default() };
    let from = mailcraft_engine::model::EmailAddress::new("Ana Lima", "ana@example.net");
    let raw = mailcraft_engine::mime::build(&d, &from, NOW, "<opening@x>").unwrap();
    let key = MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 1 };
    let summary = mailcraft_engine::mime::summary_from_full(&raw, key.clone(), Default::default(), 0, NOW);
    let st = mailcraft_engine::store::FolderState { validity: 1, uid_next: 2, messages: vec![summary.into()], ..Default::default() };
    store.save_folder(&id, "INBOX", &st).unwrap();
    store.write_body(&key, &raw).unwrap();
    s.apply(MailEvent::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    s.take_jobs();
    id
}

/// What the list draws on the line of the row whose subject is `subject` that holds its time:
/// in a combined list, where the message is, too. That's the line above the subject in the list
/// of two lines, the subject's own in the single-line list.
fn place_of(drawn: &[Drawn], subject: &str, single_line: bool) -> Vec<String> {
    let Some(row) = drawn.iter().find(|d| d.text == subject) else { return Vec::new() };
    let h = row.rect.height();
    let line = if single_line { row.rect.center().y } else { row.rect.center().y - h * 1.3 };
    // Right of the folder pane.
    drawn
        .iter()
        .filter(|d| d.text != subject && d.rect.left() > 260.0 && (d.rect.center().y - line).abs() < h * 0.6)
        .map(|d| d.text.clone())
        .collect()
}

#[test]
fn all_inboxes_names_each_messages_account() {
    let (mut a, _) = app("all-inboxes-account");
    another_account(&mut a, "zoe@example.org", "Gallery opening");
    let ctx = egui::Context::default();
    a.run("folder.unified", json!({"role": "inbox"}));
    let size = egui::vec2(1280.0, 900.0);
    for single in [false, true] {
        if single {
            // With room for it: the reading pane off, the list as wide as the window.
            a.run("view.singleLine", json!({}));
            a.session.prefs.reading_pane = ReadingPane::Off;
        }
        let mut drawn = Vec::new();
        for _ in 0..3 {
            drawn = drawn_text(&ctx, &mut a, size);
        }
        let theirs = place_of(&drawn, "Gallery opening", single);
        assert!(theirs.iter().any(|t| t == "zoe"), "single-line {single}: {theirs:?}");
        let ours = place_of(&drawn, "Storyboard review on Thursday", single);
        assert!(ours.iter().any(|t| t == "riley"), "single-line {single}: {ours:?}");
        assert!(!ours.iter().chain(&theirs).any(|t| t == "Inbox"), "single-line {single}: {ours:?} {theirs:?}");
    }
    // Two accounts whose addresses start the same: each row has the whole address.
    another_account(&mut a, "riley@example.net", "Invoice 22");
    a.run("folder.unified", json!({"role": "inbox"}));
    a.run("view.singleLine", json!({"on": false}));
    a.session.prefs.reading_pane = ReadingPane::Right;
    let mut drawn = Vec::new();
    for _ in 0..3 {
        drawn = drawn_text(&ctx, &mut a, size);
    }
    let ours = place_of(&drawn, "Storyboard review on Thursday", false);
    assert!(ours.iter().any(|t| t == "riley@studio.example"), "{ours:?}");
    let other = place_of(&drawn, "Invoice 22", false);
    assert!(other.iter().any(|t| t == "riley@example.net"), "{other:?}");
}

/// Issue #408: All Inboxes and All Sent each come off Favorites from their right-click menu, and
/// back from the Favorites heading's. They were always both there.
#[test]
fn all_inboxes_and_all_sent_come_off_favorites() {
    let (mut a, _) = app("all-sent-off");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    // A row's name has its unread mail after it.
    let find = |ctx: &egui::Context, a: &mut MailApp, label: &str| {
        frame(ctx, a, vec![]);
        named(ctx, a, size).iter().find(|n| n.label.as_deref().is_some_and(|l| l.starts_with(label))).and_then(|n| n.rect)
    };
    let click = |ctx: &egui::Context, a: &mut MailApp, label: &str, button| {
        let pos = find(ctx, a, label).unwrap_or_else(|| panic!("{label} drawn")).center();
        for e in [
            Event::PointerMoved(pos),
            Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE },
            Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE },
        ] {
            frame(ctx, a, vec![e]);
        }
    };
    use egui::PointerButton::{Primary, Secondary};
    // One account: nothing to gather, so the heading has no menu.
    click(&ctx, &mut a, "Favorites", Secondary);
    assert!(find(&ctx, &mut a, "All Sent").is_none(), "one account");
    another_account(&mut a, "zoe@example.org", "Gallery opening");
    for (name, other) in [("All Sent", "All Inboxes"), ("All Inboxes", "All Sent")] {
        click(&ctx, &mut a, name, Secondary);
        click(&ctx, &mut a, "Remove from Favorites", Primary);
        assert!(find(&ctx, &mut a, name).is_none(), "{name} off");
        assert!(find(&ctx, &mut a, other).is_some(), "{other} stays");
        let kept: mailcraft_engine::Prefs = serde_json::from_value(serde_json::to_value(&a.session.prefs).unwrap()).unwrap();
        assert_eq!((kept.all_inboxes, kept.all_sent), (name != "All Inboxes", name != "All Sent"), "kept for the next start");
        // Said by its name, with Undo, which puts it back.
        assert_eq!(a.session.notices.last().map(|n| n.text.clone()), Some(format!("“{name}” removed from Favorites")));
        for _ in 0..4 {
            frame(&ctx, &mut a, vec![]);
        }
        let drawn = drawn_text(&ctx, &mut a, size);
        assert!(drawn.iter().any(|d| d.text == "Undo"), "Undo in the notice");
        a.run("edit.undo", json!({}));
        assert!(find(&ctx, &mut a, name).is_some(), "{name} back by Undo");
        a.run(if name == "All Sent" { "view.allSent" } else { "view.allInboxes" }, json!({"on": false}));
        // Back from the heading's menu, where it's the only one of that name.
        click(&ctx, &mut a, "Favorites", Secondary);
        click(&ctx, &mut a, name, Primary);
        assert!(a.session.prefs.all_inboxes && a.session.prefs.all_sent, "{name} back");
        assert!(find(&ctx, &mut a, name).is_some());
    }
    // Off, it still opens by its command (Start in, a key of the user's own).
    a.run("view.allInboxes", json!({"on": false}));
    a.run("folder.unified", json!({"role": "inbox"}));
    assert_eq!(a.session.view, mailcraft_engine::View::Unified { role: mailcraft_engine::model::FolderRole::Inbox });
    frame(&ctx, &mut a, vec![]);
}

/// Issue #606: All Deleted Items and All Junk Email join Favorites from its heading's menu, or
/// from the menu of an account's own Deleted Items or Junk Email; off until then.
#[test]
fn all_deleted_and_all_junk_join_favorites() {
    let (mut a, _) = app("all-deleted-junk");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 1400.0);
    // `last`: the account's own row, under Favorites.
    let find = |ctx: &egui::Context, a: &mut MailApp, label: &str, last: bool| {
        frame(ctx, a, vec![]);
        let all = named(ctx, a, size);
        let mut found = all.iter().filter(|n| n.label.as_deref().is_some_and(|l| l.starts_with(label)));
        if last { found.next_back() } else { found.next() }.and_then(|n| n.rect)
    };
    let click = |ctx: &egui::Context, a: &mut MailApp, label: &str, last: bool, button| {
        let pos = find(ctx, a, label, last).unwrap_or_else(|| panic!("{label} drawn")).center();
        for e in [
            Event::PointerMoved(pos),
            Event::PointerButton { pos, button, pressed: true, modifiers: Modifiers::NONE },
            Event::PointerButton { pos, button, pressed: false, modifiers: Modifiers::NONE },
        ] {
            sized_frame(ctx, a, size, vec![e]);
        }
    };
    use egui::PointerButton::{Primary, Secondary};
    another_account(&mut a, "zoe@example.org", "Gallery opening");
    // One message in each of the sample's.
    for id in ["mail.delete", "mail.junk"] {
        a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
        let key = a.session.list.first().map(|m| m.key.to_id()).unwrap();
        a.run("list.select", json!({"key": key}));
        a.run(id, json!({}));
    }
    let rows = [("All Deleted Items", "Deleted Items", FolderRole::Trash), ("All Junk Email", "Junk Email", FolderRole::Junk)];
    for (name, own, role) in rows {
        assert!(find(&ctx, &mut a, name, false).is_none(), "{name} off to start");
        click(&ctx, &mut a, "Favorites", false, Secondary);
        click(&ctx, &mut a, name, true, Primary);
        click(&ctx, &mut a, name, false, Primary);
        assert_eq!(a.session.view, mailcraft_engine::View::Unified { role });
        assert_eq!(crate::view_title(&a.session), name);
        assert!(!a.session.list.is_empty(), "the sample's own is there");
        click(&ctx, &mut a, name, false, Secondary);
        click(&ctx, &mut a, "Remove from Favorites", false, Primary);
        assert!(find(&ctx, &mut a, name, false).is_none_or(|r| r.left() > 260.0), "{name} off");
        a.run("edit.undo", json!({}));
        a.run(if role == FolderRole::Junk { "view.allJunk" } else { "view.allDeleted" }, json!({"on": false}));
        // From the folder's own menu.
        click(&ctx, &mut a, own, true, Secondary);
        click(&ctx, &mut a, &format!("Show {name} in Favorites"), false, Primary);
        assert_eq!((a.session.prefs.all_deleted, a.session.prefs.all_junk), (true, role == FolderRole::Junk), "{name}");
    }
}

/// Two long addresses that start the same and differ only near their ends are cut in the middle,
/// so the rows still tell them apart: cut at the end, both read the same.
#[test]
fn long_addresses_alike_stay_apart() {
    let (mut a, _) = app("all-inboxes-long");
    another_account(&mut a, "raily@verylongcompanyname-europe.example", "Quarterly figures");
    another_account(&mut a, "raily@verylongcompanyname-asia.example", "Shipping dates");
    let ctx = egui::Context::default();
    a.run("folder.unified", json!({"role": "inbox"}));
    // With room for them: the reading pane off.
    a.session.prefs.reading_pane = ReadingPane::Off;
    let size = egui::vec2(1280.0, 900.0);
    let mut drawn = Vec::new();
    for _ in 0..3 {
        drawn = drawn_text(&ctx, &mut a, size);
    }
    let europe = place_of(&drawn, "Quarterly figures", false);
    let asia = place_of(&drawn, "Shipping dates", false);
    let label = |shown: &[String]| shown.iter().find(|t| t.starts_with("raily@")).cloned().unwrap_or_default();
    let (europe, asia) = (label(&europe), label(&asia));
    assert!(europe.contains('…') && europe.chars().count() <= 25, "{europe:?}");
    assert!(asia.contains('…') && asia.chars().count() <= 25, "{asia:?}");
    assert!(europe.ends_with("europe.example") && asia.ends_with("asia.example"), "{europe:?} {asia:?}");
}
