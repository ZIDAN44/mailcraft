//! A message's subject changed on a JMAP server (issue #392): a copy with it imported, in its
//! mailboxes, with its keywords and when it came, then the message destroyed.

use super::*;
use mailcraft_model::MessageKey;

/// A server whose Inbox holds `Invoice` (read, flagged, in category `$label1`, also in
/// `Projects`) and `Other`; a client on it with the Inbox read. The server, the client, its
/// numbering, a cache, and the key of `Invoice` and its id.
fn invoice(name: &str) -> (Server, crate::jmap::Client, crate::jmap::State, Store, MessageKey, String) {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let projects = d.mailbox("Projects", None, None);
    let id = d.deliver(&inbox, &mail("Invoice", "i1"), &["$seen", "$flagged", "$label1"], "2024-05-06T09:00:00Z");
    if let Some(e) = d.emails.iter_mut().find(|e| e.id == id) {
        e.mailboxes.insert(projects);
    }
    d.deliver(&inbox, &mail("Other", "o1"), &[], "2024-05-07T09:00:00Z");
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch(name)).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions { window: 100, ..Default::default() }).unwrap();
    let key = store.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Invoice").unwrap().key.clone();
    (server, c, st, store, key, id)
}

/// The emails on the server: each one's subject, keywords, mailboxes and when it came.
fn held(server: &Server) -> Vec<(String, Vec<String>, usize, String)> {
    let d = server.data.lock().unwrap();
    d.emails
        .iter()
        .map(|e| {
            let raw = d.blobs.get(&e.blob).cloned().unwrap_or_default();
            (mailcraft_mime::parse(&raw).unwrap().subject, e.keywords.iter().cloned().collect(), e.mailboxes.len(), e.received.clone())
        })
        .collect()
}

/// The copy is the message with the new subject, in both its mailboxes, marked and dated as it
/// was; the message is gone.
#[test]
fn the_message_is_replaced_by_its_copy() {
    let (server, c, mut st, store, key, id) = invoice("jmap-subject");
    let to = crate::jmap::set_subject(&c, &mut st, &store, &key, "[Paid] Invoice").unwrap().unwrap();
    assert_ne!(to, key);
    let kw: Vec<String> = ["$flagged", "$label1", "$seen"].map(String::from).to_vec();
    assert_eq!(
        held(&server),
        [
            ("Other".to_string(), Vec::new(), 1, "2024-05-07T09:00:00Z".to_string()),
            ("[Paid] Invoice".to_string(), kw, 2, "2024-05-06T09:00:00Z".to_string())
        ]
    );
    assert!(server.data.lock().unwrap().email(&id).is_none());
    assert_eq!(mailcraft_mime::parse(&store.read_body(&to).unwrap()).unwrap().subject, "[Paid] Invoice");
}

/// Asked again after an answer that never came: the copy found, none imported twice.
#[test]
fn asked_again_it_imports_no_second_copy() {
    let (server, c, mut st, store, key, id) = invoice("jmap-subject-again");
    let raw = mail("Invoice", "i1");
    store.write_body(&key, &raw).unwrap();
    let inbox = server.data.lock().unwrap().by_name("Inbox").unwrap().id.clone();
    let copy = server.data.lock().unwrap().deliver(&inbox, &mailcraft_mime::with_subject(&raw, "Paid"), &["$seen"], "2024-05-06T09:00:00Z");
    let to = crate::jmap::set_subject(&c, &mut st, &store, &key, "Paid").unwrap().unwrap();
    assert_eq!(st.id(to.uid), Some(copy.as_str()));
    assert!(server.data.lock().unwrap().email(&id).is_none());
    assert_eq!(held(&server).len(), 2, "{:?}", held(&server));
    // Once more, the message gone: the copy, nothing done.
    assert_eq!(crate::jmap::set_subject(&c, &mut st, &store, &key, "Paid").unwrap().map(|k| k.uid), Some(to.uid));
    assert_eq!(held(&server).len(), 2);
}

/// Two messages alike, with no Message-ID: the same size, given the same subject. The second's
/// change takes the first's copy for its own no more: each keeps its own text.
#[test]
fn alike_messages_without_a_message_id_each_keep_their_own() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let alert = |n: u32| format!("From: Cron <cron@studio.example>\r\nSubject: Backup\r\n\r\nBackup {n} ran.\r\n").into_bytes();
    d.deliver(&inbox, &alert(1), &[], "2024-05-06T09:00:00Z");
    d.deliver(&inbox, &alert(2), &[], "2024-05-07T09:00:00Z");
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("jmap-subject-alike")).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions { window: 100, ..Default::default() }).unwrap();
    let mut keys: Vec<MessageKey> = store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.clone()).collect();
    keys.sort_by_key(|k| k.uid);
    for key in &keys {
        crate::jmap::set_subject(&c, &mut st, &store, key, "[Done] Backup").unwrap().unwrap();
    }
    let d = server.data.lock().unwrap();
    let mut texts: Vec<String> = d.emails.iter().map(|e| String::from_utf8_lossy(&d.blobs[&e.blob]).into_owned()).collect();
    texts.sort();
    assert_eq!(texts.len(), 2, "{texts:?}");
    assert!(texts[0].ends_with("Backup 1 ran.\r\n") && texts[1].ends_with("Backup 2 ran.\r\n"), "{texts:?}");
    assert!(texts.iter().all(|t| t.contains("Subject: [Done] Backup\r\n")), "{texts:?}");
}

/// The message can't be destroyed: the copy goes again, and the change is refused.
#[test]
fn a_message_that_cant_be_destroyed_keeps_one_copy() {
    let (server, c, mut st, store, key, id) = invoice("jmap-subject-refused");
    server.data.lock().unwrap().keep.push(id.clone());
    assert!(crate::jmap::set_subject(&c, &mut st, &store, &key, "Paid").is_err());
    assert_eq!(held(&server).iter().map(|h| h.0.as_str()).collect::<Vec<_>>(), ["Invoice", "Other"]);
}

/// Through the account's worker: the window is told where the message went.
#[test]
fn replayed_by_the_worker() {
    let (server, _c, _st, _store, _key, _id) = invoice("jmap-subject-unused");
    let store = Store::open(crate::data_files::scratch::scratch("jmap-subject-worker")).unwrap();
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let key = store.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Invoice").unwrap().key.clone();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetSubject { key: key.clone(), subject: "Paid".into(), was: "Invoice".into() } });
    until(&pool, "replaced", |e| matches!(e, Event::Replaced { from, .. } if *from == key));
    eventually("the copy listed here", || {
        store.load_folder("a1", "INBOX").is_ok_and(|f| f.messages.iter().any(|m| m.subject == "Paid") && f.find(key.uid).is_none())
    });
    assert_eq!(held(&server).iter().filter(|h| h.0 == "Paid").count(), 1);
    pool.submit(Job::Remove { account: "a1".into() });
}
