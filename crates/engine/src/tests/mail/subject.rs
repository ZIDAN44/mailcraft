//! Engine tests: a received message's subject changed (issue #392), as Outlook lets one be
//! changed to keep mail in order.

use mailcraft_model::{Flags, MessageKey, Summary};

use super::*;

const MAIL: &[u8] = b"From: Ana <ana@x.example>\r\nTo: zoe@example.org\r\nSubject: Invoice 42\r\nMessage-ID: <42@x.example>\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\r\nPlease pay.\r\n";

/// A session on an IMAP account whose Inbox holds one message, unread, in category `work`, its
/// source downloaded; the Inbox open. Its key.
fn on_a_server(name: &str) -> (Session, String, MessageKey) {
    on_a_server_with(name, MAIL)
}

/// [`on_a_server`], the message being `mail`.
fn on_a_server_with(name: &str, mail: &[u8]) -> (Session, String, MessageKey) {
    on_an_account(name, mail, json!({"email": "zoe@example.org", "password": "pw"}))
}

/// [`on_a_server_with`], the account added with `add`.
fn on_an_account(name: &str, mail: &[u8], add: serde_json::Value) -> (Session, String, MessageKey) {
    let (mut s, account) = server_account(name, add, &[("INBOX", FolderRole::Inbox), ("Drafts", FolderRole::Drafts)]);
    let key = MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 9, uid: 7 };
    let flags = Flags { keywords: vec!["work".into()], ..Default::default() };
    let m: Summary = mailcraft_mime::summary_from_full(mail, key.clone(), flags, 0, NOW);
    let store = s.store.clone().unwrap();
    store
        .save_folder(&account, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 8, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    store.write_body(&key, mail).unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    s.run("folder.open", &json!({"account": account, "folder": "INBOX"})).unwrap();
    s.take_jobs();
    (s, account, key)
}

fn subjects(s: &Session) -> Vec<&str> {
    s.list.iter().map(|m| m.subject.as_str()).collect()
}

/// The subject a message open shows (its header, as parsed).
fn shown(s: &Session) -> Option<String> {
    s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.subject.clone())
}

/// The change asked of the server.
fn subject_job(jobs: &[Job]) -> Option<(MessageKey, String, String)> {
    jobs.iter().find_map(|j| match j {
        Job::Apply { op: Op::SetSubject { key, subject, was }, .. } => Some((key.clone(), subject.clone(), was.clone())),
        _ => None,
    })
}

/// On a server: shown at once (the list, the message open), asked of the server with the subject
/// it had; Undo asks for that back.
#[test]
fn a_subject_changes_at_once_and_is_asked_of_the_server() {
    let (mut s, _account, key) = on_a_server("subject-server");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    let r = s.run("mail.editSubject", &json!({"subject": "  [Paid] Invoice 42\n"})).unwrap();
    assert_eq!(r["subject"], "[Paid] Invoice 42", "made one line");
    assert_eq!(subjects(&s), ["[Paid] Invoice 42"]);
    assert_eq!(shown(&s).as_deref(), Some("[Paid] Invoice 42"));
    let jobs = s.take_jobs();
    assert_eq!(subject_job(&jobs), Some((key.clone(), "[Paid] Invoice 42".into(), "Invoice 42".into())), "{jobs:?}");
    // Its source here is the server's until the server has the change.
    assert_eq!(s.store.as_ref().unwrap().read_body(&key).as_deref(), Some(MAIL));
    // The same again: nothing asked.
    s.run("mail.editSubject", &json!({"subject": "[Paid] Invoice 42"})).unwrap();
    assert_eq!(subject_job(&s.take_jobs()), None);

    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(subjects(&s), ["Invoice 42"]);
    assert_eq!(subject_job(&s.take_jobs()), Some((key, "Invoice 42".into(), "[Paid] Invoice 42".into())));
}

/// Offline, the change waiting for the server: the message opened again shows its new subject
/// (its source here is the server's until then), in its own window and the reading pane, after
/// MailCraft starts again too.
#[test]
fn a_message_opened_again_shows_the_subject_waiting() {
    let (mut s, account, key) = on_a_server("subject-waiting");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    // Asked of the account's thread, which keeps it until the server has it.
    let store = s.store.clone().unwrap();
    for j in s.take_jobs() {
        if let Job::Apply { account, op } = j {
            store.add_op(&account, op.clone()).unwrap();
            store.apply_op(&account, &op).unwrap();
        }
    }
    s.pop_out(&key).unwrap();
    assert_eq!(s.windows[0].parsed.as_ref().map(|p| p.subject.as_str()), Some("Paid"), "its window");

    let root = s.store.as_ref().unwrap().root().to_path_buf();
    drop(s);
    let mut s = Session::open(Some(mailcraft_store::Store::open(&root).unwrap()), mailcraft_model::dates::Clock::new(NOW, 0));
    let inbox =
        mailcraft_model::Folder { account: account.clone(), path: "INBOX".into(), role: FolderRole::Inbox, selectable: true, ..Default::default() };
    s.apply(Event::Folders { account: account.clone(), folders: vec![inbox] });
    s.run("folder.open", &json!({"account": account, "folder": "INBOX"})).unwrap();
    assert_eq!(subjects(&s), ["Paid"]);
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(shown(&s).as_deref(), Some("Paid"), "opened again after a start");
}

/// The server replaced the message by its copy with the new subject: the selection, the message
/// open and Undo follow it there, and the copy coming into the Inbox isn't announced as new mail.
#[test]
fn what_pointed_at_the_message_follows_its_copy() {
    let (mut s, account, key) = on_a_server("subject-replaced");
    s.prefs.notify = true;
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.take_jobs();
    let copy = MessageKey { uid: 8, ..key.clone() };
    s.apply(Event::Replaced { from: key.clone(), to: copy.clone() });
    assert_eq!(s.selection, std::slice::from_ref(&copy));
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(copy.clone()));
    // The server's list read again: the copy, unread, and the message gone.
    let store = s.store.clone().unwrap();
    let m: Summary = mailcraft_mime::summary_from_full(&mailcraft_mime::with_subject(MAIL, "Paid"), copy.clone(), Flags::default(), 0, NOW);
    store
        .save_folder(&account, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 9, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    assert_eq!(subjects(&s), ["Paid"]);
    assert_eq!(s.selection, std::slice::from_ref(&copy));
    assert!(s.new_mail.is_empty(), "{:?}", s.new_mail);
    // Undo changes the copy.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(subject_job(&s.take_jobs()), Some((copy, "Invoice 42".into(), "Paid".into())));
}

/// The list read again with the copy before the server's word that it replaced the message (the
/// browser's tasks run ahead of its frames): the message open and the selection follow it there,
/// not closed, and the word coming after changes nothing.
#[test]
fn the_copy_listed_first_is_followed_too() {
    let (mut s, account, key) = on_a_server("subject-copy-first");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.take_jobs();
    // The echo of the change made here.
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    let copy = MessageKey { uid: 8, ..key.clone() };
    let store = s.store.clone().unwrap();
    let flags = Flags { seen: true, ..Default::default() };
    let m: Summary = mailcraft_mime::summary_from_full(&mailcraft_mime::with_subject(MAIL, "Paid"), copy.clone(), flags, 0, NOW);
    store
        .save_folder(&account, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 9, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(copy.clone()), "still open");
    assert_eq!(s.selection, std::slice::from_ref(&copy));
    assert_eq!(shown(&s).as_deref(), Some("Paid"));
    s.apply(Event::Replaced { from: key, to: copy.clone() });
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(copy.clone()));
    assert_eq!(s.selection, std::slice::from_ref(&copy));
    // Undo changes the copy.
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(subject_job(&s.take_jobs()), Some((copy, "Invoice 42".into(), "Paid".into())));
}

/// A message whose subject was changed here, its copy said already, later deleted elsewhere while
/// another with its Message-ID is listed (a duplicate): the message open closes, as any deleted
/// one does, rather than jump to the other.
#[test]
fn only_a_copy_awaited_is_followed() {
    let (mut s, account, key) = on_a_server("subject-copy-not-awaited");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.take_jobs();
    let copy = MessageKey { uid: 8, ..key.clone() };
    s.apply(Event::Replaced { from: key.clone(), to: copy.clone() });
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), Some(copy.clone()));
    let other = MessageKey { uid: 9, ..key.clone() };
    let m: Summary = mailcraft_mime::summary_from_full(&mailcraft_mime::with_subject(MAIL, "Paid"), other, Flags::default(), 0, NOW);
    let store = s.store.clone().unwrap();
    store
        .save_folder(&account, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 10, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), None, "closed");
}

/// A message with no Message-ID (nothing else tells its copy from new mail): its copy coming
/// into the Inbox isn't announced as new mail either.
#[test]
fn the_copy_of_a_message_without_a_message_id_isnt_new_mail() {
    let mail: &[u8] =
        b"From: Ana <ana@x.example>\r\nTo: zoe@example.org\r\nSubject: Invoice 42\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\r\nPlease pay.\r\n";
    let (mut s, account, key) = on_a_server_with("subject-no-id", mail);
    s.prefs.notify = true;
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.take_jobs();
    let copy = MessageKey { uid: 8, ..key.clone() };
    s.apply(Event::Replaced { from: key, to: copy.clone() });
    let store = s.store.clone().unwrap();
    let m: Summary = mailcraft_mime::summary_from_full(&mailcraft_mime::with_subject(mail, "Paid"), copy, Flags::default(), 0, NOW);
    assert!(m.message_id.is_empty());
    store
        .save_folder(&account, "INBOX", &mailcraft_store::FolderState { validity: 9, uid_next: 9, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    assert_eq!(subjects(&s), ["Paid"]);
    assert!(s.new_mail.is_empty(), "{:?}", s.new_mail);
    // New mail after it is still new.
    let later = MessageKey { account: account.clone(), folder: "INBOX".into(), validity: 9, uid: 9 };
    let n: Summary = mailcraft_mime::summary_from_full(mail, later, Flags::default(), 0, NOW);
    let mut st = store.load_folder(&account, "INBOX").unwrap();
    st.messages.push(n.into());
    st.uid_next = 10;
    store.save_folder(&account, "INBOX", &st).unwrap();
    s.apply(Event::FolderChanged { account, folder: "INBOX".into() });
    assert_eq!(s.new_mail.len(), 1, "{:?}", s.new_mail);
}

/// What's owed to the message follows its copy: marked read once it's been shown a while, and a
/// reply written to it marks the copy answered (they named a message the server no longer has).
#[test]
fn whats_owed_to_the_message_follows_its_copy() {
    let (mut s, _account, key) = on_a_server("subject-owed");
    s.run("view.readingOptions", &json!({"when": "shown", "after": 3})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    s.take_jobs();
    let copy = MessageKey { uid: 8, ..key.clone() };
    s.apply(Event::Replaced { from: key.clone(), to: copy.clone() });
    assert_eq!(s.compose.as_ref().and_then(|c| c.source.clone()), Some(copy.clone()), "the reply's");
    s.clock.now += 5;
    s.tick();
    let seen = s
        .take_jobs()
        .into_iter()
        .any(|j| matches!(j, Job::Apply { op: Op::SetFlag { keys, flag: Flag::Seen, on: true }, .. } if keys == [copy.clone()]));
    assert!(seen, "the copy marked read once shown long enough");
}

/// Refused by the server: the subject it has is shown again, and why it wasn't changed is said.
#[test]
fn a_subject_the_server_refuses_is_put_back() {
    let (mut s, account, key) = on_a_server("subject-refused");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    assert!(s.moved_in.iter().any(|(_, _, id)| id.contains("42@x.example")), "its copy awaited");
    let op = Op::SetSubject { key: key.clone(), subject: "Paid".into(), was: "Invoice 42".into() };
    s.apply(Event::OpFailed { account: account.clone(), op, error: "read-only folder".into() });
    assert!(!s.moved_in.iter().any(|(_, _, id)| id.contains("42@x.example")), "no copy coming: {:?}", s.moved_in);
    assert_eq!(shown(&s).as_deref(), Some("Invoice 42"));
    // The list as the account's thread put it back (the browser reads no folder again after).
    assert_eq!(subjects(&s), ["Invoice 42"]);
    assert!(s.notices.iter().any(|n| n.error && n.text.contains("subject couldn't be changed")), "{:?}", s.notices);
}

/// Changed twice, the first refused while the second still waits: the second is what's shown,
/// not the subject before the first, until it's made or refused too.
#[test]
fn a_refusal_with_another_change_waiting_shows_that_one() {
    let (mut s, account, key) = on_a_server("subject-refused-then");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Paid"})).unwrap();
    s.run("mail.editSubject", &json!({"subject": "Done"})).unwrap();
    // Kept by the account's thread: the second, from the subject the server has, as the first
    // was refused.
    let store = s.store.clone().unwrap();
    s.take_jobs();
    let later = Op::SetSubject { key: key.clone(), subject: "Done".into(), was: "Invoice 42".into() };
    store.add_op(&account, later.clone()).unwrap();
    store.apply_op(&account, &later).unwrap();
    let op = Op::SetSubject { key: key.clone(), subject: "Paid".into(), was: "Invoice 42".into() };
    s.apply(Event::OpFailed { account: account.clone(), op, error: "read-only folder".into() });
    assert_eq!(shown(&s).as_deref(), Some("Done"));
    assert_eq!(subjects(&s), ["Done"]);
}

/// Kept on this computer (the sample's local mailbox, as a data file's): the list and the
/// source here are changed in place, under the same key; Undo puts the subject back.
#[test]
fn a_message_kept_here_is_rewritten_in_place() {
    let mut s = sample_session("subject-local");
    let key = s.list[0].key.clone();
    let was = s.list[0].subject.clone();
    s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": "Résumé: Storyboard"})).unwrap();
    assert!(s.take_jobs().iter().all(|j| !matches!(j, Job::Apply { .. })), "nothing for a server");
    let store = s.store.clone().unwrap();
    let kept = store.load_folder(&key.account, &key.folder).unwrap();
    assert_eq!(kept.find(key.uid).map(|m| m.subject.clone()).as_deref(), Some("Résumé: Storyboard"));
    let raw = store.read_body(&key).unwrap();
    assert_eq!(mailcraft_mime::parse(&raw).unwrap().subject, "Résumé: Storyboard");
    s.run("edit.undo", &json!({})).unwrap();
    assert_eq!(store.load_folder(&key.account, &key.folder).unwrap().find(key.uid).map(|m| m.subject.clone()), Some(was.clone()));
    assert_eq!(mailcraft_mime::parse(&store.read_body(&key).unwrap()).unwrap().subject, was);
}

/// No copy is coming: on a POP account (its message rewritten here, under its key), or once the
/// server made the change without one (in place, or the message gone). A message with its
/// Message-ID coming in after is mail arriving, not taken for a copy.
#[test]
fn where_no_copy_comes_none_is_awaited() {
    let awaited = |s: &Session| s.moved_in.iter().any(|(_, _, id)| id.contains("42@x.example"));
    let (mut s, _, key) = on_an_account("subject-pop", MAIL, json!({"email": "zoe@example.org", "password": "pw", "pop": true}));
    s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": "Paid"})).unwrap();
    assert!(!awaited(&s), "POP: {:?}", s.moved_in.iter().collect::<Vec<_>>());

    let (mut s, account, key) = on_a_server("subject-no-copy");
    s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": "Paid"})).unwrap();
    assert!(awaited(&s), "its copy awaited");
    // Made by the account's thread with no copy: nothing waits, and its folder is read again.
    s.take_jobs();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "INBOX".into() });
    assert!(!awaited(&s), "{:?}", s.moved_in.iter().collect::<Vec<_>>());
}

/// Kept here, its source can't be rewritten (it can't be read): nothing changes, in the list,
/// the message open or its window, and why is said.
#[test]
fn a_source_that_cant_be_rewritten_changes_nothing() {
    let mut s = sample_session("subject-local-fails");
    let key = s.list[0].key.clone();
    let was = s.list[0].subject.clone();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.pop_out(&key).unwrap();
    let store = s.store.clone().unwrap();
    let path = store.body_path(&key);
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir_all(&path).unwrap();
    assert!(s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": "Not kept"})).is_err());
    assert_eq!(store.load_folder(&key.account, &key.folder).unwrap().find(key.uid).map(|m| m.subject.clone()), Some(was.clone()));
    assert_eq!(shown(&s), Some(was.clone()), "the message open");
    assert_eq!(s.windows[0].parsed.as_ref().map(|p| p.subject.clone()), Some(was), "its window");
}

/// What can't have its subject changed says why; junk params are refused, never a panic.
#[test]
fn refused_where_it_cant_change() {
    let (mut s, account, key) = on_a_server("subject-refusals");
    // A draft, a message waiting to be sent, a message that isn't there.
    let draft = MessageKey { folder: "Drafts".into(), uid: 1, ..key.clone() };
    let m: Summary = mailcraft_mime::summary_from_full(MAIL, draft.clone(), Flags { draft: true, ..Default::default() }, 0, NOW);
    let store = s.store.clone().unwrap();
    store
        .save_folder(&account, "Drafts", &mailcraft_store::FolderState { validity: 9, uid_next: 2, messages: vec![m.into()], ..Default::default() })
        .unwrap();
    s.apply(Event::FolderChanged { account: account.clone(), folder: "Drafts".into() });
    for (k, why) in [
        (draft, "where it's written"),
        (MessageKey { folder: crate::session::OUTBOX.into(), ..key.clone() }, "waiting to be sent"),
        (MessageKey { uid: 99, ..key.clone() }, "isn't here"),
    ] {
        let e = s.run("mail.editSubject", &json!({"key": k.to_id(), "subject": "x"})).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
    }
    for v in [json!({}), json!({"subject": 5}), json!({"subject": "x", "key": 3}), json!({"subject": "x", "key": "nonsense"})] {
        assert!(s.run("mail.editSubject", &v).is_err(), "{v}");
    }
    // Nothing open, no key: nothing to change.
    assert!(s.run("mail.editSubject", &json!({"subject": "x"})).is_err());
    assert!(subject_job(&s.take_jobs()).is_none());
    assert_eq!(subjects(&s), ["Invoice 42"]);
}

/// Microsoft 365 (Graph) changes it where it is, as Exchange does: asked of the server, no copy
/// awaited (it keeps its key).
#[test]
fn microsoft_365_changes_it_in_place() {
    let (mut s, account, key) = on_a_server("subject-graph");
    if let Some(a) = s.accounts.iter_mut().find(|a| a.config.id == account) {
        a.config.graph = Some(mailcraft_model::GRAPH_URL.into());
    }
    s.run("mail.editSubject", &json!({"key": key.to_id(), "subject": "Paid"})).unwrap();
    assert_eq!(subjects(&s), ["Paid"]);
    assert_eq!(subject_job(&s.take_jobs()), Some((key, "Paid".into(), "Invoice 42".into())));
    assert_eq!(s.moved_in.iter().count(), 0, "no copy coming: {:?}", s.moved_in);
}
