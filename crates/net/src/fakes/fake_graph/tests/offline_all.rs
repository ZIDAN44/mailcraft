//! Every message kept offline on Exchange Online: Graph lists no sizes, so mail with files is
//! downloaded ahead too when All is chosen (the size cap still leaving a big one for later).

use super::*;

fn with_files(d: &mut Data, inbox: &str, n: u32, size: usize) {
    let body = "A".repeat(size);
    let raw = format!(
        "From: Sam <sam@contoso.example>\r\nTo: me@contoso.example\r\nSubject: Files {n}\r\nMessage-ID: <f{n}@x>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/plain\r\n\r\nNotes.\r\n\
         --B\r\nContent-Type: application/octet-stream; name=\"f.bin\"\r\nContent-Disposition: attachment; filename=\"f.bin\"\r\n\r\n{body}\r\n--B--\r\n"
    );
    d.deliver(inbox, raw.as_bytes(), false, &format!("2024-05-0{n}T10:00:00Z"));
}

#[test]
fn mail_with_files_is_downloaded_ahead_when_every_message_is_kept() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    with_files(&mut d, &inbox, 1, 1000);
    with_files(&mut d, &inbox, 2, 3 << 20);
    let server = serve(d);
    let store = crate::fake::store("graph-offline-all");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 2 });
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let st = store.load_folder("a1", "INBOX").unwrap();
    let here = |s: &str| st.messages.iter().find(|m| m.subject == s).map(|m| m.has_attachments && store.has_body(&m.key));
    assert_eq!(here("Files 1"), Some(true), "a small one with files, downloaded ahead");
    assert_eq!(here("Files 2"), Some(false), "past 2 MB, left for when it's opened");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Exchange Online: the folder's list is shown before its sources come (it was said only once
/// the whole sync had ended), then every tenth of a batch of sources.
#[test]
fn the_list_shows_before_the_sources_come() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 1..=15u32 {
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Note {n}\r\nMessage-ID: <n{n}@x>\r\n\r\nHello {n}\r\n");
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-05-01T10:{:02}:{:02}Z", n / 60, n % 60));
    }
    let server = serve(d);
    let store = crate::fake::store("graph-shown");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts =
        crate::sync::SyncOptions { window: usize::MAX, ahead_per_sync: 100, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20);
    let kept = |store: &mailcraft_store::Store| {
        let f = store.load_folder("a1", "INBOX").unwrap();
        (f.messages.len(), f.messages.iter().filter(|m| store.has_body(&m.key)).count())
    };
    let mut seen = Vec::new();
    crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || seen.push(kept(&store))).unwrap();
    assert_eq!(seen, [(15, 0), (15, 10)], "the list, then ten sources");
    assert_eq!(kept(&store), (15, 15));
}
