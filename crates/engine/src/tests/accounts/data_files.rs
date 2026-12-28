//! Engine tests: Outlook data files and the accounts that start from or keep one.

use super::*;

#[test]
fn pop_accounts_download_and_can_start_from_a_data_file() {
    let store = temp("pop-account");
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    // The POP server is guessed from the address; a copy stays on the server unless asked.
    let id =
        s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw", "pop": true})).unwrap()["account"].as_str().unwrap().to_string();
    let a = s.account(&id).unwrap();
    let pop = a.config.pop.clone().unwrap();
    assert_eq!((pop.host.as_str(), pop.port, pop.security), ("mail.example.org", 995, mailcraft_model::Security::Tls));
    assert!(a.config.imap.host.is_empty() && !a.config.pop_delete && !a.is_local());
    assert_eq!((a.config.pop_keep_days, a.config.pop_delete_with_trash), (Some(14), false), "for 14 days, as Outlook's default");
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.pop.is_some()));
    assert!(s.run("account.list", &json!({})).unwrap().to_string().contains("mail.example.org:995"));
    // Changed: the other server and removing mail once it's down.
    s.run("account.update", &json!({"account": id, "popHost": "pop.example.org", "popPort": 110, "popSecurity": "starttls", "popDelete": true}))
        .unwrap();
    let a = s.account(&id).unwrap();
    assert_eq!(a.config.pop.as_ref().map(|p| (p.host.as_str(), p.port)), Some(("pop.example.org", 110)));
    assert!(a.config.pop_delete);
    s.run("account.update", &json!({"account": id, "popDelete": false, "popKeepDays": 0, "popDeleteWithTrash": true})).unwrap();
    let a = s.account(&id).unwrap();
    assert_eq!((a.config.pop_delete, a.config.pop_keep_days, a.config.pop_delete_with_trash), (false, None, true), "0: kept for good");
    s.take_jobs();
    assert!(s.run("account.add", &json!({"email": "ana@example.org", "password": "pw", "pop": true, "popHost": " "})).is_err(), "a server is needed");

    // An existing data file comes in first; then the account connects.
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw", "pop": true, "pst": "C:/Mail/old.pst"})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(matches!(s.take_jobs().as_slice(), [Job::ImportPst { path, .. }] if path == "C:/Mail/old.pst"), "held until the file is in");
    s.apply(Event::Imported { account: id.clone(), messages: 40, skipped: 0, done: true, error: None, report: None });
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.id == id));
    // A file that can't be read: the account stays, and connects anyway.
    let id =
        s.run("account.add", &json!({"email": "bo@example.org", "password": "pw", "pop": true, "pst": "C:/Mail/locked.pst"})).unwrap()["account"]
            .as_str()
            .unwrap()
            .to_string();
    s.take_jobs();
    s.apply(Event::Imported {
        account: id.clone(),
        messages: 0,
        skipped: 0,
        done: true,
        error: Some("Outlook has this data file open".into()),
        report: None,
    });
    assert!(s.account(&id).is_some());
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("Outlook has this data file open")));
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { .. }]));
}

/// A local account's counts saved while an import adds folders to its list: the folders the
/// window doesn't know yet stay in the list on disk.
#[test]
fn counts_saved_during_an_import_keep_its_folders() {
    let mut s = sample_session("recount-upsert");
    let store = s.store.clone().unwrap();
    let added = mailcraft_model::Folder { account: "sample".into(), path: "Imported".into(), delimiter: Some('/'), total: 3, ..Default::default() };
    store.upsert_folder("sample", &added).unwrap();
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.markRead", &json!({})).unwrap();
    let on_disk = store.load_folders("sample").unwrap();
    assert!(on_disk.iter().any(|f| f.path == "Imported" && f.total == 3), "{:?}", on_disk.iter().map(|f| &f.path).collect::<Vec<_>>());
    // The counts saved all the same: as the window has them.
    let View::Folder { folder, .. } = s.view.clone() else { panic!("{:?}", s.view) };
    let held = s.folder("sample", &folder).unwrap();
    assert_eq!(held.unread, 0);
    let saved = on_disk.iter().find(|f| f.path == folder).unwrap();
    assert_eq!((saved.unread, saved.total), (held.unread, held.total));
}

/// Outlook names an offline copy after its account's address (`me@corp.example.ost`): opened,
/// it's a data file's account all the same, and its name is no address of the user's.
#[test]
fn an_offline_copy_named_as_an_address_is_a_data_file() {
    let mut s = sample_session("ost-named");
    let id = s.run("account.importPst", &json!({"path": "C:/Outlook/riley@corp.example.ost"})).unwrap()["account"].as_str().unwrap().to_string();
    let a = s.account(&id).unwrap();
    assert_eq!((a.config.name.as_str(), a.config.email.as_str()), ("riley@corp.example", "riley@corp.example.ost"));
    assert!(a.is_data_file());
    assert!(!s.my_addresses().iter().any(|m| m.contains("corp.example")), "{:?}", s.my_addresses());
}

#[test]
fn outlook_data_files_open_as_accounts_on_this_computer() {
    let mut s = sample_session("pst");
    assert!(s.run("account.importPst", &json!({"path": "  "})).is_err());
    let id =
        s.run("account.importPst", &json!({"path": r"C:\Users\me\Documents\Archive 2024.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    let a = s.account(&id).unwrap();
    assert_eq!((a.config.name.as_str(), a.config.email.as_str()), ("Archive 2024", "Archive 2024.pst"));
    assert!(a.is_local());
    assert!(
        matches!(s.take_jobs().as_slice(), [Job::ImportPst { account, path, resume: false }] if *account == id && path.ends_with("Archive 2024.pst"))
    );

    // The import reports progress (shown by the window, never said in a notice), then its
    // folders, then that it's done: the Inbox opens.
    let notices = s.notices.len();
    s.apply(Event::ImportProgress { account: id.clone(), progress: Default::default() });
    let progress = mailcraft_model::job::ImportProgress {
        phase: mailcraft_model::job::ImportPhase::Importing,
        imported: 200,
        folder: "INBOX".into(),
        ..Default::default()
    };
    s.apply(Event::ImportProgress { account: id.clone(), progress });
    assert_eq!(s.notices.len(), notices, "{:?}", s.notices.last());
    assert_eq!(s.account(&id).unwrap().status, SyncStatus::Syncing { folder: "INBOX".into(), progress: None, waiting: Vec::new() });
    assert_eq!(s.import_state(&id).map(|st| st.progress.imported), Some(200));
    let inbox = mailcraft_model::Folder {
        account: id.clone(),
        path: "INBOX".into(),
        delimiter: Some('/'),
        role: FolderRole::Inbox,
        selectable: true,
        ..Default::default()
    };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    // The file's contacts were written next to its mail: they show once it's done.
    let mut pim = mailcraft_model::pim::Pim::default();
    pim.cards.push(mailcraft_model::pim::StoredCard {
        book: mailcraft_model::pim::LOCAL.into(),
        card: mailcraft_model::vcard::Card { uid: "c1".into(), name: "Ana Lima".into(), ..Default::default() },
        ..Default::default()
    });
    s.store.clone().unwrap().save_account_doc(&id, mailcraft_model::pim::PIM_DOC, &pim).unwrap();
    s.apply(Event::Imported { account: id.clone(), messages: 250, skipped: 2, done: true, error: None, report: None });
    assert!(s.pim[&id].cards.iter().any(|c| c.card.name == "Ana Lima"));
    assert!(!s.pim[&id].calendars.is_empty(), "with a calendar to add to");
    assert!(s.notices.last().is_some_and(|n| n.text.contains("250 messages imported (2 could not be read)")));
    assert_eq!(s.view, View::Folder { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(s.account(&id).unwrap().status, SyncStatus::Offline);

    // A file that isn't one: the account goes again.
    let bad = s.run("account.importPst", &json!({"path": "/tmp/notes.txt"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Imported {
        account: bad.clone(),
        messages: 0,
        skipped: 0,
        done: true,
        error: Some("not an Outlook data file".into()),
        report: None,
    });
    assert!(s.account(&bad).is_none());
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("notes.txt could not be opened")));
    // Mail came in, then the last save failed: the account and its mail stay, and it's said.
    let late = s.run("account.importPst", &json!({"path": "C:/Mail/late.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    let report = mailcraft_model::job::ImportReport { messages: 30, ..Default::default() };
    s.apply(Event::Imported {
        account: late.clone(),
        messages: 30,
        skipped: 0,
        done: true,
        error: Some("disk full".into()),
        report: Some(Box::new(report)),
    });
    assert!(s.account(&late).is_some(), "what came in is kept");
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("30 messages imported") && n.text.contains("disk full")));
    assert_eq!(s.account(&late).unwrap().status, SyncStatus::Offline);

    // Exporting: the current account, or the one asked for, to the file given.
    s.take_jobs();
    assert!(s.run("account.exportPst", &json!({"path": ""})).is_err());
    assert!(s.run("account.exportPst", &json!({"path": "out.pst", "account": "nope"})).is_err());
    // When flagged messages are due, kept only here, goes along.
    s.prefs.follow_up.insert("due@example.com".into(), 20_000);
    s.prefs.follow_up_done.insert("done@example.com".into(), 19_990);
    s.run("account.exportPst", &json!({"path": "C:/out/Archive.pst", "account": id})).unwrap();
    assert_eq!(s.exporting_now(), Some((id.as_str(), "C:/out/Archive.pst", 0)), "under way, for the Activity panel");
    assert!(matches!(s.take_jobs().as_slice(), [Job::ExportPst { account, path, name, follow_up }]
        if *account == id && path == "C:/out/Archive.pst" && name == "Archive 2024" && follow_up.due.get("due@example.com") == Some(&20_000)
            && follow_up.done.get("done@example.com") == Some(&19_990)));
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 100,
        skipped: 0,
        already: 0,
        occurrences: 0,
        replaced: 0,
        folders_skipped: 0,
        done: false,
        error: None,
    });
    assert_eq!(s.exporting_now(), Some((id.as_str(), "C:/out/Archive.pst", 100)));
    assert!(!s.notices.iter().any(|n| n.text.contains("so far")), "no notice every few seconds");
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 120,
        skipped: 3,
        already: 0,
        occurrences: 0,
        replaced: 0,
        folders_skipped: 0,
        done: true,
        error: None,
    });
    assert!(s.notices.last().is_some_and(|n| !n.error && n.text.contains("120 messages exported (3 not on this computer")));
    assert_eq!(s.exporting_now(), None, "done");
    // A series Outlook can't keep the rule of, written one occurrence at a time: the user is told.
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 5,
        skipped: 0,
        already: 0,
        occurrences: 40,
        replaced: 0,
        folders_skipped: 0,
        done: true,
        error: None,
    });
    assert!(s.notices.last().is_some_and(|n| n.text.contains("5 messages exported (40 occurrences of series whose rule Outlook can't keep")));
    // Items changed since the last export into the file, written in place of their earlier copies.
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 0,
        skipped: 0,
        already: 9,
        occurrences: 0,
        replaced: 4,
        folders_skipped: 0,
        done: true,
        error: None,
    });
    assert!(s.notices.last().is_some_and(|n| n.text.contains("0 messages exported (9 the data file already had; 4 calendar items, contacts, notes or tasks changed since the last export replaced their earlier copies)")));
    // One of each isn't said as several.
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 1,
        skipped: 1,
        already: 0,
        occurrences: 1,
        replaced: 1,
        folders_skipped: 0,
        done: true,
        error: None,
    });
    let one = "1 message exported (1 not on this computer was left out; 1 occurrence of a series whose rule Outlook can't keep went in as a single item; 1 calendar item, contact, note or task changed since the last export replaced its earlier copy)";
    assert!(s.notices.last().is_some_and(|n| n.text.ends_with(one)), "{:?}", s.notices.last());
    // Folders whose list couldn't be read: their mail isn't in it, said as a problem.
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 8,
        skipped: 0,
        already: 0,
        occurrences: 0,
        replaced: 0,
        folders_skipped: 2,
        done: true,
        error: None,
    });
    assert!(
        s.notices
            .last()
            .is_some_and(|n| n.error && n.text.contains("8 messages exported (the mail of 2 folders couldn't be read, so it isn't in the file)"))
    );
    s.apply(Event::Exported {
        account: id.clone(),
        messages: 0,
        skipped: 0,
        already: 0,
        occurrences: 0,
        replaced: 0,
        folders_skipped: 0,
        done: true,
        error: Some("disk full".into()),
    });
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("disk full")));
}

/// An import whose last save failed keeps what came in past the next start: the folder list the
/// end brought is saved again. When that fails too, the notice says to import again; and a file
/// of contacts only is kept like one of mail.
#[test]
fn a_failed_last_save_is_kept_across_a_restart() {
    use mailcraft_model::job::ImportReport;
    let store = Store::failing();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let import = |s: &mut Session, file: &str, report: ImportReport| {
        let id = s.run("account.importPst", &json!({"path": file})).unwrap()["account"].as_str().unwrap().to_string();
        let inbox =
            mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
        s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
        let messages = usize::try_from(report.messages).unwrap();
        s.apply(Event::Imported {
            account: id.clone(),
            messages,
            skipped: 0,
            done: true,
            error: Some("disk full".into()),
            report: Some(Box::new(report)),
        });
        id
    };
    let late = import(&mut s, "C:/Mail/late.pst", ImportReport { messages: 30, ..Default::default() });
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("disk full") && !n.text.contains("again")));
    let cards = import(&mut s, "C:/Mail/cards.pst", ImportReport { contacts: 3, ..Default::default() });
    assert!(s.account(&cards).is_some(), "contacts came in: the account stays");
    store.fail(None, Some("folders.json"));
    let lost = import(&mut s, "C:/Mail/lost.pst", ImportReport { messages: 5, ..Default::default() });
    assert!(s.notices.last().is_some_and(|n| n.error && n.text.contains("Import the file again")));
    store.fail(None, None);

    let again = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    for id in [&late, &cards] {
        assert!(again.account(id).is_some_and(|a| a.folder(FolderRole::Inbox).is_some()), "{id} lists its folders after a restart");
    }
    assert!(again.account(&lost).is_some_and(|a| a.folders.is_empty()));
}

/// An account whose folders were kept under another account's name (a data file brought in from
/// it) opens them as its own: opening one said "no folder … in account a1".
#[test]
fn folders_kept_under_another_account_open_as_this_ones() {
    use mailcraft_model::dates::Clock;
    use mailcraft_model::{AccountConfig, Folder};
    let dir = scratch("folder-owner");
    let store = Store::open(&dir).unwrap();
    store.save_accounts(&[AccountConfig { id: "a2".into(), email: "kim@garnetbyte.example".into(), ..Default::default() }]).unwrap();
    let f = |path: &str| Folder { account: "a1".into(), path: path.into(), ..Default::default() };
    store.save_folders("a2", &[Folder { role: FolderRole::Inbox, ..f("INBOX") }, f("INBOX/gzamer")]).unwrap();
    let mut s = Session::open(Some(store), Clock::new(1_700_000_000, 0));
    assert!(s.accounts[0].folders.iter().all(|f| f.account == "a2"));
    s.run("folder.open", &json!({"account": "a2", "folder": "INBOX/gzamer"})).unwrap();
}

/// Removing an account keeps its data file where it is, as Outlook keeps a removed account's
/// .pst: the same address added again gets a file of its own beside it, and the kept one opens
/// again as a data file. A file that failed to open, or an account starting again, isn't kept.
#[test]
fn a_removed_account_keeps_its_data_file() {
    let dir = scratch("keep-file");
    let files = dir.join("MailCraft Files");
    let store = Store::open_packed(dir.join("app"), &files).unwrap();
    let mut s = Session::open(Some(store), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let st = s.store.clone().unwrap();
    st.save_folders(&id, &[mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), selectable: true, ..Default::default() }]).unwrap();
    let kept = files.join("zoe@example.org.mailcraft");
    assert_eq!(st.data_file(&id).as_deref(), Some(kept.as_path()));

    let r = s.run("account.remove", &json!({"account": id})).unwrap();
    assert_eq!(r["dataFile"].as_str(), Some(kept.display().to_string().as_str()));
    assert!(kept.exists(), "the data file stays");
    assert!(s.accounts.is_empty() && st.data_file(&id).is_none());

    // Added again: a file of its own, the kept one untouched.
    let before = std::fs::read(&kept).unwrap();
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    st.save_folders(&id, &[mailcraft_model::Folder { account: id.clone(), path: "INBOX".into(), selectable: true, ..Default::default() }]).unwrap();
    let second = files.join("zoe@example.org (2).mailcraft");
    assert_eq!(st.data_file(&id).as_deref(), Some(second.as_path()));
    assert_eq!(std::fs::read(&kept).unwrap(), before);

    // The kept file opens again (File › Open & Export) as a mailbox of its own.
    let opened = st.clone();
    let n = opened.import_data_file("a9", &kept).unwrap();
    assert_eq!(n, 0, "no mail in it, but it opens");
    assert_eq!(opened.load_folders("a9").unwrap().len(), 1);
    drop(s);
}

/// An import thrown away ends with its account already removed, and the pool says so even when
/// nothing was importing; the next account given that id (another account added, or another file
/// opened) isn't ended by it: no "0 messages imported", no status changed, its own import going on.
#[test]
fn a_discarded_imports_end_never_reaches_the_next_account_with_its_id() {
    let mut s = sample_session("discard-reuse");
    let discarded = |account: &str| Event::Imported {
        account: account.to_string(),
        messages: 0,
        skipped: 0,
        done: true,
        error: None,
        report: Some(Box::new(mailcraft_model::job::ImportReport { stopped: Some(mailcraft_model::job::StopHow::Discard), ..Default::default() })),
    };
    // An account added, removed, and another added in its place, under the same id.
    let first = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.run("account.remove", &json!({"account": first})).unwrap();
    // As once MailCraft has opened again: while it runs, no id is given twice.
    s.gone_ids.clear();
    let id = s.run("account.add", &json!({"email": "ana@two.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(id, first, "the id is given again");
    s.take_jobs();
    let (notices, status) = (s.notices.len(), s.account(&id).unwrap().status.clone());
    s.apply(discarded(&id));
    assert_eq!(s.notices.len(), notices, "{:?}", s.notices.last());
    assert_eq!(s.account(&id).unwrap().status, status);

    // A file opened, removed while it imports (gone once its import says it's thrown away), and
    // another opened under the same id: a second word of the first one's end isn't the second's.
    s.run("account.remove", &json!({"account": id})).unwrap();
    s.gone_ids.clear();
    let a = s.run("account.importPst", &json!({"path": r"C:\Users\me\One.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    s.run("account.remove", &json!({"account": a})).unwrap();
    assert!(s.account(&a).is_some(), "until its import has stopped");
    s.apply(discarded(&a));
    assert!(s.account(&a).is_none());
    s.gone_ids.clear();
    let b = s.run("account.importPst", &json!({"path": r"C:\Users\me\Two.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(a, b);
    let notices = s.notices.len();
    s.apply(discarded(&b));
    assert_eq!(s.notices.len(), notices, "{:?}", s.notices.last());
    assert!(matches!(s.account(&b).unwrap().status, SyncStatus::Syncing { .. }), "still importing");
    s.apply(Event::Imported { account: b.clone(), messages: 3, skipped: 0, done: true, error: None, report: None });
    assert!(s.notices.last().is_some_and(|n| n.text.contains("3 messages imported")));
    assert_eq!(s.account(&b).unwrap().status, SyncStatus::Offline);
}

/// A POP account set up with an existing MailCraft data file uses it where it is, as Outlook uses
/// an existing `.pst`: nothing is imported or copied, and it connects at once. A file that can't
/// be used there is copied in, as before, and the user told why.
#[test]
fn a_pop_account_uses_its_mailcraft_file_where_it_is() {
    let dir = scratch("pop-in-place");
    // A removed account's data file, left in a folder of the user's.
    let file = {
        let old = Store::open_packed(dir.join("old"), dir.join("Backup")).unwrap();
        let inbox =
            mailcraft_model::Folder { account: "o1".into(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
        old.save_folders("o1", &[inbox]).unwrap();
        let key = mailcraft_model::MessageKey { account: "o1".into(), folder: "INBOX".into(), validity: 1, uid: 1 };
        old.write_body(&key, b"Subject: kept\r\n\r\nhello").unwrap();
        let mut st = old.load_folder("o1", "INBOX").unwrap();
        st.validity = 1;
        st.messages.push(mailcraft_model::Summary { key, subject: "kept".into(), ..Default::default() }.into());
        old.save_folder("o1", "INBOX", &st).unwrap();
        old.remove_account("o1").unwrap().unwrap()
    };
    let store = Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let path = file.to_string_lossy().into_owned();
    let added = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw", "pop": true, "pst": path})).unwrap();
    let id = added["account"].as_str().unwrap().to_string();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { account, .. }] if account.id == id), "no import: it connects at once");
    assert_eq!(store.data_file(&id).as_deref(), Some(file.as_path()), "its mail is kept in the file where it is");
    assert!(s.import_state(&id).is_none() && s.data_source(&id).is_none());
    let a = s.account(&id).unwrap();
    assert_eq!(a.folders.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["INBOX"]);
    assert_eq!(store.load_folder(&id, "INBOX").unwrap().messages[0].key.account, id, "its mail is this account's");
    // Its Inbox opens, the file's mail in the list.
    assert!(matches!(&s.view, View::Folder { account, folder } if *account == id && folder == "INBOX"), "{:?}", s.view);
    assert_eq!(s.list.iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["kept"]);
    assert!(std::fs::read_dir(dir.join("MailCraft Files")).unwrap().flatten().all(|e| e.path().extension().is_none_or(|x| x != "mailcraft")));
    // Removed: the file stays where it is.
    let removed = s.run("account.remove", &json!({"account": id})).unwrap();
    assert_eq!(removed["dataFile"].as_str(), Some(path.as_str()));
    assert!(file.is_file());
    s.take_jobs();

    // Junk, or a file open elsewhere: copied in as before (the copy says why it can't be).
    let junk = dir.join("junk.mailcraft");
    std::fs::write(&junk, b"not a data file").unwrap();
    let junk = junk.to_string_lossy().into_owned();
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw", "pop": true, "pst": junk})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(matches!(s.take_jobs().as_slice(), [Job::ImportPst { path, .. }] if *path == junk), "held until the file is in");
    assert_eq!(store.data_file(&id), None);
    assert!(s.notices.last().is_some_and(|n| n.text.contains("can't be used where it is") && n.text.contains("wasn't closed properly")));
}

/// Issue #360: a data file made from nothing, as Outlook's New Outlook Data File: a mailbox of
/// its own on this computer, with no server, its file where it was asked for and Deleted Items in
/// it. Mail moved there from another mailbox stays there, MailCraft opened again finds it, and
/// removing the mailbox leaves the file. A name that isn't a MailCraft data file's, a file there
/// already, or a folder that isn't there: refused, and nothing made.
#[test]
fn a_new_data_file_is_a_mailbox_kept_on_this_computer() {
    let dir = scratch("new-data-file");
    let store = Store::open_packed(dir.join("app"), dir.join("MailCraft Files")).unwrap();
    assert!(sample::seed_if_empty(&store, NOW).unwrap());
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    s.take_jobs();
    std::fs::create_dir_all(dir.join("Archives")).unwrap();
    let file = dir.join("Archives").join("Old mail.mailcraft");
    let path = file.to_string_lossy().into_owned();
    let made = s.run("account.newDataFile", &json!({"path": path})).unwrap();
    let id = made["account"].as_str().unwrap().to_string();
    assert!(s.take_jobs().iter().all(|j| !matches!(j, Job::Start { .. })), "no server to connect to");
    let a = s.account(&id).unwrap();
    assert!(a.is_local() && a.is_data_file(), "{:?}", a.config);
    assert_eq!(a.config.name, "Old mail");
    assert_eq!(a.folders.iter().map(|f| (f.path.as_str(), f.role)).collect::<Vec<_>>(), [("Deleted Items", FolderRole::Trash)]);
    assert_eq!(store.data_file(&id).as_deref(), Some(file.as_path()), "its mail is kept where it was asked for");
    assert!(file.is_file());

    // A folder of its own, and a message moved there from the sample's Inbox.
    s.run("folder.create", &json!({"account": id, "name": "Kept"})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let subject = s.list[0].subject.clone();
    s.run("list.select", &json!({"key": s.list[0].key.to_id()})).unwrap();
    let moved = s.run("mail.move", &json!({"folder": "Kept", "account": id})).unwrap();
    assert_eq!(moved["moved"].as_u64(), Some(1), "{moved}");
    let kept =
        |s: &Session| s.store.as_ref().unwrap().load_folder(&id, "Kept").unwrap().messages.iter().map(|m| m.subject.clone()).collect::<Vec<_>>();
    assert_eq!(kept(&s), std::slice::from_ref(&subject));

    // MailCraft opened again: the mailbox, its folders and its mail are there.
    drop(s);
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let a = s.account(&id).unwrap();
    assert!(a.folders.iter().any(|f| f.path == "Kept") && a.folders.iter().any(|f| f.role == FolderRole::Trash));
    assert_eq!(kept(&s), [subject]);
    // Removed: the file stays where it is.
    let removed = s.run("account.remove", &json!({"account": id})).unwrap();
    assert_eq!(removed["dataFile"].as_str(), Some(path.as_str()));
    assert!(file.is_file());

    // Refused, and nothing made: a file there already, another kind of file, no such folder.
    let accounts = s.accounts.len();
    for (bad, why) in [
        (path.clone(), "there already"),
        (dir.join("Archives").join("Old mail.pst").to_string_lossy().into_owned(), ".mailcraft"),
        (dir.join("Not here").join("New.mailcraft").to_string_lossy().into_owned(), "folder"),
    ] {
        let e = s.run("account.newDataFile", &json!({"path": bad})).unwrap_err().to_string();
        assert!(e.contains(why), "{bad}: {e}");
    }
    assert_eq!(s.accounts.len(), accounts);
}
