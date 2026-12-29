//! Issue #57: what's filed in a POP account's folders shows at once. Those folders are only on
//! this computer, so nothing reads them again by itself.

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, Flags, Security, ServerConfig, SyncStatus};

use super::*;

const MAIL: &[u8] = b"From: me@pop.example\r\nTo: ana@pop.example\r\nSubject: Hi\r\nMessage-ID: <s@x>\r\n\r\nhi\r\n";

fn changed(e: &Event, name: &str) -> bool {
    matches!(e, Event::FolderChanged { folder, .. } if folder == name)
}

/// A folder that has mail already is the case that went wrong: the first message in an empty one
/// always showed.
#[test]
fn a_copy_filed_in_a_folder_with_mail_shows_at_once() {
    let server = crate::pop::fake::serve(Vec::new());
    let (smtp_port, smtp) = crate::smtp::tests::serve_once();
    let store = crate::fake::store("pop-filed");
    crate::fakes::fake_dav::looked_for_today(&store, "p1");
    for folder in ["Sent Items", "Drafts"] {
        crate::pop::file_locally(&store, "p1", folder, MAIL, Flags { seen: true, ..Default::default() }, 1).unwrap();
    }
    let mut pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    let account =
        AccountConfig { smtp: ServerConfig { host: "127.0.0.1".into(), port: smtp_port, security: Security::None }, ..pop_account(server.port) };
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));

    let recipients = vec!["ana@pop.example".to_string()];
    pool.submit(Job::Send {
        account: "p1".into(),
        id: 1,
        raw: MAIL.to_vec(),
        from: "me@pop.example".into(),
        recipients,
        sent_folder: Some("Sent Items".into()),
    });
    until(&pool, "Sent Items said to have changed", |e| changed(e, "Sent Items"));
    assert!(smtp.join().unwrap().contains("RCPT TO:<ana@pop.example>"));
    assert_eq!(store.load_folder("p1", "Sent Items").unwrap().messages.len(), 2, "on disk before it's said");

    pool.submit(Job::SaveDraft { account: "p1".into(), raw: MAIL.to_vec(), folder: "Drafts".into(), replaces: None });
    until(&pool, "Drafts said to have changed", |e| changed(e, "Drafts"));
    assert_eq!(store.load_folder("p1", "Drafts").unwrap().messages.len(), 2, "on disk before it's said");
    pool.submit(Job::Remove { account: "p1".into() });
}

/// Issue #581: Gmail files what it sends in its own Sent, which an account whose mail comes in
/// with POP, or from another server, never shows: mail sent through Gmail wasn't in Sent Items.
/// Its copy is kept there.
#[test]
fn mail_sent_through_gmail_is_kept_where_gmails_folders_arent_shown() {
    let gmail = || ServerConfig { host: "smtp.gmail.com".into(), port: 587, security: Security::StartTls };
    let server = crate::pop::fake::serve(Vec::new());
    let store = crate::fake::store("pop-gmail-sent");
    let pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    let worker = |account: AccountConfig| Worker::new(account, Auth::shared("pw"), store.clone(), pool.sink.clone(), SyncOptions::default());

    let mut pop = worker(AccountConfig { smtp: gmail(), ..pop_account(server.port) });
    pop.after_sent(1, MAIL, "me@pop.example", Some("Sent Items".into()));
    assert_eq!(store.load_folder("p1", "Sent Items").unwrap().messages.len(), 1);

    let st = crate::fake::State::new();
    let mut imap = worker(AccountConfig { smtp: gmail(), ..imap_account("a1", crate::fake::serve_tcp(&st)) });
    let appends = || st.lock().unwrap().log.iter().filter(|c| c.contains("APPEND")).count();
    imap.file_sent_quick(2, MAIL, "me@studio.example", None);
    assert_eq!(appends(), 1, "sent on the second connection: {:?}", st.lock().unwrap().log);
    imap.after_sent(3, MAIL, "me@studio.example", None);
    assert_eq!(appends(), 2, "sent on the main one: {:?}", st.lock().unwrap().log);
}
