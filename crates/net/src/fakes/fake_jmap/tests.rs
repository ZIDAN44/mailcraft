//! JMAP accounts end to end, against the in-memory server.

use std::time::Duration;

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, Event, Flag, Job, Op, SyncStatus};
use mailcraft_store::Store;

use super::*;
use crate::waiting::{eventually, until};

mod subject;

/// A JMAP folder kept no more than the server's `maxObjectsInGet` (100 here) whatever it was
/// to keep, so Show more showed nothing more: the newest are asked a page at a time.
#[test]
fn a_jmap_folder_keeps_more_than_one_get() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    for n in 1..=250 {
        d.deliver(
            &inbox,
            &mail(&format!("Message {n}"), &format!("p{n}")),
            &["$seen"],
            &format!("2024-05-{:02}T{:02}:{:02}:00Z", 1 + n / 60, n % 24, n % 60),
        );
    }
    let server = serve(d);
    let dir = std::env::temp_dir().join(format!("mailcraft-jmap-pages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    let opts = |window| crate::sync::SyncOptions { window, prefetch: 0, ..Default::default() };
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(1000)).unwrap();
    assert_eq!((store.load_folder("a1", "INBOX").unwrap().messages.len(), r.total), (250, 250));
    crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts(150)).unwrap();
    assert_eq!(store.load_folder("a1", "INBOX").unwrap().messages.len(), 150, "a window of 150 keeps 150");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn whole_folder_jmap_changes_respect_the_set_limit() {
    let mut d = Data { max_set: Some(2), ..Default::default() };
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let trash = d.mailbox("Trash", None, Some("trash"));
    let kept = d.deliver(&inbox, &mail("Keep me", "kept"), &[], "2024-01-01T00:00:00Z");
    for i in 0..5 {
        d.deliver(&trash, &mail("Old mail", &format!("old{i}")), &[], "2024-01-01T00:00:00Z");
    }
    let server = serve(d);
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    server.data.lock().unwrap().calls.clear();
    let calls = ["Email/query", "Email/set", "Email/set", "Email/set", "Email/query"];
    crate::jmap::apply_remote(&c, &st, &Op::MarkFolderRead { path: "Trash".into() }).unwrap();
    {
        let mut d = server.data.lock().unwrap();
        assert_eq!(d.emails.iter().filter(|e| e.mailboxes.contains(&trash) && e.keywords.contains("$seen")).count(), 5);
        assert!(!d.email(&kept).unwrap().keywords.contains("$seen"));
        assert_eq!(d.calls, calls);
        d.calls.clear();
    }
    crate::jmap::apply_remote(&c, &st, &Op::EmptyFolder { path: "Trash".into() }).unwrap();
    let d = server.data.lock().unwrap();
    assert_eq!(d.emails.len(), 1);
    assert!(d.email(&kept).is_some());
    assert_eq!(d.calls, calls);
}

/// Found in review: a server that lists the messages gone still was asked a thousand times, once
/// one gone already counted as deleted.
#[test]
fn a_folder_still_listing_what_is_gone_is_given_up() {
    let mut d = Data::default();
    d.mailbox("Trash", None, Some("trash"));
    d.still_listed.push("gone".into());
    let server = serve(d);
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    server.data.lock().unwrap().calls.clear();
    assert!(crate::jmap::apply_remote(&c, &st, &Op::EmptyFolder { path: "Trash".into() }).is_err());
    assert_eq!(server.data.lock().unwrap().calls, ["Email/query", "Email/set", "Email/query"]);
}

#[test]
fn selected_jmap_changes_respect_the_set_limit_and_replay_deletes() {
    let mut d = Data { max_set: Some(2), ..Default::default() };
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let trash = d.mailbox("Trash", None, Some("trash"));
    let kept = d.deliver(&inbox, &mail("Keep me", "kept"), &[], "2024-01-01T00:00:00Z");
    let ids: Vec<_> = (0..5).map(|i| d.deliver(&inbox, &mail("Selected", &format!("selected{i}")), &[], "2024-01-01T00:00:00Z")).collect();
    let server = serve(d);
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    let keys = ids
        .iter()
        .map(|id| mailcraft_model::MessageKey { account: "a1".into(), folder: "INBOX".into(), validity: crate::jmap::VALIDITY, uid: st.number(id) })
        .collect::<Vec<_>>();
    for op in [
        Op::SetFlag { keys: keys.clone(), flag: Flag::Seen, on: true },
        Op::SetKeyword { keys: keys.clone(), keyword: "reviewed".into(), on: true },
        Op::Move { keys: keys.clone(), to: "Trash".into() },
    ] {
        crate::jmap::apply_remote(&c, &st, &op).unwrap();
    }
    {
        let mut d = server.data.lock().unwrap();
        for id in &ids {
            let e = d.email(id).unwrap();
            assert!(e.keywords.contains("$seen") && e.keywords.contains("reviewed"));
            assert!(e.mailboxes.contains(&trash) && !e.mailboxes.contains(&inbox));
        }
        d.keep.push(ids[3].clone());
    }
    let op = Op::Expunge { keys };
    assert!(matches!(crate::jmap::apply_remote(&c, &st, &op), Err(crate::NetError::No(why)) if why == "forbidden"));
    {
        let d = server.data.lock().unwrap();
        assert!(d.email(&ids[0]).is_none() && d.email(&ids[4]).is_none() && d.email(&ids[3]).is_some());
    }
    assert!(matches!(crate::jmap::apply_remote(&c, &st, &op), Err(crate::NetError::No(why)) if why == "forbidden"));
    server.data.lock().unwrap().keep.clear();
    crate::jmap::apply_remote(&c, &st, &op).unwrap();
    let d = server.data.lock().unwrap();
    assert_eq!(d.emails.len(), 1);
    assert!(d.email(&kept).is_some());
}

/// Issue #580: past the server's `maxObjectsInGet` (100 here) it refuses to give every folder at
/// once, and the account couldn't sync. They're asked a page at a time, a folder and those in it
/// on different pages, and one deleted meanwhile leaves none out.
#[test]
fn more_folders_than_one_get_are_listed() {
    let mut d = Data::default();
    d.mailbox("Inbox", None, Some("inbox"));
    let parent = d.mailbox("Projects", None, None);
    let within: Vec<String> = (0..247).map(|n| d.mailbox(&format!("Job {n}"), Some(&parent), None)).collect();
    d.mailbox("Deep", within.last().map(String::as_str), None);
    d.fewer_mailboxes = 1;
    let server = serve(d);
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    let listed = |st: &mut crate::jmap::State| {
        let mut paths: Vec<String> = crate::jmap::list_folders(&c, st, "a1").unwrap().into_iter().map(|f| f.path).collect();
        paths.sort();
        paths.dedup();
        paths
    };
    let paths = listed(&mut st);
    assert_eq!(paths.len(), 249, "every one, the one deleted meanwhile (Deep) aside");
    assert_eq!(paths.iter().filter(|p| p.starts_with("Projects/Job ")).count(), 247, "each in the folder it's in");
    // One made is listed too, and one exactly as many as the server gives at once.
    let make = Op::CreateFolder { path: "Projects/Job 246/New".into() };
    crate::jmap::apply_remote(&c, &st, &make).unwrap();
    assert!(listed(&mut st).contains(&"Projects/Job 246/New".to_string()));
    // One deleted as another is made: as many as before, and none left out (found in review).
    server.data.lock().unwrap().swapped_mailboxes = 1;
    let want = |s: &Data| s.mailboxes.len();
    let got = listed(&mut st).len();
    assert_eq!(got, want(&server.data.lock().unwrap()));
    server.data.lock().unwrap().mailboxes.truncate(100);
    server.data.lock().unwrap().calls.clear();
    assert_eq!(listed(&mut st).len(), 100);
    assert_eq!(server.data.lock().unwrap().calls, ["Mailbox/get"], "all at once where the server gives them");
}

/// Every message downloaded ahead: their sources' blob ids are asked a page of the server's
/// `maxObjectsInGet` (100 here) at a time; asked at once, the server refused them and the sync
/// failed.
#[test]
fn more_sources_than_one_get_are_downloaded_ahead() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    for n in 1..=250 {
        d.deliver(
            &inbox,
            &mail(&format!("Message {n}"), &format!("b{n}")),
            &[],
            &format!("2024-05-{:02}T{:02}:{:02}:00Z", 1 + n / 60, n % 24, n % 60),
        );
    }
    let server = serve(d);
    let dir = std::env::temp_dir().join(format!("mailcraft-jmap-ahead-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir).unwrap();
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let mut st = crate::jmap::State::default();
    crate::jmap::list_folders(&c, &mut st, "a1").unwrap();
    let opts = crate::sync::SyncOptions { window: 1000, ..Default::default() }.with_offline(mailcraft_model::OFFLINE_ALL, 20);
    let r = crate::jmap::sync_folder(&c, &mut st, &store, "a1", "INBOX", &opts).unwrap();
    let kept = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!((r.fetched, kept.messages.iter().filter(|m| store.has_body(&m.key)).count()), (250, 250));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Issue #330: replies another program set from Friday 14:00 to Monday 08:30, formatted, keep
/// their times and formatting when saved with only their state changed; a changed text goes as
/// text alone, not beside a formatted copy of the old words.
#[test]
fn automatic_replies_keep_their_times_and_formatting_when_saved() {
    let mut d = Data::default();
    d.mailbox("Inbox", None, Some("inbox"));
    let html = "<p><b>Away</b> until Monday</p>";
    d.vacation = serde_json::json!({
        "isEnabled": true, "subject": "Away", "textBody": "Away until Monday", "htmlBody": html,
        "fromDate": "2026-12-04T14:00:00Z", "toDate": "2026-12-07T08:30:00Z",
    });
    let server = serve(d);
    let c = crate::jmap::Client::connect(&server.base, USER, PASSWORD, false).unwrap();
    let read = c.vacation().unwrap();
    assert_eq!((read.starts.as_deref(), read.ends.as_deref()), (Some("2026-12-04T14:00:00Z"), Some("2026-12-07T08:30:00Z")));
    assert!(read.formatted && read.text == "Away until Monday", "{read:?}");
    c.set_vacation(&mailcraft_model::job::Vacation { enabled: false, ..read.clone() }).unwrap();
    {
        let v = server.data.lock().unwrap().vacation.clone();
        assert_eq!((v["isEnabled"].as_bool(), v["htmlBody"].as_str()), (Some(false), Some(html)), "{v}");
        assert_eq!((v["fromDate"].as_str(), v["toDate"].as_str()), (Some("2026-12-04T14:00:00Z"), Some("2026-12-07T08:30:00Z")));
    }
    c.set_vacation(&mailcraft_model::job::Vacation { text: "Back on Tuesday".into(), ..read }).unwrap();
    let v = server.data.lock().unwrap().vacation.clone();
    assert_eq!((v["textBody"].as_str(), v["htmlBody"].is_null()), (Some("Back on Tuesday"), true), "{v}");
    // An empty text beside the HTML: the HTML's words are the reply (it showed blank).
    server.data.lock().unwrap().vacation = serde_json::json!({"isEnabled": true, "textBody": "", "htmlBody": "<p>Gone <b>fishing</b></p>"});
    let v = c.vacation().unwrap();
    assert!(v.text.contains("Gone") && v.text.contains("fishing") && v.formatted, "{v:?}");
}

/// Gap #7: searching a JMAP server (`Email/query` with a filter) for mail past the window.
#[test]
fn a_jmap_server_is_searched_past_the_window() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    let mut ids = Vec::new();
    for n in 1..=25 {
        ids.push(
            d.deliver(
                &inbox,
                &format!(
                    "From: Zoe Park <zoe@x.example>\r\nTo: me@x.example\r\nSubject: Message {n}\r\nMessage-ID: <s{n}@x>\r\n\r\nBody tag{n}.\r\n"
                )
                .into_bytes(),
                if n <= 5 { &[] } else { &["$seen"] },
                &format!("2024-05-{n:02}T09:00:00Z"),
            ),
        );
    }
    let server = serve(d);
    let account = account("a1", &server.base);
    let data = server.data.clone();
    crate::fake::search_the_server_past_the_window("jmap-search", account, PASSWORD, &|n, read| {
        let mut d = data.lock().unwrap();
        let id = ids[n as usize - 1].clone();
        if read {
            d.emails.iter_mut().filter(|e| e.id == id).for_each(|e| {
                e.keywords.insert("$seen".into());
            });
        } else {
            d.emails.retain(|e| e.id != id);
        }
    });
}

fn mail(subject: &str, id: &str) -> Vec<u8> {
    format!("From: Zoe Park <zoe@studio.example>\r\nTo: {USER}\r\nSubject: {subject}\r\nMessage-ID: <{id}@x>\r\n\r\nHello about {subject}.\r\n")
        .into_bytes()
}

/// A rename, then a change naming the folder by its new name, with the folder listing in
/// between failing once (a busy server): the change waits for a fresh listing and is made,
/// not dropped as refused for want of the folder's id. (Seen once in CI: "never: deleted".)
#[test]
fn a_change_after_a_rename_outlives_a_failed_listing() {
    let mut d = Data::default();
    d.mailbox("Inbox", None, Some("inbox"));
    d.mailbox("Sent", None, Some("sent"));
    d.mailbox("Old name", None, None);
    let server = serve(d);
    let data = server.data.clone();
    let dir = std::env::temp_dir().join(format!("mailcraft-jmap-relist-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir).unwrap();
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    let account = account("a1", &server.base);
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    // Both queued before the worker gets to them, the listing after the rename failing.
    data.lock().unwrap().fail_mailbox_get = 1;
    store.add_op("a1", Op::RenameFolder { from: "Old name".into(), to: "Clients".into() }).unwrap();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::DeleteFolder { path: "Clients".into() } });
    eventually("renamed, then deleted", || {
        let d = data.lock().unwrap();
        d.by_name("Old name").is_none() && d.by_name("Clients").is_none()
    });
    assert_eq!(data.lock().unwrap().fail_mailbox_get, 0, "the listing did fail once");
    let mut failed = Vec::new();
    while let Some(e) = pool.wait(Duration::from_millis(200)) {
        if let Event::OpFailed { op, error, .. } = e {
            failed.push(format!("{op:?}: {error}"));
        }
    }
    assert!(failed.is_empty(), "{failed:?}");
    pool.submit(Job::Remove { account: "a1".into() });
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_jmap_account_syncs_changes_and_sends() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    d.mailbox("Sent", None, Some("sent"));
    d.mailbox("Trash", None, Some("trash"));
    let projects = d.mailbox("Projects", None, None);
    let first = d.deliver(&inbox, &mail("Storyboard", "m1"), &["$seen"], "2024-05-06T09:00:00Z");
    let second = d.deliver(&inbox, &mail("Sound mix", "m2"), &[], "2024-05-06T10:00:00Z");
    d.deliver(&projects, &mail("Plan", "m3"), &["$seen", "$label1"], "2024-05-01T10:00:00Z");
    let server = serve(d);
    let data = server.data.clone();

    let dir = crate::data_files::scratch::scratch("jmap-e2e");
    let store = Store::open(&dir).unwrap();
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    let account = AccountConfig { name: "Me".into(), ..account("a1", &server.base) };
    assert!(!account.is_local());

    // A wrong password is reported, not retried.
    pool.submit(Job::Start { account: account.clone(), password: Some(Secret("nope".into())) });
    until(&pool, "password prompt", |e| matches!(e, Event::Status { status: SyncStatus::NeedsPassword { .. }, .. }));

    pool.submit(Job::Start { account: account.clone(), password: Some(Secret(PASSWORD.into())) });
    let seen = until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let folders = seen
        .iter()
        .find_map(|e| match e {
            Event::Folders { folders, .. } => Some(folders.clone()),
            _ => None,
        })
        .unwrap();
    let paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["INBOX", "Sent", "Trash", "Projects"]);
    assert_eq!((folders[0].total, folders[0].unread), (2, 1), "counts come with the list");
    let st = store.load_folder("a1", "INBOX").unwrap();
    let subjects: Vec<&str> = st.messages.iter().map(|m| m.subject.as_str()).collect();
    assert_eq!(subjects, ["Sound mix", "Storyboard"], "newest first");
    assert!(st.messages[1].flags.seen && !st.messages[0].flags.seen);
    assert_eq!(st.messages[0].from.email, "zoe@studio.example");
    assert!(st.messages[0].preview.contains("Hello about"));
    assert!(store.has_body(&st.messages[0].key), "the newest sources are downloaded");
    let plan = store.load_folder("a1", "Projects").unwrap();
    assert!(plan.messages[0].flags.has("$label1"), "keywords become categories");

    // Open a message whose source isn't cached.
    let key = st.messages[0].key.clone();
    store.remove_body(&key);
    pool.submit(Job::FetchBody { key: key.clone() });
    until(&pool, "body", |e| matches!(e, Event::Body { key: k, raw } if *k == key && raw.starts_with(b"From:")));

    // Mark read, then move: the cache at once, the server right after.
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key.clone()], flag: Flag::Seen, on: true } });
    eventually("the server has the flag", || data.lock().unwrap().email(&second).unwrap().keywords.contains("$seen"));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::Move { keys: vec![key.clone()], to: "Projects".into() } });
    eventually("moved on the server", || data.lock().unwrap().email(&second).unwrap().mailboxes == [projects.clone()].into());
    until(&pool, "the move shows in Projects", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Projects"));
    assert!(
        store.load_folder("a1", "Projects").unwrap().messages.iter().any(|m| m.subject == "Sound mix" && m.key.uid == key.uid),
        "same message, same number"
    );

    // Folders: create inside Projects, rename it, delete it.
    pool.submit(Job::Apply { account: "a1".into(), op: Op::CreateFolder { path: "Projects/Caf&AOk-".into() } });
    eventually("created", || data.lock().unwrap().by_name("Café").is_some_and(|m| m.parent.as_deref() == Some(projects.as_str())));
    until(&pool, "folder list", |e| matches!(e, Event::Folders { folders, .. } if folders.iter().any(|f| f.path == "Projects/Caf&AOk-")));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::RenameFolder { from: "Projects/Caf&AOk-".into(), to: "Clients".into() } });
    eventually("renamed", || data.lock().unwrap().by_name("Clients").is_some_and(|m| m.parent.is_none()));
    until(&pool, "renamed in the list", |e| matches!(e, Event::Folders { folders, .. } if folders.iter().any(|f| f.path == "Clients")));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::DeleteFolder { path: "Clients".into() } });
    eventually("deleted", || data.lock().unwrap().by_name("Clients").is_none());

    // New mail arrives: the server pushes the change and the Inbox updates by itself (once
    // the worker is listening again after its last sync).
    eventually("listening for changes", || !data.lock().unwrap().listeners.is_empty());
    data.lock().unwrap().deliver(&inbox, &mail("Festival poster", "m4"), &[], "2024-05-07T08:00:00Z");
    until(&pool, "new mail, pushed", |e| {
        matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX")
            && store.load_folder("a1", "INBOX").unwrap().messages.first().is_some_and(|m| m.subject == "Festival poster")
    });

    // Mailbox settings: the space used, automatic replies, emptying Deleted Items.
    assert!(seen.iter().any(|e| matches!(e, Event::Quota { used, limit: 1_000_000, .. } if *used > 0)), "the quota comes with a full sync");
    // The addresses it sends from, as the server keeps them (issue #81).
    pool.submit(Job::FindIdentities { account: "a1".into() });
    let seen = until(&pool, "identities", |e| matches!(e, Event::IdentitiesFound { .. }));
    let Some(Event::IdentitiesFound { found, error: None, .. }) = seen.last() else { panic!("{:?}", seen.last()) };
    assert_eq!(found.iter().map(|i| (i.email.as_str(), i.name.as_str())).collect::<Vec<_>>(), [(USER, "Me")]);
    pool.submit(Job::GetVacation { account: "a1".into() });
    until(&pool, "replies read", |e| matches!(e, Event::Vacation { vacation: Some(v), error: None, .. } if !v.enabled));
    let away = mailcraft_model::job::Vacation {
        enabled: true,
        subject: "Away".into(),
        text: "Back on Monday".into(),
        from: Some("2026-10-15".into()),
        until: Some("2026-10-20".into()),
        starts: Some("2026-10-15T00:00:00Z".into()),
        ends: Some("2026-10-20T23:59:59Z".into()),
        ..Default::default()
    };
    pool.submit(Job::SetVacation { account: "a1".into(), vacation: away.clone() });
    until(&pool, "replies on", |e| matches!(e, Event::Vacation { vacation: Some(v), error: None, .. } if *v == away));
    assert_eq!(data.lock().unwrap().vacation["toDate"], "2026-10-20T23:59:59Z");
    pool.submit(Job::SetVacation { account: "a1".into(), vacation: mailcraft_model::job::Vacation { text: "refuse".into(), ..away.clone() } });
    until(&pool, "a refused change", |e| matches!(e, Event::Vacation { vacation: Some(v), error: Some(_), .. } if *v == away));
    let trash = data.lock().unwrap().by_name("Trash").unwrap().id.clone();
    for i in 0..3 {
        data.lock().unwrap().deliver(&trash, &mail(&format!("Old {i}"), &format!("t{i}")), &[], "2024-01-01T00:00:00Z");
    }
    // Marked read first, all of it (issue #197).
    pool.submit(Job::Apply { account: "a1".into(), op: Op::MarkFolderRead { path: "Trash".into() } });
    eventually("Trash read", || {
        let d = data.lock().unwrap();
        d.emails.iter().filter(|e| e.mailboxes.contains(&trash)).all(|e| e.keywords.contains("$seen"))
    });
    pool.submit(Job::Apply { account: "a1".into(), op: Op::EmptyFolder { path: "Trash".into() } });
    eventually("Trash emptied", || !data.lock().unwrap().emails.iter().any(|e| e.mailboxes.contains(&trash)));

    // Delete for good.
    let gone = store.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Storyboard").unwrap().key.clone();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::Expunge { keys: vec![gone] } });
    eventually("destroyed", || data.lock().unwrap().email(&first).is_none());

    // Send: stored in Sent, then submitted.
    let raw = b"From: me@studio.example\r\nTo: zoe@studio.example\r\nSubject: e2e\r\nMessage-ID: <e2e@x>\r\n\r\nhi\r\n".to_vec();
    let send = |id: u64, to: &str| Job::Send {
        account: "a1".into(),
        id,
        raw: raw.clone(),
        from: USER.into(),
        recipients: vec![to.into()],
        sent_folder: Some("Sent".into()),
    };
    pool.submit(send(7, "zoe@studio.example"));
    until(&pool, "sent", |e| matches!(e, Event::Sent { id: 7, .. }));
    until(&pool, "the copy in Sent", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Sent"));
    {
        let d = data.lock().unwrap();
        let (email, from, rcpt) = d.submissions.last().unwrap().clone();
        assert_eq!((from.as_str(), rcpt), (USER, vec!["zoe@studio.example".to_string()]));
        assert!(d.email(&email).unwrap().keywords.contains("$seen"));
    }
    assert_eq!(store.load_folder("a1", "Sent").unwrap().messages[0].subject, "e2e");
    // Refused by the server: reported, and no copy left in Sent.
    let sent_before = data.lock().unwrap().emails.len();
    pool.submit(send(8, "nobody@studio.example"));
    until(&pool, "refused", |e| matches!(e, Event::SendFailed { id: 8, error, .. } if error.contains("no such recipient")));
    assert_eq!(data.lock().unwrap().emails.len(), sent_before);

    // A draft replaces its earlier copy.
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft one", "d1"), folder: "Sent".into(), replaces: None });
    until(&pool, "draft", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Sent"));
    let draft = store.load_folder("a1", "Sent").unwrap().messages.iter().find(|m| m.subject == "Draft one").unwrap().key.clone();
    assert!(store.load_folder("a1", "Sent").unwrap().find(draft.uid).unwrap().flags.draft);
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft two", "d2"), folder: "Sent".into(), replaces: Some(draft) });
    eventually("one draft left", || {
        let d = data.lock().unwrap();
        d.emails.iter().filter(|e| e.keywords.contains("$draft")).count() == 1
    });
    // Saved again before the folder was listed after that save (no copy known to replace, the
    // same Message-ID): the copy of that Message-ID goes too (#462).
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft three", "d2"), folder: "Sent".into(), replaces: None });
    let drafts = || {
        let d = data.lock().unwrap();
        d.emails
            .iter()
            .filter(|e| e.keywords.contains("$draft"))
            .map(|e| d.blobs.get(&e.blob).is_some_and(|b| String::from_utf8_lossy(b).contains("Draft three")))
            .collect::<Vec<_>>()
    };
    eventually("the earlier copy of the same Message-ID replaced", || drafts() == [true]);

    // The numbering survives a restart.
    let numbers = jmap_number(&store, &second);
    pool.submit(Job::Remove { account: "a1".into() });
    assert_eq!(numbers, Some(key.uid));
    assert!(data.lock().unwrap().calls.iter().any(|c| c == "EmailSubmission/set"));
}

/// A JMAP account the server made with no identity to send from (Stalwart's new accounts):
/// one is made for the address, and the mail goes; the next sends use it.
#[test]
fn an_account_with_no_identity_gets_one_and_sends() {
    let mut d = Data { no_identity: true, ..Default::default() };
    d.mailbox("Inbox", None, Some("inbox"));
    d.mailbox("Sent", None, Some("sent"));
    let server = serve(d);
    let data = server.data.clone();
    let dir = crate::data_files::scratch::scratch("jmap-identity");
    let store = Store::open(&dir).unwrap();
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    let account = AccountConfig { name: "Me".into(), ..account("a1", &server.base) };
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let raw = b"From: me@studio.example\r\nTo: zoe@studio.example\r\nSubject: first\r\nMessage-ID: <id1@x>\r\n\r\nhi\r\n".to_vec();
    for id in [1, 2] {
        pool.submit(Job::Send {
            account: "a1".into(),
            id,
            raw: raw.clone(),
            from: USER.into(),
            recipients: vec!["zoe@studio.example".into()],
            sent_folder: Some("Sent".into()),
        });
        until(&pool, "sent", |e| matches!(e, Event::Sent { id: i, .. } if *i == id));
    }
    let d = data.lock().unwrap();
    assert_eq!(d.made_identities, [USER.to_string()], "made once, then used");
    assert_eq!(d.submissions.len(), 2);
    drop(d);
    drop(pool);
}

/// For trying the browser app by hand: a sample JMAP server at http://127.0.0.1:8775 (or
/// `MAILCRAFT_FAKE_JMAP_PORT`) for ten minutes, signing in as `me@studio.example` / `pw`.
/// `cargo test -p mailcraft-net serve_for_the_browser -- --ignored --nocapture`
#[test]
#[ignore = "a server for trying the browser app, run by hand: it runs ten minutes"]
fn serve_for_the_browser() {
    let mut d = Data::default();
    let inbox = d.mailbox("Inbox", None, Some("inbox"));
    d.mailbox("Drafts", None, Some("drafts"));
    d.mailbox("Sent", None, Some("sent"));
    d.mailbox("Trash", None, Some("trash"));
    let projects = d.mailbox("Projects", None, None);
    d.deliver(&inbox, &mail("Storyboard", "m1"), &["$seen"], "2026-10-14T09:00:00Z");
    d.deliver(&inbox, &mail("Sound mix", "m2"), &[], "2026-10-15T06:00:00Z");
    d.deliver(&projects, &mail("Plan", "m3"), &["$seen"], "2026-10-01T10:00:00Z");
    // `MAILCRAFT_FAKE_COUNT`: that many older ones in Projects ("Message 1" the oldest, each
    // body `needle-<n>`), for more mail than the page keeps (gap #7).
    let count: u32 = std::env::var("MAILCRAFT_FAKE_COUNT").ok().and_then(|n| n.parse().ok()).unwrap_or(0);
    for n in 1..=count.min(20_000) {
        let raw = format!(
            "From: Zoe Park <zoe@studio.example>\r\nTo: {USER}\r\nSubject: Message {n}\r\nMessage-ID: <old{n}@x>\r\n\r\nOld body needle-{n}.\r\n"
        );
        let at = format!("2025-01-{:02}T{:02}:{:02}:00Z", 1 + n / 1440, n / 60 % 24, n % 60);
        d.deliver(&projects, raw.as_bytes(), &["$seen"], &at);
    }
    let port = std::env::var("MAILCRAFT_FAKE_JMAP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8775);
    let server = serve_at(d, port);
    println!("JMAP at {}/.well-known/jmap ({USER} / {PASSWORD})", server.base);
    // New mail now and then, to watch push bring it in.
    for n in 1..=10 {
        std::thread::sleep(Duration::from_secs(60));
        let subject = format!("Pushed message {n}");
        server.data.lock().unwrap().deliver(&inbox, &mail(&subject, &format!("push{n}")), &[], "2026-10-15T12:00:00Z");
        println!("delivered {subject}");
    }
}

/// What an `Email/query` costs the fake over 20,000 messages (as `serve_for_the_browser` with
/// `MAILCRAFT_FAKE_COUNT=20000`): a folder's listing, and a search of it for a word.
#[test]
#[ignore = "a measurement"]
fn measure_jmap_query() {
    let mut d = Data::default();
    let projects = d.mailbox("Projects", None, None);
    for n in 1..=20_000 {
        let raw = format!(
            "From: Zoe Park <zoe@studio.example>\r\nTo: {USER}\r\nSubject: Message {n}\r\nMessage-ID: <old{n}@x>\r\n\r\nOld body needle-{n}.\r\n"
        );
        d.deliver(&projects, raw.as_bytes(), &["$seen"], "2025-01-01T00:00:00Z");
    }
    let listing = json!({"inMailbox": projects});
    let search = json!({"operator": "AND", "conditions": [{"inMailbox": projects}, {"text": "needle-777."}]});
    for (what, filter, found) in [("a folder's listing", &listing, 20_000), ("a word in it", &search, 1)] {
        let t = std::time::Instant::now();
        for _ in 0..10 {
            assert_eq!(d.emails.iter().filter(|e| d.matches(e, filter)).count(), found);
        }
        println!("MEASURE Email/query over 20,000, {what}: {:?} each", t.elapsed() / 10);
    }
}

fn jmap_number(store: &Store, id: &str) -> Option<u32> {
    let mut st = crate::jmap::State::load(store, "a1");
    let known = st.id(1).is_some() || st.id(2).is_some();
    known.then(|| st.number(id))
}

/// One request to the fake, by hand: the status it's answered with (0: none).
fn status_of(server: &Server, target: &str) -> u16 {
    use std::io::{Read, Write};
    let mut s = std::net::TcpStream::connect(server.base.trim_start_matches("http://")).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let auth = mailcraft_model::base64::encode(format!("{USER}:{PASSWORD}").as_bytes());
    write!(s, "GET {target} HTTP/1.1\r\nHost: x\r\nAuthorization: Basic {auth}\r\n\r\n").unwrap();
    // The status line alone: an event stream stays open.
    let mut head = [0u8; 12];
    let _ = s.read_exact(&mut head);
    String::from_utf8_lossy(&head).split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0)
}

/// Found in review: the fake asserted what it checks of the client on its connection's thread,
/// with its data locked, so a request breaking it poisoned the lock and every request after
/// failed. An event stream not asked for every type is refused (400) and kept; the next request
/// is answered.
#[test]
fn a_request_the_fake_forbids_is_refused_and_kept() {
    let server = serve(Data::default());
    assert_eq!(status_of(&server, "/events/?types=Email&closeafter=no&ping=1"), 400);
    assert_eq!(status_of(&server, "/.well-known/jmap"), 200);
    assert_eq!(status_of(&server, "/events/?types=*&closeafter=no&ping=1"), 200);
    let kept = std::mem::take(&mut server.data.lock().unwrap().violations);
    assert_eq!(kept.len(), 1, "{kept:?}");
}

/// A refusal no one looked at fails the test when its server goes.
#[test]
#[should_panic(expected = "the client broke what the fake checks")]
fn a_refusal_left_unseen_fails_the_test() {
    let server = serve(Data::default());
    assert_eq!(status_of(&server, "/events/?types=Email&closeafter=no&ping=1"), 400);
}
