//! The online archive: listed as a mailbox of the account's own address beside its folders, its
//! Deleted Items its bin, its messages read there; an account without one has none.

use mailcraft_model::job::Secret;
use mailcraft_model::{Event, FolderRole, Job, SyncStatus};

use super::*;
use crate::waiting::{eventually, until};

#[test]
fn the_online_archive_is_listed_and_read() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.deliver(&inbox, &mail("Own", "o1"), false, "2026-10-19T08:00:00Z");
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    let old = d.folder("Inbox", Some(&root), None, "IPF.Note");
    let year = d.folder("2019", Some(&old), None, "IPF.Note");
    d.folder("Deleted Items", None, Some("deleteditems"), "IPF.Note");
    d.folder("Deleted Items", Some(&root), Some("archivedeleteditems"), "IPF.Note");
    let kept = mail("Kept for years", "a1");
    d.deliver(&year, &kept, true, "2019-03-04T08:00:00Z");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let store = crate::fake::store("ews-archive");
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    let top = "Online Archive - riley@contoso.example";
    assert!(paths.contains(&"INBOX"), "{paths:?}");
    assert!(paths.contains(&top), "{paths:?}");
    assert!(paths.contains(&format!("{top}/Inbox").as_str()), "{paths:?}");
    let deep = format!("{top}/Inbox/2019");
    assert!(paths.contains(&deep.as_str()), "{paths:?}");
    // Its folders aren't also among the mailbox's own.
    assert_eq!(paths.iter().filter(|p| p.ends_with("/2019") || **p == "2019").count(), 1, "{paths:?}");
    // They're a mailbox of the account's own address, its Deleted Items the bin there; the
    // account's own folders are in no other mailbox.
    let of = |p: &str| folders.iter().find(|f| f.path == p).unwrap();
    let me = Some("riley@contoso.example".to_string());
    assert_eq!(of(top).mailbox, me);
    assert_eq!(of(&deep).mailbox, me);
    assert_eq!(of(&deep).mailbox_role, FolderRole::Other);
    let bin = of(&format!("{top}/Deleted Items"));
    assert_eq!((bin.mailbox.clone(), bin.mailbox_role), (me.clone(), FolderRole::Trash));
    assert_eq!(of("INBOX").mailbox, None);
    assert_eq!(folders.iter().filter(|f| f.role == FolderRole::Trash).map(|f| f.path.as_str()).collect::<Vec<_>>(), ["Deleted Items"]);
    crate::ews::sync_folder(&c, &mut st, &store, "a1", &deep, &crate::sync::SyncOptions::default()).unwrap();
    let fs = store.load_folder("a1", &deep).unwrap();
    assert_eq!(fs.messages.len(), 1);
    store.remove_body(&fs.messages[0].key);
    assert_eq!(&crate::ews::fetch_body(&c, &st, &store, &fs.messages[0].key, 0).unwrap().0, &kept);
}

#[test]
fn an_account_without_an_archive_has_none() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    assert!(folders.iter().all(|f| !f.path.starts_with("Online Archive")), "{:?}", folders.iter().map(|f| &f.path).collect::<Vec<_>>());
}

/// A folder of the account's own named as the archive's would be: the archive's is named apart,
/// so their paths, and what's done to one of them, stay apart.
#[test]
fn the_archive_isnt_named_as_a_folder_of_the_account() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let own = d.folder("Online Archive - riley@contoso.example", None, None, "IPF.Note");
    d.folder("Keep", Some(&own), None, "IPF.Note");
    // The numbered names taken too, as far as (99): the next free one, past what was tried
    // before.
    for n in 2..100 {
        d.folder(&format!("Online Archive - riley@contoso.example ({n})"), None, None, "IPF.Note");
    }
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    d.folder("Keep", Some(&root), None, "IPF.Note");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    let folders = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let paths: Vec<(&str, bool)> = folders.iter().map(|f| (f.path.as_str(), f.mailbox.is_some())).collect();
    assert!(paths.contains(&("Online Archive - riley@contoso.example/Keep", false)), "{paths:?}");
    assert!(paths.contains(&("Online Archive - riley@contoso.example (100)/Keep", true)), "{paths:?}");
}

const TOP: &str = "Online Archive - riley@contoso.example";

/// A mailbox with mail in its Inbox and an online archive with a message in its folder Old: the
/// server's data, and the archive's root.
fn with_archive() -> (Data, String) {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.deliver(&inbox, &mail("Own", "o1"), false, "2026-10-19T08:00:00Z");
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    d.folder("Deleted Items", Some(&root), Some("archivedeleteditems"), "IPF.Note");
    let old = d.folder("Old", Some(&root), None, "IPF.Note");
    d.deliver(&old, &mail("Kept for years", "a1"), true, "2019-03-04T08:00:00Z");
    (d, root)
}

/// The connection lost as the archive is listed, the mailbox itself out of reach: the listing
/// fails as a whole, so the folders listed before stay.
#[test]
fn the_connection_lost_at_the_archive_fails_the_listing() {
    let (mut d, _) = with_archive();
    d.lost_at_archive = true;
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    assert!(crate::ews::list_folders(&c, &mut crate::jmap::State::default(), "a1").is_err());
}

/// The archive alone out of reach, or its server busy for now: the mailbox is listed, and the
/// archive's folders stay as they were, ids and all. An answer that there's none has them gone.
#[test]
fn an_archive_that_cant_be_read_keeps_its_folders() {
    let (d, _) = with_archive();
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let mut st = crate::jmap::State::default();
    let before = crate::ews::list_folders(&c, &mut st, "a1").unwrap();
    let ids = st.mailboxes.clone();
    assert!(ids.contains_key(&format!("{TOP}/Old")) && !c.archive_unread());
    let set = |out: bool, error: Option<&str>| {
        let mut d = server.data.lock().unwrap();
        (d.archive_unreachable, d.archive_error) = (out, error.map(str::to_string));
    };
    for (out, error) in [(true, None), (false, Some("ErrorServerBusy")), (false, Some("ErrorMailboxStoreUnavailable"))] {
        set(out, error);
        let now = crate::ews::list_folders_after(&c, &mut st, "a1", &before).unwrap();
        assert!(c.archive_unread(), "{error:?}");
        let (mut was, mut is): (Vec<_>, Vec<_>) = (
            before.iter().map(|f| (&f.path, &f.mailbox, f.mailbox_role)).collect(),
            now.iter().map(|f| (&f.path, &f.mailbox, f.mailbox_role)).collect(),
        );
        was.sort_by_key(|f| f.0);
        is.sort_by_key(|f| f.0);
        assert_eq!(was, is, "{error:?}");
        assert_eq!(st.mailboxes, ids, "{error:?}");
    }
    // Never listed before: nothing to keep.
    let first = crate::ews::list_folders(&c, &mut crate::jmap::State::default(), "a1").unwrap();
    assert!(first.iter().all(|f| f.mailbox.is_none()));
    // A folder of the account's own named as the archive since: it's that one, by its own id.
    let own = server.data.lock().unwrap().folder(TOP, None, None, "IPF.Note");
    let (mut named, mut had) = (crate::jmap::State::default(), before.clone());
    named.mailboxes = ids.clone();
    had.retain(|f| f.mailbox.is_some());
    set(true, None);
    let now = crate::ews::list_folders_after(&c, &mut named, "a1", &had).unwrap();
    assert!(named.mailboxes[TOP] == own && now.iter().filter(|f| f.path == TOP).count() == 1);
    server.data.lock().unwrap().folders.retain(|f| f.id != own);
    set(false, Some("ErrorArchiveMailboxNotEnabled"));
    let gone = crate::ews::list_folders_after(&c, &mut st, "a1", &before).unwrap();
    assert!(!c.archive_unread() && gone.iter().all(|f| f.mailbox.is_none()), "turned off");
    set(false, None);
    assert_eq!(crate::ews::list_folders(&c, &mut st, "a1").unwrap().len(), before.len(), "there again");
}

/// The account's worker at `server`, on a store of its own.
fn worker(server: &Server, store: &mailcraft_store::Store) -> crate::worker::Pool {
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    let account = super::super::account("a1", &server.url);
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    pool
}

fn kept(store: &mailcraft_store::Store, path: &str) -> usize {
    store.load_folder("a1", path).map(|f| f.messages.len()).unwrap_or(0)
}

fn online(pool: &crate::worker::Pool) {
    until(pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
}

/// An archive out of reach from the first: the account's mail comes all the same (its listing
/// failed as a whole, and no mail came at all).
#[test]
fn mail_comes_with_the_archive_out_of_reach() {
    let (mut d, _) = with_archive();
    d.archive_unreachable = true;
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-out")).unwrap();
    let pool = worker(&server, &store);
    online(&pool);
    assert_eq!(kept(&store, "INBOX"), 1);
}

/// An archive that can't be read once its mail is here: kept, over a restart too, with the
/// account's new mail coming meanwhile; read again once it can be.
#[test]
fn the_archives_mail_is_kept_while_it_cant_be_read() {
    let (d, _) = with_archive();
    let inbox = d.folders.iter().find(|f| f.known.as_deref() == Some("inbox")).unwrap().id.clone();
    let old_id = d.folders.iter().find(|f| f.name == "Old").unwrap().id.clone();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-kept")).unwrap();
    let old = format!("{TOP}/Old");
    let mut pool = worker(&server, &store);
    online(&pool);
    assert_eq!(kept(&store, &old), 1);
    let deliver = |folder: &str, id: &str| {
        server.data.lock().unwrap().deliver(folder, &mail(id, id), false, "2026-10-20T08:00:00Z");
    };
    let shown = || store.load_folders("a1").unwrap().iter().any(|f| f.path == old && f.mailbox.is_some());
    server.data.lock().unwrap().archive_error = Some("ErrorMailboxStoreUnavailable".into());
    deliver(&inbox, "o2");
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the second message", || kept(&store, "INBOX") == 2);
    online(&pool);
    assert!(shown() && kept(&store, &old) == 1);
    drop(pool);
    // Started again with it out of reach.
    {
        let mut d = server.data.lock().unwrap();
        (d.archive_error, d.archive_unreachable) = (None, true);
    }
    deliver(&inbox, "o3");
    deliver(&old_id, "a2");
    let mut pool = worker(&server, &store);
    eventually("the third message", || kept(&store, "INBOX") == 3);
    online(&pool);
    assert!(shown() && kept(&store, &old) == 1);
    server.data.lock().unwrap().archive_unreachable = false;
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the archive's new message", || kept(&store, &old) == 2);
}

/// The archive lost after the folders are listed, as one of its folders is opened: the account
/// stays online, and the rest of it is synced.
#[test]
fn the_archive_lost_at_a_folder_leaves_the_account_online() {
    let (d, _) = with_archive();
    let inbox = d.folders.iter().find(|f| f.known.as_deref() == Some("inbox")).unwrap().id.clone();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-lost")).unwrap();
    let old = format!("{TOP}/Old");
    let mut pool = worker(&server, &store);
    online(&pool);
    {
        let mut d = server.data.lock().unwrap();
        d.archive_unreachable = true;
        d.deliver(&inbox, &mail("o2", "o2"), false, "2026-10-20T08:00:00Z");
    }
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: old.clone() });
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    let mut failed = None;
    until(&pool, "the Inbox's mail", |e| {
        if let Event::Status { status: s @ (SyncStatus::Error { .. } | SyncStatus::NeedsPassword { .. } | SyncStatus::Connecting), .. } = e {
            failed = Some(format!("{s:?}"));
        }
        matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX")
    });
    assert_eq!(failed, None);
    assert_eq!((kept(&store, "INBOX"), kept(&store, &old)), (2, 1));
}

/// A message opened in the archive, and the archive searched, while it's out of reach: that's said
/// of them, and the account stays online.
#[test]
fn reading_and_searching_an_archive_out_of_reach_leave_the_account_online() {
    let (d, _) = with_archive();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-read")).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 1000, offline: 0, offline_mb: 20 });
    pool.submit(Job::Start { account: super::super::account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    online(&pool);
    let old = format!("{TOP}/Old");
    let key = store.load_folder("a1", &old).unwrap().messages[0].key.clone();
    assert!(store.read_body(&key).is_none());
    server.data.lock().unwrap().archive_unreachable = true;
    let mut failed = None;
    let mut no_failure = |e: &Event| {
        if let Event::Status { status: s @ (SyncStatus::Error { .. } | SyncStatus::NeedsPassword { .. }), .. } = e {
            failed = Some(format!("{s:?}"));
        }
    };
    pool.submit(Job::SearchServer { account: "a1".into(), folders: vec![old, "INBOX".into()], query: "Own".into(), search: 1 });
    let mut found = 0;
    until(&pool, "the search's end", |e| {
        no_failure(e);
        if let Event::ServerSearched { keys, .. } = e {
            found += keys.len();
        }
        matches!(e, Event::ServerSearched { done: true, .. })
    });
    pool.submit(Job::FetchBody { key });
    until(&pool, "the message's failure", |e| {
        no_failure(e);
        matches!(e, Event::BodyFailed { .. })
    });
    // What follows the failure is said by the next answer.
    pool.submit(Job::SearchServer { account: "a1".into(), folders: Vec::new(), query: "Own".into(), search: 2 });
    until(&pool, "the next answer", |e| {
        no_failure(e);
        matches!(e, Event::ServerSearched { done: true, .. })
    });
    assert_eq!((failed, found), (None, 1));
}

/// Changes made in the archive while it's out of reach wait for it: the account stays online, its
/// own changes and mail go on, over a restart too, and they're made once it's back.
#[test]
fn changes_in_the_archive_wait_for_it_alone() {
    let (d, _) = with_archive();
    let inbox = d.folders.iter().find(|f| f.known.as_deref() == Some("inbox")).unwrap().id.clone();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-ops")).unwrap();
    let (old, new) = (format!("{TOP}/Old"), format!("{TOP}/Older"));
    let mut pool = worker(&server, &store);
    online(&pool);
    let key = |path: &str| store.load_folder("a1", path).unwrap().messages[0].key.clone();
    let there = |subject: &str| {
        let d = server.data.lock().unwrap();
        d.items.iter().find(|i| String::from_utf8_lossy(&i.raw).contains(subject)).map(|i| i.read)
    };
    let waiting = || store.load_ops("a1").unwrap().len();
    server.data.lock().unwrap().archive_unreachable = true;
    let change = |pool: &mut crate::worker::Pool, op: Op| {
        pool.submit(Job::Apply { account: "a1".into(), op });
    };
    change(&mut pool, Op::SetFlag { keys: vec![key(&old)], flag: Flag::Seen, on: false });
    change(&mut pool, Op::RenameFolder { from: old.clone(), to: new.clone() });
    change(&mut pool, Op::SetFlag { keys: vec![key("INBOX")], flag: Flag::Seen, on: true });
    eventually("the Inbox's change", || there("Own") == Some(true));
    eventually("the two left", || waiting() == 2);
    assert_eq!(there("Kept for years"), Some(true));
    drop(pool);
    server.data.lock().unwrap().deliver(&inbox, &mail("o2", "o2"), false, "2026-10-20T08:00:00Z");
    let mut pool = worker(&server, &store);
    eventually("the new message", || kept(&store, "INBOX") == 2);
    online(&pool);
    assert_eq!((waiting(), kept(&store, &new)), (2, 1));
    server.data.lock().unwrap().archive_unreachable = false;
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the archive's changes", || waiting() == 0);
    assert_eq!(there("Kept for years"), Some(false));
    assert!(server.data.lock().unwrap().folders.iter().any(|f| f.name == "Older"));
    eventually("listed as renamed", || store.load_folders("a1").unwrap().iter().any(|f| f.path == new) && kept(&store, &new) == 1);
}

/// Changes of one message in the archive wait in the order they were made, with one of the
/// account's between them that goes ahead: made the other way round, the message was left as the
/// first had it.
#[test]
fn changes_waiting_for_the_archive_keep_their_order() {
    let (d, _) = with_archive();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-order")).unwrap();
    let old = format!("{TOP}/Old");
    let mut pool = worker(&server, &store);
    online(&pool);
    let key = |path: &str| store.load_folder("a1", path).unwrap().messages[0].key.clone();
    let read = |subject: &str| {
        let d = server.data.lock().unwrap();
        d.items.iter().find(|i| String::from_utf8_lossy(&i.raw).contains(subject)).map(|i| i.read)
    };
    let waiting = || store.load_ops("a1").unwrap();
    server.data.lock().unwrap().archive_unreachable = true;
    let seen = |path: &str, on: bool| Op::SetFlag { keys: vec![key(path)], flag: Flag::Seen, on };
    let (first, between, last) = (seen(&old, true), seen("INBOX", true), seen(&old, false));
    store.save_ops("a1", &[first.clone(), between, last.clone()]).unwrap();
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the account's change", || read("Own") == Some(true) && waiting().len() == 2);
    assert_eq!(waiting(), [first, last]);
    online(&pool);
    server.data.lock().unwrap().archive_unreachable = false;
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the archive's changes", || waiting().is_empty());
    assert_eq!(read("Kept for years"), Some(false));
}

/// A message moved to the archive while it's out of reach, then its folder emptied: the emptying
/// waits for the move, which would have nothing left to move. Another folder's change doesn't wait,
/// and a change of messages here and there holds back a later one of the same message alone.
#[test]
fn a_change_doesnt_go_ahead_of_one_it_would_undo() {
    let (mut d, _) = with_archive();
    let inbox = d.folders.iter().find(|f| f.known.as_deref() == Some("inbox")).unwrap().id.clone();
    let kept_in = d.folder("Kept", None, None, "IPF.Note");
    let other = d.folder("Other", None, None, "IPF.Note");
    d.deliver(&kept_in, &mail("Both", "k1"), false, "2026-10-19T08:00:00Z");
    d.deliver(&other, &mail("Apart", "p1"), false, "2026-10-19T08:00:00Z");
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-after")).unwrap();
    let old = format!("{TOP}/Old");
    let mut pool = worker(&server, &store);
    online(&pool);
    let key = |path: &str| store.load_folder("a1", path).unwrap().messages[0].key.clone();
    let of = |subject: &str| {
        let d = server.data.lock().unwrap();
        d.items.iter().find(|i| String::from_utf8_lossy(&i.raw).contains(subject)).map(|i| (i.folder.clone(), i.read))
    };
    server.data.lock().unwrap().archive_unreachable = true;
    let seen = |keys: Vec<mailcraft_model::MessageKey>, on: bool| Op::SetFlag { keys, flag: Flag::Seen, on };
    let ops = [
        Op::Move { keys: vec![key("INBOX")], to: old.clone() },
        seen(vec![key("Kept"), key(&old)], true),
        Op::EmptyFolder { path: "INBOX".into() },
        seen(vec![key("Kept")], false),
        seen(vec![key("Other")], true),
    ];
    store.save_ops("a1", &ops).unwrap();
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the other folder's change", || of("Apart").is_some_and(|(_, read)| read));
    online(&pool);
    assert_eq!(store.load_ops("a1").unwrap(), ops[..4]);
    assert_eq!(of("Own").map(|(f, _)| f), Some(inbox.clone()));
    server.data.lock().unwrap().archive_unreachable = false;
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the changes", || store.load_ops("a1").unwrap().is_empty());
    assert!(of("Own").is_some_and(|(f, _)| f != inbox), "moved, not deleted");
    assert_eq!(of("Both").map(|(_, read)| read), Some(false));
}

/// More of an archive's folder asked for with the account not connected, every message kept: the
/// archive's own newest thousand and those, not every message it has once connected.
#[test]
fn more_of_the_archive_asked_for_offline_isnt_all_of_it() {
    let (d, _) = with_archive();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-more")).unwrap();
    let old = format!("{TOP}/Old");
    let pool = worker(&server, &store);
    online(&pool);
    drop(pool);
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 0 });
    // Nothing answers there.
    pool.submit(Job::Start { account: super::super::account("a1", "http://127.0.0.1:1/EWS/Exchange.asmx"), password: Some(Secret(PASSWORD.into())) });
    pool.submit(Job::MoreMail { account: "a1".into(), folder: old.clone(), more: 500 });
    let window = || store.load_account_doc::<std::collections::BTreeMap<String, usize>>("a1", "windows.json").ok().and_then(|w| w.get(&old).copied());
    eventually("the folder's window", || window().is_some());
    assert_eq!(window(), Some(crate::sync::SyncOptions::default().window + 500));
}

/// The archive's server answers that it can't for now (its database is down) as a change is made
/// there: the change waits, as with one out of reach, and isn't dropped as refused.
#[test]
fn a_change_the_archive_cant_make_for_now_waits() {
    let (d, _) = with_archive();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-busy")).unwrap();
    let old = format!("{TOP}/Old");
    let mut pool = worker(&server, &store);
    online(&pool);
    let key = store.load_folder("a1", &old).unwrap().messages[0].key.clone();
    let error = |e: Option<&str>| server.data.lock().unwrap().archive_error = e.map(str::to_string);
    error(Some("ErrorMailboxStoreUnavailable"));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: false } });
    // Said by the next answer: the change has been tried by then. The archive, searched alone and
    // not asked, isn't said to have found nothing.
    pool.submit(Job::SearchServer { account: "a1".into(), folders: vec![old], query: "Kept".into(), search: 1 });
    let (mut refused, mut said) = (false, None);
    until(&pool, "the search's end", |e| {
        refused |= matches!(e, Event::OpFailed { .. });
        if let Event::ServerSearched { done: true, error, .. } = e {
            said = error.clone();
        }
        matches!(e, Event::ServerSearched { done: true, .. })
    });
    assert!(!refused && store.load_ops("a1").unwrap().len() == 1);
    assert!(said.is_some(), "the archive wasn't searched");
    error(None);
    pool.submit(Job::SyncAll { account: "a1".into() });
    eventually("the archive's change", || store.load_ops("a1").unwrap().is_empty());
    let d = server.data.lock().unwrap();
    assert!(d.items.iter().any(|i| String::from_utf8_lossy(&i.raw).contains("Kept for years") && !i.read));
}

/// A message of the archive the server fails on each time, the archive itself answering: its change
/// is refused and said so, as one in the account's own mail is. Waiting for good, it held up every
/// later change there.
#[test]
fn a_change_refused_with_the_archive_answering_doesnt_wait() {
    let (d, _) = with_archive();
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-refused")).unwrap();
    let mut pool = worker(&server, &store);
    online(&pool);
    let key = store.load_folder("a1", &format!("{TOP}/Old")).unwrap().messages[0].key.clone();
    server.data.lock().unwrap().archive_item_error = Some("ErrorInternalServerError".into());
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: false } });
    until(&pool, "the change refused", |e| matches!(e, Event::OpFailed { .. }));
    assert!(store.load_ops("a1").unwrap().is_empty());
}

/// An Inbox refused isn't one that answers: what failed isn't put down to the archive alone.
#[test]
fn an_inbox_refused_isnt_an_answer() {
    let server = serve(Data::default());
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    assert!(!c.answers());
    server.data.lock().unwrap().folder("Inbox", None, Some("inbox"), "IPF.Note");
    assert!(c.answers());
}

/// An address with a slash, which a folder's path writes another way: a folder of the account's
/// own named as that path is still told from the archive.
#[test]
fn the_archive_is_named_apart_as_paths_are_written() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let own = d.folder("Online Archive - riley∕ops@contoso.example", None, None, "IPF.Note");
    d.folder("Keep", Some(&own), None, "IPF.Note");
    let root = d.folder("Top of Information Store", None, Some("archivemsgfolderroot"), "IPF.Note");
    d.folder("Keep", Some(&root), None, "IPF.Note");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley/ops@contoso.example").unwrap();
    let folders = crate::ews::list_folders(&c, &mut crate::jmap::State::default(), "a1").unwrap();
    let tops: std::collections::BTreeSet<(&str, bool)> =
        folders.iter().filter(|f| f.path.ends_with("Keep")).map(|f| (f.path.split('/').next().unwrap(), f.mailbox.is_some())).collect();
    let names: std::collections::BTreeSet<&str> = tops.iter().map(|(n, _)| n.split('~').next().unwrap()).collect();
    assert!(tops.len() == 2 && names.len() == 2, "{tops:?}");
}

/// Every message kept, and downloaded ahead, is the mailbox's: the archive keeps what it does
/// with the settings unchanged (its newest thousand, forty of them downloaded).
#[test]
fn keeping_every_message_isnt_for_the_archive() {
    let (mut d, root) = with_archive();
    let inbox = d.folders.iter().find(|f| f.known.as_deref() == Some("inbox")).unwrap().id.clone();
    let big = d.folder("Big", Some(&root), None, "IPF.Note");
    for i in 0..45 {
        for f in [&inbox, &big] {
            let id = format!("{f}-{i}");
            d.deliver(f, &mail(&id, &id), true, "2026-10-20T08:00:00Z");
        }
    }
    let server = serve(d);
    let store = mailcraft_store::Store::open(crate::data_files::scratch::scratch("ews-archive-all")).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 0 });
    pool.submit(Job::Start { account: super::super::account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    online(&pool);
    let bodies = |path: &str| {
        let list = store.load_folder("a1", path).unwrap().messages;
        (list.len(), list.iter().filter(|m| store.read_body(&m.key).is_some()).count())
    };
    eventually("the Inbox's", || bodies("INBOX") == (46, 46));
    eventually("the archive's", || bodies(&format!("{TOP}/Big")) == (45, 40));
}
