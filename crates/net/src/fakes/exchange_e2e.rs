//! An Exchange account's stories, told the same over EWS and over Graph: each fake's tests give
//! them the account (or a way to sync it) and a way to fill and read back their server.

use std::sync::Arc;

use mailcraft_model::job::{Secret, Vacation};
use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};
use mailcraft_model::{AccountConfig, Event, Flag, FolderRole, Job, Op, SyncStatus};
use mailcraft_store::Store;

use crate::waiting::{eventually, until};

/// A message as the server holds it.
pub(super) struct OnServer {
    pub read: bool,
    pub flagged: bool,
    /// Its folder's id.
    pub folder: String,
}

/// What the story needs of a fake Exchange server.
pub(super) trait Exchange {
    /// The id of the folder at the top of the mailbox.
    const TOP: &'static str;
    /// Whether a moved message keeps its id (Graph's immutable ids) rather than getting a new one
    /// (EWS).
    const MOVES_KEEP_IDS: bool;
    /// What the error says when a recipient is refused.
    const NO_SUCH_RECIPIENT: &'static str;
    /// A mail folder made (under the folder `parent`, at the top for none; `known` its
    /// well-known name): its id.
    fn folder(&self, name: &str, parent: Option<&str>, known: Option<&str>) -> String;
    /// `raw` delivered into the folder `folder`, read or not, received at `at`: its id.
    fn deliver(&self, folder: &str, raw: &[u8], read: bool, at: &str) -> String;
    /// The message `id`'s source refused from now on.
    fn unreadable(&self, id: &str);
    /// The message `id`, while it's there.
    fn message(&self, id: &str) -> Option<OnServer>;
    /// Whether a message whose source has `words` is in the folder `folder`.
    fn holds(&self, folder: &str, words: &str) -> bool;
    /// How many messages the folder `folder` has.
    fn count(&self, folder: &str) -> usize;
    /// The parent's id of the folder named `name`, while there's one so named.
    fn parent(&self, name: &str) -> Option<String>;
    /// How many drafts the mailbox has.
    fn drafts(&self) -> usize;
    /// The source of the last message sent.
    fn last_sent(&self) -> Option<Vec<u8>>;
    /// Checks the server keeps the automatic replies `v`, just set.
    fn replies_are(&self, v: &Vacation);
    /// The work time the mailbox keeps, as the server has it.
    fn work_time(&self) -> Option<WorkHours>;
    /// Checks of this server's own once the account is first synced.
    fn after_first_sync(&self) {}
    /// Checks of this server's own at the end.
    fn at_the_end(&self) {}
}

/// An Exchange account through the worker: signing in (a refused secret, then the right one),
/// the folder list and first sync, opening, reading, flagging and moving a message, making,
/// renaming and deleting a folder, the automatic replies (each of `replies` set in turn, then a
/// change refused), emptying Deleted Items and deleting for good, sending (with a Bcc, and to
/// someone refused) and a draft replacing its earlier copy. `wrong` is a secret the server
/// refuses, `secret` the one it takes.
pub(super) fn an_exchange_account_end_to_end<S: Exchange>(
    name: &str,
    account: AccountConfig,
    wrong: &str,
    secret: &str,
    replies: &[Vacation],
    server: &S,
) {
    let me = account.email.clone();
    let mail = |subject: &str, id: &str| {
        format!("From: Zoe Park <zoe@contoso.example>\r\nTo: {me}\r\nSubject: {subject}\r\nMessage-ID: <{id}@x>\r\n\r\nHello about {subject}.\r\n")
            .into_bytes()
    };
    let inbox = server.folder("Inbox", None, Some("inbox"));
    let drafts = server.folder("Drafts", None, Some("drafts"));
    let sent = server.folder("Sent Items", None, Some("sentitems"));
    let trash = server.folder("Deleted Items", None, Some("deleteditems"));
    server.folder("Outbox", None, Some("outbox"));
    let projects = server.folder("Projects", None, None);
    server.folder("2024", Some(&projects), None);
    let first = server.deliver(&inbox, &mail("Storyboard", "m1"), true, "2024-05-06T09:00:00Z");
    let second = server.deliver(&inbox, &mail("Sound mix", "m2"), false, "2024-05-06T10:00:00Z");
    server.deliver(&projects, &mail("Plan", "m3"), true, "2024-05-01T10:00:00Z");

    let store = crate::fakes::fake::store(name);
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    assert!(!account.is_local() && account.is_api());

    // A secret the server refuses means signing in again.
    pool.submit(Job::Start { account: account.clone(), password: Some(Secret(wrong.into())) });
    until(&pool, "sign in again", |e| matches!(e, Event::Status { status: SyncStatus::NeedsPassword { .. }, .. }));

    pool.submit(Job::Start { account: account.clone(), password: Some(Secret(secret.into())) });
    let seen = until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let folders = seen
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::Folders { folders, .. } => Some(folders.clone()),
            _ => None,
        })
        .unwrap();
    let mut paths: Vec<&str> = folders.iter().map(|f| f.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(
        paths,
        ["Deleted Items", "Drafts", "INBOX", "Projects", "Projects/2024", "Sent Items"],
        "pages followed, children listed; no Outbox, no calendar"
    );
    let role = |p: &str| folders.iter().find(|f| f.path == p).unwrap().role;
    assert_eq!((role("Sent Items"), role("Deleted Items")), (FolderRole::Sent, FolderRole::Trash));
    let inbox_folder = folders.iter().find(|f| f.path == "INBOX").unwrap();
    assert_eq!((inbox_folder.total, inbox_folder.unread), (2, 1));
    let st = store.load_folder("a1", "INBOX").unwrap();
    let subjects: Vec<&str> = st.messages.iter().map(|m| m.subject.as_str()).collect();
    assert_eq!(subjects, ["Sound mix", "Storyboard"], "newest first");
    assert!(st.messages[1].flags.seen && !st.messages[0].flags.seen);
    assert_eq!(st.messages[0].from.email, "zoe@contoso.example");
    assert!(store.has_body(&st.messages[0].key), "the newest sources are downloaded");
    server.after_first_sync();

    // Open a message whose source isn't cached.
    let key = st.messages[0].key.clone();
    store.remove_body(&key);
    pool.submit(Job::FetchBody { key: key.clone() });
    until(&pool, "body", |e| matches!(e, Event::Body { key: k, raw } if *k == key && raw.starts_with(b"From:")));

    // Read, flag, move: Graph keeps the message's id, Exchange's own web service gives it a new one.
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key.clone()], flag: Flag::Seen, on: true } });
    eventually("read on the server", || server.message(&second).is_some_and(|m| m.read));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::SetFlag { keys: vec![key.clone()], flag: Flag::Flagged, on: true } });
    eventually("flagged on the server", || server.message(&second).is_some_and(|m| m.flagged));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::Move { keys: vec![key.clone()], to: "Projects".into() } });
    eventually("moved on the server", || {
        server.holds(&projects, "Sound mix") && (!S::MOVES_KEEP_IDS || server.message(&second).is_some_and(|m| m.folder == projects))
    });
    until(&pool, "the move shows in Projects", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Projects"));
    let in_projects = || {
        store
            .load_folder("a1", "Projects")
            .unwrap()
            .messages
            .iter()
            .any(|m| m.subject == "Sound mix" && m.flags.flagged && (!S::MOVES_KEEP_IDS || m.key.uid == key.uid))
    };
    if S::MOVES_KEEP_IDS {
        assert!(in_projects(), "in Projects here as the move is said, flagged, its number kept");
    } else {
        eventually("in Projects here, flagged", in_projects);
    }

    // Folders: create inside Projects, rename and move it to the top, delete it.
    pool.submit(Job::Apply { account: "a1".into(), op: Op::CreateFolder { path: "Projects/Caf&AOk-".into() } });
    eventually("created", || server.parent("Café").is_some_and(|p| p == projects));
    until(&pool, "folder list", |e| matches!(e, Event::Folders { folders, .. } if folders.iter().any(|f| f.path == "Projects/Caf&AOk-")));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::RenameFolder { from: "Projects/Caf&AOk-".into(), to: "Clients".into() } });
    eventually("renamed", || server.parent("Clients").is_some_and(|p| p == S::TOP));
    until(&pool, "renamed in the list", |e| matches!(e, Event::Folders { folders, .. } if folders.iter().any(|f| f.path == "Clients")));
    pool.submit(Job::Apply { account: "a1".into(), op: Op::DeleteFolder { path: "Clients".into() } });
    eventually("deleted", || server.parent("Clients").is_none());

    // Automatic replies.
    pool.submit(Job::GetVacation { account: "a1".into() });
    until(&pool, "replies read", |e| matches!(e, Event::Vacation { vacation: Some(v), error: None, .. } if !v.enabled));
    for v in replies {
        pool.submit(Job::SetVacation { account: "a1".into(), vacation: v.clone() });
        until(&pool, "replies set", |e| matches!(e, Event::Vacation { vacation: Some(got), error: None, .. } if got == v));
        server.replies_are(v);
    }
    let last = replies.last().cloned().unwrap();
    pool.submit(Job::SetVacation { account: "a1".into(), vacation: Vacation { text: "refuse".into(), ..last.clone() } });
    until(&pool, "a refused change", |e| matches!(e, Event::Vacation { vacation: Some(v), error: Some(_), .. } if *v == last));

    // The work time (gap 9): read (Exchange has none till Outlook sets one; Graph always has
    // one), written in the zone it's in while it's still as read, read back as written; one
    // that can't be worked isn't sent, nor one over a work time changed since it was read.
    let answer = |events: Vec<Event>| {
        events.into_iter().rev().find_map(|e| if let Event::WorkTime { work, written, .. } = e { Some((work, written)) } else { None })
    };
    pool.submit(Job::WorkTime { account: "a1".into(), request: 0, set: None, seen: None });
    let (read, written) = answer(until(&pool, "work time read", |e| matches!(e, Event::WorkTime { error: None, .. }))).unwrap();
    assert!(!written, "only read");
    let p = WorkPeriod { days: 0b100_0011, start: 7 * 60 + 30, end: 16 * 60 };
    let zone = WorkZone { name: Some("W. Europe Standard Time".into()), bias: -60, ..WorkZone::default() };
    pool.submit(Job::WorkTime { account: "a1".into(), request: 0, set: Some(WorkHours { periods: vec![p], zone }), seen: read });
    let events = until(&pool, "work time set", |e| matches!(e, Event::WorkTime { work: Some(h), error: None, .. } if h.periods == [p]));
    assert_eq!(answer(events).map(|a| a.1), Some(true), "written");
    let kept = server.work_time().unwrap();
    assert_eq!((kept.periods.clone(), kept.zone.name.as_deref()), (vec![p], Some("W. Europe Standard Time")), "kept by the server, in its zone");
    // Changed again in the mailbox's zone: in place (Exchange's document there, its zone kept),
    // to the day's end (midnight, written as the day's last second: Graph refuses 24:00).
    let q = WorkPeriod { days: 0b001_1100, start: 9 * 60, end: 24 * 60 };
    pool.submit(Job::WorkTime {
        account: "a1".into(),
        request: 0,
        set: Some(WorkHours { periods: vec![q], zone: kept.zone.clone() }),
        seen: Some(kept.clone()),
    });
    until(&pool, "work time changed", |e| matches!(e, Event::WorkTime { work: Some(h), error: None, .. } if h.periods == [q]));
    let now = server.work_time().unwrap();
    assert_eq!((now.periods.clone(), now.zone.clone()), (vec![q], kept.zone.clone()), "its zone as it was");
    // One that was seen before that change (made in Outlook meanwhile, say) isn't written.
    let r = WorkPeriod { days: 0b001_1111, start: 6 * 60, end: 14 * 60 };
    pool.submit(Job::WorkTime {
        account: "a1".into(),
        request: 0,
        set: Some(WorkHours { periods: vec![r], zone: kept.zone.clone() }),
        seen: Some(kept),
    });
    let events = until(&pool, "a change over one unseen", |e| matches!(e, Event::WorkTime { work: Some(_), error: None, .. }));
    assert_eq!(answer(events), Some((Some(now.clone()), false)), "the mailbox's as it is, not written");
    // In another zone (hours that wouldn't fit in the mailbox's day): written with it.
    let hawaii = WorkZone { name: Some("Hawaiian Standard Time".into()), bias: 600, ..WorkZone::default() };
    pool.submit(Job::WorkTime { account: "a1".into(), request: 0, set: Some(WorkHours { periods: vec![q], zone: hawaii }), seen: Some(now) });
    until(
        &pool,
        "work time in another zone",
        |e| matches!(e, Event::WorkTime { work: Some(h), error: None, .. } if h.zone.name.as_deref() == Some("Hawaiian Standard Time")),
    );
    let there = server.work_time().unwrap();
    assert_eq!((there.periods.clone(), there.zone.offset_at(0)), (vec![q], -10 * 3600));
    let wrong = WorkHours { periods: vec![WorkPeriod { start: 600, end: 500, ..q }], zone: WorkZone::default() };
    pool.submit(Job::WorkTime { account: "a1".into(), request: 0, set: Some(wrong), seen: Some(there) });
    until(&pool, "a work time that can't be worked", |e| matches!(e, Event::WorkTime { work: None, error: Some(_), .. }));
    assert_eq!(server.work_time().map(|h| h.periods), Some(vec![q]), "left as it was");

    // Empty Deleted Items; delete for good.
    for i in 0..3 {
        server.deliver(&trash, &mail(&format!("Old {i}"), &format!("t{i}")), true, "2024-01-01T00:00:00Z");
    }
    pool.submit(Job::Apply { account: "a1".into(), op: Op::EmptyFolder { path: "Deleted Items".into() } });
    eventually("emptied", || server.count(&trash) == 0);
    let gone = store.load_folder("a1", "INBOX").unwrap().messages.iter().find(|m| m.subject == "Storyboard").unwrap().key.clone();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::Expunge { keys: vec![gone] } });
    eventually("deleted for good", || server.message(&first).is_none());

    // Send: the Bcc goes in the MIME for Exchange; Sent Items has the copy.
    let raw = format!("From: {me}\r\nTo: zoe@contoso.example\r\nSubject: e2e\r\nMessage-ID: <e2e@x>\r\n\r\nhi\r\n").into_bytes();
    let send = |id: u64, to: Vec<String>| Job::Send {
        account: "a1".into(),
        id,
        raw: raw.clone(),
        from: me.clone(),
        recipients: to,
        sent_folder: Some("Sent Items".into()),
    };
    pool.submit(send(7, vec!["zoe@contoso.example".into(), "boss@contoso.example".into()]));
    until(&pool, "sent", |e| matches!(e, Event::Sent { id: 7, .. }));
    until(&pool, "the copy in Sent", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Sent Items"));
    let out = String::from_utf8(server.last_sent().unwrap()).unwrap();
    assert!(out.starts_with("Bcc: boss@contoso.example\r\nFrom:"), "{out}");
    assert!(server.count(&sent) > 0);
    pool.submit(send(8, vec!["nobody@contoso.example".into()]));
    until(&pool, "refused", |e| matches!(e, Event::SendFailed { id: 8, error, .. } if error.contains(S::NO_SUCH_RECIPIENT)));

    // A draft replaces its earlier copy.
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft one", "d1"), folder: "Drafts".into(), replaces: None });
    until(&pool, "draft", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "Drafts"));
    let draft = store.load_folder("a1", "Drafts").unwrap().messages.iter().find(|m| m.subject == "Draft one").unwrap().key.clone();
    assert!(store.load_folder("a1", "Drafts").unwrap().messages.iter().any(|m| m.flags.draft));
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft two", "d2"), folder: "Drafts".into(), replaces: Some(draft) });
    eventually("one draft left", || server.drafts() == 1);
    // Saved again before Drafts was listed after that save (the session knows no copy to
    // replace, and hands the same Message-ID): the copy of that Message-ID goes, as on IMAP,
    // rather than staying in Drafts once the message is sent (#462).
    pool.submit(Job::SaveDraft { account: "a1".into(), raw: mail("Draft three", "d2"), folder: "Drafts".into(), replaces: None });
    eventually("saved again", || server.holds(&drafts, "Draft three"));
    eventually("the earlier copy of the same Message-ID replaced", || server.drafts() == 1);
    let listed = || store.load_folder("a1", "Drafts").unwrap().messages.iter().map(|m| m.subject.clone()).collect::<Vec<_>>();
    eventually("Drafts listed with the newer copy alone", || listed() == ["Draft three"]);

    // A folder marked read, mail not synced here too (issue #197).
    let unread: Vec<String> = (0..3)
        .map(|i| server.deliver(&inbox, &mail(&format!("Unread {i}"), &format!("u{i}")), false, &format!("2020-01-0{}T00:00:00Z", i + 1)))
        .collect();
    pool.submit(Job::Apply { account: "a1".into(), op: Op::MarkFolderRead { path: "INBOX".into() } });
    eventually("all read on the server", || unread.iter().all(|id| server.message(id).is_some_and(|m| m.read)));
    server.at_the_end();
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A message whose source the server won't give doesn't stop the folder: the others download,
/// and the folder syncs. `sync` lists the account's (`a1`) folders and syncs its Inbox into the
/// store.
pub(super) fn one_unreadable_message_holds_up_nothing(name: &str, server: &impl Exchange, sync: impl FnOnce(&Store)) {
    let mail =
        |s: &str| format!("From: Zoe <zoe@studio.example>\r\nTo: me@x.example\r\nSubject: {s}\r\nMessage-ID: <{s}@x>\r\n\r\nHello.\r\n").into_bytes();
    let inbox = server.folder("Inbox", None, Some("inbox"));
    server.deliver(&inbox, &mail("one"), false, "2026-10-01T09:00:00Z");
    let bad = server.deliver(&inbox, &mail("two"), false, "2026-10-01T10:00:00Z");
    server.deliver(&inbox, &mail("three"), false, "2026-10-01T11:00:00Z");
    server.unreadable(&bad);
    let store = crate::fakes::fake::store(name);
    sync(&store);
    let fs = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!(fs.messages.len(), 3);
    let with_body: Vec<&str> = fs.messages.iter().filter(|m| store.has_body(&m.key)).map(|m| m.subject.as_str()).collect();
    assert_eq!(with_body, ["three", "one"], "the others downloaded");
}

/// Downloading ahead stopped by failures running (three in a row): those already brought down
/// are kept, not left to be downloaded again. `sync` returns the error the folder stopped with.
pub(super) fn downloads_before_a_stop_are_kept(name: &str, server: &impl Exchange, sync: impl FnOnce(&Store)) {
    let mail =
        |s: &str| format!("From: Zoe <zoe@studio.example>\r\nTo: me@x.example\r\nSubject: {s}\r\nMessage-ID: <{s}@x>\r\n\r\nHello.\r\n").into_bytes();
    let inbox = server.folder("Inbox", None, Some("inbox"));
    for (s, at) in [("one", "09"), ("two", "10"), ("three", "11")] {
        let bad = server.deliver(&inbox, &mail(s), false, &format!("2026-10-01T{at}:00:00Z"));
        server.unreadable(&bad);
    }
    server.deliver(&inbox, &mail("four"), false, "2026-10-01T12:00:00Z");
    server.deliver(&inbox, &mail("five"), false, "2026-10-01T13:00:00Z");
    let store = crate::fakes::fake::store(name);
    sync(&store);
    let fs = store.load_folder("a1", "INBOX").unwrap();
    let with_body: Vec<&str> = fs.messages.iter().filter(|m| store.has_body(&m.key)).map(|m| m.subject.as_str()).collect();
    assert_eq!(with_body, ["five", "four"], "those downloaded before the stop kept");
}
