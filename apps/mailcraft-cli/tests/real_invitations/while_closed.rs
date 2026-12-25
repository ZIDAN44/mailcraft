//! Invitations that come while MailCraft is closed, or just as it closes (issue #20), with the
//! account's mail kept on this computer and with it kept on the server alone:
//!
//! ```text
//! MAILCRAFT_REAL_CLOSED="127.0.0.1:31143" \
//!   cargo test -p mailcraft-cli --test real_invitations while_closed -- --ignored --nocapture
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed).

use super::*;

/// An invitation as [`invitation`]'s, to `user`.
fn to(user: &str, uid: &str, summary: &str) -> Vec<u8> {
    String::from_utf8(invitation(uid, summary, "20270105T100000Z")).unwrap().replace(USER, user).into_bytes()
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_CLOSED"]
fn real_invitations_that_came_while_closed_are_in_the_calendar() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_CLOSED") else {
        eprintln!("MAILCRAFT_REAL_CLOSED isn't set: skipped");
        return;
    };
    for online in [false, true] {
        let user = format!("closed{}{}@studio.example", u8::from(online), std::process::id());
        let mut server = Imap::connect(imap.trim(), &user, "pw");
        // In the mailbox from before the account was added: not new, so not in the calendar.
        server.append("INBOX", "", &to(&user, "before@organizer.example", "Before"));
        let mut app = App::open(&format!("closed-{online}"), "pw");
        let id = app.add_plain(imap.trim(), "127.0.0.1:1", json!({"email": user, "password": "pw", "onlineOnly": online}));
        app.wait_for_mail(&id, "Invitation: Before");
        app.settle(3);
        app.close();

        server.append("INBOX", "", &to(&user, "closed@organizer.example", "While closed"));
        app.reopen();
        app.pump(120, "the one that came while closed", |s, _| s.find_event("closed@organizer.example").is_some());
        app.settle(2);
        eprintln!("online only {online}: the one that came while closed is in the calendar");

        // Synced and saved, and MailCraft closed before it was looked at.
        server.append("INBOX", "", &to(&user, "closing@organizer.example", "As it closed"));
        app.pool.submit(Job::SyncFolder { account: id.clone(), folder: "INBOX".into() });
        let end = Instant::now() + Duration::from_secs(60);
        while !matches!(app.pool.wait(Duration::from_millis(200)), Some(Event::FolderChanged { folder, .. }) if folder == "INBOX") {
            assert!(Instant::now() < end, "not synced");
        }
        app.close();
        app.reopen();
        app.pump(120, "the one that came as it closed", |s, _| s.find_event("closing@organizer.example").is_some());
        eprintln!("online only {online}: the one that came as it closed is too");
        app.settle(2);
        assert!(app.s.find_event("before@organizer.example").is_none(), "what was there before isn't new");
        app.close();
        let _ = std::fs::remove_dir_all(&app.dir);
    }
}
