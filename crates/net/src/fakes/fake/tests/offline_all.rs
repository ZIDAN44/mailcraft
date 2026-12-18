//! Every message kept offline (File › Options › Mail's All): a big folder's sources come a
//! thousand at a time, the folder synced again for the next ones, and a size cap keeps big ones
//! for when they're opened. Ten at a time here ([`SyncOptions::ahead_per_sync`]), so the tests
//! wait on tens of messages, not thousands.

use super::*;

fn folder_of(st: &Arc<Mutex<State>>, n: u32, big: &[u32]) {
    let mut s = st.lock().unwrap();
    for i in 1..=n {
        let body = if big.contains(&i) { "x".repeat(3 << 20) } else { format!("body {i}") };
        s.add_raw("INBOX", format!("Subject: Message {i}\r\nMessage-ID: <o{i}@x>\r\n\r\n{body}\r\n").into_bytes());
    }
}

fn kept(store: &Store) -> usize {
    store.load_folder("a1", "INBOX").unwrap().messages.iter().filter(|m| store.has_body(&m.key)).count()
}

/// Every message ahead, `per_sync` at a time.
fn all(per_sync: usize) -> SyncOptions {
    SyncOptions { window: usize::MAX, ahead_per_sync: per_sync, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20)
}

/// All: one sync downloads a batch and says there are more; the next ones download the rest,
/// and the last says it's done (no sync again for nothing).
#[test]
fn every_message_comes_a_batch_at_a_time() {
    let st = State::new();
    folder_of(&st, 25, &[]);
    let store = store("offline-all");
    let mut c = login(&st);
    let opts = all(10);
    let first = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((first.fetched, first.more_ahead), (10, true));
    let second = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((second.fetched, second.more_ahead), (10, true));
    let third = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((third.fetched, third.more_ahead), (5, false));
    assert_eq!(kept(&store), 25, "every message here");
    let after = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((after.fetched, after.more_ahead), (0, false));
}

/// A thousand at a time unless told otherwise.
#[test]
fn a_sync_takes_a_thousand_to_start() {
    assert_eq!(SyncOptions::default().ahead_per_sync, mailcraft_jmap::PREFETCH_PER_SYNC);
    assert_eq!((mailcraft_jmap::PREFETCH_PER_SYNC, SyncOptions::default().shown_every()), (1000, 100));
}

/// The size cap: a message past it waits to be opened, at any count; 0 is any size.
#[test]
fn a_message_past_the_size_cap_waits_to_be_opened() {
    let st = State::new();
    folder_of(&st, 5, &[2, 4]);
    let store = store("offline-size");
    let mut c = login(&st);
    let capped = SyncOptions { window: usize::MAX, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 2);
    assert_eq!(sync_folder(&mut c, &store, "a1", "INBOX", &capped).unwrap().fetched, 3, "two of 3 MB past 2 MB");
    let any = SyncOptions { window: usize::MAX, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 0);
    assert_eq!(sync_folder(&mut c, &store, "a1", "INBOX", &any).unwrap().fetched, 2, "any size");
    assert_eq!(kept(&store), 5);
}

/// The worker goes on by itself: a folder with more than a batch to download is synced again
/// at once, after what's waiting, till every message is here (not a batch every quarter hour).
/// Over IDLE, which waits on the Inbox with nothing else to do.
#[test]
fn the_worker_downloads_every_batch_in_turn() {
    use mailcraft_model::job::Secret;
    let st = State::new();
    st.lock().unwrap().caps = "IMAP4rev1 UIDPLUS MOVE CONDSTORE ENABLE QUOTA IDLE";
    folder_of(&st, 25, &[]);
    let port = serve_tcp(&st);
    let store = store("offline-worker");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.opts.ahead_per_sync = 10;
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    crate::waiting::until_idle(&pool, "a1");
    assert_eq!(kept(&store), 25, "every message downloaded");
    let fetches = st.lock().unwrap().log.iter().filter(|l| l.contains("BODY.PEEK[]")).count();
    assert!(fetches >= 3, "a batch at a time: {fetches}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// What comes is shown as it comes: the folder's list before any source, then every tenth of a
/// batch (each time saved, so the list read then has them), not once at the end.
#[test]
fn downloads_ahead_are_shown_as_they_come() {
    let st = State::new();
    folder_of(&st, 45, &[]);
    let store = store("offline-shown");
    let mut c = login(&st);
    let opts = all(100);
    let listed = crate::sync::list_folder_as(&mut c, &store, "a1", "INBOX", &opts, 0).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 45, "the list saved before any source");
    let mut seen = Vec::new();
    crate::sync::finish_folder_as(&mut c, &store, "a1", "INBOX", listed, &opts, 0, &mut || seen.push(kept(&store))).unwrap();
    assert_eq!(seen, [10, 20, 30, 40], "shown as they came");
    assert_eq!(kept(&store), 45);
}

/// A hostile server answering a download ahead with other messages than those asked: none of
/// them is taken, nothing asked came, and the folder isn't synced again for more (it was, a
/// batch after another, forever).
#[test]
fn a_server_sending_other_messages_ends_the_batches() {
    let st = State::new();
    folder_of(&st, 25, &[]);
    st.lock().unwrap().bodies_of_others = true;
    let store = store("offline-others");
    let mut c = login(&st);
    for _ in 0..2 {
        let r = sync_folder(&mut c, &store, "a1", "INBOX", &all(10)).unwrap();
        assert_eq!((r.fetched, r.more_ahead), (0, false));
    }
    assert_eq!(kept(&store), 0, "nothing taken that wasn't asked for");
}

/// One sync stops downloading ahead at its bytes' cap (20 GB in one sync was a thousand
/// messages of 20 MB, which a message opened waited behind): the folder is synced again for the
/// rest, after what's waiting.
#[test]
fn a_sync_stops_at_its_bytes_and_the_next_goes_on() {
    let st = State::new();
    folder_of(&st, 5, &[]);
    let store = store("offline-bytes");
    let mut c = login(&st);
    // Room for less than one message: one a sync (a chunk of ten was asked, far past it), the one
    // past it still coming.
    let opts = SyncOptions { ahead_bytes_per_sync: 1, ..all(100) };
    let fetched: Vec<(usize, bool)> =
        (0..6).map(|_| sync_folder(&mut c, &store, "a1", "INBOX", &opts).map(|r| (r.fetched, r.more_ahead)).unwrap()).collect();
    assert_eq!(fetched, [(1, true), (1, true), (1, true), (1, true), (1, false), (0, false)]);
    assert_eq!(SyncOptions::default().ahead_bytes_per_sync, 200 << 20, "200 MB to start");
}

/// How far a sync has come, as said to its [`Midway`](crate::sync::Midway).
#[derive(Default)]
struct Said(Vec<(u32, u32, u32, u32)>);

impl crate::sync::Midway for Said {
    fn waiting(&mut self, _: &mut mailcraft_store::FolderState) {}
    fn saved(&mut self) {}
    fn shown(&mut self) {}
    fn progress(&mut self, p: mailcraft_model::SyncProgress) {
        self.0.push((p.listed, p.total, p.downloaded, p.ahead));
    }
}

/// How far a sync has come is said as it goes: once the list is saved, then as the downloads
/// ahead are shown.
#[test]
fn a_syncs_progress_is_said_as_it_goes() {
    let st = State::new();
    folder_of(&st, 45, &[]);
    let store = store("offline-progress");
    let mut c = login(&st);
    let opts = all(100);
    let listed = crate::sync::list_folder_as(&mut c, &store, "a1", "INBOX", &opts, 0).unwrap();
    let mut said = Said::default();
    crate::sync::finish_folder_as(&mut c, &store, "a1", "INBOX", listed, &opts, 0, &mut said).unwrap();
    let each = |n| (45, 45, n, 45);
    assert_eq!(said.0, [each(0), each(10), each(20), each(30), each(40)], "listed, then as they were shown");
}

/// A folder keeping its newest 20 of 45 is listed whole at 20: its progress says so, and the
/// activity bar follows the downloads, not a listing that never ends.
#[test]
fn a_folder_listed_up_to_its_window_is_listed_whole() {
    let st = State::new();
    folder_of(&st, 45, &[]);
    let store = store("offline-progress-window");
    let mut c = login(&st);
    let opts = SyncOptions { window: 20, ..all(100) };
    let listed = crate::sync::list_folder_as(&mut c, &store, "a1", "INBOX", &opts, 0).unwrap();
    let mut said = Said::default();
    crate::sync::finish_folder_as(&mut c, &store, "a1", "INBOX", listed, &opts, 0, &mut said).unwrap();
    let each = |n| (20, 20, n, 20);
    assert_eq!(said.0, [each(0), each(10), each(20)], "20 of 20 listed");
}

/// Found in review: messages downloaded and then taken out by changes made here meanwhile (put
/// back over the list before each save) were still counted in how far the sync had come.
#[test]
fn messages_taken_out_meanwhile_leave_the_count() {
    #[derive(Default)]
    struct TakesOut(Vec<u32>, bool);
    impl crate::sync::Midway for TakesOut {
        fn waiting(&mut self, fs: &mut mailcraft_store::FolderState) {
            // After the first ten came, five of the list are taken out here.
            if !self.1 && self.0.len() == 1 {
                self.1 = true;
                fs.messages.drain(..5);
            }
        }
        fn saved(&mut self) {}
        fn shown(&mut self) {}
        fn progress(&mut self, p: mailcraft_model::SyncProgress) {
            self.0.push(p.listed);
        }
    }
    let st = State::new();
    folder_of(&st, 45, &[]);
    let store = store("offline-progress-taken-out");
    let mut c = login(&st);
    let opts = all(100);
    let listed = crate::sync::list_folder_as(&mut c, &store, "a1", "INBOX", &opts, 0).unwrap();
    let mut said = TakesOut::default();
    crate::sync::finish_folder_as(&mut c, &store, "a1", "INBOX", listed, &opts, 0, &mut said).unwrap();
    assert_eq!(said.0.first(), Some(&45));
    assert!(said.0.iter().skip(1).all(|n| *n == 40), "counted without the five: {:?}", said.0);
}
