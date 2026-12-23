//! The drafts kept on this computer as they're kept: a short list, each source a file of its own;
//! and those an earlier version kept, each source in the list itself, moved into it with none
//! lost or doubled, whenever MailCraft stops.

use super::*;
use super::{kept_texts, on_the_server, with_drafts};

fn text(n: usize) -> String {
    format!("From: me@studio.example\r\nSubject: Plans {n}\r\nMessage-ID: <old{n}@studio.example>\r\n\r\nwritten before\r\n")
}

/// The kept drafts' list as an earlier version wrote it: each source in it, a byte a number.
fn kept_by_an_earlier_version(store: &Store, texts: &[String]) {
    let old: Vec<PendingDraft> =
        texts.iter().map(|t| PendingDraft { folder: "Drafts".into(), replaces: None, raw: t.clone().into_bytes(), held: false }).collect();
    store.save_account_doc("a1", PENDING_DRAFTS, &old).unwrap();
    let written = store.load_account_doc_bytes("a1", PENDING_DRAFTS).unwrap().unwrap();
    assert!(written.starts_with(br#"[{"folder":"Drafts","replaces":null,"raw":[70,114,111,109,"#), "{}", String::from_utf8_lossy(&written));
}

fn old_list_there(store: &Store) -> bool {
    store.load_account_doc_bytes("a1", PENDING_DRAFTS).unwrap().is_some()
}

/// Drafts an earlier version kept are moved into the list as it's read, ahead of one kept after
/// them, and all filed at the next connection, in order; the old list goes, and each source with
/// its draft. The list itself stays small whatever the drafts' size.
#[test]
fn drafts_an_earlier_version_kept_are_moved_and_filed() {
    let (st, store, account) = with_drafts("kept-moved");
    let mut texts: Vec<String> = (1..=3).map(text).collect();
    kept_by_an_earlier_version(&store, &texts);
    let big = format!("From: me@studio.example\r\nSubject: Big\r\nMessage-ID: <big@studio.example>\r\n\r\n{}\r\n", "x".repeat(256 << 10));
    keep_draft(&store, "a1", "Drafts", None, big.clone().into_bytes(), false, &Order::default()).unwrap();
    texts.push(big);
    assert_eq!(kept_texts(&store), texts);
    assert!(!old_list_there(&store), "the old list removed once moved");
    assert_eq!(store.kept_draft_ids("a1").len(), 4, "a source each");
    let list = store.load_account_doc_bytes("a1", KEPT_DRAFTS).unwrap().unwrap();
    assert!(list.len() < 1500, "the list is {} bytes", list.len());
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    eventually("every draft filed", || on_the_server(&st).len() == 4 && kept_texts(&store).is_empty());
    assert_eq!(on_the_server(&st), texts);
    assert!(store.kept_draft_ids("a1").is_empty(), "no source left");
    pool.submit(Job::Remove { account: "a1".into() });
    drop(pool);
}

/// Stopped as the drafts were moved, after the new list was written and before the old one was
/// removed: both are there, and read again, the drafts aren't doubled; each is filed once.
#[test]
fn stopped_after_the_move_the_drafts_are_not_doubled() {
    let (st, store, account) = with_drafts("kept-moved-twice");
    let texts: Vec<String> = (1..=3).map(text).collect();
    kept_by_an_earlier_version(&store, &texts);
    assert_eq!(kept_texts(&store), texts);
    // The old list as it was before it was removed.
    kept_by_an_earlier_version(&store, &texts);
    assert_eq!(kept_texts(&store), texts, "not doubled");
    assert!(!old_list_there(&store));
    assert_eq!(store.kept_draft_ids("a1").len(), 3, "no source written twice");
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    eventually("every draft filed", || on_the_server(&st).len() == 3 && kept_texts(&store).is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(on_the_server(&st), texts, "each filed once");
    pool.submit(Job::Remove { account: "a1".into() });
    drop(pool);
}

/// The move failing part way (the new list, or a source, can't be written): nothing is lost,
/// nothing left over, and the next read moves them, once.
#[test]
fn a_move_that_fails_loses_nothing() {
    let store = Store::failing();
    let texts: Vec<String> = (1..=2).map(text).collect();
    kept_by_an_earlier_version(&store, &texts);
    let newer = text(3);
    for fails in [KEPT_DRAFTS, ".eml"] {
        store.fail(None, Some(fails));
        assert!(keep_draft(&store, "a1", "Drafts", None, newer.clone().into_bytes(), false, &Order::default()).is_err(), "{fails}");
        store.fail(None, None);
        assert!(old_list_there(&store), "{fails}: the old list stays");
        assert!(store.kept_draft_ids("a1").is_empty(), "{fails}: no source left over");
    }
}

/// The old list can't be removed once its drafts were moved (another program has it open): the
/// drafts are kept and read all the same (keeping one failed, and none was filed, for as long as
/// it stayed), and it isn't moved a second time: a draft filed meanwhile doesn't come back.
/// It goes at the first read that can remove it; another old list after it is moved as any.
#[test]
fn an_old_list_that_cant_be_removed_is_moved_once() {
    let store = Store::failing();
    let texts: Vec<String> = (1..=2).map(text).collect();
    kept_by_an_earlier_version(&store, &texts);
    let newer = text(3);
    store.fail(None, Some(PENDING_DRAFTS));
    keep_draft(&store, "a1", "Drafts", None, newer.clone().into_bytes(), false, &Order::default()).unwrap();
    assert_eq!(kept_texts(&store), [texts[0].clone(), texts[1].clone(), newer.clone()]);
    assert!(old_list_there(&store));
    // The first is filed: off the list, as its filing takes it.
    let mut list: Vec<serde_json::Value> = store.load_account_doc("a1", KEPT_DRAFTS).unwrap();
    list.remove(0);
    store.save_account_doc("a1", KEPT_DRAFTS, &list).unwrap();
    assert_eq!(kept_texts(&store), [texts[1].clone(), newer.clone()], "not moved again");
    store.fail(None, None);
    assert_eq!(kept_texts(&store), [texts[1].clone(), newer.clone()]);
    assert!(!old_list_there(&store), "removed once it can be");
    assert!(store.load_account_doc_bytes("a1", "drafts-pending-moved.json").unwrap().is_none(), "and the note of it");
    let later = text(4);
    kept_by_an_earlier_version(&store, std::slice::from_ref(&later));
    assert_eq!(kept_texts(&store), [texts[1].clone(), newer, later]);
    assert!(!old_list_there(&store));
}

/// A source no draft in the list names (MailCraft stopped between writing it and the list) is
/// removed; but not while a damaged list is set aside, whose draft it may be.
#[test]
fn a_source_no_draft_names_is_removed_unless_a_damaged_list_may() {
    let store = crate::fake::store("kept-sweep");
    for n in 1..=2 {
        keep_draft(&store, "a1", "Drafts", None, text(n).into_bytes(), false, &Order::default()).unwrap();
    }
    std::fs::write(store.root().join("a1").join(KEPT_DRAFTS), b"[{\"id\":").unwrap();
    assert!(kept_texts(&store).is_empty(), "a damaged list is set aside");
    sweep_kept(&store, "a1", &[]);
    assert_eq!(store.kept_draft_ids("a1").len(), 2, "its drafts' sources stay");
    std::fs::remove_file(store.root().join("a1").join(format!("{KEPT_DRAFTS}.bad"))).unwrap();
    sweep_kept(&store, "a1", &[]);
    assert!(store.kept_draft_ids("a1").is_empty(), "removed");
}

/// A draft held back (`held`: one an earlier version kept as it was, of an account that
/// encrypts, which the session couldn't open again yet, GHSA-8cfv-w723-3rmf) is never filed; the
/// others are, and it stays kept, its source too.
#[test]
fn a_held_draft_is_never_filed() {
    let (st, store, account) = with_drafts("kept-held");
    let texts: Vec<String> = (1..=2).map(text).collect();
    for t in &texts {
        keep_draft(&store, "a1", "Drafts", None, t.clone().into_bytes(), false, &Order::default()).unwrap();
    }
    let mut list: Vec<serde_json::Value> = store.load_account_doc("a1", KEPT_DRAFTS).unwrap();
    if let Some(o) = list.first_mut().and_then(|e| e.as_object_mut()) {
        o.insert("held".into(), serde_json::Value::Bool(true));
    }
    store.save_account_doc("a1", KEPT_DRAFTS, &list).unwrap();
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    pool.submit(Job::Start { account, password: Some(Secret("pw".into())) });
    eventually("the other filed", || on_the_server(&st).len() == 1);
    // Its kept copy goes once the server has said it has it, however long that takes.
    eventually("the other kept no more", || kept_texts(&store).len() == 1);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(on_the_server(&st), texts[1..], "the held one isn't");
    assert_eq!(kept_texts(&store), texts[..1], "it stays kept");
    assert_eq!(store.kept_draft_ids("a1").len(), 1, "with its source");
    pool.submit(Job::Remove { account: "a1".into() });
    drop(pool);
}

/// Found in review: a draft kept as MailCraft closed was said done to no one, so the window
/// closed whatever happened, and a message to be encrypted stayed kept as it was. It's said kept,
/// or not, with why.
#[test]
fn a_draft_kept_on_close_is_said_kept_or_not() {
    let store = Store::failing();
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    let raw = |n: u8| format!("Subject: Plans\r\nMessage-ID: <kept{n}@studio.example>\r\n\r\nto finish\r\n").into_bytes();
    pool.submit(Job::KeepDraft { account: "a1".into(), raw: raw(1), folder: "Drafts".into(), replaces: None });
    let said = pool.poll();
    assert!(said.iter().any(|e| matches!(e, Event::DraftKept { message_id, error: None, .. } if message_id == "kept1@studio.example")), "{said:?}");
    store.fail(None, Some(KEPT_DRAFTS));
    pool.submit(Job::KeepDraft { account: "a1".into(), raw: raw(2), folder: "Drafts".into(), replaces: None });
    let said = pool.poll();
    assert!(
        said.iter().any(|e| matches!(e, Event::DraftKept { message_id, error: Some(_), .. } if message_id == "kept2@studio.example")),
        "{said:?}"
    );
    store.fail(None, None);
    drop(pool);
}

/// A draft the session held back in the list an earlier version kept (one not encrypted, of an
/// account that encrypts, GHSA-8cfv-w723-3rmf) is moved held: never filed.
#[test]
fn an_old_draft_held_back_is_moved_held() {
    let store = Store::failing();
    let texts: Vec<String> = (1..=2).map(text).collect();
    let old: Vec<PendingDraft> = texts
        .iter()
        .enumerate()
        .map(|(i, t)| PendingDraft { folder: "Drafts".into(), replaces: None, raw: t.clone().into_bytes(), held: i == 0 })
        .collect();
    store.save_account_doc("a1", PENDING_DRAFTS, &old).unwrap();
    assert_eq!(kept_texts(&store), texts);
    let list: Vec<serde_json::Value> = store.load_account_doc("a1", KEPT_DRAFTS).unwrap();
    let held: Vec<bool> = list.iter().map(|e| e.get("held").and_then(serde_json::Value::as_bool).unwrap_or(false)).collect();
    assert_eq!(held, [true, false]);
}

/// Found in review: the kept drafts' list was read whole whatever its size. Past what it can
/// be, it isn't read, and stays as it is.
#[test]
fn a_kept_list_too_large_isnt_read() {
    let store = Store::failing();
    keep_draft(&store, "a1", "Drafts", None, text(1).into_bytes(), false, &Order::default()).unwrap();
    let mut list: Vec<serde_json::Value> = store.load_account_doc("a1", KEPT_DRAFTS).unwrap();
    if let Some(o) = list.first_mut().and_then(|e| e.as_object_mut()) {
        o.insert("note".into(), serde_json::Value::String("x".repeat(17 << 20)));
    }
    store.save_account_doc("a1", KEPT_DRAFTS, &list).unwrap();
    assert!(kept_raws(&store, "a1").is_err());
    assert!(store.kept_draft_raw("a1", list[0]["id"].as_u64().unwrap()).unwrap().is_some(), "left as it is");
}

/// Found in the sixth review: the list an earlier version kept, each draft's source in it, was
/// read whole whatever its size. Past what it can be, it isn't read, the drafts kept since are
/// read all the same, and it stays as it is.
#[test]
fn an_old_list_too_large_isnt_read() {
    let dir = std::env::temp_dir().join(format!("mailcraft-old-list-too-large-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let store = Store::open(&dir).unwrap();
    keep_draft(&store, "a1", "Drafts", None, text(2).into_bytes(), false, &Order::default()).unwrap();
    kept_by_an_earlier_version(&store, &[text(1)]);
    let path = store.root().join("a1").join(PENDING_DRAFTS);
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(300 << 20).unwrap();
    let before = crate::fakes::measure::peak_working_set();
    assert_eq!(kept_texts(&store), [text(2)], "the one kept since");
    let after = crate::fakes::measure::peak_working_set();
    assert_eq!(std::fs::metadata(&path).map(|m| m.len()).ok(), Some(300 << 20), "left as it is");
    if let (Some(before), Some(after)) = (before, after) {
        assert!(after.saturating_sub(before) < 100 << 20, "read: {before} then {after}");
    }
    drop(store);
    let _ = std::fs::remove_dir_all(&dir);
}
