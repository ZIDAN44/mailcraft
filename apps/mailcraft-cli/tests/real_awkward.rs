//! Awkward names and mail between two accounts, through a real IMAP server on this computer
//! (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_AWKWARD="127.0.0.1:31143" \
//!   cargo test -p mailcraft-cli --test real_awkward -- --ignored --nocapture
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed). Found there: folders whose names have
//! a `"` or a `\` in them were shown, and asked for, with the server's escapes still in. Then
//! what an audit changed in moving mail to another account: its categories and the day it came
//! go with it, and it's deleted where it was once its copy is there. And a rule moving one
//! account's mail into another account's folder. And a file written into a message's text with
//! uuencode, as an old mail program sends it: listed as the message's attachment, and saved whole.
//!
//! `real_folders_under_inbox_are_top_folders` is a server of its own: see its comment.

#[path = "support/servers.rs"]
mod servers;

use mailcraft_engine::model::Event;
use serde_json::json;
use servers::{App, Imap};

fn message(n: u32) -> Vec<u8> {
    format!(
        "From: Ana <ana@x.example>\r\nTo: kim@test.example\r\nSubject: Note {n}\r\nDate: Mon, 2 Nov 2026 10:{n:02}:00 +0000\r\n\
         Message-ID: <awkward-{n}.{}@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nNote {n}.\r\n",
        std::process::id()
    )
    .into_bytes()
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_AWKWARD"]
fn real_awkward_names_and_mail_between_accounts() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_AWKWARD") else {
        eprintln!("MAILCRAFT_REAL_AWKWARD isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let pid = std::process::id();
    let (kim, lee) = (format!("kim{pid}"), format!("lee{pid}"));
    let mut other = Imap::connect(imap, &kim, "pw");
    // As a server names them: a backslash, quotes, an ampersand (modified UTF-7's own).
    for f in [r"Back\slash", r#"Say "hi""#, "R&-D", "Trash"] {
        other.create(f);
    }
    other.append("INBOX", "", &message(1));
    other.append("INBOX", "\\Seen \\Flagged to=20do", &message(2));
    other.append("INBOX", "", &message(3));
    let mut theirs = Imap::connect(imap, &lee, "pw");

    let mut app = App::open("awkward", "pw");
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let add = |app: &mut App, user: &str| {
        app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "name": "Kim", "password": "pw"}))
    };
    let a = add(&mut app, &kim);
    let b = add(&mut app, &lee);
    app.pump(120, "Kim's Inbox", |s, _| s.folder_state(&a, "INBOX").messages.len() >= 3);
    app.pump(120, "Lee's folders", |s, _| s.account(&b).is_some_and(|x| !x.folders.is_empty()));

    // The names as they are, their escapes read.
    let paths: Vec<String> = app.s.account(&a).unwrap().folders.iter().map(|f| f.path.clone()).collect();
    for name in [r"Back\slash", r#"Say "hi""#, "R&-D"] {
        assert!(paths.iter().any(|p| p == name), "{name} in {paths:?}");
    }
    // Mail goes into them, and comes back with Undo.
    app.select(&a, "INBOX", "Note 1");
    app.s.run("mail.move", &json!({"folder": r"Back\slash"})).unwrap();
    app.settle(6);
    assert_eq!(other.subjects(r"Back\slash"), ["Note 1"]);
    app.select(&a, "INBOX", "Note 3");
    app.s.run("mail.move", &json!({"folder": r#"Say "hi""#})).unwrap();
    app.settle(6);
    assert_eq!(other.subjects(r#"Say "hi""#), ["Note 3"]);
    app.s.run("edit.undo", &json!({})).unwrap();
    app.settle(6);
    assert!(other.subjects("INBOX").contains(&"Note 3".to_string()), "put back");
    // A folder made here with both in its name is the server's by that name.
    app.s.run("folder.create", &json!({"name": r#"New "q" \ one"#, "account": a})).unwrap();
    app.settle(6);
    assert!(other.try_cmd(r#"SELECT "New \"q\" \\ one""#).contains(" OK"), "made as named");

    // To the other account's Inbox: read, flagged and categorised as it was, come the day it
    // came; gone from where it was only then; and not new mail there.
    app.select(&a, "INBOX", "Note 2");
    let r = app.s.run("mail.move", &json!({"folder": "INBOX", "account": b})).unwrap();
    assert_eq!(r["sending"], 1, "{r}");
    app.pump(120, "the copy", |_, e| matches!(e, Event::CopiesFiled { .. }));
    app.settle(8);
    let there = theirs.messages("INBOX");
    assert_eq!(there.len(), 1, "{there:?}");
    let m = &there[0];
    assert_eq!(m.subject, "Note 2");
    assert!(["\\Seen", "\\Flagged", "to=20do"].iter().all(|f| m.flags.iter().any(|x| x == f)), "{m:?}");
    assert!(m.line.contains("02-Nov-2026"), "the day it came: {m:?}");
    assert!(!other.subjects("INBOX").contains(&"Note 2".to_string()), "moved, not copied");

    // A rule for Kim's mail moving it into a folder of Lee's account, as Outlook's can: filed
    // there, gone from Kim's Inbox (the folder was looked for in Kim's account, and nothing moved).
    theirs.create("Projects");
    app.s.run("mail.sync", &json!({})).unwrap();
    app.pump(120, "Lee's Projects", |s, _| s.folder(&b, "Projects").is_some());
    let rule = json!({
        "name": "To Lee", "account": a,
        "conditions": [{"if": "subject", "value": "Note 3"}],
        "actions": [{"do": "moveToAccount", "value": {"account": b, "folder": "Projects"}}],
    });
    app.s.run("rules.set", &json!({"rules": [rule]})).unwrap();
    let r = app.s.run("rules.run", &json!({"inbox": true})).unwrap();
    assert_eq!(r["matched"], 1, "{r}");
    app.pump(120, "the rule's copy", |_, e| matches!(e, Event::CopiesFiled { .. }));
    app.settle(8);
    assert_eq!(theirs.subjects("Projects"), ["Note 3"]);
    assert!(!other.subjects("INBOX").contains(&"Note 3".to_string()), "moved by the rule");
}

/// A server that keeps every folder under INBOX (issue #353), as cPanel's and Courier's do,
/// through a real IMAP server on this computer (never a real account), run by hand:
///
/// ```text
/// printf 'auth_allow_cleartext = yes\nnamespace inbox {\n  prefix = INBOX.\n  separator = .\n
///   mailbox Sent {\n    auto = subscribe\n    special_use = \\Sent\n  }\n
///   mailbox Drafts {\n    auto = subscribe\n    special_use = \\Drafts\n  }\n
///   mailbox Trash {\n    auto = subscribe\n    special_use = \\Trash\n  }\n}\n' > /tmp/inbox-root.conf
/// docker run --rm -d --name mc-dovecot-root -e USER_PASSWORD=pw -p 127.0.0.1:31144:31143 \
///   -v /tmp/inbox-root.conf:/etc/dovecot/conf.d/inbox-root.conf:ro dovecot/dovecot:2.4.1
/// MAILCRAFT_REAL_ROOT="127.0.0.1:31144" \
///   cargo test -p mailcraft-cli --test real_awkward real_folders_under -- --ignored --nocapture
/// ```
///
/// Dovecot whose namespace has the prefix `INBOX.` (any user, password `pw`, cleartext
/// allowed; the `printf` is one line). Found there: Sent Items, Deleted Items and the user's
/// folders were all shown inside the Inbox, folded away with it.
#[test]
#[ignore = "needs a real IMAP server with INBOX as its root in MAILCRAFT_REAL_ROOT"]
fn real_folders_under_inbox_are_top_folders() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_ROOT") else {
        eprintln!("MAILCRAFT_REAL_ROOT isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let user = format!("root{}", std::process::id());
    let mut server = Imap::connect(imap, &user, "pw");
    // The server refuses a folder outside INBOX.
    assert!(server.try_cmd("CREATE Outside").contains(" NO "), "a server with INBOX as its root");
    for f in ["INBOX.Projects", "INBOX.Projects.2026"] {
        server.create(f);
    }

    let mut app = App::open("root-folder", "pw");
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let id = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    app.pump(120, "its folders", |s, _| s.account(&id).is_some_and(|a| a.folders.iter().any(|f| f.path == "INBOX.Projects.2026")));
    let shown = |app: &App| -> Vec<(String, usize)> {
        let a = app.s.account(&id).unwrap();
        app.s.pane_folders(a).iter().map(|f| (f.path.clone(), f.depth())).collect()
    };
    let pane = shown(&app);
    eprintln!("{pane:?}");
    assert_eq!(pane.first().map(|f| f.0.as_str()), Some("INBOX"));
    for (path, depth) in [("INBOX.Sent", 0), ("INBOX.Trash", 0), ("INBOX.Drafts", 0), ("INBOX.Projects", 0), ("INBOX.Projects.2026", 1)] {
        assert!(pane.contains(&(path.to_string(), depth)), "{path} at {depth}: {pane:?}");
    }
    let at = |p: &str| pane.iter().position(|f| f.0 == p).unwrap();
    assert!(at("INBOX.Projects") > at("INBOX.Sent") && at("INBOX.Projects") > at("INBOX.Trash"), "{pane:?}");

    // A folder made at the top, and one moved there, go under INBOX, where the server takes them.
    app.s.run("folder.create", &json!({"account": id, "name": "Plans"})).unwrap();
    app.settle(6);
    app.s.run("folder.move", &json!({"account": id, "folder": "INBOX.Projects.2026"})).unwrap();
    app.settle(6);
    let listed = server.cmd("LIST \"\" \"*\"");
    for path in ["INBOX.Plans", "INBOX.2026"] {
        assert!(listed.contains(&format!(" {path}\r\n")), "{path} on the server: {listed}");
    }
    assert!(!listed.contains("INBOX.Projects.2026"), "{listed}");
    assert!(shown(&app).contains(&("INBOX.2026".to_string(), 0)), "{:?}", shown(&app));

    // Given as the account's root folder path, it's the same.
    app.s.run("account.update", &json!({"account": id, "rootFolder": "INBOX"})).unwrap();
    assert!(shown(&app).contains(&("INBOX.Sent".to_string(), 0)), "{:?}", shown(&app));
    server.cmd("DELETE INBOX.Plans");
    server.cmd("DELETE INBOX.2026");
    server.cmd("DELETE INBOX.Projects");
}

/// A file written into a message's text with uuencode (an old mail program's, a script's), from
/// the Dovecot of `real_awkward_names_and_mail_between_accounts`: listed as an attachment, its
/// lines not shown, and saved as it was sent.
#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_AWKWARD"]
fn real_uuencoded_file_is_an_attachment() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_AWKWARD") else {
        eprintln!("MAILCRAFT_REAL_AWKWARD isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let user = format!("uu{}", std::process::id());
    // "Cat\n" twice, written as `uuencode cats.txt cats.txt` writes it.
    let raw = "From: Ana <ana@x.example>\r\nTo: kim@test.example\r\nSubject: The file\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\
               Message-ID: <uu@x.example>\r\n\r\nHere it is.\r\n\r\nbegin 644 cats.txt\r\n(0V%T\"D-A=`H`\r\n`\r\nend\r\n\r\nAna\r\n";
    Imap::connect(imap, &user, "pw").append("INBOX", "", raw.as_bytes());

    let mut app = App::open("uuencode", "pw");
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let id = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    let key = app.wait_for_mail(&id, "The file");
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    app.pump(60, "the message read", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some()));
    let parsed = app.s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
    let files: Vec<(&str, usize)> = parsed.attachments.iter().map(|a| (a.name.as_str(), a.size)).collect();
    eprintln!("files {files:?}; text {:?}", parsed.text);
    assert_eq!(files, [("cats.txt", 8)]);
    assert!(!parsed.text.contains("begin 644") && parsed.text.contains("Here it is.") && parsed.text.contains("Ana"), "{:?}", parsed.text);
    assert!(app.s.summary(&key).is_some_and(|m| m.has_attachments), "the paperclip");
    let saved = app.dir.join("cats.txt");
    app.s.run("attachment.save", &json!({"index": 0, "path": saved.to_string_lossy()})).unwrap();
    app.settle(2);
    assert_eq!(std::fs::read(&saved).unwrap(), b"Cat\nCat\n");
}

/// Issue #494, through a real IMAP server (as [`real_awkward_names_and_mail_between_accounts`]'s):
/// mail that arrives is copied by rules for every message into a folder of its own account and
/// into the other account's Inbox, then moved out of the Inbox; the other account's rule copies
/// all of its mail back, and nothing goes round.
#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_AWKWARD"]
fn real_rules_copy_every_message() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_AWKWARD") else {
        eprintln!("MAILCRAFT_REAL_AWKWARD isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let pid = std::process::id();
    let (kim, lee) = (format!("kimr{pid}"), format!("leer{pid}"));
    let (mut hers, mut theirs) = (Imap::connect(imap, &kim, "pw"), Imap::connect(imap, &lee, "pw"));
    for f in ["Kept", "Done", "Trash"] {
        hers.create(f);
    }
    theirs.create("Trash");
    let mut app = App::open("rules-copy", "pw");
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let add = |app: &mut App, user: &str| {
        app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "name": "Kim", "password": "pw"}))
    };
    let (a, b) = (add(&mut app, &kim), add(&mut app, &lee));
    app.pump(120, "the folders", |s, _| s.folder(&a, "Done").is_some() && s.folder(&b, "Trash").is_some());
    app.settle(6);
    let copy = |account: &str, folder: &str| json!({"do": "copyTo", "value": {"account": account, "folder": folder}});
    let every = json!([{"if": "every"}]);
    app.s
        .run(
            "rules.set",
            &json!({"rules": [
                {"name": "Keep", "account": a, "conditions": every, "actions": [copy(&a, "Kept"), copy(&b, "INBOX"), {"do": "flag"}, {"do": "moveTo", "value": "Done"}]},
                {"name": "Back", "account": b, "conditions": every, "actions": [copy(&a, "INBOX")]},
            ]}),
        )
        .unwrap();
    // Arriving while it runs: bodies not downloaded yet.
    for n in [1, 2, 3] {
        hers.append("INBOX", "", &message(n));
    }
    for _ in 0..4 {
        app.s.run("mail.sync", &json!({})).unwrap();
        app.settle(6);
    }
    let sorted = |mut v: Vec<String>| {
        v.sort();
        v
    };
    let all = ["Note 1", "Note 2", "Note 3"];
    assert_eq!(sorted(hers.subjects("Kept")), all);
    assert_eq!(sorted(hers.subjects("Done")), all, "moved, once copied");
    assert_eq!(sorted(theirs.subjects("INBOX")), all, "one each, and none came back round");
    assert_eq!(hers.subjects("INBOX"), Vec::<String>::new());
    assert!(hers.messages("Kept").iter().all(|m| m.flags.iter().any(|f| f == "\\Flagged")), "as the rules marked them");
}
