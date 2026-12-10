//! Every message kept offline (File › Options › Mail's All): a big folder's sources come a
//! thousand at a time, the folder synced again for the next ones, and a size cap keeps big ones
//! for when they're opened.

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

/// All: one sync downloads a thousand and says there are more; the next ones download the rest,
/// and the last says it's done (no sync again for nothing).
#[test]
fn every_message_comes_a_thousand_at_a_time() {
    let st = State::new();
    folder_of(&st, 2500, &[]);
    let store = store("offline-all");
    let mut c = login(&st);
    let opts = SyncOptions { window: usize::MAX, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20);
    let first = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((first.fetched, first.more_ahead), (1000, true));
    let second = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((second.fetched, second.more_ahead), (1000, true));
    let third = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((third.fetched, third.more_ahead), (500, false));
    assert_eq!(kept(&store), 2500, "every message here");
    let after = sync_folder(&mut c, &store, "a1", "INBOX", &opts).unwrap();
    assert_eq!((after.fetched, after.more_ahead), (0, false));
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

/// The worker goes on by itself: a folder with more than a thousand to download is synced again
/// at once, after what's waiting, till every message is here (not a thousand every quarter hour).
/// Over IDLE, which waits on the Inbox with nothing else to do.
#[test]
fn the_worker_downloads_every_thousand_in_turn() {
    use mailcraft_model::job::Secret;
    let st = State::new();
    st.lock().unwrap().caps = "IMAP4rev1 UIDPLUS MOVE CONDSTORE ENABLE QUOTA IDLE";
    folder_of(&st, 2500, &[]);
    let port = serve_tcp(&st);
    let store = store("offline-worker");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    pool.submit(Job::Start { account: imap_account(port, 1), password: Some(Secret("pw".into())) });
    events_until(&pool, "every message downloaded", |_| kept(&store) == 2500);
    let fetches = st.lock().unwrap().log.iter().filter(|l| l.contains("BODY.PEEK[]")).count();
    assert!(fetches > 0);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// What comes is shown as it comes: the folder's list before any source, then about every hundred
/// sources (each time saved, so the list read then has them), not once at the end.
#[test]
fn downloads_ahead_are_shown_every_hundred() {
    let st = State::new();
    folder_of(&st, 450, &[]);
    let store = store("offline-shown");
    let mut c = login(&st);
    let opts = SyncOptions { window: usize::MAX, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20);
    let listed = crate::sync::list_folder_as(&mut c, &store, "a1", "INBOX", &opts, 0).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 450, "the list saved before any source");
    let mut seen = Vec::new();
    crate::sync::finish_folder_as(&mut c, &store, "a1", "INBOX", listed, &opts, 0, &mut || seen.push(kept(&store))).unwrap();
    assert_eq!(seen, [100, 200, 300, 400], "shown as they came");
    assert_eq!(kept(&store), 450);
}
