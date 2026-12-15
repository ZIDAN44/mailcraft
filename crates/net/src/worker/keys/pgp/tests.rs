use super::*;

fn testdata(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name)).unwrap()
}

fn account(id: &str) -> AccountConfig {
    AccountConfig { id: id.into(), email: format!("{id}@posteo.example"), ..Default::default() }
}

/// GnuPG's Ana kept in the keychain (unlocked once, the passphrase never kept), a message signed
/// and encrypted to her as PGP/MIME, then decrypted with what the keychain has and its signature
/// checked over exactly what was written.
#[test]
fn a_kept_key_signs_encrypts_and_decrypts() {
    let creds = MemoryCredentials::default();
    let a = account("ana");
    let ana = pgp::read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap();
    take(&creds, &a, &ana).unwrap();
    assert_eq!(list(&creds, &a), std::slice::from_ref(&ana.info.fingerprint));
    let kept = creds.get_secret(&a, &entry(&ana.info.fingerprint)).unwrap();
    assert!(!kept.contains("secret") && unhex(&kept).is_some());
    assert_eq!(publics(&creds, &a).len(), 1);
    let bo = pgp::public_keys(&testdata("bo.asc")).unwrap().remove(0);
    let raw = b"From: Ana <ana@posteo.example>\r\nTo: bo@studio.example\r\nSubject: Plan\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThe plan =E2=9C=93\r\n";
    let sent = protect(raw, &secret(&creds, &a, &ana.info.fingerprint).unwrap(), true, &[bo.clone(), ana.public.clone()], true).unwrap();
    let text = String::from_utf8_lossy(&sent).to_string();
    assert!(text.contains("Subject: [...]") && !text.contains("The plan"), "{text}");
    let mailcraft_mime::pgp::Protection::Encrypted(data) = mailcraft_mime::pgp::protection(&sent) else { panic!("{text}") };
    let (entity, signature) = decrypt(&creds, &a, &data, false, "", &[]).unwrap();
    assert_eq!(signature, None, "signed inside the encryption, as a part of its own (RFC 3156 §6.1)");
    let inner = mailcraft_mime::smime::with_entity(&sent, &entity);
    let mailcraft_mime::pgp::Protection::Signed { content, signature } = mailcraft_mime::pgp::protection(&inner) else { panic!() };
    assert!(matches!(pgp::verify(&content, &signature, &[&ana.public]).unwrap(), pgp::Check::Good { key: 0, .. }));
    let read = mailcraft_mime::parse(&mailcraft_mime::smime::with_entity_protected(&inner, &content).0).unwrap();
    assert_eq!(read.subject, "Plan");
    assert!(read.text.contains("The plan \u{2713}"));
    // A second key takes over; the first still decrypts. Forgotten, nothing is left.
    let mut second = ana.clone();
    second.info.fingerprint = "00".repeat(20);
    take(&creds, &a, &second).unwrap();
    assert_eq!(list(&creds, &a).len(), 2);
    assert!(decrypt(&creds, &a, &data, false, "", &[]).is_ok(), "the older key is tried too");
    use_key(&creds, &a, &ana.info.fingerprint).unwrap();
    assert_eq!(list(&creds, &a)[0], ana.info.fingerprint);
    forget_all(&creds, &a);
    assert!(list(&creds, &a).is_empty() && creds.get_secret(&a, &entry(&ana.info.fingerprint)).is_none());
    assert!(decrypt(&creds, &a, &data, false, "", &[]).unwrap_err().contains("no OpenPGP key"));
}

/// Mail GnuPG encrypted to Bo alone: Ana's keychain says to which key it went.
#[test]
fn mail_for_someone_else_says_so() {
    let creds = MemoryCredentials::default();
    let a = account("ana");
    take(&creds, &a, &pgp::read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap()).unwrap();
    let e = decrypt(&creds, &a, &testdata("to-bo.asc"), false, "", &[]).unwrap_err();
    assert!(e.contains("encrypted to a key MailCraft doesn't have ("), "{e}");
    // GnuPG's own signed and encrypted mail to Ana, read as inline PGP: a text, Bo's signature good.
    let bo = pgp::public_keys(&testdata("bo.asc")).unwrap();
    let (entity, signature) = decrypt(&creds, &a, &testdata("to-ana-signed.asc"), true, "iso-8859-1", &bo).unwrap();
    assert!(entity.starts_with(b"Content-Type: text/plain; charset=utf-8\r\n"));
    assert!(matches!(signature, Some(PgpSignature::Good { key: 0, .. })));
}

#[test]
fn at_most_so_many_keys() {
    let creds = MemoryCredentials::default();
    let a = account("ana");
    let ana = pgp::read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap();
    for n in 0..KEYS_MAX {
        let mut k = ana.clone();
        k.info.fingerprint = format!("{n:040X}");
        take(&creds, &a, &k).unwrap();
    }
    let mut one_more = ana.clone();
    one_more.info.fingerprint = "F".repeat(40);
    assert!(take(&creds, &a, &one_more).unwrap_err().contains("at most"));
    // The same one again isn't one more.
    let mut again = ana;
    again.info.fingerprint = format!("{:040X}", 3);
    take(&creds, &a, &again).unwrap();
}

/// Someone's keys the user imports, whose withdrawals a read in the window left unchecked, are
/// checked in full on a thread of their own (GHSA-h8qq-2hj9-h9vg): the window waits for nothing,
/// and the answer is each key with only what its owner made, its owner's withdrawal after more
/// false ones than a read checks found.
#[test]
fn keys_to_check_are_checked_on_a_thread_of_their_own() {
    let mut pool = crate::worker::Pool::new(mailcraft_store::Store::memory(), std::sync::Arc::new(MemoryCredentials::default()));
    let revoked = pgp::public_keys(&testdata("revoked.asc")).unwrap().remove(0);
    let revoked = pgp::testing::withdrawn_past(&revoked, 1100).unwrap();
    let keys_for = mailcraft_model::KeysFor::Attached { sender: "ana@posteo.example".into() };
    pool.submit(Job::Pgp {
        account: account("a1"),
        work: PgpWork::CheckKeys { keys: vec![revoked, b"not a key".to_vec()], keys_for: keys_for.clone() },
    });
    let said = pool.wait(std::time::Duration::from_secs(30)).unwrap();
    let Event::PgpChecked { account, keys, keys_for: said_for, error: None } = said else { panic!("{said:?}") };
    assert_eq!((account.as_str(), &said_for, keys.len()), ("a1", &keys_for, 1), "one that can't be read left out");
    assert!(pgp::info(&keys[0]).unwrap().revoked.is_some());
}

/// Found in the fifteenth review: an import listed the account's keys once it let them change
/// again, so a key forgotten meanwhile came back with its answer, sent after the forgetting's.
/// What each change of them comes to is listed, and sent, before they can change again.
#[test]
fn what_the_keys_came_to_is_sent_before_they_change_again() {
    let creds = MemoryCredentials::default();
    let a = account("held");
    let ana = pgp::read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap();
    let fp = ana.info.fingerprint.clone();
    let works = [
        PgpWork::Import { file: Private(testdata("ana-secret.asc")), passphrase: mailcraft_model::job::Secret("secret".into()) },
        PgpWork::Use { fingerprint: fp.clone() },
        PgpWork::Forget { fingerprint: fp },
    ];
    let still = Still { removed: Arc::default(), account: a.id.clone(), seen: 0 };
    for (i, work) in works.into_iter().enumerate() {
        let (event, held) = work_on(&creds, &a, work, &still).unwrap();
        assert!(matches!(&event, Event::PgpKeys { keys, error: None, .. } if keys.len() == usize::from(i < 2)), "{i}: {event:?}");
        assert!(held.is_some() && CHANGING.try_lock().is_err(), "{i}: held until it's sent");
    }
}

/// Found in review: an import that ended after its account was removed wrote the key's secret
/// part once the account's entries were forgotten, and one added under the same id had it. It's
/// kept for no one and answered with nothing; the new account's own import is.
#[test]
fn an_import_ending_after_its_account_was_removed_keeps_nothing() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut pool = Pool::new(crate::fake::store("key-import-removed"), creds.clone());
    let a = account("a2");
    let import = || Job::Pgp {
        account: a.clone(),
        work: PgpWork::Import { file: Private(testdata("ana-secret.asc")), passphrase: mailcraft_model::Secret("secret".into()) },
    };
    let before = Arc::strong_count(&creds);
    let holding = changing();
    pool.submit(import());
    // As `Job::Remove` does, before it waits for the entries.
    pool.removed.add("a2");
    drop(holding);
    crate::worker::keys::until(|| Arc::strong_count(&creds) == before);
    assert_eq!(creds.get_secret(&a, LIST), None);
    assert!(pool.poll().is_empty(), "answered");
    pool.submit(import());
    crate::worker::keys::until(|| Arc::strong_count(&creds) == before);
    assert_eq!(list(creds.as_ref(), &a).len(), 1);
    assert!(matches!(pool.poll()[..], [Event::PgpKeys { error: None, .. }]));
    // One that never started, as while its sign-in waits for the browser: its keys go too.
    pool.submit(Job::Remove { account: "a2".into() });
    assert_eq!(pool.removed.times("a2"), 2, "counted as it goes");
    assert!(list(creds.as_ref(), &a).is_empty());
}

/// An account moved to Microsoft Graph starts over under its id: a key still being imported for
/// it is its own, as those it had are.
#[test]
fn a_key_imported_as_its_account_starts_over_is_kept() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut pool = Pool::new(crate::fake::store("key-import-starts-over"), creds.clone());
    let a = account("a2");
    let before = Arc::strong_count(&creds);
    let holding = changing();
    let work = PgpWork::Import { file: Private(testdata("ana-secret.asc")), passphrase: mailcraft_model::Secret("secret".into()) };
    pool.submit(Job::Pgp { account: a.clone(), work });
    pool.submit(Job::StartOver { account: "a2".into() });
    drop(holding);
    crate::worker::keys::until(|| Arc::strong_count(&creds) == before);
    assert_eq!(list(creds.as_ref(), &a).len(), 1);
}
