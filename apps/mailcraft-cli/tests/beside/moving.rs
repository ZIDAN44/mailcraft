//! An account moved to Microsoft Graph, with the session and the network layer together: the
//! secret parts of its certificate and its OpenPGP key are still in the keychain after, and sign
//! and decrypt. Nothing connects: the jobs that would aren't given.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mailcraft_engine::Session;
use mailcraft_engine::model::dates::Clock;
use mailcraft_engine::model::{AccountConfig, Event, Job};
use mailcraft_engine::store::Store;
use mailcraft_net::worker::{Credentials, MemoryCredentials, Pool};
use serde_json::json;

/// The test certificates' time.
const NOW: i64 = 1_792_900_000;

fn testdata(path: &str) -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../crates").join(path)).unwrap()
}

/// The session's jobs given to the pool, but for what would connect; what it answers, applied.
/// Until `done`.
fn until(s: &mut Session, pool: &mut Pool, what: &str, done: impl Fn(&Session) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        for j in s.take_jobs() {
            match j {
                Job::SignIn { .. } => {}
                // Set up in the pool, not looking for mail by itself.
                Job::Start { account, password } => {
                    pool.submit(Job::Start { account: AccountConfig { check_by_hand: true, ..account }, password });
                }
                j => pool.submit(j),
            }
        }
        for e in pool.poll() {
            s.apply(e);
        }
        if done(s) {
            return;
        }
        assert!(Instant::now() < end, "{what}: {:?}", s.notices);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mailcraft-moving-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

/// Every secret kept for account `id`'s certificates and keys, by its entry.
fn kept(creds: &dyn Credentials, id: &str, s: &Session) -> Vec<(String, String)> {
    let a = AccountConfig { id: id.to_string(), ..Default::default() };
    let mut entries = vec!["smime".to_string(), "pgp".to_string()];
    entries.extend(s.pgp_key(id).map(|k| format!("pgp.{}", k.fingerprint.to_lowercase())));
    entries.into_iter().filter_map(|e| creds.get_secret(&a, &e).map(|v| (e, v))).collect()
}

/// Found in review: its secret parts were deleted with the account as it was, and the public ones
/// carried over, so it showed a certificate and a key that could sign and decrypt nothing.
#[test]
fn an_account_moved_to_graph_keeps_its_secret_keys() {
    // Added second, with the first there or removed: a place free before its own.
    for first_removed in [false, true] {
        let dir = scratch(if first_removed { "free" } else { "taken" });
        let store = Store::open(dir.clone()).unwrap();
        let mut s = Session::open(Some(store.clone()), Clock::new(NOW, 0));
        let creds = Arc::new(MemoryCredentials::default());
        let mut pool = Pool::new(store, creds.clone());
        s.oauth_available = vec!["microsoft".into()];
        let add = |s: &mut Session, email: &str| {
            s.run("account.add", &json!({"email": email, "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string()
        };
        let first = add(&mut s, "first@example.org");
        let id = add(&mut s, "riley@hotmail.com");
        s.run("security.import", &json!({"account": id, "data": testdata("smime/testdata/riley-aes.p12"), "password": "secret"})).unwrap();
        s.run("pgp.import", &json!({"account": id, "data": testdata("pgp/testdata/riley-secret.asc")})).unwrap();
        until(&mut s, &mut pool, "its keys", |s| s.identity(&id).is_some() && s.pgp_key(&id).is_some());
        let before = kept(creds.as_ref(), &id, &s);
        assert_eq!(before.len(), 3, "{before:?}");
        if first_removed {
            s.run("account.remove", &json!({"account": first})).unwrap();
        }
        let new = s.run("account.useGraph", &json!({"account": id})).unwrap()["account"].as_str().unwrap().to_string();
        until(&mut s, &mut pool, "moved", |_| true);
        assert_eq!(kept(creds.as_ref(), &new, &s), before, "the secret parts");
        assert_eq!(creds.get(&s.account(&new).unwrap().config), None, "not its password");
        // They work: a message signed, through the pool, as the window asks.
        let account = s.account(&new).unwrap().config.clone();
        let raw = b"From: riley@hotmail.com\r\nTo: zoe@example.org\r\nSubject: Hi\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHi.\r\n";
        pool.submit(Job::Protect {
            account,
            id: 77,
            raw: mailcraft_engine::model::Private(raw.to_vec()),
            sign: true,
            encrypt_to: Vec::new(),
            gcm: true,
            hide_subject: false,
            signer: None,
        });
        let end = Instant::now() + Duration::from_secs(60);
        let signed = loop {
            let said = pool.poll().into_iter().find(|e| matches!(e, Event::Protected { id: 77, .. }));
            if let Some(e) = said {
                break e;
            }
            assert!(Instant::now() < end, "never signed");
            std::thread::sleep(Duration::from_millis(10));
        };
        assert!(matches!(&signed, Event::Protected { raw: Some(_), error: None, .. }), "{signed:?}");
        // Removed, they go.
        s.run("account.remove", &json!({"account": new})).unwrap();
        until(&mut s, &mut pool, "removed", |_| true);
        assert!(
            kept(creds.as_ref(), &new, &s).is_empty() && creds.get_secret(&AccountConfig { id: new, ..Default::default() }, &before[2].0).is_none()
        );
        drop((s, pool));
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// Found in review: a draft kept on this computer until it could go to the IMAP server, and one
/// closed as its save was on the way there, went with the old account.
#[test]
fn an_account_moved_to_graph_keeps_the_drafts_kept_here() {
    let dir = scratch("drafts");
    let store = Store::open(dir.clone()).unwrap();
    let mut s = Session::open(Some(store.clone()), Clock::new(NOW, 0));
    let mut pool = Pool::new(store.clone(), Arc::new(MemoryCredentials::default()));
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "riley@hotmail.com", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    until(&mut s, &mut pool, "added", |_| true);
    let raw = b"From: riley@hotmail.com\r\nSubject: Kept\r\nMessage-ID: <k1@hotmail.com>\r\n\r\nKept here.\r\n".to_vec();
    pool.submit(Job::KeepDraft { account: id.clone(), raw, folder: "INBOX.Drafts".into(), replaces: None });
    assert_eq!(store.kept_draft_ids(&id).len(), 1);
    s.run("mail.new", &json!({"account": id})).unwrap();
    s.run("compose.update", &json!({"to": "zoe@example.org", "subject": "Closed", "body": "Closed."})).unwrap();
    s.run("compose.close", &json!({})).unwrap();
    // Its save not handed out yet, or with the old account's connection: lost either way.
    s.take_jobs();
    s.run("account.useGraph", &json!({"account": id})).unwrap();
    until(&mut s, &mut pool, "both kept", |_| store.kept_draft_ids(&id).len() == 2);
    let list: Vec<serde_json::Value> = store.load_account_doc(&id, "drafts-kept.json").unwrap();
    assert!(list.len() == 2 && list.iter().all(|d| d["folder"] == "Drafts" && d["replaces"].is_null()), "{list:?}");
    let mut texts: Vec<String> = store
        .kept_draft_ids(&id)
        .into_iter()
        .filter_map(|n| store.kept_draft_raw(&id, n).unwrap())
        .map(|raw| String::from_utf8_lossy(&raw).lines().find(|l| l.starts_with("Subject:")).unwrap_or_default().to_string())
        .collect();
    texts.sort();
    assert_eq!(texts, ["Subject: Closed", "Subject: Kept"]);
    drop((s, pool));
    let _ = std::fs::remove_dir_all(dir);
}
