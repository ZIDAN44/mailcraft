//! The Outbox's rows asked about by the messages they are, and a dialog that follows its messages
//! as their keys change (GHSA-j6hp-9m89-5m2c, found in the twenty-ninth review).

use super::*;
use mailcraft_engine::model::{Event as MailEvent, MessageKey};

/// An account with an Outbox of `subjects`, each waiting for an hour, or to go ("Due").
fn outbox(name: &str, subjects: &[&str]) -> (MailApp, egui::Context, String) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a.session.prefs.animations = false;
    let account = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "imap.example.org", "smtpHost": "smtp.example.org"});
    let id = a.session.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    for (n, subject) in (1u32..).zip(subjects) {
        let raw = format!("From: zoe@example.org\r\nTo: Ann <ann@example.org>\r\nCc: ben@example.org\r\nSubject: {subject}\r\n\r\nhi\r\n");
        let item = mailcraft_engine::store::OutboxItem {
            id: u64::from(n) + 10,
            recipients: vec!["ann@example.org".into(), "ben@example.org".into(), "boss@example.org".into()],
            queued: NOW + i64::from(n),
            not_before: if *subject == "Due" { 0 } else { NOW + 3600 },
            ..Default::default()
        };
        a.session.store.clone().unwrap().outbox_add(&id, &item, raw.as_bytes()).unwrap();
    }
    a.run("folder.outbox", json!({}));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    (a, ctx, id)
}

/// The Outbox's messages, each by its key now.
fn subjects(a: &MailApp) -> Vec<(MessageKey, String)> {
    let key = |n: u32, account: &str| MessageKey { account: account.into(), folder: "\u{0}outbox".into(), validity: 0, uid: n };
    (1u32..)
        .zip(&a.session.outbox)
        .map(|(n, (account, _))| key(n, account))
        .filter_map(|k| a.session.outbox_summary(&k).map(|m| (k, m.subject)))
        .collect()
}

fn row(a: &MailApp, subject: &str) -> MessageKey {
    subjects(a).into_iter().find(|m| m.1 == subject).unwrap().0
}

fn asked(a: &mut MailApp, params: serde_json::Value) -> (u64, Vec<String>) {
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "outbox.send", "params": params})) else {
        panic!("not asked about")
    };
    (ticket, a.ui.agents.asks.iter().find(|x| x.ticket == ticket).unwrap().about.clone())
}

/// Send now says what goes and to whom, with the Outbox shown or not, and one put in that row
/// meanwhile isn't sent for it.
#[test]
fn send_now_is_asked_about_by_what_it_sends() {
    let (mut a, ctx, id) = outbox("agents-send-now", &["Plans", "Due"]);
    let key = row(&a, "Plans").to_id();
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    let (_, about) = asked(&mut a, json!({}));
    for said in ["Subject: “Due”", "To: Ann <ann@example.org>", "Cc: ben@example.org", "Bcc: boss@example.org"] {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
    assert!(!about.iter().any(|l| l.contains("Plans")), "{about:?}");
    let (ticket, about) = asked(&mut a, json!({"key": key}));
    assert!(about.iter().any(|l| l == "Subject: “Plans”") && about.iter().any(|l| l.starts_with("It was to wait until ")), "{about:?}");
    assert!(about.iter().any(|l| l == "Subject: “Due”"), "those due go along: {about:?}");

    // The row is another message by then.
    let store = a.session.store.clone().unwrap();
    store.outbox_remove(&id, 11).unwrap();
    a.session.apply(MailEvent::Sent { account: id.clone(), id: 11 });
    a.session.take_jobs();
    a.agent_decide(ticket, true, false);
    assert!(a.agent_decisions().is_empty(), "asked about again");
    assert!(a.session.take_jobs().is_empty(), "nothing sent");
    let again = a.ui.agents.asks.iter().find(|x| x.ticket == ticket).unwrap();
    assert!(again.changed && !again.about.iter().any(|l| l.contains("Plans")), "{:?}", again.about);
    frame(&ctx, &mut a, vec![]);
}

/// Found in the thirtieth review: one named hundreds of times was read as often, and counted so.
#[test]
fn a_row_named_again_and_again_is_asked_about_once() {
    let (mut a, _, _) = outbox("agents-row-repeated", &["First", "Second"]);
    let (first, second) = (row(&a, "First").to_id(), row(&a, "Second").to_id());
    let keys: Vec<&String> = [&first, &second].into_iter().cycle().take(400).collect();
    let AgentAnswer::Asking(ticket) = a.agent_request("engine.execute", &json!({"command": "mail.delete", "params": {"keys": keys}})) else {
        panic!("not asked about")
    };
    let ask = a.ui.agents.asks.iter().find(|x| x.ticket == ticket).unwrap();
    assert_eq!(ask.params["keys"], json!([first, second]));
    assert!(!ask.about.iter().any(|l| l.starts_with("And ")), "{:?}", ask.about);
}

/// Delete asked about in the Outbox, and the row above goes before the answer: the message it
/// asked about is deleted, and no other; that one gone, it closes.
#[test]
fn a_question_about_a_row_stays_on_its_message() {
    let left = |a: &MailApp| subjects(a).into_iter().map(|m| m.1).collect::<Vec<_>>();
    let (mut a, ctx, id) = outbox("agents-row-dialog", &["First", "Second", "Third"]);
    let store = a.session.store.clone().unwrap();
    let keys = vec![row(&a, "Second")];
    a.ui.dialog = Some(Dialog::ConfirmDelete { count: 1, keys, one: None, window: false });
    store.outbox_remove(&id, 11).unwrap();
    a.session.apply(MailEvent::Sent { account: id.clone(), id: 11 });
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(matches!(&a.ui.dialog, Some(Dialog::ConfirmDelete { keys, .. }) if *keys == [row(&a, "Second")]), "{:?}", a.ui.dialog);
    super::opened_on::answer(&ctx, &mut a, "Delete");
    assert_eq!(left(&a), ["Third"]);
    let keys = vec![row(&a, "Third")];
    a.ui.dialog = Some(Dialog::ConfirmDelete { count: 1, keys, one: None, window: false });
    store.outbox_remove(&id, 13).unwrap();
    a.session.apply(MailEvent::Sent { account: id, id: 13 });
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    assert!(a.session.notices.iter().any(|n| n.text.contains("aren't in the list any more")));
}

/// A subject just changed puts a copy of the message in its place: the dialogs opened on it,
/// in the list, by its row or in the To-Do Bar, stay open on the copy.
#[test]
fn a_dialog_follows_a_message_replaced_by_a_copy() {
    let (mut a, _) = app("agents-replaced-dialog");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let mut key = a.session.list[0].key.clone();
    let other = a.session.list[1].key.clone();
    a.run("mail.flag", json!({"keys": [key.to_id()], "on": true}));
    a.session.selection = vec![key.clone(), other.clone()];
    // The To-Do Bar's flagged mail is read on a thread of its own.
    a.run("view.todoBar", json!({"on": true}));
    let waited = std::time::Instant::now();
    while a.session.todo_message(&key).is_none() && waited.elapsed().as_secs() < 20 {
        frame(&ctx, &mut a, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let todo =
        |a: &MailApp, k: &MessageKey| Dialog::FollowUp(Box::new(crate::pim_dialogs::FollowUpForm::new(&a.session, k).expect("in the To-Do Bar")));
    for n in 0..5u32 {
        let dialog = match n {
            0 => todo(&a, &key),
            1 => Dialog::ConfirmDelete { count: 2, keys: vec![key.clone(), other.clone()], one: None, window: false },
            2 => Dialog::ConfirmDelete { count: 1, keys: Vec::new(), one: Some(key.clone()), window: false },
            3 => Dialog::MoveTo { keys: Some(vec![key.clone(), other.clone()]), filter: String::new(), copy: false, window: false, chosen: None },
            _ => Dialog::Snooze(Box::new(crate::pim_dialogs::SnoozeForm::for_selection(&a.session).unwrap())),
        };
        a.ui.dialog = Some(dialog);
        frame(&ctx, &mut a, vec![]);
        let to = MessageKey { uid: 70_000 + n, ..key.clone() };
        a.session.apply(MailEvent::Replaced { from: key.clone(), to: to.clone() });
        frame(&ctx, &mut a, vec![]);
        let about: Vec<MessageKey> = match a.ui.dialog.as_ref().unwrap_or_else(|| panic!("{n}: closed")) {
            Dialog::ConfirmDelete { one: Some(k), .. } => vec![k.clone()],
            Dialog::ConfirmDelete { keys, .. } | Dialog::MoveTo { keys: Some(keys), .. } => keys.clone(),
            Dialog::Snooze(f) => f.keys.clone(),
            Dialog::FollowUp(f) => match &f.target {
                crate::pim_dialogs::follow_up::FollowUpTarget::Todo(k) => vec![MessageKey::from_id(k).unwrap()],
                _ => Vec::new(),
            },
            d => panic!("{d:?}"),
        };
        assert!(about.contains(&to) && !about.contains(&key), "{n}: {about:?}");
        assert_eq!(about.len(), if matches!(n, 0 | 2) { 1 } else { 2 }, "{n}: none left out");
        key = to;
    }
}
