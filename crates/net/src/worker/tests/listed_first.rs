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
