//! Old mail archived to an Outlook data file on this computer (issue #179), through a real IMAP
//! server on this computer (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_ARCHIVE="127.0.0.1:31143" \
//!   cargo test -p mailcraft-cli --test real_archive -- --ignored --nocapture
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed; `servers.md` in the issues skill has the
//! line). The account keeps only the newest message of each folder here, none downloaded ahead,
//! as a big mailbox would: the old mail is found on the server and downloaded. The Inbox's old
//! mail and its folder's go into the file, in folders of the same names; they're deleted on the
//! server only then; the new mail stays; and the file opens in the folder list. Archived again
//! into the file open by then, what's new is read into it. AutoArchive (issue #180) archives each
//! folder by its own settings: one to the file, one deleted for good, one left alone.

#[path = "support/servers.rs"]
mod servers;

use mailcraft_engine::model::Event;
use serde_json::json;
use servers::{App, Imap};

fn message(subject: &str, date: &str) -> Vec<u8> {
    format!(
        "From: Ana <ana@x.example>\r\nTo: kim@test.example\r\nSubject: {subject}\r\nDate: {date}\r\n\
         Message-ID: <{}.{}@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{subject}.\r\n",
        subject.replace(' ', "-"),
        std::process::id()
    )
    .into_bytes()
}

/// Every message of every folder of `account` here, by subject, in order.
fn subjects_here(s: &mut mailcraft_engine::Session, account: &str) -> Vec<String> {
    let folders: Vec<String> = s.account(account).map(|a| a.folders.iter().map(|f| f.path.clone()).collect()).unwrap_or_default();
    let mut all = Vec::new();
    for f in &folders {
        all.extend(s.folder_state(account, f).messages.iter().map(|m| m.subject.clone()));
    }
    all.sort();
    all
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_ARCHIVE"]
fn real_old_mail_is_archived_to_a_data_file() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_ARCHIVE") else {
        eprintln!("MAILCRAFT_REAL_ARCHIVE isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let user = format!("kim{}", std::process::id());
    let mut server = Imap::connect(imap, &user, "pw");
    // The server's own separator: Projects under the Inbox.
    let list = server.cmd(r#"LIST "" """#);
    let sep = list.split('"').nth(1).filter(|s| s.chars().count() == 1).unwrap_or("/").to_string();
    let projects = format!("INBOX{sep}Projects");
    server.create(&projects);
    server.create("Kept");
    server.append("INBOX", "", &message("Old one", "Mon, 2 Nov 2020 10:00:00 +0000"));
    server.append("INBOX", "\\Seen \\Flagged", &message("Old two", "Tue, 3 Nov 2020 10:00:00 +0000"));
    server.append("INBOX", "", &message("New one", "Mon, 2 Nov 2026 10:00:00 +0000"));
    server.append(&projects, "", &message("Old plan", "Wed, 4 Nov 2020 10:00:00 +0000"));
    server.append("Kept", "", &message("Old kept", "Wed, 4 Nov 2020 10:00:00 +0000"));

    let mut app = App::open("archive", "pw");
    app.s.run("account.keepMail", &json!({"messages": 1, "offline": 0})).unwrap();
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let a = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    app.pump(120, "the Inbox", |s, _| !s.folder_state(&a, "INBOX").messages.is_empty());
    app.settle(4);
    let listed = app.s.folder_state(&a, "INBOX").messages.iter().map(|m| m.subject.clone()).collect::<Vec<_>>();
    assert_eq!(listed, ["New one"], "only the newest kept here");

    // The Inbox and its folder, before 2024: into the file; Kept and the new one stay.
    let file = app.dir.join("archive.pst");
    let before = 1_704_067_200; // 2024-01-01
    let path = file.to_string_lossy().to_string();
    app.s.run("dataFile.archive", &json!({"account": a, "path": path, "before": before, "folder": "INBOX"})).unwrap();
    app.pump(180, "the archive opened", |_, e| matches!(e, Event::Imported { done: true, .. }));
    app.settle(6);
    assert!(file.is_file());
    let archive = app.s.accounts.iter().find(|x| x.config.name == "archive").map(|x| x.config.id.clone()).expect("the archive in the folder list");
    assert_eq!(subjects_here(&mut app.s, &archive), ["Old one", "Old plan", "Old two"]);
    let plan_folder =
        app.s.account(&archive).unwrap().folders.iter().find(|f| f.path.ends_with("Projects")).map(|f| f.path.clone()).expect("its Projects");
    assert_eq!(app.s.folder_state(&archive, &plan_folder).messages.iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["Old plan"]);
    let two = app.s.folder_state(&archive, "INBOX").messages.iter().find(|m| m.subject == "Old two").map(|m| m.flags.clone()).expect("Old two");
    assert!(two.seen && two.flagged, "as it was marked: {two:?}");
    // Gone from the server; the rest stays.
    assert_eq!(server.subjects("INBOX"), ["New one"]);
    assert!(server.subjects(&projects).is_empty());
    assert_eq!(server.subjects("Kept"), ["Old kept"]);

    // Again, into the file open by then: Kept's old mail is read into it.
    app.s.run("dataFile.archive", &json!({"account": a, "path": path, "before": before, "folder": "Kept"})).unwrap();
    app.pump(180, "the archive read again", |s, _| subjects_here(s, &archive).contains(&"Old kept".to_string()));
    app.settle(6);
    assert!(server.subjects("Kept").is_empty());
    assert_eq!(subjects_here(&mut app.s, &archive), ["Old kept", "Old one", "Old plan", "Old two"]);
    assert_eq!(app.s.accounts.iter().filter(|x| x.config.name == "archive").count(), 1, "the same one, not opened twice");

    // Nothing old left: said, and nothing changes.
    app.s.run("dataFile.archive", &json!({"account": a, "path": path, "before": before})).unwrap();
    app.pump(60, "nothing to archive", |s, _| s.archiving_now().is_none());
    assert!(app.s.notices.iter().any(|n| n.text.contains("No mail old enough")), "{:?}", app.s.notices);
    assert_eq!(server.subjects("INBOX"), ["New one"]);
}

/// More old mail in a folder than a server finds at a time: archived in rounds, all of it.
#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_ARCHIVE"]
fn real_a_big_folder_is_archived_in_rounds() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_ARCHIVE") else {
        eprintln!("MAILCRAFT_REAL_ARCHIVE isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let user = format!("bulk{}", std::process::id());
    let mut server = Imap::connect(imap, &user, "pw");
    server.create("Bulk");
    for n in 0..520 {
        server.append("Bulk", "\\Seen", &message(&format!("Bulk {n}"), "Mon, 2 Nov 2020 10:00:00 +0000"));
    }
    server.append("Bulk", "", &message("Bulk new", "Mon, 2 Nov 2026 10:00:00 +0000"));

    let mut app = App::open("archive-bulk", "pw");
    app.s.run("account.keepMail", &json!({"messages": 20, "offline": 0})).unwrap();
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let a = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    app.pump(120, "Bulk", |s, _| s.folder_state(&a, "Bulk").messages.len() >= 20);
    let file = app.dir.join("bulk.pst");
    let path = file.to_string_lossy().to_string();
    app.s.run("dataFile.archive", &json!({"account": a, "path": path, "before": 1_704_067_200})).unwrap();
    app.pump(600, "the archive opened", |_, e| matches!(e, Event::Imported { done: true, .. }));
    app.settle(8);
    assert!(
        app.s.notices.iter().any(|n| n.text.contains("520 messages archived")),
        "{:?}",
        app.s.notices.iter().map(|n| &n.text).collect::<Vec<_>>()
    );
    assert_eq!(server.subjects("Bulk"), ["Bulk new"]);
    let archive = app.s.accounts.iter().find(|x| x.config.name == "bulk").map(|x| x.config.id.clone()).expect("the archive in the folder list");
    let mut there = subjects_here(&mut app.s, &archive);
    there.dedup();
    assert_eq!(there.len(), 520, "each once");
}

/// AutoArchive run: the Inbox by the default settings (into the file), Projects by its own
/// (deleted for good), Kept never archived.
#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_ARCHIVE"]
fn real_autoarchive_goes_by_each_folder_s_settings() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_ARCHIVE") else {
        eprintln!("MAILCRAFT_REAL_ARCHIVE isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let user = format!("auto{}", std::process::id());
    let mut server = Imap::connect(imap, &user, "pw");
    server.create("Projects");
    server.create("Kept");
    server.append("INBOX", "", &message("Auto old", "Mon, 2 Nov 2020 10:00:00 +0000"));
    server.append("INBOX", "", &message("Auto new", "Mon, 2 Nov 2026 10:00:00 +0000"));
    server.append("Projects", "", &message("Auto plan", "Mon, 2 Nov 2020 10:00:00 +0000"));
    server.append("Kept", "", &message("Auto kept", "Mon, 2 Nov 2020 10:00:00 +0000"));

    let mut app = App::open("autoarchive", "pw");
    app.s.run("account.keepMail", &json!({"messages": 1, "offline": 0})).unwrap();
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let a = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    app.pump(120, "the folders", |s, _| s.account(&a).is_some_and(|x| x.folders.iter().any(|f| f.path == "Kept")));
    app.settle(3);
    let file = app.dir.join("auto.pst").to_string_lossy().to_string();
    app.s.run("autoArchive.set", &json!({"everyDays": 14, "path": file})).unwrap();
    app.s.run("autoArchive.folder", &json!({"account": a, "folder": "Projects", "archive": "own", "delete": true})).unwrap();
    app.s.run("autoArchive.folder", &json!({"account": a, "folder": "Kept", "archive": "off"})).unwrap();
    app.s.run("autoArchive.run", &json!({})).unwrap();
    app.pump(300, "AutoArchive done", |s, _| !s.auto_archive_running() && s.archiving_now().is_none());
    app.settle(8);
    assert_eq!(server.subjects("INBOX"), ["Auto new"]);
    assert!(server.subjects("Projects").is_empty(), "deleted for good");
    assert_eq!(server.subjects("Kept"), ["Auto kept"], "never archived");
    let archive = app.s.accounts.iter().find(|x| x.config.name == "auto").map(|x| x.config.id.clone()).expect("the file in the folder list");
    assert_eq!(subjects_here(&mut app.s, &archive), ["Auto old"], "only what was archived, not what was deleted");
}

/// Issue #583: an Outlook data file's folders copied into an account on the server: made there
/// (one named in Cyrillic, one with the server's own separator), all the mail in them as it was
/// marked and dated; stopped on the way and asked for again, each message is there once.
#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_ARCHIVE"]
fn real_a_data_file_is_copied_into_an_account() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_ARCHIVE") else {
        eprintln!("MAILCRAFT_REAL_ARCHIVE isn't set: skipped");
        return;
    };
    let imap = imap.trim();
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let mut app = App::with_data_files("folder-copy", "pw");
    // A data file made here, its folders filled.
    let path = app.dir.join("Old mail.mailcraft").to_string_lossy().to_string();
    let local = app.s.run("account.newDataFile", &json!({"path": path})).unwrap()["account"].as_str().unwrap().to_string();
    app.settle(2);
    for (parent, name) in [(None, "Clients"), (Some("Clients"), "Гавань"), (None, "Tax 2019. Final")] {
        app.s.run("folder.create", &json!({"account": local, "parent": parent, "name": name})).unwrap();
        app.settle(1);
    }
    let paths: Vec<String> = app.s.account(&local).unwrap().folders.iter().map(|f| f.path.clone()).collect();
    let harbour = paths.iter().find(|p| p.starts_with("Clients") && p.len() > 8).cloned().expect("the folder in Clients");
    let mut write = |folder: &str, n: usize| {
        let files: Vec<String> = (0..n)
            .map(|i| {
                let file = app.dir.join(format!("{folder}-{i}.eml").replace(['/', '&', ' '], "_"));
                std::fs::write(
                    &file,
                    message(&format!("{} {i}", if folder == harbour { "Harbour" } else { "Tax" }), "Mon, 2 Nov 2020 10:00:00 +0000"),
                )
                .unwrap();
                file.to_string_lossy().to_string()
            })
            .collect();
        app.s.run("file.addToFolder", &json!({"account": local, "folder": folder, "paths": files})).unwrap();
        app.settle(4);
    };
    write(&harbour, 130);
    write("Tax 2019. Final", 3);
    let user = format!("copy{}", std::process::id());
    let mut server = Imap::connect(imap, &user, "pw");
    let a = app.add_plain(imap, &smtp, json!({"email": format!("{user}@test.example"), "username": user, "password": "pw"}));
    app.pump(120, "the folders", |s, _| s.account(&a).is_some_and(|x| !x.folders.is_empty()));
    app.settle(3);
    app.s.run("folder.copyTo", &json!({"account": local, "to": a})).unwrap();
    (0..6).for_each(|_| app.s.tick());
    app.pump(120, "the first batch there", |s, _| s.copying_folder().is_none_or(|c| c.done >= 50));
    assert!(app.s.copying_folder().is_some(), "{:?}", app.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    app.s.run("folder.stopCopy", &json!({})).unwrap();
    app.settle(4);
    app.s.run("folder.copyTo", &json!({"account": local, "to": a})).unwrap();
    let start = std::time::Instant::now();
    while app.s.copying_folder().is_some() && start.elapsed().as_secs() < 240 {
        app.s.tick();
        app.settle(1);
    }
    eprintln!("{:?}", app.s.notices.iter().map(|n| n.text.clone()).collect::<Vec<_>>());
    app.settle(6);
    let made: Vec<String> = app.s.account(&a).unwrap().folders.iter().map(|f| f.path.clone()).collect();
    eprintln!("{made:?}\n{}", server.cmd(r#"LIST "" "*""#));
    let there = made.iter().find(|p| p.contains("Clients") && p.contains('&')).expect("the Cyrillic folder");
    let mut got = server.subjects(there);
    got.sort();
    got.dedup();
    assert_eq!((got.len(), server.subjects(there).len()), (130, 130), "each once");
    let tax = made.iter().find(|p| p.contains("Tax 2019")).expect("the folder with a dot");
    assert_eq!(server.subjects(tax).len(), 3);
    let kept = app.s.folder_state(&a, there).messages.clone();
    assert!(kept.iter().all(|m| m.flags.seen && m.date == 1_604_311_200), "{:?}", kept.first().map(|m| (m.flags.clone(), m.date)));
}
