//! Every message downloaded ahead (#448), a batch after another: what's asked meanwhile and new
//! mail go between two batches, Cancel ends them.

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
