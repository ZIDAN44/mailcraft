//! Drafts of messages to be encrypted on a real IMAP server, by hand (GHSA-8cfv-w723-3rmf): with
//! no certificate of the account's own, nothing reaches Drafts; with one, the draft there is
//! encrypted; a draft not to be encrypted is filed as it is.
//!
//! ```text
//! MAILCRAFT_REAL_DRAFTS="127.0.0.1:31143 riley@studio.example pw" \
//!   cargo test -p mailcraft-net real_sealed_drafts -- --ignored --nocapture
//! ```
//!
//! Dovecot from `.claude/skills/mailcraft-issues/reference/setup/dovecot.sh` takes any user.

use mailcraft_model::job::Secret;
use mailcraft_model::{DRAFT_NOT_ENCRYPTED, Event, Job, Private, SyncStatus};

use super::real_servers::{at, imap_account, until};
use crate::worker::{MemoryCredentials, Pool};

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_DRAFTS"]
fn real_sealed_drafts() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_DRAFTS") else {
        eprintln!("MAILCRAFT_REAL_DRAFTS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [imap, user, pass] = p.as_slice() else { panic!("MAILCRAFT_REAL_DRAFTS: imap user password") };
    let imap = at(imap);
    let mut other = crate::imap::Client::connect(&imap).unwrap();
    other.login(user, pass).unwrap();
    let _ = other.create("Drafts");
    let store = crate::fake::store("real-sealed-drafts");
    let mut pool = Pool::new(store.clone(), std::sync::Arc::new(MemoryCredentials::default()));
    let account = imap_account("d1", user, &imap);
    pool.submit(Job::Start { account: account.clone(), password: Some(Secret(pass.to_string())) });
    until(&pool, 60, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let tag = std::process::id();
    let draft = |n: &str| {
        format!(
            "From: {user}\r\nTo: ana@posteo.example\r\nSubject: Plans {n} {tag}\r\nDate: Mon, 14 Dec 2026 10:00:00 +0000\r\nMessage-ID: <{n}{tag}@studio.example>\r\n\
MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nNot for the server's eyes {n}.\r\n"
        )
        .into_bytes()
    };
    let saved = |pool: &Pool, n: &str| {
        let id = format!("{n}{tag}@studio.example");
        let seen = until(pool, 60, &format!("the save of {n}"), |e| matches!(e, Event::DraftSaved { message_id, .. } if *message_id == id));
        let Some(Event::DraftSaved { error, .. }) = seen.last() else { panic!("{seen:?}") };
        error.clone()
    };
    let seal = |n: &str| Job::SealDraft { account: account.clone(), raw: Private(draft(n)), folder: "Drafts".into(), replaces: None, keep: false };

    // No certificate: refused, said so.
    pool.submit(seal("bare"));
    assert_eq!(saved(&pool, "bare").as_deref(), Some(DRAFT_NOT_ENCRYPTED));
    // A certificate of its own: the draft encrypted to it.
    let data = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley-legacy.p12")).unwrap();
    pool.submit(Job::ImportIdentity { account: account.clone(), data, password: Secret("secret".into()) });
    let seen = until(&pool, 30, "the certificate", |e| matches!(e, Event::Identity { .. }));
    assert!(matches!(seen.last(), Some(Event::Identity { error: None, .. })), "{seen:?}");
    pool.submit(seal("sealed"));
    assert_eq!(saved(&pool, "sealed"), None);
    // Not to be encrypted: filed as it is (Drafts takes them).
    pool.submit(Job::SaveDraft { account: "d1".into(), raw: draft("plain"), folder: "Drafts".into(), replaces: None });
    assert_eq!(saved(&pool, "plain"), None);

    // What the server has, as another client reads it.
    other.select("Drafts", true).unwrap();
    let on_server = |c: &mut crate::imap::Client<crate::stream::Stream>, n: &str| -> Vec<Vec<u8>> {
        let uids = c.uid_search(&format!("HEADER Message-ID \"{n}{tag}@studio.example\"")).unwrap();
        let set = uids.iter().map(u32::to_string).collect::<Vec<_>>().join(",");
        c.uid_fetch(&set, "BODY.PEEK[]", "").unwrap().into_iter().filter_map(|f| f.body).collect()
    };
    assert!(on_server(&mut other, "bare").is_empty(), "the draft not encrypted reached the server");
    let sealed = on_server(&mut other, "sealed");
    let text = String::from_utf8_lossy(sealed.first().expect("the encrypted draft is in Drafts")).to_string();
    assert!(text.to_ascii_lowercase().contains("application/pkcs7-mime") && !text.contains("server's eyes"), "{text}");
    let plain = on_server(&mut other, "plain");
    assert!(String::from_utf8_lossy(plain.first().expect("the plain draft is in Drafts")).contains("server's eyes plain"));
    eprintln!("Drafts: none not encrypted, one encrypted ({} bytes), one plain", sealed[0].len());
    pool.submit(Job::Remove { account: "d1".into() });
}
