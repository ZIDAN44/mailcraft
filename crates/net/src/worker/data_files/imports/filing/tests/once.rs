//! Issue #494: two computers running one rule copy a message into a folder once between them.

use super::*;

const RAW: &[u8] = b"From: Zoe <zoe@studio.test>\r\nTo: me@studio.test\r\nSubject: Copied\r\nMessage-ID: <rule@studio.test>\r\nDate: Mon, 2 Nov 2026 10:00:00 +0000\r\n\r\nHi.\r\n";

fn key(uid: u32) -> MessageKey {
    MessageKey { account: "file".into(), folder: "Kept".into(), validity: 1, uid }
}

/// A computer connected to the server at `port`, with `messages` messages to copy.
fn computer(name: &str, port: u16, messages: u32) -> Pool {
    signed_in(name, AccountConfig { smtp: no_smtp(), ..imap_account("a1", port) }, "pw", "", messages)
}

/// A computer signed in to `account`, with `messages` messages to copy, `tag` in their ids.
fn signed_in(name: &str, account: AccountConfig, password: &str, tag: &str, messages: u32) -> Pool {
    let store = crate::fake::store(name);
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    for n in 1..=messages {
        let raw = String::from_utf8_lossy(RAW).replace("<rule@", &format!("<rule{tag}{n}@"));
        store.write_body(&key(n), raw.as_bytes()).unwrap();
    }
    let mut pool = Pool::new(store, std::sync::Arc::new(MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    pool.submit(Job::Start { account, password: Some(Secret(password.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool
}

/// Both at the same moment, forty messages: one of each is left, and neither says one failed.
#[test]
fn two_computers_rules_put_one_copy() {
    const MESSAGES: u32 = 40;
    let st = State::new();
    let port = serve_tcp(&st);
    let pools = [computer("once-one", port, MESSAGES), computer("once-two", port, MESSAGES)];
    copied_at_once(pools, "Archive", MESSAGES);
    let mut s = st.lock().unwrap();
    let mut ids: Vec<String> = s.mailbox("Archive").unwrap().msgs.iter().map(|m| mailcraft_mime::written_message_id(&m.raw)).collect();
    ids.sort();
    let mut wanted: Vec<String> = (1..=MESSAGES).map(|n| format!("rule{n}@studio.test")).collect();
    wanted.sort();
    assert_eq!(ids, wanted);
}

/// A message whose Message-ID only has this one's in it isn't it; a copy put by hand is put again.
#[test]
fn only_the_same_message_counts_as_there() {
    let st = State::new();
    let mut pool = computer("once-alike", serve_tcp(&st), 1);
    let alike = String::from_utf8_lossy(RAW).replace("<rule@", "<other-rule1@");
    st.lock().unwrap().add_raw("Archive", alike.into_bytes());
    let mut copy = |unless| {
        pool.submit(Job::FileCopies { account: "a1".into(), folder: "Archive".into(), mail: vec![(key(1), Flags::default())], moved: false, unless });
        until(&pool, "copied", |e| matches!(e, Event::CopiesFiled { .. }));
        st.lock().unwrap().mailbox("Archive").unwrap().msgs.len()
    };
    assert_eq!(copy(1), 2);
    assert_eq!(copy(1), 2, "there already");
    assert_eq!(copy(0), 3, "by hand: as asked");
}

/// Two computers that order the two copies differently (one over IMAP, the other over JMAP) each
/// take their own out: the last to do so puts its copy back, as a rule's move may follow.
#[test]
fn a_copy_is_put_back_when_both_were_taken_out() {
    use crate::fakes::{fake_ews, fake_graph, fake_jmap};
    let st = State::new();
    let mut pool = computer("once-both", serve_tcp(&st), 1);
    let (hold, putting) = crate::fake::Hold::on("APPEND");
    st.lock().unwrap().hold_on = Some(hold);
    pool.submit(Job::FileCopies { account: "a1".into(), folder: "Archive".into(), mail: vec![(key(1), Flags::default())], moved: false, unless: 1 });
    putting.came();
    let (hold, taking_out) = crate::fake::Hold::on("UID EXPUNGE");
    {
        let mut s = st.lock().unwrap();
        s.add_raw("Archive", String::from_utf8_lossy(RAW).replace("<rule@", "<rule1@").into_bytes());
        s.hold_on = Some(hold);
    }
    putting.go(crate::fake::LetGo::Answer);
    taking_out.came();
    st.lock().unwrap().mailbox("Archive").unwrap().msgs.remove(0);
    taking_out.go(crate::fake::LetGo::Answer);
    let seen = until(&pool, "copied", |e| matches!(e, Event::CopiesFiled { .. }));
    assert!(matches!(seen.last(), Some(Event::CopiesFiled { done, .. }) if done.len() == 1), "{seen:?}");
    assert_eq!(st.lock().unwrap().mailbox("Archive").unwrap().msgs.len(), 1, "IMAP");

    let early = || Some("2001-01-01T00:00:00Z".to_string());
    let mut d = fake_ews::Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    (d.twin, d.both_go) = (early(), true);
    let server = fake_ews::serve(d);
    assert_eq!(rule_copy(fake_ews::account("e1", &server.url), fake_ews::PASSWORD, "INBOX"), []);
    let d = server.data.lock().unwrap();
    assert_eq!((d.items.iter().filter(|i| i.folder == inbox).count(), d.both_go), (1, false), "EWS");

    let mut d = fake_graph::Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.folder("Drafts", None, Some("drafts"));
    (d.twin, d.both_go) = (early(), true);
    let server = fake_graph::serve(d);
    assert_eq!(rule_copy(fake_graph::account("g1", &server.base), fake_graph::TOKEN, "INBOX"), []);
    let d = server.data.lock().unwrap();
    assert_eq!((d.messages.len(), d.both_go), (1, false), "Graph");

    let mut d = fake_jmap::Data::default();
    d.mailbox("Inbox", None, Some("inbox"));
    (d.twin, d.both_go) = (Some("A".into()), true);
    let server = fake_jmap::serve(d);
    assert_eq!(rule_copy(fake_jmap::account("j1", &server.base), fake_jmap::PASSWORD, "INBOX"), []);
    let d = server.data.lock().unwrap();
    assert_eq!((d.emails.len(), d.both_go), (1, false), "JMAP");
}

/// The connection goes just after the copy went in, as another computer's is looked for: the
/// copy is there, so it's done, and the rule's move that waits for it goes on.
#[test]
fn a_copy_made_before_the_connection_went_is_done() {
    let st = State::new();
    let mut pool = computer("once-cut", serve_tcp(&st), 2);
    let (hold, looking) = crate::fake::Hold::on("SELECT \"Archive\"");
    st.lock().unwrap().hold_on = Some(hold);
    let mail = (1..=2).map(|n| (key(n), Flags::default())).collect();
    pool.submit(Job::FileCopies { account: "a1".into(), folder: "Archive".into(), mail, moved: false, unless: 1 });
    looking.came();
    looking.go(crate::fake::LetGo::AnswerThenHangUp);
    let seen = until(&pool, "copied", |e| matches!(e, Event::CopiesFiled { .. }));
    let Some(Event::CopiesFiled { done, failed, .. }) = seen.last() else { panic!() };
    assert_eq!((done.as_slice(), failed.len()), ([key(1)].as_slice(), 0), "{failed:?}");
    // The other, never tried, is said once the account isn't connected: the rule's waits for it.
    let seen = until(&pool, "the rest", |e| matches!(e, Event::CopiesFiled { .. }));
    assert!(matches!(seen.first(), Some(Event::Status { status: SyncStatus::Error { .. }, .. })), "{seen:?}");
    let Some(Event::CopiesFiled { done, failed, .. }) = seen.last() else { panic!() };
    assert_eq!((done.len(), failed.iter().map(|f| f.0.clone()).collect::<Vec<_>>()), (0, vec![key(2)]));
    assert_eq!(st.lock().unwrap().mailbox("Archive").unwrap().msgs.len(), 1);
}

/// Found in review of #583: the second message of one Message-ID of a folder being copied is put
/// beside the first, and stays; copied again after a stop, it isn't put a third time, however
/// little of the folder is known here.
#[test]
fn a_second_message_of_one_id_is_put_once() {
    use crate::fakes::{fake_ews, fake_graph, fake_jmap};
    let twice = |account: &dyn Fn() -> AccountConfig, password: &str, there: &dyn Fn() -> usize, kind: &str| {
        for (unless, left) in [(1, 1), (2, 2), (1, 2), (2, 2)] {
            assert_eq!(copy_unless(account(), password, "INBOX", unless), [], "{kind}");
            assert_eq!(there(), left, "{kind}, unless {unless}");
        }
    };
    let st = State::new();
    let port = serve_tcp(&st);
    let before = st.lock().unwrap().mailbox("INBOX").unwrap().msgs.len();
    let account = || AccountConfig { smtp: no_smtp(), ..imap_account("i1", port) };
    twice(&account, "pw", &|| st.lock().unwrap().mailbox("INBOX").unwrap().msgs.len() - before, "IMAP");

    let mut d = fake_ews::Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    let server = fake_ews::serve(d);
    let there = || server.data.lock().unwrap().items.iter().filter(|i| i.folder == inbox).count();
    twice(&|| fake_ews::account("e1", &server.url), fake_ews::PASSWORD, &there, "EWS");

    let mut d = fake_graph::Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.folder("Drafts", None, Some("drafts"));
    let server = fake_graph::serve(d);
    twice(&|| fake_graph::account("g1", &server.base), fake_graph::TOKEN, &|| server.data.lock().unwrap().messages.len(), "Graph");

    let mut d = fake_jmap::Data::default();
    d.mailbox("Inbox", None, Some("inbox"));
    let server = fake_jmap::serve(d);
    twice(&|| fake_jmap::account("j1", &server.base), fake_jmap::PASSWORD, &|| server.data.lock().unwrap().emails.len(), "JMAP");
}

/// The rule's copy of message 1 put in `folder`: the ones that couldn't be.
fn rule_copy(account: AccountConfig, password: &str, folder: &str) -> Vec<(MessageKey, String)> {
    copy_unless(account, password, folder, 1)
}

/// Message 1 put in `folder` unless it has that many of it: the ones that couldn't be.
fn copy_unless(account: AccountConfig, password: &str, folder: &str, unless: usize) -> Vec<(MessageKey, String)> {
    let id = account.id.clone();
    // Tests run at once: a folder for each call.
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let store = crate::fake::store(&format!("once-kind-{id}-{}", CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    crate::fakes::fake_dav::looked_for_today(&store, &id);
    store.write_body(&key(1), RAW).unwrap();
    let mut pool = Pool::new(store, std::sync::Arc::new(MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    pool.submit(Job::Start { account, password: Some(Secret(password.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::FileCopies { account: id, folder: folder.into(), mail: vec![(key(1), Flags::default())], moved: false, unless });
    let seen = until(&pool, "copied", |e| matches!(e, Event::CopiesFiled { .. }));
    let Some(Event::CopiesFiled { done, failed, .. }) = seen.last().cloned() else { panic!() };
    assert_eq!(done.len() + failed.len(), 1);
    failed
}

/// Another computer's copy comes beside this one's: this one's is taken out when it's the later
/// of them, and the other one never is, whatever it is (a copy put there by hand, say).
#[test]
fn only_the_copy_put_here_is_ever_taken_out() {
    use crate::fakes::{fake_ews, fake_graph, fake_jmap};
    const EARLY: &str = "2001-01-01T00:00:00Z";
    const LATE: &str = "2040-01-01T00:00:00Z";
    for (twin, left) in [(EARLY, vec![EARLY]), (LATE, vec!["this one", LATE])] {
        let mut d = fake_ews::Data::default();
        let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
        d.twin = Some(twin.into());
        let server = fake_ews::serve(d);
        assert_eq!(rule_copy(fake_ews::account("e1", &server.url), fake_ews::PASSWORD, "INBOX"), []);
        let told = |at: &str| if [EARLY, LATE].contains(&at) { at.to_string() } else { "this one".into() };
        let d = server.data.lock().unwrap();
        let there: Vec<String> = d.items.iter().filter(|i| i.folder == inbox).map(|i| told(&i.received)).collect();
        assert_eq!(there, left, "EWS");

        let mut d = fake_graph::Data::default();
        d.folder("Inbox", None, Some("inbox"));
        d.folder("Drafts", None, Some("drafts"));
        d.twin = Some(twin.into());
        let server = fake_graph::serve(d);
        assert_eq!(rule_copy(fake_graph::account("g1", &server.base), fake_graph::TOKEN, "INBOX"), []);
        let there: Vec<String> = server.data.lock().unwrap().messages.iter().map(|m| told(&m.received)).collect();
        assert_eq!(there, left, "Graph");

        // Its ids are `E1`, `E2`…
        let id = if twin == EARLY { "A" } else { "Z" };
        // (As Stalwart does it too: this one's id isn't the one it was made with any more.)
        for renames in [false, true] {
            let mut d = fake_jmap::Data::default();
            d.mailbox("Inbox", None, Some("inbox"));
            d.twin = Some(id.into());
            d.renames = renames;
            let server = fake_jmap::serve(d);
            assert_eq!(rule_copy(fake_jmap::account("j1", &server.base), fake_jmap::PASSWORD, "INBOX"), []);
            let there: Vec<bool> = server.data.lock().unwrap().emails.iter().map(|e| e.id == id).collect();
            assert_eq!(there, if twin == EARLY { vec![true] } else { vec![false, true] }, "JMAP, {renames}");
        }
    }
}

/// A JMAP server that keeps one message of each in the whole account refuses the copy of one it
/// has in another mailbox: that's no copy, and a rule's move waits for one. In the mailbox
/// itself, it's there.
#[test]
fn a_message_the_server_has_elsewhere_is_no_copy() {
    use crate::fakes::fake_jmap;
    for (folder, refused) in [("Archive", 1), ("INBOX", 0)] {
        let mut d = fake_jmap::Data::default();
        let inbox = d.mailbox("Inbox", None, Some("inbox"));
        d.mailbox("Archive", None, Some("archive"));
        d.deliver(&inbox, RAW, &[], "2026-11-02T10:00:00Z");
        d.one_of_each = true;
        let server = fake_jmap::serve(d);
        let failed = rule_copy(fake_jmap::account("j1", &server.base), fake_jmap::PASSWORD, folder);
        assert_eq!(failed.len(), refused, "{folder}: {failed:?}");
        assert_eq!(server.data.lock().unwrap().emails.len(), 1);
    }
}

/// Each of two computers puts a rule's copies of the same messages in `folder`, at the same moment.
fn copied_at_once(pools: [Pool; 2], folder: &str, messages: u32) {
    let start = std::sync::Arc::new(std::sync::Barrier::new(2));
    let both = pools.map(|mut pool| {
        let folder = folder.to_string();
        let start = start.clone();
        std::thread::spawn(move || {
            let mail = (1..=messages).map(|n| (key(n), Flags::default())).collect();
            start.wait();
            pool.submit(Job::FileCopies { account: "a1".into(), folder, mail, moved: false, unless: 1 });
            let seen = until(&pool, "copied", |e| matches!(e, Event::CopiesFiled { .. }));
            let Some(Event::CopiesFiled { done, failed, .. }) = seen.last() else { panic!() };
            assert_eq!((done.len(), failed.len()), (messages as usize, 0), "{failed:?}");
        })
    });
    both.into_iter().for_each(|t| t.join().unwrap());
}

/// The same with a real server, by hand: each message is there once. `MAILCRAFT_REAL_ONCE` is an IMAP
/// server in plain text (`host:port user password`), an Exchange server (`url user password`) or a JMAP one
/// (`jmap=url user password`);
/// the folder is the Inbox, so it runs with a mailbox of its own.
#[test]
#[ignore = "needs a real server in MAILCRAFT_REAL_ONCE"]
fn real_two_computers_rules_put_one_copy() {
    const MESSAGES: u32 = 25;
    let Ok(v) = std::env::var("MAILCRAFT_REAL_ONCE") else { return eprintln!("MAILCRAFT_REAL_ONCE isn't set: skipped") };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [at, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_ONCE: server user password") };
    let named = |account: AccountConfig| AccountConfig { email: user.to_string(), username: user.to_string(), ..account };
    let account = match (at.strip_prefix("jmap="), at.rsplit_once(':').filter(|_| !at.contains("//"))) {
        (Some(base), _) => named(crate::fakes::fake_jmap::account("a1", base)),
        (None, Some((host, port))) => {
            let imap = mailcraft_model::ServerConfig { host: host.into(), port: port.parse().unwrap(), security: mailcraft_model::Security::None };
            named(AccountConfig { imap, smtp: no_smtp(), ..imap_account("a1", 1) })
        }
        (None, None) => named(crate::fakes::fake_ews::account("a1", at)),
    };
    let tag = format!("{}-", now());
    let pools = ["real-once-one", "real-once-two"].map(|name| signed_in(name, account.clone(), password, &tag, MESSAGES));
    copied_at_once(pools, "INBOX", MESSAGES);
    // As a third reads it.
    let store = crate::fake::store("real-once-read");
    crate::fakes::fake_dav::looked_for_today(&store, "a1");
    let mut pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    pool.opts.prefetch = 0;
    pool.submit(Job::Start { account, password: Some(Secret(password.to_string())) });
    until(&pool, "the Inbox", |e| matches!(e, Event::FolderChanged { folder, .. } if folder == "INBOX"));
    let ours = |id: &str| id.starts_with(&format!("rule{tag}"));
    let mut there: Vec<String> =
        store.load_folder("a1", "INBOX").unwrap().messages.iter().map(|m| m.message_id.clone()).filter(|i| ours(i)).collect();
    there.sort();
    let mut wanted: Vec<String> = (1..=MESSAGES).map(|n| format!("rule{tag}{n}@studio.test")).collect();
    wanted.sort();
    assert_eq!(there, wanted);
}
