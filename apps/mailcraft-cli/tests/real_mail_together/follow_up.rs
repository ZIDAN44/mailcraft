//! A message flagged to follow up while it's written (issue #297), through real servers on this
//! computer (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_FOLLOW_UP="127.0.0.1:31143 127.0.0.1:3025" \
//! MAILCRAFT_REAL_FOLLOW_UP_STALWART="127.0.0.1:<imap> 127.0.0.1:<smtp> ann@st.test bob@st.test <password>" \
//! MAILCRAFT_REAL_FOLLOW_UP_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test bob@gro.test <password>" \
//!   cargo test -p mailcraft-cli --test real_mail_together follow_up -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed) for the mailbox, GreenMail (any password)
//! to send through; Sam's reply is put in the Inbox as the server's delivery puts it.
//!
//! Stalwart 1.x (`stalwart.sh` in the issues skill, with `ST_IMAP` and `ST_SMTP`): its port 143
//! and 25 published too, and over its settings (JMAP, `urn:stalwart:jmap`) an
//! `x:NetworkListener` for IMAP in plain text on 143, `x:Imap`'s `allowPlainTextAuth`, and
//! `x:SpamSettings`' `enable` off (mail from port 25 went to Junk, where a reply isn't looked
//! for). Its JMAP can't be used from here: the URLs its session gives are `https://` on its host
//! name. Ann writes in one MailCraft, Bob answers in another, each sending through port 25
//! without signing in (a company's relay), so the server delivers Ann's message to Bob and his
//! reply to her.
//!
//! grommunio (`grommunio.sh` in the issues skill) over Exchange Web Services, Ann and Bob the
//! same way, each in a MailCraft of their own.
//!
//! Each way the copy in Sent is flagged on the server, due tomorrow and reminding then here
//! (in the To-Do Bar under Tomorrow), and the reply marks it complete there. On Dovecot and
//! grommunio a message written with a follow-up is kept in Drafts and closed, opened again from
//! Drafts as the server has it (nothing of the follow-up in it), and sent: its copy is flagged.

use super::servers::{App, Imap};
use mailcraft_engine::Session;
use mailcraft_engine::TodoGroup;
use mailcraft_engine::TodoWhat;
use mailcraft_engine::model::dates;
use mailcraft_engine::model::{FOLLOW_UP_COMPLETE, FolderRole, Summary};
use serde_json::json;

/// The path of `account`'s folder with `role`.
fn folder(s: &Session, account: &str, role: FolderRole) -> Option<String> {
    s.account(account).and_then(|a| a.folder(role)).map(|f| f.path.clone())
}

/// The message with this subject in `account`'s folder with `role`, as kept here.
fn kept(s: &mut Session, account: &str, role: FolderRole, subject: &str) -> Option<Summary> {
    let f = folder(s, account, role)?;
    s.folder_state(account, &f).messages.iter().find(|m| m.subject == subject).map(|m| Summary::clone(m))
}

/// Write to `to` from `account`, flagged to follow up tomorrow with a reminder at ten, and send
/// it; the reminder's time.
fn send_flagged(app: &mut App, account: &str, to: &str, subject: &str) -> i64 {
    let today = dates::today(&app.s.clock);
    let tomorrow = dates::day_string(today + 1);
    app.s.prefs.undo_send_secs = 0;
    app.s.run("mail.new", &json!({"account": account})).unwrap();
    let follow_up = json!({"due": "tomorrow", "reminder": format!("{tomorrow}T10:00")});
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Can you send the figures?", "followUp": follow_up})).unwrap();
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(120, "the message sent", |_, e| matches!(e, mailcraft_engine::model::Event::Sent { .. }));
    app.s.clock.utc((today + 1) * 86_400 + 10 * 3600)
}

/// Its copy in Sent flagged here, due tomorrow and reminding at `at`, and in the To-Do Bar's
/// tasks under Tomorrow.
fn flagged_here(app: &mut App, account: &str, subject: &str, at: i64) -> Summary {
    app.pump(120, "the copy flagged", |s, _| kept(s, account, FolderRole::Sent, subject).is_some_and(|m| m.flags.flagged));
    let m = kept(&mut app.s, account, FolderRole::Sent, subject).unwrap();
    let today = dates::today(&app.s.clock);
    assert_eq!((app.s.follow_up_due(&m), app.s.message_reminder(&m)), (Some(today + 1), Some(at)));
    // The bar reads each folder's flagged mail as kept, read again as the server's answer
    // changes it.
    let group = |s: &mut Session| {
        while s.todo_step() {}
        s.todo_items().into_iter().find(|i| matches!(&i.what, TodoWhat::Mail { key } if *key == m.key)).map(|i| i.group)
    };
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while group(&mut app.s).is_none() && std::time::Instant::now() < end {
        app.settle(1);
    }
    assert_eq!(group(&mut app.s), Some(TodoGroup::Tomorrow), "in the To-Do Bar");
    m
}

/// The copy marked complete here once the reply is in: no longer flagged or reminding.
fn complete_here(app: &mut App, account: &str, subject: &str) {
    // Marked as the reply came in, perhaps already.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while !kept(&mut app.s, account, FolderRole::Sent, subject).is_some_and(|m| m.flags.follow_up_complete()) {
        assert!(std::time::Instant::now() < end, "the copy wasn't marked complete");
        app.settle(1);
    }
    let m = kept(&mut app.s, account, FolderRole::Sent, subject).unwrap();
    assert!(!m.flags.flagged && app.s.message_reminder(&m).is_none(), "{:?}", m.flags);
    while app.s.todo_step() {}
    assert!(!app.s.todo_items().iter().any(|i| matches!(&i.what, TodoWhat::Mail { key } if *key == m.key)), "off the To-Do Bar");
    app.settle(3);
}

#[test]
#[ignore = "needs Dovecot and GreenMail in MAILCRAFT_REAL_FOLLOW_UP"]
fn real_imap_follow_up_until_a_reply() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_FOLLOW_UP") else {
        eprintln!("MAILCRAFT_REAL_FOLLOW_UP isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [imap, smtp] = p.as_slice() else { panic!("MAILCRAFT_REAL_FOLLOW_UP: imap smtp") };
    let pid = std::process::id();
    let user = format!("riley{pid}");
    let (mut app, a) = App::at(imap, smtp, &format!("{user}@test.example"), &user, "pw", "follow-up");
    app.pump(120, "the folders", |s, _| folder(s, &a, FolderRole::Inbox).is_some());
    let subject = format!("Budget {pid}");
    let at = send_flagged(&mut app, &a, "sam@test.example", &subject);
    let m = flagged_here(&mut app, &a, &subject, at);
    app.settle(3);
    let sent = folder(&app.s, &a, FolderRole::Sent).unwrap();
    let mut server = Imap::connect(imap, &user, "pw");
    let flags = server.flags(&sent, &subject);
    assert!(flags.iter().any(|f| f == "\\Flagged"), "flagged on the server: {flags:?}");

    // Mail of Riley's own naming it changes nothing; Sam's reply, delivered to the Inbox, does.
    let id = format!("<{}>", m.message_id.trim().trim_matches(['<', '>']));
    let mail = |from: &str, n: &str| {
        format!(
            "From: {from}\r\nTo: {user}@test.example\r\nSubject: Re: {subject}\r\nMessage-ID: <{n}.{pid}@test.example>\r\n\
             In-Reply-To: {id}\r\nReferences: {id}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHere they are.\r\n"
        )
        .into_bytes()
    };
    server.append("INBOX", "", &mail(&format!("Riley <{user}@test.example>"), "own"));
    app.wait_for_mail(&a, &format!("Re: {subject}"));
    app.settle(3);
    assert!(kept(&mut app.s, &a, FolderRole::Sent, &subject).unwrap().flags.flagged, "the user's own mail isn't a reply");
    server.append("INBOX", "", &mail("Sam <sam@test.example>", "re"));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while app.s.folder_state(&a, "INBOX").messages.iter().filter(|m| m.subject == format!("Re: {subject}")).count() < 2 {
        assert!(std::time::Instant::now() < end, "Sam's reply didn't come");
        app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: a.clone(), folder: "INBOX".into() });
        app.settle(2);
    }
    complete_here(&mut app, &a, &subject);
    let flags = server.flags(&sent, &subject);
    assert!(
        !flags.iter().any(|f| f == "\\Flagged") && flags.iter().any(|f| f.eq_ignore_ascii_case(FOLLOW_UP_COMPLETE)),
        "complete on the server: {flags:?}"
    );
    eprintln!("IMAP: flagged in {sent} on the server, then complete after Sam's reply: {flags:?}");
    let draft = format!("Plans {pid}");
    draft_round_trip(&mut app, &a, "sam@test.example", &draft);
    let flags = server.flags(&sent, &draft);
    assert!(flags.iter().any(|f| f == "\\Flagged"), "sent from Drafts, flagged on the server: {flags:?}");
}

/// Wait for mail with this subject in `account`'s folder with `role`, syncing it now and then.
fn wait_in(app: &mut App, account: &str, role: FolderRole, subject: &str, what: &str) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while kept(&mut app.s, account, role, subject).is_none() {
        assert!(std::time::Instant::now() < end, "{what} didn't come");
        // A folder made as the message was filed (Drafts on a server that had none) is listed
        // after.
        if let Some(path) = folder(&app.s, account, role) {
            app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: account.to_string(), folder: path });
        }
        app.settle(2);
    }
}

/// Wait for mail with this subject in `account`'s Inbox, syncing it now and then.
fn wait_in_inbox(app: &mut App, account: &str, subject: &str, what: &str) {
    wait_in(app, account, FolderRole::Inbox, subject, what);
}

/// Written with a follow-up for next week, kept in Drafts and closed, then opened again from
/// Drafts as the server has it: it has its follow-up, which nothing in the draft on the server
/// says, and sent, its copy in Sent is flagged so.
fn draft_round_trip(app: &mut App, account: &str, to: &str, subject: &str) {
    let due = dates::FollowUp::NextWeek.due(&app.s.clock);
    app.s.prefs.undo_send_secs = 0;
    app.s.run("mail.new", &json!({"account": account})).unwrap();
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Plans.", "followUp": {"due": "nextWeek"}})).unwrap();
    app.s.run("compose.close", &json!({})).unwrap();
    app.pump(120, "the draft saved", |_, e| matches!(e, mailcraft_engine::model::Event::DraftSaved { .. }));
    assert!(app.s.compose.is_none(), "closed");
    // Drafts made for it on a server that had none, Sent Items is still the account's (it was
    // gone until the folders were listed again).
    assert!(folder(&app.s, account, FolderRole::Sent).is_some(), "Sent Items as Drafts was made");
    wait_in(app, account, FolderRole::Drafts, subject, "the draft");
    let drafts = folder(&app.s, account, FolderRole::Drafts).unwrap();
    // Its source, downloaded as it's read.
    app.select(account, &drafts, subject);
    let key = app.key(account, &drafts, subject);
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    if app.s.reading.as_ref().is_none_or(|r| r.parsed.is_none()) {
        app.pump(120, "the draft's text", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
    }
    let source = app.s.run("message.source", &json!({"key": key.to_id()})).unwrap();
    let text = source["text"].as_str().unwrap_or_default().to_ascii_lowercase();
    assert!(text.contains("message-id") && !text.contains("follow"), "nothing of it in the draft: {text}");
    app.s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let kept_with = app.s.compose.as_ref().and_then(|c| c.follow_up);
    assert_eq!(kept_with, Some(mailcraft_engine::SentFollowUp { due: Some(due), reminder: None }), "opened again with its follow-up");
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(120, "the draft sent", |_, e| matches!(e, mailcraft_engine::model::Event::Sent { .. }));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while kept(&mut app.s, account, FolderRole::Sent, subject).is_none_or(|m| !m.flags.flagged) {
        assert!(std::time::Instant::now() < end, "the copy of the draft sent wasn't flagged");
        let sent = folder(&app.s, account, FolderRole::Sent).unwrap();
        app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: account.to_string(), folder: sent });
        app.settle(2);
    }
    let m = kept(&mut app.s, account, FolderRole::Sent, subject).unwrap();
    assert_eq!(app.s.follow_up_due(&m), Some(due));
    app.settle(3);
    eprintln!("a draft kept with its follow-up, opened again from {drafts} and sent: flagged in Sent, due {due}");
}

/// The message with this subject, once in `account`'s Inbox, answered (Reply) and sent.
fn reply(app: &mut App, account: &str, subject: &str) {
    wait_in_inbox(app, account, subject, "the message");
    let inbox = folder(&app.s, account, FolderRole::Inbox).unwrap();
    app.select(account, &inbox, subject);
    let key = app.key(account, &inbox, subject);
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    if app.s.reading.as_ref().is_none_or(|r| r.parsed.is_none()) {
        app.pump(120, "the message's text", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
    }
    app.s.prefs.undo_send_secs = 0;
    app.s.run("mail.reply", &json!({})).unwrap();
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(120, "the reply sent", |_, e| matches!(e, mailcraft_engine::model::Event::Sent { .. }));
}

#[test]
#[ignore = "needs Stalwart in MAILCRAFT_REAL_FOLLOW_UP_STALWART"]
fn real_stalwart_follow_up_until_a_colleagues_reply() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_FOLLOW_UP_STALWART") else {
        eprintln!("MAILCRAFT_REAL_FOLLOW_UP_STALWART isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [imap, smtp, ann, bob, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_FOLLOW_UP_STALWART: imap smtp ann bob password") };
    let pid = std::process::id();
    let open = |who: &str| {
        let mut app = App::open(&format!("follow-up-{}", who.split('@').next().unwrap_or_default()), password);
        let id = app.add_plain(imap, smtp, json!({"email": who, "username": who, "password": password, "smtpSignIn": "none"}));
        app.pump(120, "the folders", |s, _| folder(s, &id, FolderRole::Inbox).is_some());
        (app, id)
    };
    let (mut ann_app, a) = open(ann);
    let (mut bob_app, b) = open(bob);

    let subject = format!("Budget {pid}");
    let at = send_flagged(&mut ann_app, &a, bob, &subject);
    flagged_here(&mut ann_app, &a, &subject, at);
    ann_app.settle(3);
    let sent = folder(&ann_app.s, &a, FolderRole::Sent).unwrap();
    let mut server = Imap::connect(imap, ann, password);
    let flags = server.flags(&sent, &subject);
    assert!(flags.iter().any(|f| f == "\\Flagged"), "flagged on the server: {flags:?}");

    // Bob answers it in his MailCraft; the server delivers his reply to Ann.
    reply(&mut bob_app, &b, &subject);
    wait_in_inbox(&mut ann_app, &a, &format!("Re: {subject}"), "Bob's reply");
    complete_here(&mut ann_app, &a, &subject);
    let flags = server.flags(&sent, &subject);
    assert!(
        !flags.iter().any(|f| f == "\\Flagged") && flags.iter().any(|f| f.eq_ignore_ascii_case(FOLLOW_UP_COMPLETE)),
        "complete on the server: {flags:?}"
    );
    eprintln!("Stalwart: flagged in {sent} on the server, then complete after Bob's reply: {flags:?}");
}

/// Exchange Web Services (grommunio, `grommunio.sh` in the issues skill), run by hand with
/// `MAILCRAFT_REAL_FOLLOW_UP_EWS="<EWS address> ann@gro.test bob@gro.test <password>"`: the sent
/// item flagged on the server, due tomorrow and reminding, as Outlook sets it (a fresh MailCraft
/// reads it so), then complete there once Bob's reply is in.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_FOLLOW_UP_EWS"]
fn real_ews_follow_up_until_a_colleagues_reply() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_FOLLOW_UP_EWS") else {
        eprintln!("MAILCRAFT_REAL_FOLLOW_UP_EWS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, ann, bob, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_FOLLOW_UP_EWS: url ann bob password") };
    let pid = std::process::id();
    let open = |tag: &str, who: &str| {
        let mut app = App::open(&format!("follow-up-ews-{tag}"), password);
        let id = app.add(json!({"email": who, "username": who, "password": password, "ews": url}));
        app.pump(120, "the folders", |s, _| folder(s, &id, FolderRole::Sent).is_some());
        (app, id)
    };
    let (mut ann_app, a) = open("ann", ann);
    let (mut bob_app, b) = open("bob", bob);
    let subject = format!("Budget {pid}");
    let at = send_flagged(&mut ann_app, &a, bob, &subject);
    // Exchange files the copy itself: read when Sent Items is.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while kept(&mut ann_app.s, &a, FolderRole::Sent, &subject).is_none_or(|m| !m.flags.flagged) {
        assert!(std::time::Instant::now() < end, "the sent item wasn't flagged");
        let sent = folder(&ann_app.s, &a, FolderRole::Sent).unwrap();
        ann_app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: a.clone(), folder: sent });
        ann_app.settle(2);
    }
    flagged_here(&mut ann_app, &a, &subject, at);
    ann_app.settle(5);
    // As the server keeps it: a MailCraft that never saw it written reads it flagged so.
    let (mut fresh, f) = open("fresh", ann);
    let today = dates::today(&fresh.s.clock);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while kept(&mut fresh.s, &f, FolderRole::Sent, &subject).is_none() {
        assert!(std::time::Instant::now() < end, "Sent Items wasn't read");
        fresh.settle(2);
    }
    let m = kept(&mut fresh.s, &f, FolderRole::Sent, &subject).unwrap();
    assert!(m.flags.flagged, "flagged on the server");
    assert_eq!((fresh.s.follow_up_due(&m), fresh.s.message_reminder(&m)), (Some(today + 1), Some(at)), "its day and reminder on the server");
    drop(fresh);

    reply(&mut bob_app, &b, &subject);
    wait_in_inbox(&mut ann_app, &a, &format!("Re: {subject}"), "Bob's reply");
    complete_here(&mut ann_app, &a, &subject);
    ann_app.settle(5);
    let (mut fresh, f) = open("fresh-again", ann);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while kept(&mut fresh.s, &f, FolderRole::Sent, &subject).is_none() {
        assert!(std::time::Instant::now() < end, "Sent Items wasn't read");
        fresh.settle(2);
    }
    let m = kept(&mut fresh.s, &f, FolderRole::Sent, &subject).unwrap();
    assert!(m.flags.follow_up_complete() && fresh.s.message_reminder(&m).is_none(), "complete on the server: {:?}", m.flags);
    eprintln!("Exchange: the sent item flagged on the server, due tomorrow with its reminder, then complete after Bob's reply");
    draft_round_trip(&mut ann_app, &a, bob, &format!("Plans {pid}"));
}
