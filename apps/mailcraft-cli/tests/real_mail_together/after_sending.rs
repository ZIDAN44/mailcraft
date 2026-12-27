//! What happens to a message sent, through a real server on this computer (never a real account):
//! a copy of each to oneself (issue #497), and a reply kept with what it answers (discussion 565).
//! Run by hand:
//!
//! ```text
//! docker run --rm -d --name mc-greenmail -p 127.0.0.1:3025:3025 -p 127.0.0.1:3143:3143 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.auth.disabled' \
//!   greenmail/standalone:2.1.3
//! MAILCRAFT_REAL_AFTER_SENDING="127.0.0.1:3143 127.0.0.1:3025" \
//!   cargo test -p mailcraft-cli --test real_mail_together after_sending -- --ignored --nocapture
//! ```

use std::time::{Duration, Instant};

use super::servers::{App, Imap};
use mailcraft_engine::model::Event;
use serde_json::json;

/// Until `folder` on the server has a message with this subject.
fn comes(app: &mut App, server: &mut Imap, folder: &str, subject: &str) {
    let end = Instant::now() + Duration::from_secs(90);
    while !server.subjects(folder).iter().any(|s| s == subject) {
        assert!(Instant::now() < end, "{subject:?} in {folder}: {:?}", server.subjects(folder));
        app.settle(1);
    }
}

#[test]
#[ignore = "needs a real server in MAILCRAFT_REAL_AFTER_SENDING"]
fn real_a_copy_comes_to_me_and_a_reply_goes_with_what_it_answers() {
    let Ok(servers) = std::env::var("MAILCRAFT_REAL_AFTER_SENDING") else {
        eprintln!("MAILCRAFT_REAL_AFTER_SENDING isn't set: skipped");
        return;
    };
    let (imap, smtp) = servers.split_once(' ').expect("\"imap smtp\"");
    let run = std::process::id();
    let (riley, zoe) = (format!("riley{run}@gm.test"), format!("zoe{run}@gm.test"));
    let mut mine = Imap::connect(imap, &riley, "pw");
    let mut hers = Imap::connect(imap, &zoe, "pw");
    mine.create("Sent");
    mine.create("Projects");
    for (folder, subject) in [("Projects", "Short film"), ("INBOX", "Lunch")] {
        let raw = format!(
            "From: Zoe <{zoe}>\r\nTo: {riley}\r\nSubject: {subject}\r\nDate: Mon, 21 Dec 2026 09:00:00 +0000\r\n\
             Message-ID: <{folder}-{run}@gm.test>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\n{subject}?\r\n"
        );
        mine.append(folder, "", raw.as_bytes());
    }
    let (mut app, id) = App::at(imap, smtp, &riley, &riley, "pw", "after-sending");
    app.wait_for_mail(&id, "Lunch");
    app.s.run("options.bccMyself", &json!({"on": true})).unwrap();
    app.s.run("options.repliesInFolder", &json!({"on": true})).unwrap();
    for (folder, subject) in [("Projects", "Short film"), ("INBOX", "Lunch")] {
        app.s.run("folder.open", &json!({"account": id, "folder": folder})).unwrap();
        app.settle(4);
        let key = app.key(&id, folder, subject);
        app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        app.pump(60, "its text", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
        app.s.run("mail.reply", &json!({})).unwrap();
        app.s.run("compose.update", &json!({"body": "Yes, gladly."})).unwrap();
        app.s.run("compose.send", &json!({})).unwrap();
        app.pump(60, "the reply sent", |_, e| matches!(e, Event::Sent { .. }));
    }
    for subject in ["Re: Short film", "Re: Lunch"] {
        comes(&mut app, &mut hers, "INBOX", subject);
        comes(&mut app, &mut mine, "INBOX", subject);
    }
    let text = hers.newest_text("INBOX");
    assert!(text.contains("Yes, gladly.") && !text.to_lowercase().contains("bcc:"), "she isn't told of the copy: {text}");
    // The reply to mail in a folder is kept there, out of Sent; the one to the Inbox stays in Sent.
    comes(&mut app, &mut mine, "Projects", "Re: Short film");
    comes(&mut app, &mut mine, "Sent", "Re: Lunch");
    app.settle(3);
    assert_eq!(mine.subjects("Sent"), ["Re: Lunch"]);
    assert_eq!(mine.subjects("Projects").len(), 2, "{:?}", mine.subjects("Projects"));
    assert_eq!(mine.subjects("INBOX").iter().filter(|s| s.as_str() == "Re: Short film").count(), 1, "one copy");
}
