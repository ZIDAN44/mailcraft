//! Issue #106: All Inboxes says which account each message came to, by its address up to the @
//! (the whole address when two accounts' addresses start the same). Every row's folder is an
//! Inbox there, so each said "Inbox".

use super::*;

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
