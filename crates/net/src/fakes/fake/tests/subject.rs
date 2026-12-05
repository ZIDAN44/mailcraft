//! A message's subject changed on an IMAP server (issue #392): a copy with it appended, marked
//! and dated as the message is, then the message deleted. One copy at every step that can fail.

use super::*;
use crate::NetError;
use crate::worker::imap_set_subject;

fn inbox(uid: u32) -> MessageKey {
    MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 100, uid }
}

/// The Inbox on the server: each message's UID, subject (as written) and flags.
fn held(st: &Arc<Mutex<State>>) -> Vec<(u32, String, Vec<String>)> {
    let mut s = st.lock().unwrap();
    s.mailbox("INBOX")
        .unwrap()
        .msgs
        .iter()
        .map(|m| (m.uid, mailcraft_mime::parse(&m.raw).map(|p| p.subject).unwrap_or_default(), m.flags.clone()))
        .collect()
}

/// A server whose Inbox holds `Invoice` (read, flagged, in category `$label1`) and `Other`.
fn server() -> Arc<Mutex<State>> {
    let st = State::new();
    st.lock().unwrap().add("INBOX", "Invoice", &["\\Seen", "\\Flagged", "$label1"]);
    st.lock().unwrap().add("INBOX", "Other", &[]);
    st
}

/// The copy is the message with the new subject, marked as it was; the message is gone, the
/// other one untouched, and the copy's source kept here under its key.
#[test]
fn the_message_is_replaced_by_its_copy() {
    let st = server();
    let store = store("subject-replaced");
    let mut c = login(&st);
    let to = imap_set_subject(&mut c, &store, &inbox(1), "[Paid] Invoice", None).unwrap().unwrap();
    assert_eq!(to, inbox(3));
    let flags: Vec<String> = ["\\Seen", "\\Flagged", "$label1"].map(String::from).to_vec();
    assert_eq!(held(&st), [(2, "Other".to_string(), Vec::new()), (3, "[Paid] Invoice".to_string(), flags)]);
    let raw = st.lock().unwrap().mailbox("INBOX").unwrap().msgs[1].raw.clone();
    assert_eq!(mailcraft_mime::written_message_id(&raw), "Invoice-1@studio.example", "the same message");
    assert!(raw.ends_with(b"\r\n\r\nBody of Invoice.\r\n"));
    assert_eq!(store.read_body(&to), Some(raw));
    // Its date as the server keeps it went with it.
    assert!(
        st.lock().unwrap().log.iter().any(|l| l.starts_with("APPEND") && l.contains("14-Oct-2026 09:30:00 +0000")),
        "{:?}",
        st.lock().unwrap().log
    );
}

/// Asked again after an answer that never came (the copy put, the message still there): the
/// copy is found, not put twice, and the message deleted. Asked once more (deleted, no answer):
/// nothing more is done.
#[test]
fn asked_again_it_puts_no_second_copy() {
    let st = server();
    let store = store("subject-again");
    let mut c = login(&st);
    // Its source kept here, as one open is. A first try put the copy and its answer never came.
    let raw = st.lock().unwrap().mailbox("INBOX").unwrap().msgs[0].raw.clone();
    store.write_body(&inbox(1), &raw).unwrap();
    let copy = mailcraft_mime::with_subject(&raw, "Paid");
    c.append("INBOX", "\\Seen", &copy).unwrap();
    let to = imap_set_subject(&mut c, &store, &inbox(1), "Paid", None).unwrap();
    assert_eq!(to, Some(inbox(3)));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(2, "Other"), (3, "Paid")]);
    let again = imap_set_subject(&mut c, &store, &inbox(1), "Paid", None).unwrap();
    assert_eq!(again, Some(inbox(3)), "the copy found, the message gone");
    assert_eq!(held(&st).len(), 2);
}

/// The message can't be deleted (the server refuses): the copy goes again, so there's one, and
/// the change is refused. Its copy can't be put: nothing's deleted.
#[test]
fn a_refusal_on_either_side_leaves_one_copy() {
    let st = server();
    st.lock().unwrap().refuse_on = Some("STORE 1 ");
    let store = store("subject-refused");
    let mut c = login(&st);
    let r = imap_set_subject(&mut c, &store, &inbox(1), "Paid", None);
    assert!(matches!(r, Err(NetError::No(_))), "{r:?}");
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);

    let st = server();
    st.lock().unwrap().refuse_appends = Some("INBOX");
    let mut c = login(&st);
    assert!(imap_set_subject(&mut c, &store, &inbox(1), "Paid", None).is_err());
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
}

/// Two messages alike, with no Message-ID: the same size, given the same subject. The second's
/// change takes the first's copy for its own no more (it deleted the second, its text with it):
/// each keeps its own text.
#[test]
fn alike_messages_without_a_message_id_each_keep_their_own() {
    let st = State::new();
    let alert = |n: u32| format!("From: Cron <cron@studio.example>\r\nSubject: Backup\r\n\r\nBackup {n} ran.\r\n").into_bytes();
    st.lock().unwrap().add_raw("INBOX", alert(1));
    st.lock().unwrap().add_raw("INBOX", alert(2));
    let store = store("subject-alike");
    let mut c = login(&st);
    assert_eq!(imap_set_subject(&mut c, &store, &inbox(1), "[Done] Backup", None).unwrap(), Some(inbox(3)));
    assert_eq!(imap_set_subject(&mut c, &store, &inbox(2), "[Done] Backup", None).unwrap(), Some(inbox(4)));
    let bodies: Vec<String> =
        st.lock().unwrap().mailbox("INBOX").unwrap().msgs.iter().map(|m| String::from_utf8_lossy(&m.raw).into_owned()).collect();
    assert_eq!(bodies.len(), 2, "{bodies:?}");
    assert!(bodies[0].ends_with("Backup 1 ran.\r\n") && bodies[1].ends_with("Backup 2 ran.\r\n"), "{bodies:?}");
    assert!(bodies.iter().all(|b| b.contains("Subject: [Done] Backup\r\n")), "{bodies:?}");

    // Without UIDPLUS too: the copy just put is found among those numbered since.
    let st = State::new();
    st.lock().unwrap().caps = "IMAP4rev1 MOVE CONDSTORE";
    st.lock().unwrap().add_raw("INBOX", alert(1));
    let mut c = login(&st);
    assert_eq!(imap_set_subject(&mut c, &store, &inbox(1), "[Done] Backup", None).unwrap(), Some(inbox(2)));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(2, "[Done] Backup")]);
}

/// A delete the server answers and lets go by (a folder the user may add to and not delete
/// from): the copy goes again, so there's one, and the change is refused.
#[test]
fn a_delete_let_go_by_leaves_one_copy() {
    let st = server();
    st.lock().unwrap().ignore_on = Some("STORE 1 ");
    let store = store("subject-ignored");
    let mut c = login(&st);
    let r = imap_set_subject(&mut c, &store, &inbox(1), "Paid", None);
    assert!(matches!(r, Err(NetError::No(_))), "{r:?}");
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
}

/// A server that keeps one message of a Message-ID answers the copy with the message itself: it
/// isn't deleted, and the change is refused.
#[test]
fn a_server_keeping_one_per_message_id_keeps_the_message() {
    let st = server();
    st.lock().unwrap().one_per_message_id = true;
    let store = store("subject-one-per-id");
    let mut c = login(&st);
    let r = imap_set_subject(&mut c, &store, &inbox(1), "Paid", None);
    assert!(matches!(r, Err(NetError::No(_))), "{r:?}");
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
}

/// Gone from the server, or its folder numbered anew: nothing is put back.
#[test]
fn a_message_gone_from_the_server_isnt_put_back() {
    let st = server();
    let store = store("subject-gone");
    // Its source kept here: still not put back.
    store.write_body(&inbox(1), &st.lock().unwrap().mailbox("INBOX").unwrap().msgs[0].raw.clone()).unwrap();
    st.lock().unwrap().mailbox("INBOX").unwrap().msgs.remove(0);
    let mut c = login(&st);
    assert_eq!(imap_set_subject(&mut c, &store, &inbox(1), "Paid", None).unwrap(), None);
    assert_eq!(imap_set_subject(&mut c, &store, &MessageKey { validity: 99, ..inbox(2) }, "Paid", None).unwrap(), None);
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(2, "Other")]);
}

/// A server without UIDPLUS says no UID for the copy: it's looked for, and the message
/// expunged without touching what another program marked deleted.
#[test]
fn without_uidplus_the_copy_is_looked_for() {
    let st = server();
    st.lock().unwrap().caps = "IMAP4rev1 MOVE CONDSTORE";
    st.lock().unwrap().mailbox("INBOX").unwrap().msgs[1].flags.push("\\Deleted".into());
    let store = store("subject-no-uidplus");
    let mut c = login(&st);
    assert_eq!(imap_set_subject(&mut c, &store, &inbox(1), "Paid", None).unwrap(), Some(inbox(3)));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(2, "Other"), (3, "Paid")]);
}

/// Through the account's worker: the change made offline is replayed once back, the message is
/// its copy on the server and here, the window told where it went; a flag set on it meanwhile
/// (queued after, naming it as it was) lands on the copy.
#[test]
fn replayed_by_the_worker_with_what_came_after() {
    let st = server();
    let port = serve_tcp(&st);
    let store = store("subject-worker");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::WorkOffline { on: true });
    until(&pool, "offline", |e| matches!(e, Event::Status { status: SyncStatus::Offline, .. }));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Paid".into(), was: "Invoice".into() } });
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetKeyword { keys: vec![inbox(1)], keyword: "$label2".into(), on: true } });
    // Shown here at once.
    eventually("the subject in the list", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_some_and(|m| m.subject == "Paid")));
    pool.submit(Job::WorkOffline { on: false });
    until(&pool, "replaced", |e| matches!(e, Event::Replaced { from, to } if *from == inbox(1) && *to == inbox(3)));
    eventually("every change sent", || store.load_ops("a1").is_ok_and(|ops| ops.is_empty()));
    eventually("the copy in the list here", || {
        store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_none() && f.find(3).is_some_and(|m| m.subject == "Paid"))
    });
    let on_server = held(&st);
    assert_eq!(on_server.len(), 2, "{on_server:?}");
    assert!(on_server[1].2.contains(&"$label2".to_string()), "{on_server:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A change that comes after the message was replaced, naming it as it was (the window queued it
/// before it heard): made on the copy, not lost on a message the server no longer has.
#[test]
fn a_change_naming_the_message_as_it_was_lands_on_its_copy() {
    let st = server();
    let port = serve_tcp(&st);
    let store = store("subject-worker-late");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Paid".into(), was: "Invoice".into() } });
    until(&pool, "replaced", |e| matches!(e, Event::Replaced { from, to } if *from == inbox(1) && *to == inbox(3)));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetKeyword { keys: vec![inbox(1)], keyword: "$label2".into(), on: true } });
    eventually("every change sent", || store.load_ops("a1").is_ok_and(|ops| ops.is_empty()));
    eventually("the keyword on the copy", || held(&st).iter().any(|(u, _, f)| *u == 3 && f.contains(&"$label2".to_string())));
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Refused by the server (a folder that can't be changed): said, and the subject it has is the
/// one listed here again.
#[test]
fn a_refusal_puts_the_subject_back_here() {
    let st = server();
    st.lock().unwrap().refuse_on = Some("STORE 1 ");
    let port = serve_tcp(&st);
    let store = store("subject-worker-refused");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Paid".into(), was: "Invoice".into() } });
    until(&pool, "refused", |e| matches!(e, Event::OpFailed { op: Op::SetSubject { .. }, .. }));
    eventually("the subject back", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_some_and(|m| m.subject == "Invoice")));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Changed twice while offline (Invoice to Paid, then Paid to Done), and both refused: the list
/// ends on the subject the server has, not on the one between that it never had.
#[test]
fn two_changes_refused_leave_the_servers_subject() {
    let st = server();
    st.lock().unwrap().refuse_on = Some("STORE 1 ");
    let port = serve_tcp(&st);
    let store = store("subject-worker-refused-twice");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::WorkOffline { on: true });
    until(&pool, "offline", |e| matches!(e, Event::Status { status: SyncStatus::Offline, .. }));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Paid".into(), was: "Invoice".into() } });
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Done".into(), was: "Paid".into() } });
    eventually("both shown here", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_some_and(|m| m.subject == "Done")));
    pool.submit(Job::WorkOffline { on: false });
    let mut refused = 0;
    while refused < 2 {
        let seen = until(&pool, "refused", |e| matches!(e, Event::OpFailed { op: Op::SetSubject { .. }, .. }));
        refused += seen.iter().filter(|e| matches!(e, Event::OpFailed { op: Op::SetSubject { .. }, .. })).count();
    }
    eventually("every change dropped", || store.load_ops("a1").is_ok_and(|ops| ops.is_empty()));
    eventually("the server's subject", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_some_and(|m| m.subject == "Invoice")));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Gmail deletes for good by moving to Trash and expunging there. The message moved, but its
/// expunge in Trash refused: it's gone from its folder all the same (in Trash, which empties
/// itself), so the copy stays, and the message isn't lost from the folder.
#[test]
fn gmail_trash_refusing_the_expunge_keeps_the_copy() {
    let st = server();
    {
        let mut s = st.lock().unwrap();
        s.caps = "IMAP4rev1 UIDPLUS MOVE X-GM-EXT-1";
        s.boxes.push(Mailbox::new("[Gmail]/Trash", "\\Trash", 600));
        s.add("[Gmail]/Trash", "binned", &[]);
        // The message comes into Trash as its second.
        s.refuse_on = Some("STORE 2 ");
    }
    let store = store("subject-gmail-trash");
    let mut c = login(&st);
    let to = imap_set_subject(&mut c, &store, &inbox(1), "Paid", Some("[Gmail]/Trash")).unwrap();
    assert_eq!(to, Some(inbox(3)));
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(2, "Other"), (3, "Paid")]);
}

/// Changed offline, and the folder numbered anew on the server meanwhile (UIDVALIDITY): nothing
/// is changed there, and the folder read again lists what the server has, not the subject given.
#[test]
fn a_folder_numbered_anew_lists_the_servers_subject() {
    let st = server();
    let port = serve_tcp(&st);
    let store = store("subject-worker-validity");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::WorkOffline { on: true });
    until(&pool, "offline", |e| matches!(e, Event::Status { status: SyncStatus::Offline, .. }));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: inbox(1), subject: "Paid".into(), was: "Invoice".into() } });
    eventually("shown here", || store.load_folder("a1", "INBOX").is_ok_and(|f| f.find(1).is_some_and(|m| m.subject == "Paid")));
    st.lock().unwrap().mailbox("INBOX").unwrap().validity = 101;
    pool.submit(Job::WorkOffline { on: false });
    eventually("every change sent", || store.load_ops("a1").is_ok_and(|ops| ops.is_empty()));
    eventually("the server's subjects", || {
        store.load_folder("a1", "INBOX").is_ok_and(|f| f.validity == 101 && f.messages.iter().all(|m| m.subject != "Paid") && f.messages.len() == 2)
    });
    assert_eq!(held(&st).iter().map(|(u, s, _)| (*u, s.as_str())).collect::<Vec<_>>(), [(1, "Invoice"), (2, "Other")]);
    pool.submit(Job::Remove { account: "a1".into() });
}
