//! Keys and messages GnuPG 2.4 made, run as a command-line tool in a keyring of its own
//! (`--quick-gen-key`, `--quick-add-key`; the expired key with `--faked-system-time 20200101T000000`
//! and a day's validity, the withdrawn one with its revocation certificate imported; the messages
//! with `--sign --encrypt`, `--encrypt`, `--clearsign` and `--detach-sign`), read here: what other
//! programs send reads in MailCraft. Ana's passphrase is `secret`; Bo's key has none.

use super::*;

fn testdata(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("testdata").join(name)).unwrap()
}

pub(super) fn public(name: &str) -> Vec<u8> {
    public_keys(&testdata(name)).unwrap().remove(0)
}

#[test]
fn gnupg_keys_read_as_they_are() {
    let ana = read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap();
    assert_eq!(ana.info.emails, ["ana@posteo.example"]);
    assert!(ana.info.encrypts && ana.info.signs && ana.info.expires.is_none() && ana.info.revoked.is_none());
    assert_eq!(read_secret_key(&testdata("ana-secret.asc"), "Secret").unwrap_err(), Error::Passphrase);
    // Binary, without a passphrase.
    let bo = read_secret_key(&testdata("bo-secret.gpg"), "").unwrap();
    assert_eq!((bo.info.name.as_str(), bo.info.algorithm.as_str()), ("Bo Berg", "RSA"));
    assert!(same_key(&bo.public, &public("bo.asc")));
    // One that signs only, one that ran out, one withdrawn.
    let sig = info(&public("sign-only.asc")).unwrap();
    assert!(sig.signs && !sig.encrypts);
    let old = info(&public("expired.asc")).unwrap();
    assert_eq!(old.expires, Some(1_577_836_800 + 86_400));
    assert_eq!(old.encryptable(NOW), Err(Problem::Expired(1_577_836_800 + 86_400)));
    let rev = info(&public("revoked.asc")).unwrap();
    assert!(rev.revoked.is_some());
    assert!(matches!(rev.encryptable(NOW), Err(Problem::Revoked(_))));
    for k in ["sign-only.asc", "expired.asc", "revoked.asc"] {
        assert!(encrypt(b"x", &[&public(k)], None, NOW, &mut rng()).is_err(), "{k}");
    }
}

#[test]
fn gnupg_mail_decrypts_and_verifies() {
    let ana = read_secret_key(&testdata("ana-secret.asc"), "secret").unwrap();
    let bo = public("bo.asc");
    let d = decrypt(&testdata("to-ana-signed.asc"), &[&ana.secret], &[&bo]).unwrap();
    assert_eq!(d.data, testdata("part.txt"));
    assert!(matches!(d.check, Some(Check::Good { key: 0, .. })), "{:?}", d.check);
    // Encrypted to Bo alone: Ana can't, and the message says to whom it went.
    assert_eq!(decrypt(&testdata("to-bo.asc"), &[&ana.secret], &[]).unwrap_err(), Error::Decrypt);
    let bo_secret = read_secret_key(&testdata("bo-secret.gpg"), "").unwrap();
    assert_eq!(recipients(&testdata("to-bo.asc")).len(), 1);
    assert_eq!(decrypt(&testdata("to-bo.asc"), &[&ana.secret, &bo_secret.secret], &[]).unwrap().data, testdata("part.txt"));
    // A detached signature, and a cleartext-signed text with a dash-escaped line.
    assert!(matches!(verify(&testdata("part.txt"), &testdata("part.sig"), &[&bo]).unwrap(), Check::Good { key: 0, .. }));
    assert_eq!(verify(b"Content-Type: text/plain\r\n\r\nchanged\r\n", &testdata("part.sig"), &[&bo]).unwrap(), Check::Bad);
    let (text, check) = verify_cleartext(&testdata("clearsigned.txt"), &[&bo]).unwrap();
    assert!(matches!(check, Check::Good { .. }));
    assert!(text.contains("\r\n- this line starts with a dash\r\n"), "{text:?}");
}

/// Found in review: a copy in mail of a key the user confirmed, without its withdrawal, took
/// its place, and the key withdrawn read as good again. Merged, a copy adds what it brings (a
/// withdrawal too) and takes nothing away; another key is refused.
#[test]
fn a_copy_of_a_key_adds_to_it_and_takes_nothing_away() {
    let revoked = public("revoked.asc");
    let mut key: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    key.details.revocation_signatures.clear();
    let unrevoked = key.to_bytes().unwrap();
    assert!(info(&unrevoked).unwrap().revoked.is_none());
    for (old, new) in [(&revoked, &unrevoked), (&unrevoked, &revoked), (&revoked, &revoked)] {
        let merged = merge(old, new).unwrap();
        assert!(info(&merged).unwrap().revoked.is_some());
        assert!(same_key(&merged, &revoked));
    }
    assert_eq!(merge(&revoked, &unrevoked).unwrap(), revoked, "nothing added");
    // Autocrypt's least of a key: the user IDs and subkeys it leaves out stay.
    let ana = public("ana.asc");
    let least = minimal(&ana, "ana@posteo.example").unwrap();
    assert_eq!(merge(&ana, &least).unwrap(), ana);
    assert_eq!(info(&merge(&least, &ana).unwrap()).unwrap(), info(&ana).unwrap());
    assert!(merge(&revoked, &public("bo.asc")).is_err(), "another key");
}

/// Found in the seventh review: what a copy brought was taken without a check, up to 64 in a
/// part: a copy full of signatures someone else made kept the owner's own revocation out when
/// it came. Only what the key's owner made is taken.
#[test]
fn a_copy_adds_only_what_the_keys_owner_made() {
    let revoked = public("revoked.asc");
    let mut key: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    key.details.revocation_signatures.clear();
    let unrevoked = key.to_bytes().unwrap();
    // Signatures made by 64 other keys, each over their own user ID.
    let theirs: Vec<pgp::packet::Signature> = (0..64)
        .map(|i| {
            let other = public_keys(&make(&format!("Eve {i} <eve{i}@posteo.example>"), None, false)).unwrap().remove(0);
            let other: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&other[..]).unwrap();
            other.details.users[0].signatures[0].clone()
        })
        .collect();
    let mut filled = key.clone();
    filled.details.revocation_signatures = theirs.clone();
    filled.details.direct_signatures = theirs.clone();
    for u in &mut filled.details.users {
        u.signatures.extend(theirs.iter().cloned());
    }
    let filled = filled.to_bytes().unwrap();
    let merged = merge(&unrevoked, &filled).unwrap();
    assert_eq!(merged, unrevoked, "nothing of theirs taken");
    let merged = merge(&merged, &revoked).unwrap();
    assert!(info(&merged).unwrap().revoked.is_some(), "the owner's revocation still comes in");
}

/// Found in the eighth review: copies of the owner's own certification, each with something
/// else in what isn't signed, were taken as 64 signatures and filled the user ID's part: a later
/// withdrawal or shorter expiry never came in. They're one signature, and at the cap a
/// withdrawal, or a newer one, takes the oldest's place.
#[test]
fn copies_of_one_signature_fill_nothing() {
    use pgp::packet::{Subpacket, SubpacketData};
    let revoked = public("revoked.asc");
    let mut key: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    key.details.revocation_signatures.clear();
    let unrevoked = key.to_bytes().unwrap();
    let mut filled = key.clone();
    let own = filled.details.users[0].signatures[0].clone();
    for i in 0..64 {
        let mut copy = own.clone();
        copy.unhashed_subpacket_push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).unwrap()).unwrap();
        filled.details.users[0].signatures.push(copy);
    }
    let merged = merge(&unrevoked, &filled.to_bytes().unwrap()).unwrap();
    assert_eq!(merged, unrevoked, "one signature, there already");
    // At the cap: a withdrawal takes the oldest's place; one older than all kept doesn't come in.
    let others: Vec<pgp::packet::Signature> = (0..64)
        .map(|i| {
            let other = public_keys(&make(&format!("Eve {i} <eve{i}@posteo.example>"), None, false)).unwrap().remove(0);
            let other: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&other[..]).unwrap();
            other.details.users[0].signatures[0].clone()
        })
        .collect();
    let whole: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    let withdrawal = whole.details.revocation_signatures[0].clone();
    let mut list = others.clone();
    crate::keys::add(&mut list, [own.clone()]);
    assert_eq!(list.len(), 64);
    assert!(!list.contains(&own), "older than every one kept");
    crate::keys::add(&mut list, [withdrawal.clone()]);
    assert_eq!(list.len(), 64);
    assert!(list.contains(&withdrawal), "a withdrawal comes in");
}

/// `s` with `i` in what it signs, its signature as it was: one that claims to be the same
/// signer's, of the same kind, and doesn't hold.
pub(super) fn forged(s: &pgp::packet::Signature, i: usize) -> pgp::packet::Signature {
    use pgp::packet::{Subpacket, SubpacketData};
    let mut config = s.config().unwrap().clone();
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).unwrap());
    pgp::packet::Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
}

/// Signatures made by `n` other keys, each over their own user ID.
fn theirs(n: usize) -> Vec<pgp::packet::Signature> {
    (0..n)
        .map(|i| {
            let other = public_keys(&make(&format!("Eve {i} <eve{i}@posteo.example>"), None, false)).unwrap().remove(0);
            let other: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&other[..]).unwrap();
            other.details.users[0].signatures[0].clone()
        })
        .collect()
}

/// Found in the ninth review: a key was kept as it first came, so 64 withdrawals claiming to be
/// its owner's, none of which holds, filled its part, and the owner's own never came in: none
/// of them could make room. What a key keeps is checked as it's kept, and merged into.
#[test]
fn a_key_kept_full_of_false_withdrawals_takes_the_owners() {
    let revoked = public("revoked.asc");
    let whole: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    let withdrawal = whole.details.revocation_signatures[0].clone();
    let mut planted = whole.clone();
    planted.details.revocation_signatures = (0..64).map(|i| forged(&withdrawal, i)).collect();
    let planted = planted.to_bytes().unwrap();
    assert!(info(&planted).unwrap().revoked.is_none(), "none of them holds");
    let merged = merge(&planted, &revoked).unwrap();
    assert!(info(&merged).unwrap().revoked.is_some(), "the owner's comes in");
    let kept: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&own_only(&planted).unwrap()[..]).unwrap();
    assert!(kept.details.revocation_signatures.is_empty(), "kept with none of them");
    assert_eq!(own_only(&revoked).unwrap(), revoked, "the owner's own kept as it is");
}

/// Found in the ninth review: a key's first 64 signatures of a part were taken, then checked, so
/// 65 that don't hold hid a withdrawal or a binding after them, and a key with more than 64
/// certifications by others its own self-signature. Each is checked before any is counted.
#[test]
fn what_hides_past_64_signatures_still_counts() {
    let revoked = public("revoked.asc");
    let whole: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    let withdrawal = whole.details.revocation_signatures[0].clone();
    let mut late = whole.clone();
    late.details.revocation_signatures = (0..65).map(|i| forged(&withdrawal, i)).chain([withdrawal.clone()]).collect();
    assert!(info(&late.to_bytes().unwrap()).unwrap().revoked.is_some(), "the withdrawal after 65");

    let ana = public("ana.asc");
    let key: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&ana[..]).unwrap();
    let before = info(&ana).unwrap();
    assert!(before.encrypts && !before.emails.is_empty());
    let mut bound = key.clone();
    for sub in &mut bound.public_subkeys {
        let binding = sub.signatures[0].clone();
        sub.signatures = (0..65).map(|i| forged(&binding, i)).chain([binding.clone()]).collect();
    }
    let bound = bound.to_bytes().unwrap();
    assert_eq!(info(&bound).unwrap().encrypts, before.encrypts, "its subkey bound after 65");
    let mut certified = key.clone();
    let others = theirs(70);
    for u in &mut certified.details.users {
        let own: Vec<pgp::packet::Signature> = std::mem::take(&mut u.signatures);
        u.signatures = others.iter().cloned().chain(own).collect();
    }
    let certified = certified.to_bytes().unwrap();
    assert_eq!(info(&certified).unwrap().emails, before.emails, "its user IDs, self-signed after 70 others'");
    assert_eq!(info(&own_only(&certified).unwrap()).unwrap(), before, "kept with its own");
}

/// `s` with `i` in what it signs and no maker named, its signature as it was: one that may be
/// anyone's, and is checked.
fn nameless(s: &pgp::packet::Signature, i: usize) -> pgp::packet::Signature {
    use pgp::packet::{Subpacket, SubpacketData};
    let mut config = s.config().unwrap().clone();
    config.hashed_subpackets.retain(|p| !matches!(p.data, SubpacketData::IssuerFingerprint(_) | SubpacketData::IssuerKeyId(_)));
    config.unhashed_subpackets.clear();
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).unwrap());
    pgp::packet::Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
}

/// A key made here with a subkey to encrypt to: the key as it was, and with that subkey
/// withdrawn by its owner.
pub(super) fn with_subkey_withdrawn() -> (pgp::composed::SignedPublicKey, pgp::composed::SignedPublicKey) {
    use pgp::packet::{Subpacket, SubpacketData};
    use pgp::types::KeyDetails as _;
    let file = make("Bo <bo@studio.example>", None, true);
    let (secret, _) = <pgp::composed::SignedSecretKey as pgp::composed::Deserializable>::from_armor_single(&file[..]).unwrap();
    let key = secret.to_public_key();
    let mut config = pgp::packet::SignatureConfig::from_key(&mut rng(), &secret.primary_key, pgp::packet::SignatureType::SubkeyRevocation).unwrap();
    config.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::SignatureCreationTime(pgp::types::Timestamp::now())).unwrap(),
        Subpacket::regular(SubpacketData::IssuerFingerprint(secret.primary_key.fingerprint())).unwrap(),
    ];
    let sub = &key.public_subkeys[0].key;
    let withdrawal = config.sign_subkey_binding(&secret.primary_key, secret.primary_key.public_key(), &pgp::types::Password::empty(), sub).unwrap();
    let mut withdrawn = key.clone();
    withdrawn.public_subkeys[0].signatures.push(withdrawal);
    (key, withdrawn)
}

/// Found in the tenth review: one count of checks for a whole key, spent part by part, so a copy
/// whose user ID came with 1024 certifications that might be its owner's (half naming none) left
/// the subkey's withdrawal after it unchecked: merged, or kept, the withdrawn subkey was still
/// encrypted to. Each part has its own.
#[test]
fn a_flood_on_one_part_leaves_the_others_checked() {
    let (key, withdrawn) = with_subkey_withdrawn();
    let before = key.to_bytes().unwrap();
    assert!(info(&before).unwrap().encrypts);
    assert!(!info(&withdrawn.to_bytes().unwrap()).unwrap().encrypts, "withdrawn");
    let mut flooded = withdrawn.clone();
    let own = flooded.details.users[0].signatures[0].clone();
    let flood = (0..1024).map(|i| if i % 2 == 0 { nameless(&own, i) } else { forged(&own, i) });
    flooded.details.users[0].signatures = flood.collect::<Vec<_>>().into_iter().chain([own.clone()]).collect();
    let flooded = flooded.to_bytes().unwrap();
    assert!(!info(&merge(&before, &flooded).unwrap()).unwrap().encrypts, "merged");
    assert!(!info(&own_only(&flooded).unwrap()).unwrap().encrypts, "kept");
}

/// Found in the tenth review: withdrawals were counted with the rest, so a key's own withdrawal
/// after 1024 that claim to be its owner's (and don't hold) went unchecked, merged or kept as it
/// first came. Withdrawals are checked first, as many as a read checks (found in the thirteenth
/// review: as many as a megabyte holds took a minute to check).
#[test]
fn a_withdrawal_past_false_ones_counts() {
    let revoked = public("revoked.asc");
    let whole: pgp::composed::SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    let withdrawal = whole.details.revocation_signatures[0].clone();
    let mut bare = whole.clone();
    bare.details.revocation_signatures.clear();
    let bare = bare.to_bytes().unwrap();
    let mut padded = whole.clone();
    let false_ones = crate::keys::KEY_CHECKS_MAX - 1;
    padded.details.revocation_signatures = (0..false_ones).map(|i| forged(&withdrawal, i)).chain([withdrawal.clone()]).collect();
    let padded = padded.to_bytes().unwrap();
    assert!(info(&padded).unwrap().revoked.is_some(), "read");
    assert!(info(&merge(&bare, &padded).unwrap()).unwrap().revoked.is_some(), "merged");
    assert!(info(&own_only(&padded).unwrap()).unwrap().revoked.is_some(), "kept as it first comes");
}
