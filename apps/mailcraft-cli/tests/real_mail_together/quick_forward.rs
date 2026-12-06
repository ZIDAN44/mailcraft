//! A Quick Step that forwards (issue #405), through real servers on this computer (never a real
//! account), run by hand:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/dovecot.sh
//! docker run --rm -d --name mc-greenmail -p 127.0.0.1:3025:3025 -p 127.0.0.1:3143:3143 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.auth.disabled' \
//!   greenmail/standalone:2.1.3
//! MAILCRAFT_REAL_QUICK_FORWARD="127.0.0.1:31143 127.0.0.1:3025 127.0.0.1:3143" \
//!   cargo test -p mailcraft-cli --test real_mail_together quick_forward -- --ignored --nocapture
//! ```
//!
//! Riley's mailbox on Dovecot (any user, password `pw`, cleartext allowed); sent through
//! GreenMail (any user, any password), whose own IMAP holds what it delivers. A message with a
//! file comes to Riley; a Quick Step forwards it to the job tracker's address with words after
//! the subject, then moves it to a folder. The tracker gets it, its file and all; Riley's copy is
//! in the folder, marked forwarded.

use super::servers::{App, Imap};
use mailcraft_engine::model::Event;
use serde_json::json;

#[test]
#[ignore = "needs real IMAP and SMTP servers in MAILCRAFT_REAL_QUICK_FORWARD"]
fn real_quick_step_forwards_then_moves() {
    let Ok(servers) = std::env::var("MAILCRAFT_REAL_QUICK_FORWARD") else {
        eprintln!("MAILCRAFT_REAL_QUICK_FORWARD isn't set: skipped");
        return;
    };
    let mut servers = servers.split_whitespace();
    let (Some(imap), Some(smtp), Some(delivered)) = (servers.next(), servers.next(), servers.next()) else {
        panic!("\"imap smtp delivered-imap\"");
    };
    let run = std::process::id();
    let (riley, tracker) = (format!("riley{run}"), format!("jobs{run}@gm.test"));
    let subject = format!("Leaking tap {run}");
    let mut server = Imap::connect(imap, &riley, "pw");
    server.create("Jobs");
    let raw = format!(
        "From: Ana <ana@tenant.example>\r\nTo: {riley}@test.example\r\nSubject: {subject}\r\nDate: Mon, 30 Nov 2026 09:00:00 +0000\r\n\
         Message-ID: <tap-{run}@tenant.example>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe kitchen tap drips.\r\n\
         --b\r\nContent-Type: image/png; name=\"tap.png\"\r\nContent-Disposition: attachment; filename=\"tap.png\"\r\n\
         Content-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b--\r\n"
    );
    server.append("INBOX", "", raw.as_bytes());

    let (mut app, id) = App::at(imap, smtp, &format!("{riley}@test.example"), &riley, "pw", "quick-forward");
    let key = app.wait_for_mail(&id, &subject);
    app.select(&id, "INBOX", &subject);
    let step = json!({"name": "To the tracker", "forward": {"to": tracker, "addToSubject": "[job]"}, "actions": [{"do": "moveTo", "value": "Jobs"}]});
    app.s.run("quickStep.create", &step).unwrap();
    // Where it isn't on this computer yet, the step is refused, and nothing goes or moves; opened,
    // it's there.
    if app.s.run("quickStep.1", &json!({})).is_err() {
        assert_eq!(app.s.folder_state(&id, "INBOX").messages.len(), 1, "nothing moved");
        app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        app.pump(60, "its text", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
        app.select(&id, "INBOX", &subject);
        let r = app.s.run("quickStep.1", &json!({})).unwrap();
        assert_eq!(r["forwarded"], 1, "{r}");
    }
    app.pump(60, "the forward sent", |_, e| matches!(e, Event::Sent { .. }));
    app.settle(6);

    let mut theirs = Imap::connect(delivered, &tracker, "pw");
    let got = theirs.subjects("INBOX");
    assert!(got.iter().any(|s| s.ends_with(&format!("{subject} [job]"))), "the tracker has it: {got:?}");
    let text = theirs.newest_text("INBOX");
    assert!(text.contains("tap.png") && text.contains("The kitchen tap drips."), "its file and text go along: {text}");
    // The move reaches the server once the account's first look round it is done.
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    while !server.subjects("Jobs").contains(&subject) {
        assert!(std::time::Instant::now() < end, "moved to Jobs");
        app.settle(2);
    }
    assert!(!server.subjects("INBOX").contains(&subject), "moved out of the Inbox");
    let flags = server.flags("Jobs", &subject);
    assert!(flags.iter().any(|f| f.eq_ignore_ascii_case("$Forwarded")), "marked forwarded: {flags:?}");
}
