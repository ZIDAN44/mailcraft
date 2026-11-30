//! Drafts through a real IMAP server on this computer (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_DRAFTS="127.0.0.1:31143 127.0.0.1:31587" \
//!   cargo test -p mailcraft-cli --test real_mail_together real_drafts -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed; IMAP, then its submission port, which
//! nothing here sends through). A message saved again while the account works offline stays one
//! draft in Drafts once it's online (found with #327: each save was a draft of its own).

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
