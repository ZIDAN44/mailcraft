//! Changes to a server account's mail, made in the cache on the pool's own thread: off the
//! caller's, in the order they were made, and dropped for an account removed.

use super::*;

/// A read mark (or any change to a server account's mail) is made in the cache on the pool's
/// own thread, not the caller's (the window's: on a folder of ten thousand messages it read and
/// wrote the whole list there, every Down that opened one); said changed once it's on disk.
#[test]
fn a_change_is_made_off_the_callers_thread() {
    let s = indexed_mail(3);
    let mut pool = Pool::new(s.clone(), Arc::new(MemoryCredentials::default()));
    // The thread each event is said on: the change's own are said where it's made.
    let said_on: Arc<Mutex<Vec<Option<String>>>> = Arc::default();
    let on = said_on.clone();
    pool.set_waker(Arc::new(move || on.lock().unwrap().push(std::thread::current().name().map(str::to_string))));
    let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 7, uid: 2 };
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: true } });
    until(&pool, "the Inbox changed", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX"));
    assert!(s.load_folder("a1", "INBOX").unwrap().messages.iter().any(|m| m.key.uid == 2 && m.flags.seen));
    assert_eq!(s.load_ops("a1").unwrap().len(), 1, "queued for the server");
    let me = std::thread::current().name().map(str::to_string);
    // The waker runs just after the event is sent: it may come a moment after it.
    let made_there = || said_on.lock().unwrap().iter().any(|t| t.as_deref() == Some("mail-edits"));
    eventually("the change's thread said", made_there);
    let on = said_on.lock().unwrap().clone();
    assert!(on.iter().any(|t| t.as_deref() == Some("mail-edits")), "{on:?}");
    assert!(!on.contains(&me), "made on the caller's thread: {on:?}");
}

/// Changes made in a row are made in that order, and are all on disk once the pool has shut
/// down (the app closing right after a read mark keeps it).
#[test]
fn changes_keep_their_order_and_outlive_the_pool() {
    let s = indexed_mail(3);
    let mut pool = Pool::new(s.clone(), Arc::new(MemoryCredentials::default()));
    let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 7, uid: 1 };
    for i in 0..41 {
        pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key.clone()], flag: Flag::Seen, on: i % 2 == 0 } });
        pool.submit(Job::Apply { account: "a1".into(), op: Op::SetKeyword { keys: vec![key.clone()], keyword: "$label1".into(), on: i % 2 == 1 } });
    }
    // As the app closes: the changes on disk before the data files are sealed.
    pool.shutdown();
    let st = s.load_folder("a1", "INBOX").unwrap();
    let m = st.messages.iter().find(|m| m.key.uid == 1).unwrap();
    assert!(m.flags.seen, "the last of them, read, wins");
    assert!(!m.flags.keywords.iter().any(|k| k == "$label1"));
    assert_eq!(s.load_ops("a1").unwrap().len(), 82);
}

/// An account removed while changes to its mail wait on the pool's thread: its files go at
/// once, on the window's thread, and the changes queued before aren't made after, which wrote
/// its folder and its queue for the server back.
#[test]
fn changes_waiting_for_a_removed_account_are_dropped() {
    let s = indexed_mail(2000);
    let mut pool = Pool::new(s.clone(), Arc::new(MemoryCredentials::default()));
    for uid in 1..=2000 {
        let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 7, uid };
        pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: true } });
    }
    s.delete_account("a1").unwrap();
    pool.submit(Job::Remove { account: "a1".into() });
    pool.shutdown();
    assert_eq!(s.account_size("a1"), 0, "nothing of it written back");
    assert!(s.load_ops("a1").unwrap_or_default().is_empty());
    // Added again under the same id: its changes are made.
    fill(&s, 3);
    let mut pool = Pool::new(s.clone(), Arc::new(MemoryCredentials::default()));
    let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 7, uid: 2 };
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: true } });
    pool.shutdown();
    assert!(s.load_folder("a1", "INBOX").unwrap().messages.iter().any(|m| m.key.uid == 2 && m.flags.seen));
}

/// A change the cache can't take is said, and its folder said changed all the same: the window
/// shows it already, and reads the folder again to show what's really kept.
#[test]
fn a_change_the_cache_cant_take_is_said_and_read_again() {
    let s = Store::failing();
    fill(&s, 2);
    s.fail(Some("state.json"), None);
    let mut pool = Pool::new(s.clone(), Arc::new(MemoryCredentials::default()));
    let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: 7, uid: 1 };
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key], flag: Flag::Seen, on: true } });
    let seen = until(&pool, "the Inbox changed", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX"));
    assert!(matches!(seen.as_slice(), [.., Event::Notice { .. }, Event::FolderChanged { .. }]), "{seen:?}");
    s.fail(None, None);
    assert!(s.load_ops("a1").unwrap().is_empty(), "nothing queued that the cache doesn't have");
}

/// Test failure under load, and what it brought to light: a read mark made as a sync of its
/// folder went was lost from the cache. The sync read the folder before the mark, wrote it back
/// with the server's flags after it, and put back the changes queued by then; the mark was made
/// in the cache first and queued second, so one queued just after that missed both, and the
/// message showed unread again until the next sync. (A full test run looked at the Inbox every
/// 300 ms then: the end-to-end test's mark was gone just after it was said made.) Each change
/// is queued before it's made in the cache now: a sync that writes over it puts it back.
#[test]
fn a_mark_made_as_its_folder_syncs_is_kept() {
    let st = crate::fake::State::new();
    st.lock().unwrap().add("INBOX", "hello", &[]);
    let id = "marked-mid-sync";
    let store = crate::fake::store(id);
    crate::fakes::fake_dav::looked_for_today(&store, id);
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { smtp: no_smtp(), ..imap_account(id, crate::fake::serve_tcp(&st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    crate::waiting::until_idle(&pool, id);
    let key = store.load_folder(id, "INBOX").unwrap().messages[0].key.clone();
    // The Inbox's sync held at its SELECT, the folder read from the cache by then.
    let (hold, holding) = crate::fake::Hold::on("SELECT \"INBOX\"");
    st.lock().unwrap().hold_on = Some(hold);
    pool.submit(Job::SyncFolder { account: id.into(), folder: "INBOX".into() });
    holding.came();
    // The mark made, and held between its two writes until the sync is done.
    let (came, at_mark) = mpsc::channel();
    let (go, let_go) = mpsc::channel::<()>();
    let hold_mark = move || {
        let _ = came.send(());
        let _ = let_go.recv_timeout(crate::waiting::DEADLINE);
    };
    crate::worker::edits::BETWEEN_WRITES.lock().unwrap().push((id.into(), Box::new(hold_mark)));
    pool.submit(Job::Apply { account: id.into(), op: Op::SetFlag { keys: vec![key.clone()], flag: Flag::Seen, on: true } });
    assert!(at_mark.recv_timeout(crate::waiting::DEADLINE).is_ok(), "the mark never came between its writes");
    holding.go(crate::fake::LetGo::Answer);
    crate::waiting::until_idle(&pool, id);
    go.send(()).unwrap();
    // Sent to the server once made: the cache has it by then.
    eventually("the mark on the server", || st.lock().unwrap().mailbox("INBOX").unwrap().msgs[0].flags.iter().any(|f| f == "\\Seen"));
    let read = store.load_folder(id, "INBOX").unwrap().find(key.uid).is_some_and(|m| m.flags.seen);
    assert!(read, "the mark kept in the cache");
    pool.submit(Job::Remove { account: id.into() });
}
