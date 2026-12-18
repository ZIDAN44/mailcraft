//! Issue #460: a Microsoft 365 account's new mail doesn't wait for a long full sync: it's looked
//! for between the folders, as an Exchange account's has been since #145.

use mailcraft_store::Store;

use super::*;

/// How often these tests' accounts look for new mail.
const LOOK: Duration = Duration::from_millis(150);

fn subjects(store: &Store, account: &str, folder: &str) -> Vec<String> {
    store.load_folder(account, folder).map(|f| f.messages.iter().map(|m| m.subject.clone()).collect()).unwrap_or_default()
}

/// A full sync longer than the look's time (nine folders, each listed slowly) looks at the
/// Inbox between its folders when the look is due: mail that came after it read the Inbox is
/// there before it ends (it waited for the whole sync, fifteen minutes on a big mailbox).
#[test]
fn a_long_full_sync_doesnt_hold_new_mail_up() {
    let id = "graph-long";
    crate::worker::POLL_FOR.lock().unwrap().push((id.into(), LOOK));
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 0..8 {
        d.folder(&format!("Old {n}"), None, None);
    }
    let server = serve(d);
    let store = crate::fake::store(id);
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account(id, &server.base), password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    server.data.lock().unwrap().mail_slow = Some(LOOK * 2);
    pool.submit(Job::SyncAll { account: id.into() });
    // The Inbox read, the rest of the folders to go: mail comes.
    until(&pool, "a folder past the Inbox", |e| matches!(e, Event::Status { status: SyncStatus::Syncing { folder, .. }, .. } if folder != "INBOX"));
    server.data.lock().unwrap().deliver(&inbox, &mail("During the full sync", "during"), false, "2026-12-11T10:00:00Z");
    until(&pool, "the full sync done", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let inbox_now = subjects(&store, id, "INBOX");
    assert!(inbox_now.iter().any(|s| s == "During the full sync"), "read before the full sync ended: {inbox_now:?}");
}
