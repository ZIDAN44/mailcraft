//! Drafts 0.45 kept on this computer to be filed as they were, of an account that encrypts
//! (GHSA-8cfv-w723-3rmf, found in review: its worker filed them in Drafts so): opened again here
//! as this version first opens, never filed; the others' filed as before.

use super::*;

/// What says the drafts an earlier version kept were looked at.
const LOOKED_AT: &str = "drafts-kept-looked-at.json";

/// A draft kept as 0.45's worker kept it, to be filed: its source and its entry in the list.
fn kept_as_it_was(store: &Store, account: &str, id: u64, subject: &str) {
    let raw = format!(
        "From: zoe@example.org\r\nTo: ann@example.org\r\nSubject: {subject}\r\nMessage-ID: <{id}@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nfor Ann alone\r\n"
    );
    store.kept_draft_add(account, id, raw.as_bytes()).unwrap();
    let mut list: Vec<Value> = store.load_account_doc(account, "drafts-kept.json").unwrap();
    list.push(json!({"id": id, "folder": "Drafts", "message_id": format!("<{id}@example.org>"), "sha256": "00", "len": raw.len()}));
    store.save_account_doc(account, "drafts-kept.json", &list).unwrap();
}

/// The worker's list of drafts to file: each one's id, and whether it's held back.
fn listed(store: &Store, account: &str) -> Vec<(u64, bool)> {
    let list: Vec<Value> = store.load_account_doc(account, "drafts-kept.json").unwrap();
    list.iter().map(|e| (e["id"].as_u64().unwrap_or(0), e.get("held").and_then(Value::as_bool).unwrap_or(false))).collect()
}

fn reopen(store: &Store) -> Session {
    Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0))
}

/// Two accounts, one encrypting new messages, each with a draft kept as 0.45 kept it; and the
/// drafts never looked at, as 0.45 left them.
fn as_it_was_left() -> (Store, String, String) {
    let mut s = Session::open(Some(Store::failing()), mailcraft_model::dates::Clock::new(NOW, 0));
    let store = s.store.clone().unwrap();
    let add = |s: &mut Session, email: &str| {
        s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string()
    };
    let encrypts = add(&mut s, "zoe@example.org");
    let plain = add(&mut s, "bob@example.net");
    // Its settings as kept: new messages encrypted.
    store.save_account_doc(&encrypts, "smime.json", &json!({"encrypt": true})).unwrap();
    kept_as_it_was(&store, &encrypts, 7, "Plans");
    kept_as_it_was(&store, &plain, 8, "Lunch");
    // One kept encrypted: filed as it is.
    let sealed = "From: zoe@example.org\r\nSubject: [...]\r\nMessage-ID: <6@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: application/pkcs7-mime; smime-type=enveloped-data; name=smime.p7m\r\nContent-Transfer-Encoding: base64\r\n\r\nMIAGCSqGSIb3DQEHA6CAMIACAQA=\r\n";
    store.kept_draft_add(&encrypts, 6, sealed.as_bytes()).unwrap();
    let mut list: Vec<Value> = store.load_account_doc(&encrypts, "drafts-kept.json").unwrap();
    list.insert(0, json!({"id": 6, "folder": "Drafts", "message_id": "<6@example.org>", "sha256": "00", "len": sealed.len()}));
    store.save_account_doc(&encrypts, "drafts-kept.json", &list).unwrap();
    store.save_doc(LOOKED_AT, &false).unwrap();
    (store, encrypts, plain)
}

fn subjects(s: &Session) -> Vec<String> {
    s.all_composes().map(|c| c.subject.clone()).collect()
}

/// The encrypting account's draft opens as a message being written, to be encrypted, kept on
/// this computer, and goes from the worker's list with its source; the other account's stays to
/// be filed. Done once: one kept so after that is filed as any.
#[test]
fn drafts_kept_as_they_were_to_be_encrypted_open_again_once() {
    let (store, encrypts, plain) = as_it_was_left();
    let s = reopen(&store);
    assert_eq!(subjects(&s), ["Plans"]);
    let c = s.all_composes().next().unwrap();
    assert!(c.window && c.encrypt && c.unsealed_here && c.account == encrypts, "{c:?}");
    assert_eq!(listed(&store, &encrypts), [(6, false)], "the one encrypted filed");
    assert!(store.kept_draft_raw(&encrypts, 7).unwrap().is_none(), "its source gone");
    let unsent: Vec<crate::Compose> = store.load_doc("unsent.json").unwrap();
    assert_eq!(unsent.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["Plans"], "kept here");
    assert_eq!(listed(&store, &plain), [(8, false)], "the other account's filed as before");
    assert!(store.load_doc::<bool>(LOOKED_AT).unwrap());
    // Once.
    kept_as_it_was(&store, &encrypts, 9, "Later");
    let s = reopen(&store);
    assert_eq!(subjects(&s), ["Plans"], "kept here until saved, and nothing more");
    assert_eq!(listed(&store, &encrypts), [(6, false), (9, false)]);
}

/// Where `unsent.json` can't take them, they stay in the worker's list held back, never filed,
/// said so, and those held are looked at again at each start.
#[test]
fn drafts_this_computer_cant_keep_stay_held_until_it_can() {
    let (store, encrypts, plain) = as_it_was_left();
    store.fail(None, Some("unsent.json"));
    let s = reopen(&store);
    assert!(subjects(&s).is_empty());
    assert_eq!(listed(&store, &encrypts), [(6, false), (7, true)], "held back");
    assert!(store.kept_draft_raw(&encrypts, 7).unwrap().is_some(), "its source kept");
    assert_eq!(listed(&store, &plain), [(8, false)]);
    assert_eq!(held(&s), Some(1), "said");
    store.fail(None, None);
    // One kept to be filed since is.
    kept_as_it_was(&store, &encrypts, 9, "Later");
    let s = reopen(&store);
    assert_eq!(subjects(&s), ["Plans"]);
    assert_eq!(held(&s), None);
    assert_eq!(listed(&store, &encrypts), [(6, false), (9, false)]);
    assert!(store.load_doc::<bool>(LOOKED_AT).unwrap());
}

/// How many drafts it says are held still.
fn held(s: &Session) -> Option<usize> {
    let (before, _) = mailcraft_model::DRAFTS_HELD.split_once("{n}").unwrap();
    s.notices
        .iter()
        .find_map(|n| n.text.strip_prefix(before))
        .map(|rest| rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().unwrap())
}

/// Found in review: with more of them than `unsent.json` takes, none was ever opened, and only
/// the log said so. As many as fit open at each start, and how many wait is said.
#[test]
fn more_drafts_than_fit_open_as_there_is_room() {
    let (store, encrypts, _) = as_it_was_left();
    for id in 100..125 {
        kept_as_it_was(&store, &encrypts, id, &format!("Plans {id}"));
    }
    let mut s = reopen(&store);
    assert_eq!(s.all_composes().count(), 20, "as many as it takes");
    assert_eq!(held(&s), Some(6));
    let waiting = listed(&store, &encrypts);
    assert_eq!(waiting.iter().filter(|(_, held)| *held).count(), 6, "never filed: {waiting:?}");
    assert!(waiting.contains(&(6, false)), "the one encrypted filed");
    // Two thrown away: two more open, beside the eighteen.
    for _ in 0..2 {
        let id = s.all_composes().next().unwrap().id;
        s.run("compose.activate", &json!({"id": id})).unwrap();
        s.run("compose.discard", &json!({})).unwrap();
    }
    let s = reopen(&store);
    assert_eq!(s.all_composes().count(), 20);
    assert_eq!(held(&s), Some(4));
    let names: std::collections::HashSet<String> = subjects(&s).into_iter().collect();
    assert_eq!(names.len(), 20, "each once");
}

/// One whose source can't be read stays held, and is said to be, rather than filed once it can.
#[test]
fn a_draft_that_cant_be_read_is_held() {
    let (store, encrypts, _) = as_it_was_left();
    kept_before_0_39(&store, &encrypts, "Old plans", false);
    let mut list: Vec<Value> = store.load_account_doc(&encrypts, "drafts-pending.json").unwrap();
    list[0]["raw"] = json!("not bytes");
    store.save_account_doc(&encrypts, "drafts-pending.json", &list).unwrap();
    for _ in 0..2 {
        let s = reopen(&store);
        assert_eq!(subjects(&s), ["Plans"]);
        assert_eq!(held(&s), Some(1));
        let list: Vec<Value> = store.load_account_doc(&encrypts, "drafts-pending.json").unwrap();
        assert_eq!(list[0]["held"], json!(true));
    }
}

/// Two with the same Message-ID: the second doesn't take the first's place in `unsent.json`.
#[test]
fn two_kept_with_one_message_id_are_both_kept() {
    let (store, encrypts, _) = as_it_was_left();
    let raw = b"From: zoe@example.org\r\nSubject: Other plans\r\nMessage-ID: <7@example.org>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nalso\r\n";
    store.kept_draft_add(&encrypts, 8, raw).unwrap();
    let mut list: Vec<Value> = store.load_account_doc(&encrypts, "drafts-kept.json").unwrap();
    list.push(json!({"id": 8, "folder": "Drafts", "message_id": "<7@example.org>", "sha256": "00", "len": raw.len()}));
    store.save_account_doc(&encrypts, "drafts-kept.json", &list).unwrap();
    let s = reopen(&store);
    assert_eq!(subjects(&s), ["Plans"]);
    assert_eq!(held(&s), Some(1));
    assert_eq!(listed(&store, &encrypts), [(6, false), (8, true)]);
}

/// A draft in the list a version before 0.39 kept, each source in it, as it left it.
fn kept_before_0_39(store: &Store, account: &str, subject: &str, sealed: bool) {
    let raw = if sealed {
        format!(
            "From: zoe@example.org\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: application/pkcs7-mime; smime-type=enveloped-data; name=smime.p7m\r\nContent-Transfer-Encoding: base64\r\n\r\nMIAGCSqGSIb3DQEHA6CAMIACAQA=\r\n"
        )
    } else {
        format!(
            "From: zoe@example.org\r\nTo: ann@example.org\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nfor Ann alone\r\n"
        )
    };
    let mut list: Vec<Value> = store.load_account_doc(account, "drafts-pending.json").unwrap();
    list.push(json!({"folder": "Drafts", "replaces": null, "raw": raw.into_bytes()}));
    store.save_account_doc(account, "drafts-pending.json", &list).unwrap();
}

/// The subjects in the list a version before 0.39 kept, and whether each is held back.
fn listed_before_0_39(store: &Store, account: &str) -> Vec<(String, bool)> {
    let list: Vec<Value> = store.load_account_doc(account, "drafts-pending.json").unwrap();
    list.iter()
        .map(|e| {
            let raw: Vec<u8> = serde_json::from_value(e["raw"].clone()).unwrap();
            let subject = String::from_utf8_lossy(&raw).lines().find_map(|l| l.strip_prefix("Subject: ").map(str::to_string)).unwrap_or_default();
            (subject, e.get("held").and_then(Value::as_bool).unwrap_or(false))
        })
        .collect()
}

/// Found in review: the list a version before 0.39 kept was moved into the worker's later, its
/// drafts not encrypted filed as they were. They open here too; those `unsent.json` can't take
/// stay held back in it, which the worker moves held.
#[test]
fn drafts_in_the_list_before_0_39_are_held_too() {
    let (store, encrypts, plain) = as_it_was_left();
    kept_before_0_39(&store, &encrypts, "Old plans", false);
    kept_before_0_39(&store, &encrypts, "Sealed", true);
    kept_before_0_39(&store, &plain, "Old lunch", false);
    store.fail(None, Some("unsent.json"));
    let s = reopen(&store);
    assert!(subjects(&s).is_empty());
    assert_eq!(listed_before_0_39(&store, &encrypts), [("Old plans".to_string(), true), ("Sealed".to_string(), false)], "held back");
    assert_eq!(held(&s), Some(2), "said");
    store.fail(None, None);
    let mut s = reopen(&store);
    let mut opened = subjects(&s);
    opened.sort();
    assert_eq!(opened, ["Old plans", "Plans"]);
    assert_eq!(listed_before_0_39(&store, &encrypts), [("Sealed".to_string(), false)], "the one encrypted filed");
    assert_eq!(listed_before_0_39(&store, &plain), [("Old lunch".to_string(), false)], "the other account's filed as before");
    assert!(store.load_doc::<bool>(LOOKED_AT).unwrap());
    // With nothing else in it, the list goes.
    s.take_jobs();
    let (store, encrypts, _) = as_it_was_left();
    kept_before_0_39(&store, &encrypts, "Old plans", false);
    let s = reopen(&store);
    assert_eq!(subjects(&s).len(), 2);
    assert!(store.load_account_doc_bytes(&encrypts, "drafts-pending.json").unwrap().is_none());
}

/// Found in review: the worker's list was read whole whatever its size. Past what it can be, it
/// isn't read, and is looked at again at the next start.
#[test]
fn a_list_too_large_isnt_read() {
    let (store, encrypts, _) = as_it_was_left();
    let mut list: Vec<Value> = store.load_account_doc(&encrypts, "drafts-kept.json").unwrap();
    if let Some(o) = list.last_mut().and_then(Value::as_object_mut) {
        o.insert("note".into(), Value::String("x".repeat(17 << 20)));
    }
    store.save_account_doc(&encrypts, "drafts-kept.json", &list).unwrap();
    let s = reopen(&store);
    assert!(subjects(&s).is_empty(), "not read");
    assert!(!store.load_doc::<bool>(LOOKED_AT).unwrap(), "looked at again");
}

/// Found in the sixth review: the list a version before 0.39 kept was read whole whatever its
/// size. Past what it can be, it isn't read, and stays as it is.
#[test]
fn a_list_before_0_39_too_large_isnt_read() {
    let store = temp("pending-too-large");
    let mut s = reopen(&store);
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    store.save_account_doc(&id, "smime.json", &json!({"encrypt": true})).unwrap();
    kept_before_0_39(&store, &id, "Old plans", false);
    store.save_doc(LOOKED_AT, &false).unwrap();
    let path = store.root().join(&id).join("drafts-pending.json");
    std::fs::OpenOptions::new().write(true).open(&path).unwrap().set_len(300 << 20).unwrap();
    let s = reopen(&store);
    assert!(subjects(&s).is_empty(), "not read");
    assert_eq!(std::fs::metadata(&path).map(|m| m.len()).ok(), Some(300 << 20), "left as it is");
}
