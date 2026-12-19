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

/// Graph lists no sizes, so one with files past the cap is downloaded to be found too big. Its
/// size is kept: the next syncs don't download it again (they did every time, up to 64 MB each),
/// and a batch of only those still has the folder synced again for the smaller mail behind them
/// (it ended there, nothing kept).
#[test]
fn mail_too_big_is_downloaded_once_and_the_rest_still_come() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 1..=2 {
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Note {n}\r\nMessage-ID: <n{n}@x>\r\n\r\nHello {n}\r\n");
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-05-0{n}T10:00:00Z"));
    }
    with_files(&mut d, &inbox, 3, 3 << 20);
    with_files(&mut d, &inbox, 4, 3 << 20);
    let server = serve(d);
    let store = crate::fake::store("graph-too-big");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, ahead_per_sync: 2, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 2);
    let mut sync = || {
        let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
        (r.fetched, r.more_ahead)
    };
    assert_eq!(sync(), (0, true), "the two newest too big: the next two still to come");
    assert_eq!(sync(), (2, true));
    assert_eq!(sync(), (0, false));
    let downloads = server.data.lock().unwrap().calls.iter().filter(|c| c.ends_with("$value")).count();
    assert_eq!(downloads, 4, "each downloaded once");
    let f = store.load_folder("a1", "INBOX").unwrap();
    let big: Vec<u32> = f.messages.iter().filter(|m| m.has_attachments).map(|m| m.size).collect();
    assert!(big.len() == 2 && big.iter().all(|s| *s > 2 << 20), "their sizes kept: {big:?}");
}

/// Found in review: a sync that only found mail too big, with nothing else new, still shows the
/// sizes it kept (the list's Size stayed empty till something else changed).
#[test]
fn sizes_found_too_big_are_shown() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    with_files(&mut d, &inbox, 1, 3 << 20);
    let server = serve(d);
    let store = crate::fake::store("graph-too-big-shown");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let listed = crate::sync::SyncOptions { window: usize::MAX, ..Default::default() }.with_offline(0, 2);
    crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &listed, 0, &mut || {}).unwrap();
    let ahead = listed.with_offline(mailcraft_model::OFFLINE_ALL, 2);
    let mut shown = 0;
    let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &ahead, 0, &mut || shown += 1).unwrap();
    assert!(!r.touched(), "nothing else to show");
    assert_eq!(shown, 1, "its size shown");
    assert!(store.load_folder("a1", "INBOX").unwrap().messages[0].size > 2 << 20);
}

/// Exchange Online too: one sync stops downloading ahead at its bytes' cap, and the next goes on.
#[test]
fn a_sync_stops_at_its_bytes_and_the_next_goes_on() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 1..=3u32 {
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Note {n}\r\nMessage-ID: <b{n}@x>\r\n\r\nHello {n}\r\n");
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-05-0{n}T10:00:00Z"));
    }
    let server = serve(d);
    let store = crate::fake::store("graph-bytes");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    // Past it after any one message.
    let opts =
        crate::sync::SyncOptions { window: usize::MAX, ahead_bytes_per_sync: 1, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20);
    let mut sync = || {
        let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
        (r.fetched, r.more_ahead)
    };
    assert_eq!([sync(), sync(), sync(), sync()], [(1, true), (1, true), (1, false), (0, false)]);
}

/// Mail without files found too big is put off as mail with files is: its size kept, it isn't
/// downloaded again, and the mail behind it comes (it was downloaded and dropped every sync, the
/// batch after it never reached).
#[test]
fn text_too_big_is_downloaded_once_too() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    for n in 1..=4u32 {
        let body = if n > 2 { "A".repeat(3 << 20) } else { format!("Hello {n}") };
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Long {n}\r\nMessage-ID: <l{n}@x>\r\n\r\n{body}\r\n");
        d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-05-0{n}T10:00:00Z"));
    }
    let server = serve(d);
    let store = crate::fake::store("graph-text-too-big");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, ahead_per_sync: 2, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 2);
    let mut sync = || {
        let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
        (r.fetched, r.more_ahead)
    };
    assert_eq!([sync(), sync(), sync()], [(0, true), (2, true), (0, false)], "the two too big, then the two behind them");
    let downloads = server.data.lock().unwrap().calls.iter().filter(|c| c.ends_with("$value")).count();
    assert_eq!(downloads, 4, "each downloaded once");
}

pub(super) fn notes(d: &mut Data, inbox: &str, count: u32) {
    for n in 1..=count {
        let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: Note {n}\r\nMessage-ID: <n{n}@x>\r\n\r\nHello {n}\r\n");
        d.deliver(inbox, raw.as_bytes(), false, &format!("2024-05-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
    }
}

/// Every message kept in a big folder: the first sync lists the newest thousand (shown in
/// seconds; every header of tens of thousands came before anything was), the next the rest.
#[test]
fn a_big_folder_is_listed_a_part_at_a_time() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-listed-in-parts");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = || crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    let first = sync();
    let listed = store.load_folder("a1", "INBOX").unwrap().messages;
    assert_eq!((first.new, first.more_ahead), (1000, true), "the newest thousand, and more to list");
    assert_eq!(listed.first().map(|m| m.subject.as_str()), Some("Note 2500"), "the newest first");
    let second = sync();
    assert_eq!((second.new, second.removed, second.more_ahead), (1500, 0, false), "the rest, the first kept");
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 2500);
}

/// The worker lists the next part at once, without waiting for the next check of the folder.
#[test]
fn the_worker_lists_the_rest_of_a_big_folder_at_once() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 1200);
    let server = serve(d);
    let store = crate::fake::store("graph-listed-by-worker");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: 0, offline_mb: 20 });
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    until(&pool, "every message listed", |_| store.load_folder("a1", "INBOX").is_ok_and(|f| f.messages.len() == 1200));
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A listing a few short of the part asked for (a real mailbox's 16,000 came 15,991) still
/// asks for the next part: the rest of the folder was never listed. Once the part asked for is
/// past the folder's total, it's done, whatever the server leaves out.
#[test]
fn a_listing_short_of_its_part_still_lists_the_rest() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    d.short_first_page = 9;
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-listed-short");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = || crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    let first = sync();
    assert_eq!((first.new, first.more_ahead), (991, true), "nine short of the thousand, and more to list");
    let second = sync();
    assert_eq!((second.new, second.more_ahead), (1500, false), "the rest (nine short again); past the total, nothing more asked");
}

/// Found in review: more new mail than a part of the listing takes, in a folder that kept a few
/// hundred: the part didn't reach the older ones, which were taken out, the sources downloaded
/// with them, and only their headers came back.
#[test]
fn a_part_of_a_listing_takes_out_none_it_didnt_reach() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 20);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-part-keeps");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, ..Default::default() };
    let mut sync = |prefetch| {
        let opts = crate::sync::SyncOptions { prefetch, ..opts };
        crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap()
    };
    assert_eq!(sync(20).fetched, 20);
    {
        let mut d = server.data.lock().unwrap();
        d.messages.retain(|m| !m.raw.starts_with(b"From: Sam <sam@contoso.example>\r\nSubject: Note 1\r\n"));
        for n in 1..=1100 {
            let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: New {n}\r\nMessage-ID: <new{n}@x>\r\n\r\nHi\r\n");
            d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-06-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
        }
    }
    let part = sync(0);
    assert_eq!((part.new, part.removed, part.more_listed), (1000, 0, true), "a part, nothing out yet");
    let whole = sync(0);
    assert_eq!((whole.new, whole.removed, whole.more_listed), (100, 1, false), "the rest, and the one the server removed out");
    let f = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!((f.messages.len(), f.messages.iter().filter(|m| store.has_body(&m.key)).count()), (1119, 19), "their sources kept");
}

/// A folder whose total counts more than its listing gives: a part that brings nothing new is the
/// last (it was asked for again at once, for ever).
#[test]
fn a_part_that_brings_nothing_new_is_the_last() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    d.short_first_page = 1000;
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-part-nothing");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    assert_eq!((r.new, r.more_listed, r.more_ahead), (0, false, false));
}

/// A folder listed whole, synced again only for its next downloads ahead: only the newest are
/// listed (a whole listing of a big folder took half an hour before each thousand downloaded),
/// new mail comes in, and nothing is taken out for not being listed. The next whole listing
/// takes out what was removed on the server.
#[test]
fn a_sync_for_the_next_downloads_lists_only_the_newest() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-newest-only");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let whole = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = |opts| crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    while sync(whole).more_listed {}
    {
        let mut d = server.data.lock().unwrap();
        d.messages.retain(|m| !m.raw.starts_with(b"From: Sam <sam@contoso.example>\r\nSubject: Note 1\r\n"));
        d.deliver(&inbox, b"From: Sam <sam@contoso.example>\r\nSubject: New\r\nMessage-ID: <new@x>\r\n\r\nHi\r\n", false, "2024-06-01T00:00:00Z");
        d.calls.clear();
    }
    let ahead = sync(crate::sync::SyncOptions { newest_only: true, ..whole });
    let pages = server.data.lock().unwrap().calls.iter().filter(|c| c.contains("/messages?")).count();
    assert_eq!((ahead.new, ahead.removed, ahead.more_listed, pages), (1, 0, false, 1), "the newest page alone, the new mail in, none out");
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 2501);
    let again = sync(whole);
    assert_eq!(again.removed, 1, "the next whole listing takes out what the server removed");
}

/// Found in review: more new mail than the newest take, come since the folder was listed whole
/// (1,001 for a thousand): the newest are listed, and the folder is to be listed again, not left
/// without the rest till the next whole listing.
#[test]
fn more_new_mail_than_the_newest_take_lists_the_folder_again() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 1500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-newest-overrun");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let whole = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = |opts| crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    while sync(whole).more_listed {}
    {
        let mut d = server.data.lock().unwrap();
        for n in 1..=1001 {
            let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: New {n}\r\nMessage-ID: <new{n}@x>\r\n\r\nHi\r\n");
            d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-06-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
        }
    }
    let ahead = sync(crate::sync::SyncOptions { newest_only: true, ..whole });
    assert_eq!((ahead.new, ahead.more_listed, ahead.more_ahead), (1000, true, true), "the newest, and the folder to list again");
    while sync(whole).more_listed {}
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 2501, "the one left out listed");
}

/// Found in review: the same with one kept here newer than all that came (dated ahead): the
/// newest held it and 999 new, and the rest was left out till the next whole listing.
#[test]
fn more_new_mail_than_the_newest_take_under_one_kept_lists_the_folder_again() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 1500);
    d.deliver(&inbox, b"From: Sam <sam@contoso.example>\r\nSubject: Ahead\r\nMessage-ID: <ahead@x>\r\n\r\nHi\r\n", false, "2025-01-01T00:00:00Z");
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-newest-overrun-kept");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let whole = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = |opts| crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    while sync(whole).more_listed {}
    {
        let mut d = server.data.lock().unwrap();
        for n in 1..=1001 {
            let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: New {n}\r\nMessage-ID: <new{n}@x>\r\n\r\nHi\r\n");
            d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-06-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
        }
    }
    let ahead = sync(crate::sync::SyncOptions { newest_only: true, ..whole });
    assert_eq!((ahead.new, ahead.more_listed), (999, true), "the folder to list again");
    while sync(whole).more_listed {}
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 2502, "the rest listed");
}

/// Found in review: the same with the newest come short of a thousand (Graph's entries with no
/// id): the rest was left out till the next whole listing.
#[test]
fn more_new_mail_than_a_short_newest_take_lists_the_folder_again() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 1500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-newest-overrun-short");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let whole = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut sync = |opts| crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut || {}).unwrap();
    while sync(whole).more_listed {}
    {
        let mut d = server.data.lock().unwrap();
        d.short_first_page = 9;
        for n in 1..=1001 {
            let raw = format!("From: Sam <sam@contoso.example>\r\nSubject: New {n}\r\nMessage-ID: <new{n}@x>\r\n\r\nHi\r\n");
            d.deliver(&inbox, raw.as_bytes(), false, &format!("2024-06-01T{:02}:{:02}:{:02}Z", n / 3600, n / 60 % 60, n % 60));
        }
    }
    let ahead = sync(crate::sync::SyncOptions { newest_only: true, ..whole });
    assert_eq!((ahead.new, ahead.more_listed), (991, true), "the folder to list again");
    server.data.lock().unwrap().short_first_page = 0;
    while sync(whole).more_listed {}
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 2501, "the rest listed");
}

/// Found on a real server: a big folder listed a part at a time said the part as its total
/// (1,000 of 1,000 listed), so how far its listing had come never showed.
#[test]
fn a_part_listed_counts_against_the_whole_folder() {
    #[derive(Default)]
    struct Said(Vec<(u32, u32)>);
    impl crate::sync::Midway for Said {
        fn waiting(&mut self, _: &mut mailcraft_store::FolderState) {}
        fn saved(&mut self) {}
        fn shown(&mut self) {}
        fn progress(&mut self, p: mailcraft_model::SyncProgress) {
            self.0.push((p.listed, p.total));
        }
    }
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-part-progress");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 0, ..Default::default() };
    let mut said = Said::default();
    let r = crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut said).unwrap();
    assert!(r.more_listed);
    assert_eq!(said.0.last(), Some(&(1000, 2500)), "{:?}", said.0);
}

/// The worker lists a big folder whole once, then only its newest before each next batch of
/// downloads ahead, till every message is here.
#[test]
fn the_worker_lists_a_whole_folder_once_while_its_messages_come() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 2500);
    // The listing a server without delta queries gets (with them, #499, what changed is asked).
    d.delta_refused = true;
    let server = serve(d);
    let store = crate::fake::store("graph-listed-once");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    let all_here = |s: &mailcraft_store::Store| {
        s.load_folder("a1", "INBOX").is_ok_and(|f| f.messages.len() == 2500 && f.messages.iter().all(|m| s.has_body(&m.key)))
    };
    // Under a minute alone (15 seconds here), past it on a Windows runner busy with every other
    // test: a whole minute and only 1,300 of them come.
    crate::waiting::until_within(&pool, Duration::from_secs(300), "every message downloaded", |_| all_here(&store));
    pool.submit(Job::Remove { account: "a1".into() });
    // Later pages of the Inbox's listing: the whole listing's second and third, once (each
    // batch's whole listing again asked them every time).
    let later =
        server.data.lock().unwrap().calls.iter().filter(|c| c.contains(&format!("/mailFolders/{inbox}/messages?")) && c.contains("$skip=")).count();
    assert_eq!(later, 2, "listed whole once");
}

/// The folders still to be synced are said with the one being synced, and its progress.
#[test]
fn the_folders_waiting_are_said_with_the_one_syncing() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 150);
    d.folder("Sent Items", None, Some("sentitems"));
    let server = serve(d);
    let store = crate::fake::store("graph-waiting-said");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::SetSync { messages: 0, offline: mailcraft_model::OFFLINE_ALL, offline_mb: 20 });
    pool.submit(Job::Start { account: account("a1", &server.base), password: Some(Secret(TOKEN.into())) });
    let said = until(
        &pool,
        "the Inbox's progress",
        |e| matches!(e, Event::Status { status: mailcraft_model::SyncStatus::Syncing { folder, progress: Some(p), .. }, .. } if folder == "INBOX" && p.downloaded == 100),
    );
    let waiting = said.iter().rev().find_map(|e| match e {
        Event::Status { status: mailcraft_model::SyncStatus::Syncing { folder, progress: Some(p), waiting }, .. } if folder == "INBOX" => {
            Some((*p, waiting.clone()))
        }
        _ => None,
    });
    let (p, waiting) = waiting.unwrap();
    assert_eq!((p.listed, p.total, p.downloaded, p.ahead), (150, 150, 100, 150));
    assert!(waiting.iter().any(|f| f.contains("Sent")), "Sent Items waits: {waiting:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found in use: MailCraft closed while a sync downloaded ahead kept the folder's list (and the
/// sources under its numbers) but not the numbers given its messages, and the next start gave
/// them to other messages: thousands opened with another's text. Each list is kept with the
/// numbers it uses already kept.
#[test]
fn a_list_is_never_kept_with_numbers_not_kept() {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    notes(&mut d, &inbox, 1500);
    let server = serve(d);
    let store = crate::fake::store("graph-numbers-kept");
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = mailcraft_jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: usize::MAX, prefetch: 300, ..Default::default() };
    let (mut checked, mut unknown) = (0, 0);
    let mut saved = || {
        // What a start after this would find.
        let kept = mailcraft_jmap::State::load(&store, "a1");
        let fs = store.load_folder("a1", "INBOX").unwrap();
        unknown += fs.messages.iter().filter(|m| kept.id(m.key.uid).is_none()).count();
        checked += 1;
    };
    crate::graph::sync_folder_as(&c, &mut st, &store, "a1", "INBOX", &opts, 0, &mut saved).unwrap();
    assert!(checked > 1, "the list kept, then as sources came");
    assert_eq!(unknown, 0, "every number listed kept");
}
