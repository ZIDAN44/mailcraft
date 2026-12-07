//! Drafts through a real IMAP server on this computer (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_DRAFTS="127.0.0.1:31143 127.0.0.1:31587" \
//!   cargo test -p mailcraft-cli --test real_mail_together real_drafts -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed; IMAP, then its submission port, which
//! nothing here sends through). A message saved again while the account works offline stays one
//! draft in Drafts once it's online (found with #327: each save was a draft of its own). A message
//! saved on its own every few minutes while it's written (#327, the session's clock moved on) is
//! one copy in Drafts, the newest, with nothing said of it; and so it is while working offline,
//! once online again. A draft written in a font and opened again from the server's Drafts is in
//! that font still, a word's own font and size too (#323: it came back in MailCraft's own). With
//! another program's mail marked deleted in Drafts, a draft deleted takes every copy of it along
//! and leaves that mail, marked as it was; run on a Dovecot that doesn't offer UIDPLUS too
//! (`imap_capability = IMAP4rev1 LITERAL+ ENABLE IDLE NAMESPACE UNSELECT SPECIAL-USE MOVE`).

use super::servers::{App, Imap};
use mailcraft_engine::model::{Event, FolderRole};
use serde_json::json;

/// The IMAP and SMTP servers, or `None` (skipped) when the variable isn't set.
fn servers() -> Option<(String, String)> {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_DRAFTS") else {
        eprintln!("MAILCRAFT_REAL_DRAFTS isn't set: skipped");
        return None;
    };
    let mut p = v.split_whitespace().map(str::to_string);
    Some((p.next().expect("MAILCRAFT_REAL_DRAFTS: imap smtp"), p.next().expect("MAILCRAFT_REAL_DRAFTS: imap smtp")))
}

/// A new user's MailCraft, its Drafts listed; the other side's view of the mailbox too.
fn opened(tag: &str, imap: &str, smtp: &str) -> (App, String, Imap) {
    let user = format!("{tag}{}@studio.example", std::process::id());
    let mut other = Imap::connect(imap, &user, "pw");
    other.create("Drafts");
    let mut app = App::open(tag, "pw");
    let id = app.add_plain(imap, smtp, json!({"email": user, "name": "Dana", "password": "pw"}));
    app.pump(120, "Drafts listed", |s, _| s.account(&id).is_some_and(|a| a.folder(FolderRole::Drafts).is_some()));
    (app, id, other)
}

/// Wait for the save just asked for to be said done.
fn saved(app: &mut App) {
    app.pump(60, "the draft saved", |_, e| matches!(e, Event::DraftSaved { error: None, .. }));
}

/// The drafts in Drafts that aren't marked deleted, by subject.
fn drafts(other: &mut Imap) -> Vec<String> {
    other.messages("Drafts").into_iter().filter(|m| !m.flags.iter().any(|f| f == "\\Deleted")).map(|m| m.subject).collect()
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_DRAFTS"]
fn real_drafts_saved_offline_twice_are_one_draft() {
    let Some((imap, smtp)) = servers() else { return };
    let (mut app, id, mut other) = opened("offline", &imap, &smtp);
    app.s.run("mail.workOffline", &json!({"on": true})).unwrap();
    app.settle(2);
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": "ann@studio.example", "subject": "Plans offline", "body": "One"})).unwrap();
    app.s.run("compose.saveDraft", &json!({})).unwrap();
    saved(&mut app);
    app.s.run("compose.update", &json!({"body": "One two"})).unwrap();
    app.s.run("compose.saveDraft", &json!({})).unwrap();
    saved(&mut app);
    assert!(drafts(&mut other).is_empty(), "offline: nothing on the server yet");
    app.s.run("mail.workOffline", &json!({"on": false})).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while drafts(&mut other).is_empty() {
        assert!(std::time::Instant::now() < end, "the draft never got to Drafts");
        app.settle(1);
    }
    // Whatever else was on its way gets there too.
    app.settle(5);
    assert_eq!(drafts(&mut other), ["Plans offline"], "one draft");
    let text = other.newest_text("Drafts");
    assert!(text.contains("One two"), "the newer: {text}");
}

/// Each look three minutes on (the session's clock moved on), the message changed since: saved.
fn saved_on_its_own(app: &mut App, body: &str) {
    app.s.run("compose.update", &json!({"body": body})).unwrap();
    app.s.clock.now += 180;
    app.s.tick();
    saved(app);
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_DRAFTS"]
fn real_drafts_saved_on_their_own_are_one_copy() {
    let Some((imap, smtp)) = servers() else { return };
    let (mut app, id, mut other) = opened("autosave", &imap, &smtp);
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": "ann@studio.example", "subject": "Plans on its own", "body": "One"})).unwrap();
    app.s.tick();
    for body in ["One", "One two", "One two three", "One two three four"] {
        saved_on_its_own(&mut app, body);
    }
    app.settle(3);
    let held = other.messages("Drafts");
    assert_eq!(drafts(&mut other), ["Plans on its own"], "one copy: {held:?}");
    assert!(!held.iter().any(|m| m.flags.iter().any(|f| f == "\\Deleted")), "none left marked deleted: {held:?}");
    let text = other.newest_text("Drafts");
    assert!(text.contains("One two three four"), "the newest: {text}");
    assert!(!app.s.notices.iter().any(|n| n.text.contains("Draft saved") || n.text.contains("draft")), "said nothing: {:?}", app.s.notices);
    assert!(app.s.compose.as_ref().is_some_and(|c| c.saved_at.is_some()), "when, for the message to say");

    // Offline: saved on this computer each time, quietly; online again, one copy, the newest.
    app.s.run("mail.workOffline", &json!({"on": true})).unwrap();
    app.settle(2);
    for body in ["Offline five", "Offline five six"] {
        saved_on_its_own(&mut app, body);
    }
    assert!(!app.s.notices.iter().any(|n| n.text.contains("draft")), "said nothing offline: {:?}", app.s.notices);
    app.s.run("mail.workOffline", &json!({"on": false})).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !other.newest_text("Drafts").contains("Offline five six") {
        assert!(std::time::Instant::now() < end, "the draft saved offline never got to Drafts");
        app.settle(1);
    }
    app.settle(5);
    assert_eq!(drafts(&mut other), ["Plans on its own"], "still one copy");
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_DRAFTS"]
fn real_drafts_keep_their_fonts() {
    let Some((imap, smtp)) = servers() else { return };
    let (mut app, id, mut other) = opened("fonts", &imap, &smtp);
    app.s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    app.s.run("options.composeSize", &json!({"size": 14})).unwrap();
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": "ann@studio.example", "subject": "Plans in Georgia", "body": "Hello Anna"})).unwrap();
    {
        let c = app.s.compose.as_mut().unwrap();
        c.styles = mailcraft_engine::mime::rich::Styles::plain(&c.body);
        c.styles.restyle(&c.body, 6..10, |st| mailcraft_engine::mime::rich::Style { font: Some("Courier New".into()), size: Some(18), ..st.clone() });
    }
    app.s.run("compose.saveDraft", &json!({})).unwrap();
    saved(&mut app);
    app.s.run("compose.discard", &json!({})).unwrap();
    assert_eq!(drafts(&mut other), ["Plans in Georgia"], "on the server");
    // As the server keeps it: listed from there, opened again.
    app.s.run("folder.open", &json!({"account": id, "folder": "Drafts"})).unwrap();
    app.pump(60, "the draft listed", |s, _| s.folder_state(&id, "Drafts").messages.iter().any(|m| m.subject == "Plans in Georgia"));
    let key = app.key(&id, "Drafts", "Plans in Georgia");
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    app.pump(60, "the draft read", |s, _| s.readable_raw(&key).is_some());
    app.s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let c = app.s.compose.clone().expect("being written again");
    let at = |i: usize| c.styles.style(i);
    assert_eq!((at(0).font.as_deref(), at(0).size), (Some("Georgia"), Some(14)));
    assert_eq!((at(7).font.as_deref(), at(7).size), (Some("Courier New"), Some(18)));
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_DRAFTS"]
fn real_drafts_leave_no_copies_beside_others_deleted_mail() {
    let Some((imap, smtp)) = servers() else { return };
    let (mut app, id, mut other) = opened("copies", &imap, &smtp);
    let uidplus = other.cmd("CAPABILITY").contains("UIDPLUS");
    other.append("Drafts", r"\Seen \Deleted", &super::message("dana@studio.example", "ann@studio.example", "Crossed out elsewhere", 60));
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": "ann@studio.example", "subject": "Plans to drop", "body": "One"})).unwrap();
    app.s.tick();
    for body in ["One", "One two", "One two three"] {
        saved_on_its_own(&mut app, body);
    }
    app.settle(3);
    assert_eq!(drafts(&mut other), ["Plans to drop"], "one copy shown");
    let copies = |other: &mut Imap| other.subjects("Drafts").iter().filter(|s| *s == "Plans to drop").count();
    let n = copies(&mut other);
    assert!(if uidplus { n == 1 } else { n > 1 }, "UIDPLUS {uidplus}: {n} copies while it's written");
    // Deleted from Drafts: none of its copies left there, the other program's as it was.
    app.s.run("compose.discard", &json!({})).unwrap();
    app.s.run("folder.open", &json!({"account": id, "folder": "Drafts"})).unwrap();
    app.settle(2);
    let key = app.s.list.iter().find(|m| m.subject == "Plans to drop").map(|m| m.key.clone()).unwrap();
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    app.s.run("mail.delete", &json!({})).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while copies(&mut other) > 0 {
        assert!(std::time::Instant::now() < end, "its copies stay: {:?}", other.messages("Drafts"));
        app.settle(1);
    }
    app.settle(2);
    assert_eq!(other.subjects("Drafts"), ["Crossed out elsewhere"]);
    assert!(other.flags("Drafts", "Crossed out elsewhere").iter().any(|f| f == r"\Deleted"), "marked as it was");
}
