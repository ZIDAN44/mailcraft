//! Drafts on a real Exchange Web Services server (grommunio in Docker; never a real account),
//! run by hand, as `real_ews.rs`'s tests are:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/grommunio.sh <password>
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   cargo test -p mailcraft-net real_ews_drafts -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Microsoft Graph, which the issue is about, has no server to run here: its fake
//! (`fake_graph`) tells the same story.

use std::time::{Duration, Instant};

use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, Event, FolderRole, Job, Op, SyncStatus};

use crate::worker::{MemoryCredentials, Pool};

/// `url user password` from the environment, or `None` (the test is skipped).
fn server() -> Option<(String, String, String)> {
    let v = std::env::var("MAILCRAFT_REAL_EWS").ok()?;
    let mut parts = v.split_whitespace().map(str::to_string);
    Some((parts.next()?, parts.next()?, parts.next()?))
}

/// The next event `f` takes, within five minutes.
fn wait(pool: &mut Pool, what: &str, f: &dyn Fn(&Event) -> bool) -> Event {
    let end = Instant::now() + Duration::from_secs(300);
    while Instant::now() < end {
        if let Some(e) = pool.wait(Duration::from_millis(100))
            && f(&e)
        {
            return e;
        }
    }
    panic!("no {what}");
}

/// Issue #462 on a real server: a draft saved again before Drafts was listed after its first save
/// (the session knows no copy to replace, and hands the same Message-ID) leaves one copy in
/// Drafts, the newer, rather than two, one of which stayed once the message was sent.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_drafts_saved_again_before_listed_are_one_copy() {
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let store = crate::fake::store("real-ews-drafts");
    let mut pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    let account = AccountConfig { id: "x1".into(), email: user.clone(), username: user.clone(), ews: Some(url), ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret(password)) });
    wait(&mut pool, "online", &|e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let drafts = store.load_folders("x1").unwrap().into_iter().find(|f| f.role == FolderRole::Drafts).expect("Drafts").path;
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let id = format!("mc-462-{}-{at}@studio.example", std::process::id());
    let draft =
        |body: &str| format!("From: {user}\r\nTo: bo@vendor.example\r\nSubject: Draft {id}\r\nMessage-ID: <{id}>\r\n\r\n{body}\r\n").into_bytes();
    for body in ["One", "One two"] {
        pool.submit(Job::SaveDraft { account: "x1".into(), raw: draft(body), folder: drafts.clone(), replaces: None });
        match wait(&mut pool, "the draft saved", &|e| matches!(e, Event::DraftSaved { .. })) {
            Event::DraftSaved { error, .. } => assert_eq!(error, None),
            other => panic!("{other:?}"),
        }
    }
    pool.submit(Job::SyncFolder { account: "x1".into(), folder: drafts.clone() });
    wait(&mut pool, "Drafts listed", &|e| matches!(e, Event::FolderChanged { folder, .. } if *folder == drafts));
    let copies: Vec<_> = store
        .load_folder("x1", &drafts)
        .unwrap()
        .messages
        .iter()
        .filter(|m| mailcraft_model::thread::norm_id(&m.message_id) == id)
        .map(|m| m.key.clone())
        .collect();
    let bodies: Vec<String> = copies.iter().map(|k| String::from_utf8_lossy(&store.read_body(k).unwrap_or_default()).into_owned()).collect();
    eprintln!("copies in Drafts: {}", copies.len());
    // Taken away again either way.
    pool.submit(Job::Apply { account: "x1".into(), op: Op::Expunge { keys: copies.clone() } });
    wait(&mut pool, "the copies deleted", &|e| matches!(e, Event::FolderChanged { folder, .. } if *folder == drafts));
    assert_eq!(copies.len(), 1, "one copy of the draft");
    assert!(bodies.iter().all(|b| b.is_empty() || b.contains("One two")), "the newer: {bodies:?}");
}

/// Issue #568: a message's categories on a real server, both ways: put on by their names beside
/// the one another program gave, read back in the folder's listing and in the message's details,
/// and taken off.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_categories_go_both_ways() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_EWS") else { return };
    let mut p = v.split_whitespace();
    let (url, user, password) = (p.next().unwrap(), p.next().unwrap(), p.next().unwrap());
    let c = crate::ews::Client::connect(url, user, password, user).unwrap();
    *c.categories.listed.lock().unwrap() = vec![mailcraft_model::organize::Category { name: "Work".into(), keyword: "$label2".into(), color: 1 }];
    eprintln!("the server's list: {:?}", c.category_list());
    let store = crate::fake::store("real-ews-categories");
    let mut st = crate::jmap::State::default();
    crate::ews::list_folders(&c, &mut st, "x7").unwrap();
    let raw = format!("From: a@ews.test\r\nTo: {user}\r\nSubject: Categories\r\nMessage-ID: <cat{}@ews.test>\r\n\r\nx\r\n", crate::worker::now());
    let id = crate::ews::append(&c, &st, "INBOX", raw.as_bytes()).unwrap();
    let ids = [id.clone()];
    let mut kept = || {
        crate::ews::sync_folder(&c, &mut st, &store, "x7", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
        let n = st.number(&id);
        store.load_folder("x7", "INBOX").unwrap().messages.iter().find(|m| m.key.uid == n).map(|m| m.flags.keywords.clone()).unwrap()
    };
    // Another program's, then the user's own; read as new mail, and again as mail kept here.
    c.categorize_items(&ids, "red=20category", true).unwrap();
    c.categorize_items(&ids, "$label2", true).unwrap();
    let (new, again) = (kept(), kept());
    c.categorize_items(&ids, "red=20category", false).unwrap();
    let one = kept();
    c.categorize_items(&ids, "$label2", false).unwrap();
    let none = kept();
    c.call(&format!("<m:DeleteItem DeleteType=\"HardDelete\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>", crate::ews::esc(&id)))
        .unwrap();
    assert_eq!(new, ["$label2", "red=20category"]);
    assert_eq!(again, new);
    assert_eq!(one, ["$label2"]);
    assert!(none.is_empty(), "{none:?}");
}
