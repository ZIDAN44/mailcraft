//! Engine tests: mail moved or copied into a folder of an Outlook data file opened here
//! (issue #82), or of an account on a server, from another account or within one. Dragged
//! there, nothing happened.

use mailcraft_model::{Flags, Folder, MessageKey, Summary};

use super::*;

const FIRST: &[u8] = b"From: Ana <ana@x.example>\r\nTo: zoe@example.org\r\nSubject: First\r\nMessage-ID: <1@x.example>\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\r\nThe first one.\r\n";
const SECOND: &[u8] = b"From: Ben <ben@x.example>\r\nTo: zoe@example.org\r\nSubject: Second\r\nMessage-ID: <2@x.example>\r\nDate: Tue, 3 Nov 2026 10:00:00 +0000\r\n\r\nThe second one.\r\n";

fn folder(account: &str, path: &str, role: FolderRole) -> Folder {
    Folder { account: account.into(), path: path.into(), delimiter: Some('/'), role, selectable: true, ..Default::default() }
}

/// A session with an Outlook data file open (`INBOX`, `Kept`) and an account on a server whose
/// Inbox holds two messages: the first downloaded and flagged, the second only listed. Returns
/// the session, the data file's account, the server's, and the two messages' keys.
fn two_accounts(name: &str) -> (Session, String, String, [MessageKey; 2]) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let file = s.run("account.importPst", &json!({"path": r"C:\Mail\Archive.pst"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Folders {
        account: file.clone(),
        folders: vec![folder(&file, "INBOX", FolderRole::Inbox), folder(&file, "Kept", FolderRole::default())],
    });
    s.apply(Event::Imported { account: file.clone(), messages: 0, skipped: 0, done: true, error: None, report: None });
    let server = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Folders {
        account: server.clone(),
        folders: vec![folder(&server, "INBOX", FolderRole::Inbox), folder(&server, "Trash", FolderRole::Trash)],
    });
    let key = |uid| MessageKey { account: server.clone(), folder: "INBOX".into(), validity: 9, uid };
    let store = s.store.clone().unwrap();
    let flagged = Flags { seen: true, flagged: true, keywords: vec!["work".into()], ..Default::default() };
    let first: Summary = mailcraft_mime::summary_from_full(FIRST, key(1), flagged, 0, NOW);
    let second: Summary = mailcraft_mime::summary_from_header(SECOND, key(2), Flags::default(), 0, NOW);
    let st = mailcraft_store::FolderState { validity: 9, uid_next: 3, highest_modseq: 0, messages: vec![second.into(), first.into()], window: 0 };
    store.save_folder(&server, "INBOX", &st).unwrap();
    store.write_body(&key(1), FIRST).unwrap();
    s.apply(Event::FolderChanged { account: server.clone(), folder: "INBOX".into() });
    s.run("folder.open", &json!({"account": server, "folder": "INBOX"})).unwrap();
    assert_eq!(s.list.len(), 2);
    s.take_jobs();
    let keys = [key(1), key(2)];
    (s, file, server, keys)
}

/// What a folder holds: each message's subject, whether it's read, flagged, and its categories.
fn held(s: &Session, account: &str, folder: &str) -> Vec<(String, bool, bool, Vec<String>)> {
    let st = s.store.as_ref().unwrap().load_folder(account, folder).unwrap();
    st.messages.iter().map(|m| (m.subject.clone(), m.flags.seen, m.flags.flagged, m.flags.keywords.clone())).collect()
}

/// Moved to another server from a window of its own: the window closes once the message is gone,
/// not while its copy is on its way, nor when that server won't take it (found in
/// GHSA-j6hp-9m89-5m2c's thirtieth review). One moved from the list leaves its window alone.
#[test]
fn a_window_closes_once_its_message_is_on_the_other_server() {
    for window in [true, false] {
        let (mut s, file, server, [first, _]) = two_accounts(&format!("across-window-{window}"));
        s.run("list.open", &json!({"key": first.to_id()})).unwrap();
        s.run("mail.copy", &json!({"folder": "INBOX", "account": file})).unwrap();
        s.run("folder.open", &json!({"account": file, "folder": "INBOX"})).unwrap();
        let there = s.list[0].key.clone();
        s.run("message.popOut", &json!({"key": there.to_id()})).unwrap();
        s.run("folder.open", &json!({"account": server, "folder": "INBOX"})).unwrap();
        s.take_jobs();
        let mv = |s: &mut Session| {
            if window {
                s.stand_in(&there);
                s.run("mail.move", &json!({"folder": "Trash", "account": server})).unwrap();
                s.stand_back();
            } else {
                s.run("folder.open", &json!({"account": file, "folder": "INBOX"})).unwrap();
                s.run("list.selectAll", &json!({})).unwrap();
                s.run("mail.move", &json!({"folder": "Trash", "account": server})).unwrap();
            }
            assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FileCopies { .. })));
        };
        let filed = |s: &mut Session, done, failed| {
            s.apply(Event::CopiesFiled { account: server.clone(), folder: "Trash".into(), done, failed, moved: true })
        };
        mv(&mut s);
        assert_eq!(s.windows.len(), 1, "on its way");
        filed(&mut s, vec![], vec![(there.clone(), "the mailbox is full".into())]);
        assert_eq!(s.windows.len(), 1, "it stays, and its window");
        mv(&mut s);
        filed(&mut s, vec![there.clone()], vec![]);
        assert!(held(&s, &file, "INBOX").is_empty());
        assert_eq!(s.windows.is_empty(), window);
    }
}

/// Moved to a data file from its window before it was downloaded: the window closes once it's
/// come and gone there. Copied, it stays (found in GHSA-j6hp-9m89-5m2c's thirty-first review).
#[test]
fn a_window_closes_once_its_message_came_and_was_filed() {
    for command in ["mail.move", "mail.copy"] {
        let (mut s, file, _, [_, second]) = two_accounts(&format!("across-window-later-{command}"));
        s.run("message.popOut", &json!({"key": second.to_id()})).unwrap();
        s.stand_in(&second);
        s.run(command, &json!({"folder": "INBOX", "account": file})).unwrap();
        s.stand_back();
        assert!(s.transfers.len() == 1 && s.windows.len() == 1, "waited for");
        s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
        assert_eq!(held(&s, &file, "INBOX").len(), 1);
        let moved = command == "mail.move";
        assert_eq!(s.gone_from_folder(&second), moved);
        assert_eq!(s.windows.is_empty(), moved, "{command}");
    }
}

/// Moved into a data file's folder: the message is there, as it was marked and with its source,
/// and deleted on its server only then. One not downloaded yet is asked for, stays where it is
/// until it's here, and goes over when it comes.
#[test]
fn mail_moves_from_a_server_into_a_data_file() {
    let (mut s, file, server, [first, second]) = two_accounts("across-move");
    s.run("list.selectAll", &json!({})).unwrap();
    let r = s.run("mail.move", &json!({"folder": "Kept", "account": file})).unwrap();
    assert_eq!((r["moved"].as_u64(), r["waiting"].as_u64(), r["failed"].as_u64()), (Some(1), Some(1), Some(0)), "{r}");
    assert_eq!(held(&s, &file, "Kept"), [("First".to_string(), true, true, vec!["work".to_string()])]);
    let kept = s.store.as_ref().unwrap().load_folder(&file, "Kept").unwrap();
    let there = kept.messages[0].key.clone();
    assert_eq!(s.store.as_ref().unwrap().read_body(&there).as_deref(), Some(FIRST));
    assert_eq!(kept.messages[0].date, mailcraft_mime::summary_from_full(FIRST, there, Flags::default(), 0, 0).date, "its own date");
    // Deleted on the server, the other asked for; that one is still in the list.
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(
            |j| matches!(j, Job::Apply { account, op: Op::Expunge { keys } } if account == &server && keys.as_slice() == std::slice::from_ref(&first))
        ),
        "{jobs:?}"
    );
    assert!(jobs.iter().any(|j| matches!(j, Job::FetchBody { key } if key == &second)), "{jobs:?}");
    assert_eq!(s.list.iter().map(|m| m.subject.as_str()).collect::<Vec<_>>(), ["Second"]);
    assert!(s.notices.iter().any(|n| !n.error && n.text.contains("not downloaded yet")), "{:?}", s.notices);

    // Asked again while it waits: not twice.
    s.run("list.selectAll", &json!({})).unwrap();
    let again = s.run("mail.move", &json!({"folder": "Kept", "account": file})).unwrap();
    assert_eq!((again["moved"].as_u64(), again["waiting"].as_u64()), (Some(0), Some(0)), "{again}");
    s.take_jobs();

    // Its source comes: filed, then deleted where it was.
    s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
    let subjects: Vec<String> = held(&s, &file, "Kept").into_iter().map(|m| m.0).collect();
    assert_eq!(subjects, ["Second", "First"], "newest first");
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::Apply { account, op: Op::Expunge { keys } } if account == &server && keys.as_slice() == std::slice::from_ref(&second))),
        "{jobs:?}"
    );
    assert!(s.list.is_empty() && s.transfers.is_empty());
    // It comes again (the reading pane asked too): nothing more.
    s.apply(Event::Body { key: second, raw: SECOND.to_vec() });
    assert_eq!(held(&s, &file, "Kept").len(), 2);
}

/// Copied: it's in both, nothing asked of the server but the source of one not here. One that
/// can't be downloaded stays where it is, and that's said.
#[test]
fn mail_copies_into_a_data_file_and_stays_where_it_was() {
    let (mut s, file, server, [_, second]) = two_accounts("across-copy");
    s.run("list.selectAll", &json!({})).unwrap();
    let r = s.run("mail.copy", &json!({"folder": "Kept", "account": file})).unwrap();
    assert_eq!((r["copied"].as_u64(), r["waiting"].as_u64()), (Some(1), Some(1)), "{r}");
    assert_eq!(held(&s, &file, "Kept").len(), 1);
    assert_eq!(s.list.len(), 2, "still where it was");
    let jobs = s.take_jobs();
    assert!(!jobs.iter().any(|j| matches!(j, Job::Apply { .. })), "{jobs:?}");
    s.apply(Event::BodyFailed { key: second, error: "the server is away".into() });
    assert!(s.transfers.is_empty());
    assert!(s.notices.iter().any(|n| n.error && n.text.contains("couldn't be copied") && n.text.contains("the server is away")), "{:?}", s.notices);
    assert_eq!((held(&s, &file, "Kept").len(), held(&s, &server, "INBOX").len()), (1, 2));

    // Within the data file: a copy in another of its folders, the first still in its place.
    s.run("folder.open", &json!({"account": file, "folder": "Kept"})).unwrap();
    s.run("list.selectAll", &json!({})).unwrap();
    let r = s.run("mail.copy", &json!({"folder": "INBOX"})).unwrap();
    assert_eq!(r["copied"].as_u64(), Some(1), "{r}");
    assert_eq!((held(&s, &file, "Kept").len(), held(&s, &file, "INBOX").len()), (1, 1));
    // And a move within it by its account's name is the move it always was.
    let r = s.run("mail.move", &json!({"folder": "INBOX", "account": file})).unwrap();
    assert_eq!(r["moved"].as_u64(), Some(1), "{r}");
    assert_eq!((held(&s, &file, "Kept").len(), held(&s, &file, "INBOX").len()), (0, 2));
}

/// More than can wait for their downloads at once, with more than a batch that are here:
/// refused, and the sources of those here, written as they were read, taken away again (no list
/// names them).
#[test]
fn a_copy_refused_leaves_no_source_behind() {
    let (store, mut s, local) = data_files_to_copy("across-refused", 1001, 501, "Hi.");
    let e = s.run("mail.copy", &json!({"account": local, "folder": "INBOX"})).unwrap_err();
    assert!(e.to_string().contains("pick fewer"), "{e}");
    assert!(held(&s, &local, "INBOX").is_empty());
    let left: Vec<u32> =
        (1..=1001).filter(|&uid| store.has_body(&MessageKey { account: local.clone(), folder: "INBOX".into(), validity: 1, uid })).collect();
    assert!(left.is_empty(), "{} sources no list names", left.len());
    let jobs = s.take_jobs();
    assert!(s.transfers.is_empty() && jobs.is_empty(), "nothing asked for: {jobs:?}");
    drop(s);
    drop(store);
}

/// Into a folder on a server: the network layer is asked to upload a copy, and what was moved
/// is deleted where it was only when it says the copy is there. One it couldn't upload stays,
/// and why is said. A folder or an account that isn't there: nothing moves.
#[test]
fn mail_goes_into_a_folder_on_a_server_once_its_copy_is_there() {
    let (mut s, file, server, [first, second]) = two_accounts("across-server");
    // Into the data file first, to have mail there: the downloaded one goes.
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.copy", &json!({"folder": "INBOX", "account": file})).unwrap();
    s.apply(Event::BodyFailed { key: second.clone(), error: "away".into() });
    s.take_jobs();
    s.run("folder.open", &json!({"account": file, "folder": "INBOX"})).unwrap();
    s.run("list.selectAll", &json!({})).unwrap();
    let there = s.list[0].key.clone();

    // Moved from the data file to the server's Trash: asked of the network layer, still here.
    let r = s.run("mail.move", &json!({"folder": "Trash", "account": server})).unwrap();
    assert_eq!((r["moved"].as_u64(), r["sending"].as_u64()), (Some(0), Some(1)), "{r}");
    let jobs = s.take_jobs();
    match jobs.as_slice() {
        [Job::FileCopies { account, folder, mail, moved: true, .. }] => {
            assert_eq!((account, folder.as_str()), (&server, "Trash"));
            assert_eq!(mail.len(), 1);
            assert_eq!(mail[0].0, there);
            assert!(mail[0].1.seen && mail[0].1.flagged && mail[0].1.keywords == ["work"], "as it was marked: {:?}", mail[0].1);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(held(&s, &file, "INBOX").len(), 1, "not deleted before its copy is there");
    // Said meanwhile (issue #85): it's still where it was, and looked like nothing happened.
    assert!(s.notices.iter().any(|n| !n.error && n.text == "Moving 1 message to Trash…"), "{:?}", s.notices.last());
    // Asked again while it's on its way: not twice.
    let again = s.run("mail.move", &json!({"folder": "Trash", "account": server})).unwrap();
    assert_eq!(again["sending"].as_u64(), Some(0), "{again}");
    assert!(s.take_jobs().is_empty());
    // The server wouldn't take it: it stays, and that's said.
    s.apply(Event::CopiesFiled {
        account: server.clone(),
        folder: "Trash".into(),
        done: vec![],
        failed: vec![(there.clone(), "the mailbox is full".into())],
        moved: true,
    });
    assert_eq!(held(&s, &file, "INBOX").len(), 1);
    assert!(
        s.notices.iter().any(|n| n.error && n.text.contains("couldn't be moved to Trash") && n.text.contains("the mailbox is full")),
        "{:?}",
        s.notices
    );
    // Tried again, and it's there: deleted where it was.
    s.run("list.selectAll", &json!({})).unwrap();
    s.run("mail.move", &json!({"folder": "Trash", "account": server})).unwrap();
    s.take_jobs();
    s.apply(Event::CopiesFiled { account: server.clone(), folder: "Trash".into(), done: vec![there], failed: vec![], moved: true });
    assert!(s.notices.iter().any(|n| !n.error && n.text == "1 message moved to Trash"), "{:?}", s.notices.last());
    assert!(held(&s, &file, "INBOX").is_empty() && s.list.is_empty() && s.transfers.is_empty());

    // A copy within the server's account: uploaded too; the one not downloaded is asked for
    // first, and uploaded when it's here. Neither is deleted.
    s.run("folder.open", &json!({"account": server, "folder": "INBOX"})).unwrap();
    s.run("list.selectAll", &json!({})).unwrap();
    let r = s.run("mail.copy", &json!({"folder": "Trash"})).unwrap();
    assert_eq!((r["copied"].as_u64(), r["sending"].as_u64(), r["waiting"].as_u64()), (Some(0), Some(1), Some(1)), "{r}");
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::FileCopies { mail, moved: false, .. } if mail.len() == 1 && mail[0].0 == first)), "{jobs:?}");
    assert!(jobs.iter().any(|j| matches!(j, Job::FetchBody { key } if key == &second)), "{jobs:?}");
    s.store.as_ref().unwrap().write_body(&second, SECOND).unwrap();
    s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::FileCopies { mail, moved: false, .. } if mail.len() == 1 && mail[0].0 == second)), "{jobs:?}");
    s.apply(Event::CopiesFiled { account: server.clone(), folder: "Trash".into(), done: vec![first, second], failed: vec![], moved: false });
    assert!(s.transfers.is_empty() && !s.take_jobs().iter().any(|j| matches!(j, Job::Apply { .. })));
    assert_eq!(held(&s, &server, "INBOX").len(), 2);

    assert!(matches!(s.run("mail.copy", &json!({"folder": "Nowhere", "account": file})), Err(CmdError::Params(_))));
    assert!(matches!(s.run("mail.move", &json!({"folder": "INBOX", "account": "nobody"})), Err(CmdError::Params(_))));

    // The account removed while its messages are on their way: they're forgotten.
    s.run("mail.copy", &json!({"folder": "Trash"})).unwrap();
    assert_eq!(s.transfers.len(), 2);
    s.run("account.remove", &json!({"account": server})).unwrap();
    assert!(s.transfers.is_empty());
}

/// Found in review. A move the network layer never answered (its connection ended first) kept
/// the message "on its way": moved again, nothing happened, until MailCraft started again; and
/// one that waited for its download went when the message was merely opened, long after. Such
/// a one is forgotten after a while. Mail put into another account's Inbox didn't arrive
/// there: no rule runs on it.
#[test]
fn a_move_never_answered_is_forgotten_and_what_is_put_in_an_inbox_did_not_arrive() {
    let (mut s, file, server, [first, second]) = two_accounts("across-stale");
    // From the data file into the server's Inbox... first there has to be mail in the file.
    s.run("list.select", &json!({"key": first.to_id()})).unwrap();
    s.run("mail.copy", &json!({"folder": "Kept", "account": file})).unwrap();
    s.run("folder.open", &json!({"account": file, "folder": "Kept"})).unwrap();
    let kept = s.list.first().unwrap().key.clone();
    s.run("list.select", &json!({"key": kept.to_id()})).unwrap();
    let r = s.run("mail.copy", &json!({"folder": "INBOX", "account": server})).unwrap();
    assert_eq!(r["sending"], 1);
    assert!(s.moved_in.iter().any(|(a, f, id)| *a == server && f == "INBOX" && id.contains("1@x.example")), "put there by hand: {:?}", s.moved_in);
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FileCopies { .. })));
    // Not answered yet, however long it takes (an upload waits behind the account's sync):
    // asked again, it's on its way, and isn't sent twice. Answered that it didn't go (its
    // connection stopped first): it can be sent again.
    let again = s.run("mail.copy", &json!({"folder": "INBOX", "account": server})).unwrap();
    assert_eq!(again["sending"], 0);
    s.clock.now += 31 * 60;
    let again = s.run("mail.copy", &json!({"folder": "INBOX", "account": server})).unwrap();
    assert_eq!(again["sending"], 0, "still on its way: not there twice");
    s.apply(Event::CopiesFiled {
        account: server.clone(),
        folder: "INBOX".into(),
        done: Vec::new(),
        failed: vec![(kept.clone(), "the account's connection stopped first".into())],
        moved: false,
    });
    let again = s.run("mail.copy", &json!({"folder": "INBOX", "account": server})).unwrap();
    assert_eq!(again["sending"], 1);
    s.take_jobs();

    // One waiting for its download, which never came: opened much later, it stays put.
    s.run("folder.open", &json!({"account": server, "folder": "INBOX"})).unwrap();
    s.run("list.select", &json!({"key": second.to_id()})).unwrap();
    let r = s.run("mail.move", &json!({"folder": "Kept", "account": file})).unwrap();
    assert_eq!(r["waiting"], 1);
    s.clock.now += 31 * 60;
    let store = s.store.clone().unwrap();
    store.write_body(&second, SECOND).unwrap();
    s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
    assert!(store.load_folder(&server, "INBOX").unwrap().messages.iter().any(|m| m.key == second), "not moved after all that time");
    assert_eq!(held(&s, &file, "Kept").len(), 1);
}

/// Found in review. Moved to the folder it's in (Archive pressed in Archive), a message gave
/// way to the next one though nothing moved. And an Undo whose mail is gone from where it was
/// moved to (deleted for good since) was kept to be tried again, in the way of every Undo
/// after: it's dropped, and what was done before it is undone.
#[test]
fn nothing_moved_leaves_the_message_open_and_an_undo_that_cant_be_done_is_dropped() {
    let (mut s, _file, _server, [first, _second]) = two_accounts("across-undo");
    s.run("list.open", &json!({"key": first.to_id()})).unwrap();
    let r = s.run("mail.move", &json!({"folder": "INBOX"})).unwrap();
    assert_eq!(r["moved"], 0);
    assert_eq!(s.selection.first(), Some(&first), "still the one open");

    // Flagged off, then moved to Trash; gone from Trash since.
    s.run("mail.flag", &json!({"on": false})).unwrap();
    s.run("mail.move", &json!({"folder": "Trash"})).unwrap();
    s.take_jobs();
    // Pressed at once, on a server account: the server hasn't moved it yet. Kept, to be tried
    // again (found in a second review: dropped, an Undo a second after a move was lost).
    let err = s.run("edit.undo", &json!({})).unwrap_err().to_string();
    assert!(err.contains("still being moved"), "{err}");
    s.clock.now += 600;
    let err = s.run("edit.undo", &json!({})).unwrap_err().to_string();
    assert!(err.contains("can't be put back"), "{err}");
    // The one before it is undone now.
    let undone = s.run("edit.undo", &json!({})).unwrap();
    assert_ne!(undone["undone"], json!("move"), "{undone}");
}

/// Data files as the app keeps them: an account kept on this computer with an empty Inbox, and
/// a server account whose Inbox, open and all selected, has `here` messages with their sources
/// (`text` each) and `listed` more not downloaded. Returns the store, the session and the local
/// account.
fn data_files_to_copy(name: &str, here: u32, listed: u32, text: &str) -> (Store, Session, String) {
    let dir = scratch(name);
    let store = Store::open_packed(dir.join("cache"), dir.join("files")).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let local = s.run("account.add", &json!({"email": "ben@example.org", "local": true})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Folders { account: local.clone(), folders: vec![folder(&local, "INBOX", FolderRole::Inbox)] });
    let server = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::Folders { account: server.clone(), folders: vec![folder(&server, "INBOX", FolderRole::Inbox)] });
    let (mut messages, mut bodies) = (Vec::new(), Vec::new());
    for uid in 1..=here.saturating_add(listed) {
        let key = MessageKey { account: server.clone(), folder: "INBOX".into(), validity: 9, uid };
        let raw =
            format!("From: Ana <ana@x.example>\r\nTo: zoe@example.org\r\nSubject: Note {uid}\r\nMessage-ID: <{uid}@x.example>\r\n\r\n{text}\r\n");
        if uid <= here {
            messages.push(mailcraft_mime::summary_from_full(raw.as_bytes(), key.clone(), Flags::default(), 0, NOW).into());
            bodies.push((key, Store::prepare(store.packs(&server), raw.into_bytes())));
        } else {
            messages.push(mailcraft_mime::summary_from_header(raw.as_bytes(), key, Flags::default(), 0, NOW).into());
        }
    }
    store.write_prepared(bodies, true).unwrap();
    let st =
        mailcraft_store::FolderState { validity: 9, uid_next: here.saturating_add(listed).saturating_add(1), highest_modseq: 0, messages, window: 0 };
    store.save_folder(&server, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account: server.clone(), folder: "INBOX".into() });
    s.run("folder.open", &json!({"account": server, "folder": "INBOX"})).unwrap();
    s.run("list.selectAll", &json!({})).unwrap();
    assert_eq!(s.selection.len(), (here + listed) as usize);
    s.take_jobs();
    (store, s, local)
}

/// 5,000 messages of about 4 KB copied from a server account into a folder of an account kept on
/// this computer, in data files as the app keeps them, timed. Run under the heavy lock:
/// `cargo test -p mailcraft-engine --lib measure_copy_many -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measure_copy_many() {
    let filler = "Some words of a long note, kept to see a copy's cost. ".repeat(70);
    let (store, mut s, local) = data_files_to_copy("measure-copy", 5000, 0, &filler);
    let t = std::time::Instant::now();
    let r = s.run("mail.copy", &json!({"account": local, "folder": "INBOX"})).unwrap();
    println!("MEASURE copy 5000 into a data file: {} ms ({r})", t.elapsed().as_millis());
    assert_eq!(held(&s, &local, "INBOX").len(), 5000);
    drop(s);
    drop(store);
}

/// A folder named in modified UTF-7 on the server (`Entw&APw-rfe`) is named as the user knows it
/// when mail couldn't go there, as when it went.
#[test]
fn a_failed_copy_names_the_folder_as_shown() {
    let (mut s, _, server, [first, _]) = two_accounts("across-folder-name");
    let folders = vec![
        folder(&server, "INBOX", FolderRole::Inbox),
        folder(&server, "Trash", FolderRole::Trash),
        folder(&server, "Entw&APw-rfe", FolderRole::default()),
    ];
    s.apply(Event::Folders { account: server.clone(), folders });
    s.run("list.select", &json!({"key": first.to_id()})).unwrap();
    assert_eq!(s.run("mail.copy", &json!({"folder": "Entw&APw-rfe", "account": server})).unwrap()["sending"], 1);
    s.take_jobs();
    let failed = vec![(first, "the mailbox is full".into())];
    s.apply(Event::CopiesFiled { account: server.clone(), folder: "Entw&APw-rfe".into(), done: vec![], failed, moved: false });
    let said = s.notices.last().map(|n| n.text.clone()).unwrap_or_default();
    assert!(said.contains("copied to Entwürfe") && !said.contains("&APw-"), "{said}");
}

/// A rule for one account's mail moves it into another account's folder, as Outlook's can: its
/// copy is filed there with what the rules marked, then deleted where it came; one not
/// downloaded yet goes when it is. (The folder was looked for in the mail's own account, so
/// nothing moved, and the Rules dialog made the rule the folder's account's.)
#[test]
fn a_rule_moves_mail_into_another_accounts_folder() {
    let (mut s, file, server, [first, second]) = two_accounts("across-rule");
    let rule = json!({
        "name": "To the file", "account": server,
        "conditions": [{"if": "from", "value": "x.example"}],
        "actions": [{"do": "markRead"}, {"do": "moveToAccount", "value": {"account": file, "folder": "Kept"}}],
    });
    s.run("rules.set", &json!({"rules": [rule]})).unwrap();
    let r = s.run("rules.run", &json!({"inbox": true})).unwrap();
    assert_eq!(r["matched"].as_u64(), Some(2), "{r}");
    assert_eq!(held(&s, &file, "Kept"), [("First".to_string(), true, true, vec!["work".to_string()])]);
    let jobs = s.take_jobs();
    assert!(
        jobs.iter().any(
            |j| matches!(j, Job::Apply { account, op: Op::Expunge { keys } } if account == &server && keys.as_slice() == std::slice::from_ref(&first))
        ),
        "deleted where it came: {jobs:?}"
    );
    assert!(jobs.iter().any(|j| matches!(j, Job::FetchBody { key } if key == &second)), "{jobs:?}");
    // The other comes: filed, marked read by the rule.
    s.apply(Event::Body { key: second.clone(), raw: SECOND.to_vec() });
    let kept = held(&s, &file, "Kept");
    assert_eq!(kept.iter().map(|m| (m.0.as_str(), m.1)).collect::<Vec<_>>(), [("Second", true), ("First", true)]);

    // A folder of the mail's own account, named with it: moved there as ever.
    let (mut s, _, server, [first, _]) = two_accounts("across-rule-own");
    let rule = json!({
        "name": "Away", "conditions": [{"if": "from", "value": "ana@"}],
        "actions": [{"do": "moveToAccount", "value": {"account": server, "folder": "Trash"}}],
    });
    s.run("rules.set", &json!({"rules": [rule]})).unwrap();
    s.run("rules.run", &json!({"inbox": true})).unwrap();
    let jobs = s.take_jobs();
    assert!(
        jobs.iter()
            .any(|j| matches!(j, Job::Apply { op: Op::Move { keys, to }, .. } if to == "Trash" && keys.as_slice() == std::slice::from_ref(&first))),
        "{jobs:?}"
    );
}

/// The jobs putting copies on a server: the folder, which, and how many there keep one from it.
fn copies(s: &mut Session) -> Vec<(String, Vec<MessageKey>, usize)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| match j {
        Job::FileCopies { folder, mail, unless, moved: false, .. } => Some((folder, mail.into_iter().map(|(k, _)| k).collect(), unless)),
        _ => None,
    })
    .collect()
}

/// `n` messages in `folder` of the data file `file`.
fn fill(s: &mut Session, file: &str, folder: &str, n: usize) {
    let store = s.store.clone().unwrap();
    let mut filing = mailcraft_store::Filing::new(&store, file, folder).unwrap();
    for i in 0..n {
        let raw = format!("From: a@x.example\r\nSubject: {folder} {i}\r\nMessage-ID: <{folder}-{i}@x.example>\r\n\r\nText\r\n");
        Session::file_raw(&mut filing, raw.into_bytes(), Flags { seen: true, ..Default::default() }, NOW - 1000 + i as i64).unwrap();
    }
    drop(filing.finish().unwrap());
    s.apply(Event::FolderChanged { account: file.into(), folder: folder.into() });
}

/// Issue #583: an Outlook data file's folders go into a mail account, each made as it's come to,
/// a batch of mail at a time, the next once the last is there; an answer that none went stops it.
#[test]
fn a_data_files_folders_are_copied_into_an_account() {
    let (mut s, file, server, _) = two_accounts("folder-copy");
    let mut folders = vec![folder(&file, "INBOX", FolderRole::Inbox), folder(&file, "Clients", FolderRole::default())];
    folders.extend([folder(&file, "Clients/Harbour", FolderRole::default()), folder(&file, "Empty", FolderRole::default())]);
    s.apply(Event::Folders { account: file.clone(), folders });
    fill(&mut s, &file, "INBOX", 2);
    fill(&mut s, &file, "Clients/Harbour", 60);
    assert!(s.can_copy_folders(&file) && !s.can_copy_folders(&server), "a server's folder is kept here in part");
    assert!(s.run("folder.copyTo", &json!({"account": server, "folder": "INBOX", "to": file})).is_err());
    assert!(s.run("folder.copyTo", &json!({"account": file, "folder": "Clients", "to": file})).is_err());
    assert!(s.run("folder.copyTo", &json!({"account": file, "folder": "Empty", "to": server})).is_err(), "no mail in it");
    s.take_jobs();
    s.run("folder.copyTo", &json!({"account": file, "to": server})).unwrap();
    assert!(s.run("folder.copyTo", &json!({"account": file, "to": server})).is_err(), "one at a time");
    // Each batch, answered for before the next is handed over.
    let mut went: Vec<(String, usize)> = Vec::new();
    let mut last: Vec<MessageKey> = Vec::new();
    for _ in 0..40 {
        s.tick();
        for (to, keys, unless) in copies(&mut s) {
            assert!(unless == 1 && s.folder(&server, &to).is_some(), "{to}");
            s.tick();
            assert!(copies(&mut s).is_empty(), "one batch at a time");
            went.push((to.clone(), keys.len()));
            last.clone_from(&keys);
            s.apply(Event::CopiesFiled { account: server.clone(), folder: to, done: keys, failed: Vec::new(), moved: false });
        }
    }
    let top = went[0].0.split('/').next().unwrap().to_string();
    assert_eq!(
        went,
        [(format!("{top}/Inbox"), 2), (format!("{top}/Clients/Harbour"), 50), (format!("{top}/Clients/Harbour"), 10)],
        "Clients made, Empty left out"
    );
    assert!(top.contains("Archive"), "named after the file: {top}");
    assert!(s.folder(&server, &format!("{top}/Clients")).is_some() && s.folder(&server, &format!("{top}/Empty")).is_none());
    assert_eq!(last[0].uid, 51, "the oldest first");
    assert!(s.copying_folder().is_none());
    assert!(s.notices.iter().any(|n| n.text.contains("62 messages")), "{:?}", s.notices);
    assert_eq!(s.folder_state(&file, "Clients/Harbour").messages.len(), 60, "a copy");
    // The Inbox alone at the account's top: never into the account's own.
    s.run("folder.copyTo", &json!({"account": file, "folder": "INBOX", "to": server})).unwrap();
    s.tick();
    s.tick();
    let [(to, keys, _)] = &copies(&mut s)[..] else { panic!("one batch") };
    assert!(to != "INBOX" && to.contains("Archive"), "{to}");
    // Not connected: none went, and it stops, saying so.
    let failed = keys.iter().map(|k| (k.clone(), "not connected".to_string())).collect();
    s.apply(Event::CopiesFiled { account: server.clone(), folder: to.clone(), done: Vec::new(), failed, moved: false });
    assert!(s.copying_folder().is_none());
    assert!(s.notices.iter().any(|n| n.text.contains("stopped at 0 of 2") && n.text.contains("not connected")), "{:?}", s.notices);
    // Stopped by hand, or with its account.
    s.run("folder.copyTo", &json!({"account": file, "folder": "INBOX", "to": server})).unwrap();
    s.run("folder.stopCopy", &json!({})).unwrap();
    assert!(s.copying_folder().is_none() && s.run("folder.stopCopy", &json!({})).is_err());
    // A folder of one message isn't said to have "1 messages".
    fill(&mut s, &file, "Empty", 1);
    s.run("folder.copyTo", &json!({"account": file, "folder": "Empty", "to": server})).unwrap();
    s.run("folder.stopCopy", &json!({})).unwrap();
    assert!(s.notices.last().is_some_and(|n| n.text.contains("0 of 1 message was copied")), "{:?}", s.notices.last());
}

/// Into an account on this computer too, and again, nothing twice.
#[test]
fn a_folder_copied_again_goes_on_where_it_stopped() {
    let (mut s, file, _, _) = two_accounts("folder-copy-here");
    s.apply(Event::Folders {
        account: file.clone(),
        folders: vec![folder(&file, "INBOX", FolderRole::Inbox), folder(&file, "Kept", FolderRole::default())],
    });
    fill(&mut s, &file, "Kept", 450);
    let local = s.run("account.add", &json!({"email": "me@example.org", "local": true})).unwrap()["account"].as_str().unwrap().to_string();
    let copy = |s: &mut Session, ticks: usize| {
        s.run("folder.copyTo", &json!({"account": file, "folder": "Kept", "to": local})).unwrap();
        (0..ticks).for_each(|_| s.tick());
    };
    copy(&mut s, 2);
    s.run("folder.stopCopy", &json!({})).unwrap();
    assert_eq!(s.folder_state(&local, "Kept").messages.len(), 200);
    copy(&mut s, 10);
    assert!(s.copying_folder().is_none());
    let kept = s.folder_state(&local, "Kept");
    assert_eq!(kept.messages.len(), 450);
    assert!(kept.messages.iter().all(|m| m.flags.seen));
    assert_eq!(kept.messages.iter().map(|m| m.message_id.as_str()).collect::<std::collections::HashSet<_>>().len(), 450);
    // This account has no folders in folders: one in another goes beside it, named after both.
    s.apply(Event::Folders {
        account: file.clone(),
        folders: vec![folder(&file, "Clients", FolderRole::default()), folder(&file, "Clients/Harbour", FolderRole::default())],
    });
    fill(&mut s, &file, "Clients", 1);
    fill(&mut s, &file, "Clients/Harbour", 2);
    assert!(s.run("folder.copyTo", &json!({"account": file, "folder": "Clients", "to": local, "parent": "Kept"})).is_err());
    s.run("folder.copyTo", &json!({"account": file, "folder": "Clients", "to": local})).unwrap();
    (0..8).for_each(|_| s.tick());
    assert_eq!((s.folder_state(&local, "Clients").messages.len(), s.folder_state(&local, "Clients - Harbour").messages.len()), (1, 2));
}

/// Found in review of #583: a folder's listing from before the next one was made stopped the
/// copy as if that one were gone; and of two messages with one Message-ID (one sent, and the
/// copy its mailing list sent back) one alone was copied, both counted.
#[test]
fn a_folder_copy_outlasts_an_old_listing_and_keeps_both_of_an_id() {
    let (mut s, file, server, _) = two_accounts("folder-copy-listing");
    let source = vec![folder(&file, "Clients", FolderRole::default()), folder(&file, "Clients/Harbour", FolderRole::default())];
    s.apply(Event::Folders { account: file.clone(), folders: source });
    let twice = |s: &mut Session| {
        let store = s.store.clone().unwrap();
        let mut filing = mailcraft_store::Filing::new(&store, &file, "Clients/Harbour").unwrap();
        for (i, (id, by)) in [("one", "Me"), ("one", "The list"), ("two", "Me")].iter().enumerate() {
            let raw = format!("From: a@x.example\r\nSubject: Quay\r\nMessage-ID: <{id}@x.example>\r\n\r\n{by}\r\n");
            Session::file_raw(&mut filing, raw.into_bytes(), Flags::default(), NOW - 1000 + i as i64).unwrap();
        }
        let raw = b"From: a@x.example\r\nSubject: No id\r\n\r\nText\r\n".to_vec();
        Session::file_raw(&mut filing, raw, Flags::default(), NOW - 10).unwrap();
        drop(filing.finish().unwrap());
        s.apply(Event::FolderChanged { account: file.clone(), folder: "Clients/Harbour".into() });
    };
    twice(&mut s);
    s.take_jobs();
    let before: Vec<Folder> = s.account(&server).unwrap().folders.clone();
    s.run("folder.copyTo", &json!({"account": file, "folder": "Clients", "to": server})).unwrap();
    let mut went = Vec::new();
    for _ in 0..12 {
        s.tick();
        // Each listing is from before: without the folder made last.
        s.apply(Event::Folders { account: server.clone(), folders: before.clone() });
        for (to, keys, unless) in copies(&mut s) {
            went.push((to.clone(), keys.len(), unless));
            s.apply(Event::CopiesFiled { account: server.clone(), folder: to, done: keys, failed: Vec::new(), moved: false });
        }
    }
    assert!(s.copying_folder().is_none());
    let to = "Clients/Harbour".to_string();
    assert_eq!(went, [(to.clone(), 1, 1), (to.clone(), 1, 2), (to, 2, 1)], "{:?}", s.notices);
    assert!(s.notices.iter().any(|n| n.text.contains("4 messages")), "{:?}", s.notices);
    // On this computer: all of them, and none again when it's copied again.
    let local = s.run("account.add", &json!({"email": "me@example.org", "local": true})).unwrap()["account"].as_str().unwrap().to_string();
    for _ in 0..2 {
        s.run("folder.copyTo", &json!({"account": file, "folder": "Clients/Harbour", "to": local})).unwrap();
        (0..6).for_each(|_| s.tick());
        assert_eq!(s.folder_state(&local, "Harbour").messages.len(), 4);
    }
}
