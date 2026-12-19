//! An account moved to Microsoft Graph under its id: what its IMAP connection still says or keeps
//! isn't the account's any more, and the drafts it kept are filed in Graph's Drafts.

use super::*;
use crate::fakes::fake_graph::{Data, TOKEN, account, serve};

fn online(account: &str) -> Event {
    Event::Status { account: account.into(), status: SyncStatus::Online { at: 1 } }
}

/// The IMAP connection at work as the account moved: its folders, its status and the failure it
/// ends with are said to no one, and it's still told of mail that went.
#[test]
fn an_account_moved_hears_nothing_of_the_one_it_was() {
    let st = crate::fake::State::new();
    let (hold, holding) = crate::fake::Hold::on("SELECT \"INBOX\"");
    st.lock().unwrap().add("INBOX", "m1", &[]);
    st.lock().unwrap().hold_on = Some(hold);
    let port = crate::fake::serve_tcp(&st);
    let store = crate::fake::store("lives-moved");
    let mut pool = Pool::new(store, Arc::new(MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account("a1", port), password: Some(Secret("pw".into())) });
    holding.came();
    let (old, other) = (pool.sink_of("a1"), pool.sink_of("a2"));
    pool.submit(Job::StartOver { account: "a1".into() });
    let now = pool.sink_of("a1");
    // Said before the move and not taken yet, and after it: neither is this account's.
    holding.go(crate::fake::LetGo::Answer);
    eventually("the old connection to end", || Arc::strong_count(&pool.filing) == 1);
    old.emit(online("a1"));
    old.emit(Event::Sent { account: "a1".into(), id: 7 });
    let failed = |id, error: &str| Event::SendFailed { account: "a1".into(), id, error: error.into() };
    let queued = |id| Event::Queued { account: "a1".into(), id, error: "offline".into(), kind: Default::default() };
    // Not sent, the session has the only copy of it. Waiting in the Outbox, it's there when the
    // Outbox went along, and not sent when it went with the account.
    old.emit(failed(8, "refused"));
    pool.store.outbox_add("a1", &mailcraft_store::OutboxItem { id: 9, ..Default::default() }, b"Subject: kept\r\n\r\n").unwrap();
    old.emit(queued(9));
    old.emit(queued(10));
    other.emit(online("a2"));
    now.emit(online("a1"));
    let of_mail =
        |e: &Event| matches!(e, Event::Status { .. } | Event::Folders { .. } | Event::Sent { .. } | Event::SendFailed { .. } | Event::Queued { .. });
    let said: Vec<Event> = pool.poll().into_iter().filter(of_mail).collect();
    let sent = Event::Sent { account: "a1".into(), id: 7 };
    let want = [sent, failed(8, "refused"), queued(9), failed(10, "offline"), online("a2"), online("a1")];
    assert_eq!(format!("{said:?}"), format!("{want:?}"));
}

/// A token renewed, or a sign-in finished in the browser, for the account as it was isn't kept
/// for the one it is.
#[test]
fn an_account_moved_is_not_signed_in_as_the_one_it_was() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut pool = Pool::new(crate::fake::store("lives-keychain"), creds.clone());
    let acc = imap_account("a1", 1);
    let old = pool.sink_of("a1");
    assert_eq!(old.while_on(|| creds.set(&acc, "first")), Some(Ok(())));
    // The connection as it was, its password given and not kept yet.
    let mut w = Worker::new(acc.clone(), Auth::shared("old"), pool.store.clone(), old.clone(), SyncOptions::default());
    w.creds = Some(creds.clone());
    w.keychain = Some(Some("old".into()));
    pool.submit(Job::StartOver { account: "a1".into() });
    assert_eq!(creds.get(&acc), None, "taken out as it moved");
    assert!(w.settle_password());
    assert_eq!(old.while_on(|| creds.set(&acc, "old")), None);
    assert_eq!(creds.get(&acc), None);
    assert_eq!(pool.sink_of("a1").while_on(|| creds.set(&acc, "new")), Some(Ok(())));
    assert_eq!(creds.get(&acc).as_deref(), Some("new"));
}

/// A keychain asking the user before it writes a password given (macOS), or reads that of the
/// account `asks`, till `answered`.
struct Asking {
    kept: MemoryCredentials,
    asks: Mutex<mpsc::Sender<()>>,
    answered: Mutex<mpsc::Receiver<()>>,
}

impl Asking {
    fn ask(&self) {
        let _ = self.asks.lock().unwrap().send(());
        let _ = self.answered.lock().unwrap().recv_timeout(Duration::from_secs(20));
    }
}

impl Credentials for Asking {
    fn get(&self, account: &AccountConfig) -> Option<String> {
        if account.id == "asks" {
            self.ask();
        }
        self.kept.get(account)
    }
    fn set(&self, account: &AccountConfig, password: &str) -> std::result::Result<(), String> {
        if password == "asks first" {
            self.ask();
        }
        self.kept.set(account, password)
    }
    fn delete(&self, account: &AccountConfig) {
        self.kept.delete(account);
    }
    fn get_smtp(&self, account: &AccountConfig) -> Option<String> {
        self.kept.get_smtp(account)
    }
    fn set_smtp(&self, account: &AccountConfig, password: &str) -> std::result::Result<(), String> {
        self.kept.set_smtp(account, password)
    }
    fn delete_smtp(&self, account: &AccountConfig) {
        self.kept.delete_smtp(account);
    }
}

/// Found in the thirty-second review: an account moved or removed as the keychain asked about
/// its password waited for the answer on the window's thread, which drew nothing till then. The
/// password is taken out once it's written, and before the account's new sign-in is.
#[test]
fn an_account_moved_while_the_keychain_asks_waits_for_no_answer() {
    for starts_over in [true, false] {
        let ((asks, asked), (answer, answered)) = (mpsc::channel(), mpsc::channel());
        let creds = Arc::new(Asking { kept: MemoryCredentials::default(), asks: Mutex::new(asks), answered: Mutex::new(answered) });
        let mut pool = Pool::new(crate::fake::store("lives-asking"), creds.clone());
        let acc = imap_account("a1", 1);
        let (old, c, a) = (pool.sink_of("a1"), creds.clone(), acc.clone());
        let writing = std::thread::spawn(move || old.while_on(|| c.set(&a, "asks first")));
        asked.recv_timeout(Duration::from_secs(20)).unwrap();
        let account = String::from("a1");
        pool.submit(if starts_over { Job::StartOver { account } } else { Job::Remove { account } });
        assert!(!writing.is_finished(), "not waited for");
        // The new sign-in, kept after: the answer comes once it's waiting.
        let (now, c, a) = (pool.sink_of("a1"), creds.clone(), acc.clone());
        let (begun, begins) = mpsc::channel();
        let signing_in = std::thread::spawn(move || {
            begun.send(()).unwrap();
            now.while_on(|| (c.get(&a), c.set(&a, "new")))
        });
        begins.recv().unwrap();
        answer.send(()).unwrap();
        assert_eq!(writing.join().unwrap(), Some(Ok(())));
        assert_eq!(signing_in.join().unwrap(), Some((None, Ok(()))), "the old password gone first");
        assert_eq!(creds.get(&acc).as_deref(), Some("new"), "and the new one kept");
    }
}

/// A message handed to a connection as it stops is answered: kept in the Outbox, or not sent
/// when the account went with it (found in the thirty-second review: said nothing of, one closed
/// while it was being sent was lost).
#[test]
fn a_message_left_to_a_connection_that_stops_is_answered() {
    for moved in [false, true] {
        let store = crate::fake::store("lives-left");
        let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
        let mut w = Worker::new(imap_account("a1", 1), Auth::shared("pw"), store.clone(), pool.sink_of("a1"), SyncOptions::default());
        let (tx, rx) = mpsc::channel();
        let raw = b"From: a@x.example\r\nTo: bo@x.example\r\nSubject: Reel\r\n\r\nhi\r\n".to_vec();
        let (account, from, recipients) = ("a1".to_string(), "a@x.example".to_string(), vec!["bo@x.example".to_string()]);
        tx.send(Job::Send { account, id: 7, raw, from, recipients, sent_folder: None }).unwrap();
        drop(tx);
        if moved {
            store.remove_account("a1").unwrap();
            pool.submit(Job::StartOver { account: "a1".into() });
        }
        w.keep_unsaved_drafts(&rx);
        let said: Vec<Event> = pool.poll().into_iter().filter(|e| matches!(e, Event::Queued { .. } | Event::SendFailed { .. })).collect();
        let answered = match said.as_slice() {
            [Event::Queued { id: 7, .. }] => "waits",
            [Event::SendFailed { id: 7, error, .. }] if error.contains("stopped first") => "not sent",
            _ => panic!("{moved}: {said:?}"),
        };
        assert_eq!((answered, store.outbox("a1").len()), if moved { ("not sent", 0) } else { ("waits", 1) });
    }
}

fn a_message(account: &str, id: u64) -> Job {
    let raw = b"From: a@x.example\r\nTo: bo@x.example\r\nSubject: Reel\r\n\r\nhi\r\n".to_vec();
    Job::Send { account: account.into(), id, raw, from: "a@x.example".into(), recipients: vec!["bo@x.example".into()], sent_folder: None }
}

/// Found in the thirty-third review: mail sent while the keychain was asking for the account's
/// password was dropped, unsaid, when it had none to give (or the account moved meanwhile). It
/// waits in the Outbox, or is said not sent when that went with the account. Likewise when the
/// account's connection has ended.
#[test]
fn mail_sent_while_the_keychain_has_no_password_is_answered() {
    for moved in [false, true] {
        let ((asks, asked), (answer, answered)) = (mpsc::channel(), mpsc::channel());
        let creds = Asking { kept: MemoryCredentials::default(), asks: Mutex::new(asks), answered: Mutex::new(answered) };
        let store = crate::fake::store("lives-no-password");
        let mut pool = Pool::new(store.clone(), Arc::new(creds));
        pool.submit(Job::Start { account: imap_account("asks", 1), password: None });
        asked.recv_timeout(Duration::from_secs(20)).unwrap();
        pool.submit(a_message("asks", 7));
        // On the main connection's queue, as one handed over by the second is.
        pool.workers["asks"].tx.send(a_message("asks", 8)).unwrap();
        if moved {
            store.remove_account("asks").unwrap();
            pool.submit(Job::StartOver { account: "asks".into() });
        }
        answer.send(()).unwrap();
        let mut said = Vec::new();
        eventually("both answered", || {
            said.extend(pool.poll().into_iter().filter_map(|e| match e {
                Event::Queued { id, .. } => Some((id, "waits")),
                Event::SendFailed { id, .. } => Some((id, "not sent")),
                _ => None,
            }));
            said.len() >= 2
        });
        said.sort_unstable();
        let how = if moved { "not sent" } else { "waits" };
        assert_eq!((said, store.outbox("asks").len()), (vec![(7, how), (8, how)], if moved { 0 } else { 2 }));
    }
    let store = crate::fake::store("lives-ended");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.submit(Job::Start { account: imap_account("a1", 1), password: Some(Secret("pw".into())) });
    let h = pool.workers.get_mut("a1").unwrap();
    (h.quick, h.tx) = (None, mpsc::channel().0);
    pool.submit(a_message("a1", 7));
    assert!(pool.poll().iter().any(|e| matches!(e, Event::Queued { id: 7, .. })));
    assert_eq!(store.outbox("a1").len(), 1);
}

/// Found in the thirty-third review: the connection the account had made what waited for its
/// new one: here, a change of Microsoft Graph's, made on the IMAP server and taken off the list.
#[test]
fn a_change_for_the_new_connection_is_left_to_it() {
    let st = crate::fake::State::new();
    st.lock().unwrap().add("INBOX", "m1", &[]);
    let port = crate::fake::serve_tcp(&st);
    for moved in [true, false] {
        let store = crate::fake::store("lives-changes");
        let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
        let mut w = Worker::new(imap_account("a1", port), Auth::shared("pw"), store.clone(), pool.sink.clone(), SyncOptions::default());
        w.connect().unwrap();
        if moved {
            store.remove_account("a1").unwrap();
        }
        store.add_op("a1", Op::CreateFolder { path: "Reels".into() }).unwrap();
        w.replay();
        let made = st.lock().unwrap().mailbox("Reels").is_some();
        assert_eq!((made, store.load_ops("a1").unwrap().len()), if moved { (false, 1) } else { (true, 0) });
    }
}

/// A draft kept while the account was on IMAP goes in Graph's Drafts at the first connection,
/// before its folders were ever listed here, whatever its language names that folder.
#[test]
fn a_draft_kept_over_imap_is_filed_in_graphs_drafts() {
    for name in ["Drafts", "Entw\u{fc}rfe"] {
        let mut d = Data::default();
        d.folder("Inbox", None, Some("inbox"));
        let drafts = d.folder(name, None, Some("drafts"));
        let server = serve(d);
        let store = crate::fake::store("lives-drafts");
        let raw = b"From: me@contoso.example\r\nSubject: Storyboard\r\nMessage-ID: <s1@contoso.example>\r\n\r\nPage one.\r\n".to_vec();
        keep_draft(&store, "g1", "Drafts", None, raw, false, &Order::default()).unwrap();
        let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
        pool.submit(Job::Start { account: account("g1", &server.base), password: Some(Secret(TOKEN.into())) });
        let said =
            events_until(&pool, "its first sync", |said| said.iter().any(|e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. })));
        let failed: Vec<&Event> = said.iter().filter(|e| matches!(e, Event::DraftNotice { .. } | Event::Notice { .. })).collect();
        assert!(store.kept_draft_ids("g1").is_empty(), "{name}: {failed:?}");
        let there = server.data.lock().unwrap().messages.iter().filter(|m| m.folder == drafts && m.draft).count();
        assert_eq!(there, 1, "{name}");
    }
}
