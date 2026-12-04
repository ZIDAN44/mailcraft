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

/// A folder made under the shared mailbox's top one is made there (the change asked for in its
/// mailbox, in the top folder the folder list gave as the parent).
#[test]
fn a_folder_made_under_the_shared_mailbox_is_made_there() {
    let (server, _) = shared_server(0);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "g1").unwrap();
    crate::graph::apply_remote(&c, &st, &Op::CreateFolder { path: "help@contoso.example/Made here".into() }).unwrap();
    let d = server.data.lock().unwrap();
    assert!(d.shared[0].folders.iter().any(|f| f.name == "Made here"), "{:?}", d.shared[0].folders);
    assert!(!d.folders.iter().any(|f| f.name == "Made here"));
    assert!(
        d.calls.iter().any(|call| call.contains("/users/help%40contoso.example/mailFolders") && call.contains("childFolders")),
        "{:?}",
        d.calls.last()
    );
}

/// One change on mail in both mailboxes (a selection over both) is asked for in each: the
/// shared mailbox's copies there, the account's own in its own.
#[test]
fn a_change_on_mail_in_both_mailboxes_is_asked_for_in_each() {
    let (server, _) = shared_server(1);
    let store = crate::fake::store("shared-graph-both");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    let mut acc = account("g1", &server.base);
    acc.shared_mailboxes = vec!["help@contoso.example".to_string()];
    pool.submit(Job::Start { account: acc, password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // The shared mailbox's key first: asked for as one change in one mailbox, the account's own
    // would be looked for in the shared mailbox's and not found there.
    let own: MessageKey = store.load_folder("g1", "INBOX").unwrap().messages[0].key.clone();
    let shared: MessageKey = store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages[0].key.clone();
    pool.submit(Job::Apply { account: "g1".into(), op: Op::SetFlag { keys: vec![shared, own], flag: mailcraft_model::Flag::Seen, on: true } });
    eventually("the mail marked read in the shared mailbox", || server.data.lock().unwrap().shared[0].messages[0].read);
    eventually("the account's own read", || server.data.lock().unwrap().messages[0].read);
    until_idle(&pool, "g1");
}

/// Mail sent from the shared mailbox finds its copy in that mailbox's Sent Items (the account
/// looks there after the send; the server files it a moment later), not in the account's own.
#[test]
fn the_copies_of_mail_sent_from_the_shared_mailbox_come_in_from_its_sent_items() {
    let mut d = Data { file_late: true, ..Default::default() };
    {
        let inbox = d.folder("Inbox", None, Some("inbox"));
        d.deliver(&inbox, &mail("me@contoso.example", "Own0"), false, "2024-05-06T09:00:00Z");
    }
    {
        let s = d.shared("help@contoso.example");
        let inbox = s.folder("Inbox", None, Some("inbox"));
        s.deliver(&inbox, &mail("help@contoso.example", "Shared"), false, "2024-05-06T10:00:00Z");
        s.folder("Sent Items", None, Some("sentitems"));
    }
    let server = serve(d);
    let store = crate::fake::store("shared-graph-sent");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.opts.prefetch = 0;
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
    // The copy filed in the shared mailbox's Sent Items, not the account's own.
    eventually("the copy filed in the shared mailbox's Sent Items", || {
        server.data.lock().unwrap().shared[0].messages.iter().any(|m| m.raw == raw.as_bytes())
    });
    // And read in from there.
    eventually("the copy read in from the shared mailbox's Sent Items", || {
        store.load_folder("g1", "help@contoso.example/Sent Items").is_ok_and(|fs| fs.messages.iter().any(|m| m.subject == "From help"))
    });
    assert!(
        !store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages.iter().any(|m| m.subject == "From help"),
        "the copy read in from the wrong folder of the shared mailbox"
    );
}

/// Mail moved between the account's own mailbox and a shared one goes there: Graph moves (and
/// copies) within one mailbox only, so it's read in its own, filed in the other's folder with
/// its read state, and removed where it was. Asked for as a move, the server refused it (not
/// found there) and the mail stayed, while MailCraft showed it moved until the next sync. Both
/// ways: into the shared mailbox's Inbox, and deleted from it into the account's own Deleted
/// Items (where Delete puts mail of a shared mailbox, as on EWS).
#[test]
fn mail_moved_between_mailboxes_goes_there() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    d.folder("Deleted Items", None, Some("deleteditems"));
    d.deliver(&inbox, &mail("me@contoso.example", "Own"), true, "2024-05-06T09:00:00Z");
    {
        let s = d.shared("help@contoso.example");
        let inbox = s.folder("Inbox", None, Some("inbox"));
        s.deliver(&inbox, &mail("help@contoso.example", "Shared"), false, "2024-05-06T10:00:00Z");
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-move-between");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    for folder in ["INBOX", "help@contoso.example/Inbox"] {
        crate::graph::sync_folder(&c, &mut st, &store, "g1", folder, &opts).unwrap();
    }
    let key = |folder: &str| store.load_folder("g1", folder).unwrap().messages[0].key.clone();

    // The account's own mail into the shared mailbox's Inbox, read as it was.
    crate::graph::apply_remote(&c, &st, &Op::Move { keys: vec![key("INBOX")], to: "help@contoso.example/Inbox".into() }).unwrap();
    {
        let d = server.data.lock().unwrap();
        assert!(!d.messages.iter().any(|m| m.raw == mail("me@contoso.example", "Own")), "gone from the account's own Inbox");
        let there = d.shared[0].messages.iter().find(|m| m.raw == mail("me@contoso.example", "Own")).expect("in the shared mailbox");
        assert!(there.read, "read, as it was");
    }

    // The shared mailbox's mail deleted: into the account's own Deleted Items.
    crate::graph::apply_remote(&c, &st, &Op::Move { keys: vec![key("help@contoso.example/Inbox")], to: "Deleted Items".into() }).unwrap();
    let d = server.data.lock().unwrap();
    assert!(!d.shared[0].messages.iter().any(|m| m.raw == mail("help@contoso.example", "Shared")), "gone from the shared mailbox");
    let trash = d.resolve("deleteditems").unwrap();
    let there = d.messages.iter().find(|m| m.raw == mail("help@contoso.example", "Shared")).expect("in the account's own");
    assert_eq!(there.folder, trash);
    assert!(!there.read, "unread, as it was");
}

/// A shared mailbox's mail opened on a connection that hasn't listed the folders (the second
/// connection, which opens mail while the first is busy): read in that mailbox all the same.
/// The folders' mailboxes were known only from a listing, so it was asked for in the account's
/// own, where it isn't, and didn't open.
#[test]
fn shared_mail_opens_on_a_connection_that_listed_no_folders() {
    let (server, raw) = shared_server(1);
    let first = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    first.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&first, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-second-connection");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    crate::graph::sync_folder(&first, &mut st, &store, "g1", "help@contoso.example/Inbox", &opts).unwrap();
    let key = store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages[0].key.clone();
    let second = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    second.set_shared(&["help@contoso.example".to_string()]);
    let (got, _) = crate::graph::fetch_body(&second, &st, &store, &key, 0).unwrap();
    assert_eq!(got, raw);
    // Moved into the account's own Inbox from another such connection: it goes there too.
    let third = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    third.set_shared(&["help@contoso.example".to_string()]);
    crate::graph::apply_remote(&third, &st, &Op::Move { keys: vec![key], to: "INBOX".into() }).unwrap();
    let d = server.data.lock().unwrap();
    assert!(d.shared[0].messages.iter().all(|m| m.raw != raw), "gone from the shared mailbox");
    assert!(d.messages.iter().any(|m| m.raw == raw), "in the account's own");
}

/// A move between mailboxes that fails once its copy is filed (its read state not set there)
/// leaves the mail where it was, and only there: the copy filed is taken away again. It stayed,
/// so the mail was in both mailboxes, and the move asked for again filed another.
#[test]
fn a_move_between_mailboxes_that_fails_leaves_one_copy() {
    let (server, raw) = shared_server(0);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-move-fails");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    crate::graph::sync_folder(&c, &mut st, &store, "g1", "help@contoso.example/Inbox", &opts).unwrap();
    let key = store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages[0].key.clone();
    let copies = |server: &Server| {
        let d = server.data.lock().unwrap();
        (d.shared[0].messages.iter().filter(|m| m.raw == raw).count(), d.messages.iter().filter(|m| m.raw == raw).count())
    };
    let to_inbox = Op::Move { keys: vec![key], to: "INBOX".into() };
    server.data.lock().unwrap().unchangeable = true;
    assert!(crate::graph::apply_remote(&c, &st, &to_inbox).is_err(), "the move failed");
    assert_eq!(copies(&server), (1, 0), "where it was, and only there");
    // Asked for again, once the server takes it: moved, once.
    server.data.lock().unwrap().unchangeable = false;
    crate::graph::apply_remote(&c, &st, &to_inbox).unwrap();
    assert_eq!(copies(&server), (0, 1));
}

/// Two shared mailboxes: each one's folders say it's theirs, and its mail is read there. (The
/// fake gave both the same ids, so the second's folders were taken for the first's.)
#[test]
fn two_shared_mailboxes_keep_their_own_folders() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    for who in ["help@contoso.example", "sales@contoso.example"] {
        let s = d.shared(who);
        let inbox = s.folder("Inbox", None, Some("inbox"));
        s.deliver(&inbox, &mail(who, who), false, "2024-05-06T10:00:00Z");
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string(), "sales@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    let found = crate::graph::list_folders(&c, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-two");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    for who in ["help@contoso.example", "sales@contoso.example"] {
        for path in [who.to_string(), format!("{who}/Inbox")] {
            let f = found.iter().find(|f| f.path == path).unwrap_or_else(|| panic!("{path}: {found:?}"));
            assert_eq!(f.mailbox.as_deref(), Some(who), "{path}");
        }
        let inbox = format!("{who}/Inbox");
        crate::graph::sync_folder(&c, &mut st, &store, "g1", &inbox, &opts).unwrap();
        let key = store.load_folder("g1", &inbox).unwrap().messages[0].key.clone();
        let (raw, _) = crate::graph::fetch_body(&c, &st, &store, &key, 0).unwrap();
        assert_eq!(raw, mail(who, who), "{who}'s own mail");
    }
}

/// A shared mailbox whose folders couldn't be listed a moment (on a connection that listed
/// none) is listed again a while later, and its mail then read there: noted as listed, it was
/// asked for in the account's own mailbox until the connection was made again.
#[test]
fn a_shared_mailbox_not_listed_a_moment_is_listed_again() {
    let (server, raw) = shared_server(0);
    let first = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    first.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&first, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-listed-again");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    crate::graph::sync_folder(&first, &mut st, &store, "g1", "help@contoso.example/Inbox", &opts).unwrap();
    let key = store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages[0].key.clone();
    let second = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    second.set_shared(&["help@contoso.example".to_string()]);
    second.list_shared_again_after(std::time::Duration::ZERO);
    server.data.lock().unwrap().shared_down = true;
    assert!(crate::graph::fetch_body(&second, &st, &store, &key, 0).is_err(), "down");
    server.data.lock().unwrap().shared_down = false;
    let (got, _) = crate::graph::fetch_body(&second, &st, &store, &key, 0).unwrap();
    assert_eq!(got, raw);
}

/// The same when only its folders' listing failed, its well-known folders found: the top one
/// noted alone was taken for the mailbox listed, so it wasn't asked for again.
#[test]
fn a_shared_mailbox_whose_folders_were_not_listed_is_listed_again() {
    let (server, raw) = shared_server(0);
    let first = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    first.set_shared(&["help@contoso.example".to_string()]);
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&first, &mut st, "g1").unwrap();
    let store = crate::fake::store("shared-graph-folders-listed-again");
    let opts = crate::sync::SyncOptions { prefetch: 0, ..Default::default() };
    crate::graph::sync_folder(&first, &mut st, &store, "g1", "help@contoso.example/Inbox", &opts).unwrap();
    let key = store.load_folder("g1", "help@contoso.example/Inbox").unwrap().messages[0].key.clone();
    let second = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    second.set_shared(&["help@contoso.example".to_string()]);
    second.list_shared_again_after(std::time::Duration::ZERO);
    server.data.lock().unwrap().shared_lists_down = true;
    assert!(crate::graph::fetch_body(&second, &st, &store, &key, 0).is_err(), "its folders not listed");
    server.data.lock().unwrap().shared_lists_down = false;
    let (got, _) = crate::graph::fetch_body(&second, &st, &store, &key, 0).unwrap();
    assert_eq!(got, raw);
}

/// The fake files a sent copy kept for a shared mailbox even when it falls due while that
/// mailbox's requests fail ([`Data::shared_down`]): the server took the mail, so its copy is
/// filed all the same. It was dropped, and the copy never came.
#[test]
fn a_late_copy_for_a_shared_mailbox_down_a_moment_is_filed() {
    let mut d = Data { file_late: true, ..Default::default() };
    d.folder("Inbox", None, Some("inbox"));
    d.shared("help@contoso.example").folder("Sent Items", None, Some("sentitems"));
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string()]);
    let raw = "From: help@contoso.example\r\nTo: zoe@studio.example\r\nSubject: Late\r\n\r\nHello.\r\n";
    crate::graph::send(&c, raw.as_bytes(), Some("help@contoso.example"), &["zoe@studio.example".to_string()]).unwrap();
    server.data.lock().unwrap().shared_down = true;
    std::thread::sleep(std::time::Duration::from_millis(1100));
    // Due now: a request to the server files it.
    c.get("/me/mailFolders/inbox?$select=id").unwrap();
    server.data.lock().unwrap().shared_down = false;
    let d = server.data.lock().unwrap();
    assert_eq!(d.shared[0].messages.len(), 1, "its copy filed in the shared mailbox's Sent Items");
}

/// A shared mailbox the account can't open is said, with why, by the folder listing and by the
/// worker after it (for Account settings): it was only in the log, and the mailbox just never
/// came. One that opens isn't; the next listing says it again, or that none is refused.
#[test]
fn a_shared_mailbox_that_cant_be_opened_is_said() {
    let (server, _) = shared_server(0);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses(["me@contoso.example"]);
    c.set_shared(&["help@contoso.example".to_string(), "nobody@contoso.example".to_string()]);
    crate::graph::list_folders(&c, &mut crate::jmap::State::default(), "g1").unwrap();
    let refused = c.refused_shared();
    assert_eq!(refused.iter().map(|(a, _)| a.as_str()).collect::<Vec<_>>(), ["nobody@contoso.example"], "{refused:?}");
    assert!(!refused[0].1.is_empty(), "with why");
    // The account's worker says it.
    let store = crate::fake::store("shared-graph-refused");
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    let mut acc = account("g1", &server.base);
    acc.shared_mailboxes = vec!["help@contoso.example".to_string(), "nobody@contoso.example".to_string()];
    pool.submit(Job::Start { account: acc, password: Some(Secret(TOKEN.into())) });
    until(
        &pool,
        "the refused one said",
        |e| matches!(e, Event::SharedRefused { account, refused } if account == "g1" && refused.len() == 1 && refused[0].0 == "nobody@contoso.example"),
    );
    until_idle(&pool, "g1");
}
