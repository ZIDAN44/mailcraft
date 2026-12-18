//! Keys the user imports or confirms (GHSA-h8qq-2hj9-h9vg, the thirteenth review): read with
//! every withdrawal checked, however many false ones come first, away from the window; those that
//! come in mail within a message's checks.

use mailcraft_model::KeysFor;
use rpgp::composed::{Deserializable as _, SignedPublicKey, SignedSecretKey};
use rpgp::packet::{Signature, SignatureType, Subpacket, SubpacketData};

use super::confirmed::ana_key;
use super::room::{bringing, signed};
use super::*;

/// `s` claiming more in what it signs: the same quick check, and it doesn't hold.
fn forged(s: &Signature, i: usize) -> Signature {
    let mut config = s.config().unwrap().clone();
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).unwrap());
    Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
}

/// Ana's key withdrawn by her, the withdrawal after `false_ones` that claim to be hers.
fn withdrawn_past(false_ones: usize) -> SignedPublicKey {
    let secret = SignedSecretKey::from_bytes(&ana_secret().secret[..]).unwrap();
    let mut copy = secret.to_public_key();
    let withdrawal = signed(&secret, SignatureType::KeyRevocation, 0);
    copy.details.revocation_signatures = (0..false_ones).map(|i| forged(&withdrawal, i)).chain([withdrawal.clone()]).collect();
    copy
}

fn bytes(key: &SignedPublicKey) -> Vec<u8> {
    rpgp::ser::Serialize::to_bytes(key).unwrap()
}

/// The network layer's answers to the keys being checked in full, played: how many jobs.
fn checked(s: &mut Session) -> usize {
    let mut n = 0;
    for j in s.take_jobs() {
        if let Job::Pgp { account, work: PgpWork::CheckKeys { keys, keys_for } } = j {
            let keys = keys.iter().filter_map(|k| pgp::own_only_in_full(k).ok()).collect();
            s.apply(Event::PgpChecked { account: account.id, keys, keys_for, error: None });
            n += 1;
        }
    }
    n
}

/// The tenth review's, found again in the thirteenth: a key the user imported was read within a
/// read's checks, so a withdrawal after more false ones than it checks was missed, and the key
/// was used. One the user imports has every withdrawal checked, away from the window, and is kept
/// once that's done; one with none past a read's checks is kept at once.
#[test]
fn a_key_imported_has_every_withdrawal_checked() {
    let mut s = session("pgp-import-in-full");
    let out = s.run("pgp.importPublic", &json!({"data": bytes(&withdrawn_past(1100))})).unwrap();
    assert!(ana_key(&s).is_none(), "kept once checked: {out}");
    assert!(s.pgp_work_now().0.is_some(), "said to be under way");
    assert_eq!(checked(&mut s), 1);
    assert!(ana_key(&s).is_some_and(|k| k.info.revoked.is_some() && k.from == crate::KeySource::Imported), "withdrawn");
    assert!(s.pgp_work_now().0.is_none(), "done");
    let mut s = session("pgp-import-at-once");
    s.run("pgp.importPublic", &json!({"data": bytes(&withdrawn_past(10))})).unwrap();
    assert!(ana_key(&s).is_some_and(|k| k.info.revoked.is_some()), "kept at once");
    assert_eq!(checked(&mut s), 0);
}

/// The same for a key attached to a message that the user imports: kept for its sender once
/// checked.
#[test]
fn a_key_attached_and_imported_has_every_withdrawal_checked() {
    let mut s = session("pgp-import-attached-in-full");
    bringing(&mut s, 9821, &withdrawn_past(1100));
    assert!(ana_key(&s).is_none(), "neither as the message opened nor yet");
    assert_eq!(checked(&mut s), 1);
    assert!(ana_key(&s).is_some_and(|k| k.info.revoked.is_some() && k.from == crate::KeySource::Attached), "withdrawn");
}

/// A key offered beside the one kept, as a MailCraft before this one kept it (as it came), the
/// user confirms: read within a read's checks, then with every withdrawal checked away from the
/// window, its owner's withdrawal stays in it.
#[test]
fn a_key_kept_as_it_came_keeps_its_withdrawal_once_confirmed() {
    let mut s = session("pgp-confirm-in-full");
    let raw = bytes(&withdrawn_past(1100));
    let offered = crate::KnownKey { info: pgp::info(&pgp::own_only_in_full(&raw).unwrap()).unwrap(), key: raw, ..Default::default() };
    let bo = pgp::public_keys(&pgpdata("bo.asc")).unwrap().remove(0);
    let kept = crate::KnownKey { info: pgp::info(&bo).unwrap(), key: bo, confirmed: true, offered: Some(Box::new(offered)), ..Default::default() };
    let mut settings = s.pgp_settings("sample").clone();
    settings.known.insert("ana@posteo.example".into(), kept);
    s.store.as_ref().unwrap().save_account_doc("sample", crate::PGP_DOC, &settings).unwrap();
    s.load_pgp();
    let fp = ana_key(&s).and_then(|k| k.offered).map(|o| o.info.fingerprint).unwrap();
    s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": fp})).unwrap();
    // Nothing changes until it's checked (found in the fifteenth review: confirmed at once).
    assert!(ana_key(&s).is_some_and(|k| k.info.fingerprint != fp && k.offered.is_some()), "as it was");
    assert!(s.pgp_confirming("sample", "ana@posteo.example"));
    assert_eq!(checked(&mut s), 1);
    assert!(!s.pgp_confirming("sample", "ana@posteo.example"));
    let k = ana_key(&s).unwrap();
    assert!(k.confirmed && k.info.fingerprint == fp);
    assert!(pgp::info(&k.key).unwrap().revoked.is_some(), "the withdrawal in the key kept");
    let read: SignedPublicKey = SignedPublicKey::from_bytes(&k.key[..]).unwrap();
    assert_eq!(read.details.revocation_signatures.len(), 1, "only its owner's");
}

/// Ana's key as a MailCraft before this one kept it from mail (as it came, its withdrawal after
/// 1,100 false ones), not confirmed: its fingerprint.
fn kept_as_it_came(s: &mut Session) -> String {
    let raw = bytes(&withdrawn_past(1100));
    let info = pgp::info(&pgp::own_only_in_full(&raw).unwrap()).unwrap();
    let fp = info.fingerprint.clone();
    let mut settings = s.pgp_settings("sample").clone();
    settings.known.insert("ana@posteo.example".into(), crate::KnownKey { info, key: raw, ..Default::default() });
    s.store.as_ref().unwrap().save_account_doc("sample", crate::PGP_DOC, &settings).unwrap();
    s.load_pgp();
    fp
}

/// Found in the fifteenth review: a key confirmed was kept confirmed before every withdrawal was
/// checked, and stayed so when the check failed, its owner's withdrawal missing for good. It's
/// confirmed only once checked: a check that fails leaves it unconfirmed, said.
#[test]
fn a_key_confirmed_whose_check_fails_isnt_trusted() {
    let mut s = session("pgp-confirm-unchecked");
    let fp = kept_as_it_came(&mut s);
    s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": fp})).unwrap();
    assert!(ana_key(&s).is_some_and(|k| !k.confirmed), "not until it's checked");
    let Some(Job::Pgp { work: PgpWork::CheckKeys { keys_for, .. }, .. }) = s.take_jobs().into_iter().find(|j| matches!(j, Job::Pgp { .. })) else {
        panic!("checked away from the window")
    };
    s.apply(Event::PgpChecked { account: "sample".into(), keys: Vec::new(), keys_for, error: Some("no thread".into()) });
    assert!(ana_key(&s).is_some_and(|k| !k.confirmed), "a check that failed confirms nothing");
    assert!(!s.pgp_confirming("sample", "ana@posteo.example"));
    assert!(s.notices.iter().any(|n| n.text.contains("couldn't be checked")), "{:?}", s.notices);
}

/// Found in the fifteenth review: the answer to a confirmation could confirm whatever key was
/// kept for the address by then. Forgotten meanwhile and come again, or another key kept in its
/// place, it confirms nothing.
#[test]
fn an_old_answer_confirms_no_other_key() {
    // Forgotten, then the same key from mail again.
    let mut s = session("pgp-confirm-forgotten");
    let fp = kept_as_it_came(&mut s);
    s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": fp})).unwrap();
    s.run("pgp.forgetPublic", &json!({"email": "ana@posteo.example"})).unwrap();
    assert!(!s.pgp_confirming("sample", "ana@posteo.example"));
    kept_as_it_came(&mut s);
    assert_eq!(checked(&mut s), 1);
    assert!(ana_key(&s).is_some_and(|k| !k.confirmed), "confirmed before it was forgotten, not since");
    // Another key kept in its place meanwhile.
    let mut s = session("pgp-confirm-replaced");
    let fp = kept_as_it_came(&mut s);
    s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": fp})).unwrap();
    let bo = pgp::public_keys(&pgpdata("bo.asc")).unwrap().remove(0);
    let mut settings = s.pgp_settings("sample").clone();
    settings.known.insert("ana@posteo.example".into(), crate::KnownKey { info: pgp::info(&bo).unwrap(), key: bo, ..Default::default() });
    s.store.as_ref().unwrap().save_account_doc("sample", crate::PGP_DOC, &settings).unwrap();
    s.load_pgp();
    assert_eq!(checked(&mut s), 1);
    assert!(ana_key(&s).is_some_and(|k| !k.confirmed && k.info.fingerprint != fp), "the other key, not confirmed");
}

/// Checked away from the window, and it couldn't be: said, nothing kept.
#[test]
fn a_key_that_couldnt_be_checked_is_said() {
    let mut s = session("pgp-import-unchecked");
    s.run("pgp.importPublic", &json!({"data": bytes(&withdrawn_past(1100))})).unwrap();
    s.take_jobs();
    s.apply(Event::PgpChecked { account: "sample".into(), keys: Vec::new(), keys_for: KeysFor::Imported, error: Some("no thread".into()) });
    assert!(ana_key(&s).is_none() && s.pgp_work_now().0.is_none());
    assert!(s.notices.iter().any(|n| n.text.contains("couldn't be checked")), "{:?}", s.notices);
}

/// Checked once its account was removed: nothing kept for it.
#[test]
fn a_key_checked_for_an_account_removed_is_kept_for_none() {
    let mut s = session("pgp-import-removed");
    s.run("pgp.importPublic", &json!({"data": bytes(&withdrawn_past(1100))})).unwrap();
    s.run("account.remove", &json!({"account": "sample"})).unwrap();
    assert_eq!(checked(&mut s), 1);
    assert!(s.pgp_settings("sample").known.is_empty() && s.pgp_work_now().0.is_none());
}
