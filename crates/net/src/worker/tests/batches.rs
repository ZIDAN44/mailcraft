//! Every message downloaded ahead (#448), a batch after another: what's asked meanwhile and new
//! mail go between two batches, Cancel ends them, and an account started again takes over from a
//! worker still at one.

use mailcraft_model::OFFLINE_ALL;
use mailcraft_model::job::Secret;

use super::*;
use crate::fake::{Hold, LetGo, State, serve_tcp};

const ALL: Job = Job::SetSync { messages: 0, offline: OFFLINE_ALL, offline_mb: 20 };

/// A pool downloading ten at a time, its account `a1` at rest, the Inbox empty.
fn at_rest(st: &Arc<Mutex<State>>, name: &str) -> (Pool, Store) {
    let store = crate::fake::store(name);
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.ahead_per_sync = 10;
    pool.submit(ALL);
    let account = AccountConfig { smtp: no_smtp(), ..imap_account("a1", serve_tcp(st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    crate::waiting::until_idle(&pool, "a1");
    (pool, store)
}

/// Thirty messages come, and the first batch of them held by the server.
fn first_batch_held(st: &Arc<Mutex<State>>, pool: &mut Pool) -> crate::fake::Holding {
    let (hold, holding) = Hold::on("BODY.PEEK[]");
    {
        let mut st = st.lock().unwrap();
        for i in 1..=30 {
            st.add("INBOX", &format!("Note {i}"), &[]);
        }
        st.log.clear();
        st.hold_on = Some(hold);
    }
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    holding.came();
    holding
}

fn downloaded(store: &Store) -> usize {
    store.load_folder("a1", "INBOX").unwrap().messages.iter().filter(|m| store.has_body(&m.key)).count()
}

/// Found in review: what was asked for while a batch came (here another folder) waited for the
/// next one too, a thousand messages or 200 MB later.
#[test]
fn what_is_asked_during_a_batch_goes_before_the_next() {
    let st = State::new();
    let (mut pool, store) = at_rest(&st, "batch-asked");
    let holding = first_batch_held(&st, &mut pool);
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "Archive".into() });
    holding.go(LetGo::Answer);
    crate::waiting::until_idle(&pool, "a1");
    assert_eq!(downloaded(&store), 30);
    let log = st.lock().unwrap().log.clone();
    let archive = log.iter().position(|l| l.contains("\"Archive\"")).expect("the folder asked for read");
    let batches: Vec<usize> = log.iter().enumerate().filter(|(_, l)| l.contains("BODY.PEEK[]")).map(|(i, _)| i).collect();
    assert_eq!(batches.len(), 3, "{log:#?}");
    assert!(batches[0] < archive && archive < batches[1], "{log:#?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found in review: Cancel stopped a Send / Receive, and the batches went on to the last message.
#[test]
fn cancel_ends_the_batches() {
    let st = State::new();
    let (mut pool, store) = at_rest(&st, "batch-cancel");
    let holding = first_batch_held(&st, &mut pool);
    pool.submit(Job::CancelTransfers { account: "a1".into() });
    holding.go(LetGo::Answer);
    crate::waiting::until_idle(&pool, "a1");
    assert_eq!(downloaded(&store), 10, "the batch under way alone");
    // Asked again, they go on.
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    crate::waiting::eventually("every message downloaded", || downloaded(&store) == 30);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A download of hours doesn't hold new mail back: the Inbox is looked at between two batches of
/// another folder once its look is due (the queue never empty, it was only after the last).
#[test]
fn new_mail_is_looked_for_between_batches() {
    let st = State::new();
    let store = crate::fake::store("batch-look");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let mut w = Worker::new(imap_account("a1", serve_tcp(&st)), Auth::shared("pw"), store.clone(), pool.sink.clone(), SyncOptions::default());
    w.connect().unwrap();
    assert!(w.relist());
    let listed = || store.load_folder("a1", "INBOX").map(|f| f.messages.len()).unwrap_or(0);
    st.lock().unwrap().add("INBOX", "Just in", &[]);
    w.looked = Some(Instant::now());
    w.go_on_ahead("Archive");
    assert_eq!(listed(), 0, "looked at just now");
    w.looked = None;
    w.go_on_ahead("Archive");
    assert_eq!(listed(), 1, "its look due");
}

/// An account started again (its size limit changed) while its worker before downloads a batch:
/// the old one kept its numbers over the new one's as it ended, and the next start gave the new
/// one's to other messages, which opened with another's text.
#[test]
fn a_worker_replaced_keeps_no_numbers_over_the_next() {
    use crate::fakes::fake_jmap::{Data, PASSWORD, USER, serve};
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let note = |n: u32| format!("From: Sam <sam@studio.example>\r\nSubject: Note {n}\r\nMessage-ID: <n{n}@x>\r\n\r\nHello\r\n");
    d.deliver(&inbox, note(1).as_bytes(), &[], "2024-05-01T10:00:00Z");
    let server = serve(d);
    let hold = Arc::new(crate::fakes::proxy::Hang::default());
    let jmap = Some(super::removed::held(&server.base, b"GET /download", &hold));
    let store = crate::fake::store("batch-replaced");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { id: "a1".into(), email: USER.into(), username: USER.into(), jmap, ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    crate::waiting::eventually("the download held", || hold.hung.load(Ordering::Relaxed));
    server.data.lock().unwrap().deliver(&inbox, note(2).as_bytes(), &[], "2024-05-02T10:00:00Z");
    pool.submit(Job::SetSync { messages: 1000, offline: 0, offline_mb: 20 });
    // The next worker's numbers are kept as its folder's list is, and it has no more to keep.
    let kept_both = || {
        let kept = crate::jmap::State::load(&store, "a1");
        let f = store.load_folder("a1", "INBOX").unwrap();
        (f.messages.len(), f.messages.iter().filter(|m| kept.id(m.key.uid).is_some()).count()) == (2, 2)
    };
    crate::waiting::eventually("the next worker to list both", || kept_both() && pool.idle("a1"));
    hold.closed.store(true, Ordering::Relaxed);
    crate::waiting::eventually("the worker before to end", || connect::ended::count(&store, "a1") == 1);
    assert!(kept_both(), "both still listed, their numbers kept");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found in review: a folder with more to download than a batch, waiting for its next, wasn't
/// said to be waiting while another folder's batch came.
#[test]
fn a_folder_between_two_batches_is_said_to_wait() {
    let st = State::new();
    let (mut pool, _store) = at_rest(&st, "batch-waiting");
    {
        let mut st = st.lock().unwrap();
        for i in 1..=30 {
            st.add("INBOX", &format!("Note {i}"), &[]);
            st.add("Archive", &format!("Kept {i}"), &[]);
        }
    }
    pool.submit(Job::SyncAll { account: "a1".into() });
    let second = |e: &Event| matches!(e, Event::Status { status: SyncStatus::Syncing { folder, progress: Some(p), .. }, .. } if folder == "INBOX" && p.downloaded >= 20);
    let seen = until(&pool, "the Inbox's second batch", second);
    let waiting = seen.iter().rev().find_map(|e| match e {
        Event::Status { status: SyncStatus::Syncing { waiting, .. }, .. } if second(e) => Some(waiting.clone()),
        _ => None,
    });
    assert_eq!(waiting, Some(vec!["Archive".to_string()]));
    pool.submit(Job::Remove { account: "a1".into() });
}
