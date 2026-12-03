//! Shared mailboxes on a Microsoft 365 account (added by hand, as Outlook's Open these
//! additional mailboxes are): their folders listed with the account's, their mail read and
//! changed in them, and mail sent from them.

use mailcraft_model::{Event, FolderRole, Job, MessageKey, Op, Secret, SyncStatus};

use super::*;

fn mail(to: &str, subject: &str) -> Vec<u8> {
    format!(
        "From: Zoe Park <zoe@studio.example>\r\nTo: {to}\r\nSubject: {subject}\r\nMessage-ID: <{subject}@x>\r\nDate: Mon, 6 May 2024 09:00:00 +0000\r\n\r\nHello.\r\n"
    )
    .into_bytes()
}

/// A Graph account with a shared mailbox its Full Access opens: `help@contoso.example`, with an
/// Inbox of its own holding one mail, a folder made in it, and `own` mails in the account's own
/// Inbox.
fn shared_server(own: usize) -> (Server, Vec<u8>) {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 0..own {
        d.deliver(&inbox, &mail("me@contoso.example", &format!("Own{n}")), false, "2024-05-06T09:00:00Z");
    }
    {
        let s = d.shared("help@contoso.example");
        let inbox = s.folder("Inbox", None, Some("inbox"));
        s.folder("Asked for", Some(&inbox), None);
        s.deliver(&inbox, &mail("help@contoso.example", "Shared"), false, "2024-05-06T10:00:00Z");
    }
    let raw = d.shared("help@contoso.example").messages[0].raw.clone();
    (serve(d), raw)
}

/// The folders listed: the shared mailbox's as its own section, each saying whose it is and
/// what it is there, and only in that mailbox asked for.
#[test]
fn a_shared_mailboxs_folders_are_listed_with_the_accounts() {
    let (server, _) = shared_server(1);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let found = crate::graph::list_folders(&c, &mut crate::jmap::State::default(), "g1").unwrap();
    let inbox = found.iter().find(|f| f.path == "INBOX").unwrap();
    assert_eq!(
        (inbox.mailbox.as_deref(), inbox.mailbox_role),
        (None, FolderRole::Other),
        "the account's own (its role is the folder's; no other mailbox is named)"
    );
    let help = found.iter().find(|f| f.path == "help@contoso.example").unwrap();
    assert_eq!(help.mailbox.as_deref(), Some("help@contoso.example"), "the top folder of the shared mailbox");
    let asked = found.iter().find(|f| f.path == "help@contoso.example/Inbox/Asked for").unwrap();
    assert_eq!((asked.mailbox.as_deref(), asked.role, asked.mailbox_role), (Some("help@contoso.example"), FolderRole::Other, FolderRole::Other));
    let shared_inbox = found.iter().find(|f| f.path == "help@contoso.example/Inbox").unwrap();
    assert_eq!(shared_inbox.mailbox_role, FolderRole::Inbox, "its Inbox too is one here");
    assert!(found.iter().filter(|f| f.mailbox.is_none()).all(|f| !f.path.starts_with("help@")), "{found:?}");
    let calls = server.data.lock().unwrap().calls.clone();
    assert!(calls.iter().any(|call| call.contains("/users/help%40contoso.example/mailFolders")), "asked for in its mailbox: {calls:?}");
}

/// The account's whole worker: the shared mailbox's folders come with a relist and its mail is
/// read there (and marked read there, not in the account's own).
#[test]
fn mail_in_the_shared_mailbox_is_read_there() {
    let (server, raw) = shared_server(1);
    let store = crate::fake::store("shared-graph-read");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    let mut acc = account("g1", &server.base);
    acc.shared_mailboxes = vec!["help@contoso.example".to_string()];
    pool.submit(Job::Start { account: acc, password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // Its mail came in with the sync, and the account's own Inbox holds none of it.
    let folder = store.load_folder("g1", "help@contoso.example/Inbox").unwrap();
    assert_eq!(folder.messages.len(), 1, "{:?}", folder.messages);
    let key: MessageKey = folder.messages.first().unwrap().key.clone();
    assert!(store.load_folder("g1", "INBOX").unwrap().messages.iter().all(|m| m.subject != "Shared"));
    pool.submit(Job::FetchBody { key: key.clone() });
    until(&pool, "the mail", |e| matches!(e, Event::Body { key: k, raw: r } if k == &key && r == &raw));
    // Read here, read there.
    pool.submit(Job::Apply { account: "g1".into(), op: Op::SetFlag { keys: vec![key], flag: mailcraft_model::Flag::Seen, on: true } });
    // The change reaches the shared mailbox's copy on its server (its FolderChanged here is the
    // folder's own, from the change carried out), and none of the account's own.
    eventually("the mail marked read in the shared mailbox", || server.data.lock().unwrap().shared[0].messages[0].read);
    assert!(!server.data.lock().unwrap().messages.iter().any(|m| m.read), "none read in the account's own");
    until_idle(&pool, "g1");
}

/// Sent from the shared mailbox's address, the mail goes out of that mailbox; from the
/// account's own, out of its own, as it was.
#[test]
fn mail_is_sent_from_the_shared_mailbox() {
    let (server, _) = shared_server(0);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let raw = "From: help@contoso.example\r\nTo: zoe@studio.example\r\nSubject: From help\r\nMessage-ID: <help@x>\r\n\r\nHello.\r\n";
    crate::graph::send(&c, raw.as_bytes(), Some("help@contoso.example"), &["zoe@studio.example".to_string()]).unwrap();
    {
        let d = server.data.lock().unwrap();
        assert_eq!(d.shared[0].sent.len(), 1, "out of the shared mailbox");
        assert!(d.sent.is_empty(), "and not out of the account's own");
        assert!(d.calls.iter().any(|call| call.contains("/users/help%40contoso.example/sendMail")), "{:?}", d.calls.last());
    }
    // From the account's own address, as it was.
    let own = "From: me@contoso.example\r\nTo: zoe@studio.example\r\nSubject: Own\r\n\r\nHello.\r\n";
    crate::graph::send(&c, own.as_bytes(), Some("me@contoso.example"), &["zoe@studio.example".to_string()]).unwrap();
    assert_eq!(server.data.lock().unwrap().sent.len(), 1);
}

/// A mail sent with the worker, from the shared mailbox's address, goes out of it.
#[test]
fn the_worker_sends_from_the_shared_mailbox() {
    let (server, _) = shared_server(1);
    let store = crate::fake::store("shared-graph-send");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    let mut acc = account("g1", &server.base);
    acc.shared_mailboxes = vec!["help@contoso.example".to_string()];
    pool.submit(Job::Start { account: acc, password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let raw = "From: help@contoso.example\r\nTo: zoe@studio.example\r\nSubject: From help\r\nMessage-ID: <help@x>\r\n\r\nHello.\r\n";
    pool.submit(Job::Send {
        account: "g1".into(),
        id: 1,
        raw: raw.as_bytes().to_vec(),
        from: "help@contoso.example".into(),
        recipients: vec!["zoe@studio.example".to_string()],
        sent_folder: None,
    });
    until(&pool, "sent", |e| matches!(e, Event::Sent { .. } | Event::SendFailed { .. }));
    let d = server.data.lock().unwrap();
    assert_eq!(d.shared[0].sent.first().map(|s| s.as_slice()), Some(raw.as_bytes()), "out of the shared mailbox: {:?}", d.sent.last());
    assert!(d.sent.is_empty(), "and not out of the account's own");
}

/// A mailbox the account has no Full Access on is left out: the account's own folders are still
/// listed, with none of them said to be that mailbox's.
#[test]
fn a_shared_mailbox_not_opened_is_left_out() {
    let (server, _) = shared_server(0);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["nobody@contoso.example".to_string()]);
    let found = crate::graph::list_folders(&c, &mut crate::jmap::State::default(), "g1").unwrap();
    assert!(found.iter().all(|f| f.mailbox.is_none()), "{found:?}");
    assert_eq!(found.len(), 1, "the account's own Inbox: {found:?}");
}
