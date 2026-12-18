//! Issue #357: a folder's list is shown as soon as it's read, before its newest messages are
//! downloaded (as many as 40 of up to 2 MB each: seconds for a new message on a slow server, and
//! minutes before a first sync showed a folder at all).

use std::time::Duration;

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, SyncStatus};

use super::*;
use crate::fake::{Hold, LetGo, State, serve_tcp};
use crate::waiting::until_within;

/// A new message in the Inbox is in the window's list while its source is still on its way, the
/// download held by the server; the folder is said again once the download fills its preview.
#[test]
fn a_new_message_shows_before_its_download() {
    let st = State::new();
    let store = crate::fake::store("listed-first");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.prefetch = 40;
    let account = AccountConfig { smtp: no_smtp(), ..imap_account("a1", serve_tcp(&st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // The next download of a whole message waits until the test lets it go.
    let (hold, holding) = Hold::on("BODY.PEEK[]");
    {
        let mut st = st.lock().unwrap();
        st.hold_on = Some(hold);
        st.add("INBOX", "Just in", &[]);
    }
    pool.submit(Job::SyncFolder { account: "a1".into(), folder: "INBOX".into() });
    holding.came();
    let inbox = |e: &Event| matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX");
    until_within(&pool, Duration::from_secs(10), "the Inbox said while its download is held", inbox);
    assert!(store.load_folder("a1", "INBOX").unwrap().messages.iter().any(|m| m.subject == "Just in"));
    holding.go(LetGo::Answer);
    until(&pool, "the Inbox said again, its download done", inbox);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Every message downloaded ahead, the folder shown as they come: a message read and one moved
/// while that goes on stay so in each list saved meanwhile. Those lists were the server's, read
/// before the changes: the one moved came back, and the one read showed unread, till the end.
#[test]
fn changes_waiting_stay_on_the_lists_saved_as_sources_come() {
    let st = State::new();
    for i in 1..=30 {
        st.lock().unwrap().add("INBOX", &format!("Note {i}"), &[]);
    }
    let store = crate::fake::store("listed-waiting");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.ahead_per_sync = 100;
    // The first download of whole messages waits till the changes are made.
    let (hold, holding) = Hold::on("BODY.PEEK[]");
    st.lock().unwrap().hold_on = Some(hold);
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    let account = AccountConfig { smtp: no_smtp(), ..imap_account("a1", serve_tcp(&st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    holding.came();
    let listed = store.load_folder("a1", "INBOX").unwrap();
    let (read, moved) = (listed.messages[29].key.clone(), listed.messages[28].key.clone());
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![read.clone()], flag: Flag::Seen, on: true } });
    pool.submit(Job::Apply { account: "a1".into(), op: Op::Move { keys: vec![moved.clone()], to: "Archive".into() } });
    let changed = || {
        let f = store.load_folder("a1", "INBOX").unwrap();
        (f.find(read.uid).is_some_and(|m| m.flags.seen), f.find(moved.uid).is_none())
    };
    crate::waiting::eventually("the changes made here", || changed() == (true, true));
    // The next download held too: what the first one's sources saved is what shows meanwhile.
    let (next, held) = Hold::on("BODY.PEEK[]");
    st.lock().unwrap().hold_on = Some(next);
    holding.go(LetGo::Answer);
    held.came();
    assert_eq!(changed(), (true, true), "read, and moved, in the list saved as sources came");
    held.go(LetGo::Answer);
    crate::waiting::until_idle(&pool, "a1");
    assert_eq!(changed(), (true, true), "and once they all have");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A folder emptied here while a batch of its sources is on its way: the list saved meanwhile is
/// empty, and the sources that came go with their messages (they stayed, in no list, the changes
/// put back at the end finding no message to take out).
#[test]
fn sources_of_a_folder_emptied_meanwhile_go_with_it() {
    let st = State::new();
    for i in 1..=30 {
        st.lock().unwrap().add("INBOX", &format!("Note {i}"), &[]);
    }
    let store = crate::fake::store("listed-emptied");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.opts.ahead_per_sync = 100;
    let (hold, holding) = Hold::on("BODY.PEEK[]");
    st.lock().unwrap().hold_on = Some(hold);
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    let account = AccountConfig { smtp: no_smtp(), ..imap_account("a1", serve_tcp(&st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    holding.came();
    let keys: Vec<MessageKey> = store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.clone()).collect();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::EmptyFolder { path: "INBOX".into() } });
    crate::waiting::eventually("the Inbox emptied here", || store.load_folder("a1", "INBOX").unwrap().messages.is_empty());
    holding.go(LetGo::Answer);
    crate::waiting::until_idle(&pool, "a1");
    let left: Vec<u32> = keys.iter().filter(|k| store.has_body(k)).map(|k| k.uid).collect();
    assert!(left.is_empty(), "sources with no message: {left:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// The same with the sync failing after its last save (the unread count refused): the sources
/// of the folder emptied here go all the same, as soon as the list is saved without them (they
/// were to go once the whole sync had ended well, and stayed for good).
#[test]
fn sources_of_a_folder_emptied_go_though_the_sync_then_fails() {
    let st = State::new();
    for i in 1..=5 {
        st.lock().unwrap().add("INBOX", &format!("Note {i}"), &[]);
    }
    let store = crate::fake::store("listed-emptied-failed");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let (hold, holding) = Hold::on("BODY.PEEK[]");
    st.lock().unwrap().hold_on = Some(hold);
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    let account = AccountConfig { smtp: no_smtp(), ..imap_account("a1", serve_tcp(&st)) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    holding.came();
    let keys: Vec<MessageKey> = store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.key.clone()).collect();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::EmptyFolder { path: "INBOX".into() } });
    crate::waiting::eventually("the Inbox emptied here", || store.load_folder("a1", "INBOX").unwrap().messages.is_empty());
    // The one batch is the last: after its save, the unread count is refused.
    st.lock().unwrap().refuse_on = Some("UNSEEN");
    holding.go(LetGo::Answer);
    crate::waiting::until_idle(&pool, "a1");
    let left: Vec<u32> = keys.iter().filter(|k| store.has_body(k)).map(|k| k.uid).collect();
    assert!(left.is_empty(), "sources with no message: {left:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found in review: Show more on a folder whose list was left whole for its next downloads ahead
/// (the next sync to list only the newest) listed only the newest: the older messages asked for
/// never came. A wider window lists the folder again.
#[test]
fn show_more_lists_a_folder_left_for_its_downloads_again() {
    use crate::fakes::fake_graph::{Data, TOKEN, account, serve};
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 1..=2500 {
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Note {n}\r\nMessage-ID: <n{n}@x>\r\n\r\nHello\r\n");
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-05-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
    }
    let server = serve(d);
    let store = crate::fake::store("show-more-after-batch");
    let pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let opts = SyncOptions { window: 1000, prefetch: 0, ..SyncOptions::default() };
    let mut w = Worker::new(account("a1", &server.base), Auth::shared(TOKEN), store.clone(), pool.sink.clone(), opts);
    w.connect().unwrap();
    assert!(w.relist());
    w.sync_one("INBOX");
    let listed = || store.load_folder("a1", "INBOX").map(|f| f.messages.len()).unwrap_or(0);
    assert_eq!(listed(), 1000);
    // A batch of downloads ahead left the list, whole for its window, for the next.
    w.ahead_only.insert("INBOX".into(), 1000);
    w.handle(Job::MoreMail { account: "a1".into(), folder: "INBOX".into(), more: 1500 });
    assert_eq!(listed(), 2500, "the older messages asked for listed");
}
