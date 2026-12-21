//! What a key kept takes room with (GHSA-h8qq-2hj9-h9vg): its owner's signatures with only what
//! they sign, and room made for a withdrawal.

use pgp::composed::{SignedPublicKey, SignedSecretKey};
use pgp::packet::{Signature, SignatureConfig, SignatureType, Subpacket, SubpacketData};
use pgp::types::{KeyDetails as _, KeyVersion, Password, Timestamp};

use super::*;

/// How many signatures were made here.
static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A key made here, of OpenPGP `version` (4 or 6), with no passphrase.
pub(super) fn made(version: KeyVersion) -> SignedSecretKey {
    let (key, sub) = if version == KeyVersion::V6 {
        (KeyType::Ed25519, KeyType::X25519)
    } else {
        (KeyType::Ed25519Legacy, KeyType::ECDH(ECCCurve::Curve25519Legacy))
    };
    let sub = SubkeyParamsBuilder::default().version(version).key_type(sub).can_encrypt(EncryptionCaps::All).build().unwrap();
    let params = SecretKeyParamsBuilder::default()
        .version(version)
        .key_type(key)
        .can_certify(true)
        .can_sign(true)
        .primary_user_id("Ana Lima <ana@posteo.example>".into())
        .subkeys(vec![sub])
        .build()
        .unwrap();
    params.generate(&mut rng()).unwrap()
}

/// A signature of `typ` over `secret`'s own key, made by it, with `padding` characters in what it
/// signs.
pub(super) fn own(secret: &SignedSecretKey, typ: SignatureType, padding: usize) -> Signature {
    let mut config = SignatureConfig::from_key(&mut rng(), &secret.primary_key, typ).unwrap();
    config.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap(),
        Subpacket::regular(SubpacketData::IssuerFingerprint(secret.primary_key.fingerprint())).unwrap(),
    ];
    // Each its own (two made alike in a second are one).
    let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("{n:05}{}", "k".repeat(padding)))).unwrap());
    config.sign_key(&secret.primary_key, &Password::empty(), secret.primary_key.public_key()).unwrap()
}

/// `s` with `n` characters more in what it doesn't sign: the same signature, which still holds.
fn padded(s: &Signature, n: usize) -> Signature {
    let mut config = s.config().unwrap().clone();
    config.unhashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer("p".repeat(n))).unwrap());
    Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
}

fn bytes(key: &SignedPublicKey) -> Vec<u8> {
    key.to_bytes().unwrap()
}

/// The key `secret` withdrawn by its owner, as its copy would come.
fn withdrawn(secret: &SignedSecretKey) -> Vec<u8> {
    let mut key = secret.to_public_key();
    key.details.revocation_signatures.push(own(secret, SignatureType::KeyRevocation, 0));
    bytes(&key)
}

/// Found in the eleventh review: what a copy of a key carried in what its owner's signatures don't
/// sign was kept with them, and a v6 signature takes 4 GiB of it: a copy in mail, the key itself
/// with its genuine fingerprint, padded to just under the 1 MiB MailCraft keeps, left no room for
/// its owner's withdrawal later. A signature is kept with only what it signs and who made it.
#[test]
fn nothing_left_unsigned_is_kept_of_a_v6_key() {
    let secret = made(KeyVersion::V6);
    let mut copy = secret.to_public_key();
    let room = (1 << 20) - bytes(&copy).len() - 2048;
    let s = copy.details.users[0].signatures[0].clone();
    copy.details.users[0].signatures[0] = padded(&s, room);
    let copy = bytes(&copy);
    assert!(copy.len() < 1 << 20 && copy.len() > (1 << 20) - 4096, "{}", copy.len());
    let kept = own_only(&copy).unwrap();
    assert!(kept.len() < 4096, "{}", kept.len());
    assert_eq!(info(&kept).unwrap().emails, ["ana@posteo.example"]);
    for merged in [merge(&kept, &withdrawn(&secret)).unwrap(), merge(&copy, &withdrawn(&secret)).unwrap()] {
        assert!(merged.len() < 4096 && info(&merged).unwrap().revoked.is_some(), "{}", merged.len());
    }
}

/// The same for a v4 key, whose signatures take up to 64 KiB each there: sixteen of its owner's,
/// each padded so.
#[test]
fn nothing_left_unsigned_is_kept_of_a_v4_key() {
    let secret = made(KeyVersion::V4);
    let mut copy = secret.to_public_key();
    copy.details.direct_signatures = (0..16).map(|_| padded(&own(&secret, SignatureType::Key, 0), 64_000)).collect();
    let copy = bytes(&copy);
    assert!(copy.len() > 1_000_000, "{}", copy.len());
    let kept = own_only(&copy).unwrap();
    assert!(kept.len() < 8192, "{}", kept.len());
    let merged = merge(&copy, &withdrawn(&secret)).unwrap();
    assert!(merged.len() < 8192 && info(&merged).unwrap().revoked.is_some(), "{}", merged.len());
    // Its maker named a thousand times over is named once.
    let mut named = secret.to_public_key();
    let s = own(&secret, SignatureType::Key, 0);
    let mut config = s.config().unwrap().clone();
    let issuer = Subpacket::regular(SubpacketData::IssuerKeyId(secret.primary_key.legacy_key_id())).unwrap();
    config.unhashed_subpackets = vec![issuer; 1000];
    named.details.direct_signatures = vec![Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()];
    assert!(own_only(&bytes(&named)).unwrap().len() < 1024);
}

/// Found in the eleventh review: a withdrawal that made a key kept near the cap too big was
/// refused, and the key withdrawn stayed in use. Its oldest signatures that withdraw nothing go
/// first, each part keeping its newest.
#[test]
fn a_key_too_big_keeps_its_withdrawal() {
    let secret = made(KeyVersion::V4);
    let mut key = secret.to_public_key();
    key.details.direct_signatures = (0..8).map(|_| own(&secret, SignatureType::Key, 60_000)).collect();
    key.details.revocation_signatures.push(own(&secret, SignatureType::KeyRevocation, 0));
    let big = bytes(&key);
    let max = big.len() - 100_000;
    let fitted = fit(&big, max).unwrap();
    assert!(fitted.len() <= max, "{}", fitted.len());
    let (before, after) = (info(&big).unwrap(), info(&fitted).unwrap());
    assert!(after.revoked.is_some() && after.encrypts == before.encrypts && after.emails == before.emails);
    let kept: SignedPublicKey = pgp::composed::Deserializable::from_bytes(&fitted[..]).unwrap();
    assert!(!kept.details.direct_signatures.is_empty() && kept.details.direct_signatures.len() < 8);
    assert_eq!(fit(&big, big.len()).unwrap(), big, "as it is when it fits");
    assert_eq!(fit(&big, 1000).unwrap_err(), Error::TooBig);
}

/// Found in the eleventh review: a key of thousands of copies of its owner's withdrawal had each
/// checked, a quarter of a second for a megabyte of them, read several times as a message with
/// several opened. A copy of one checked isn't checked again.
#[test]
fn copies_of_a_signature_are_checked_once() {
    let revoked = super::gnupg::public("revoked.asc");
    let whole: SignedPublicKey = pgp::composed::Deserializable::from_bytes(&revoked[..]).unwrap();
    let mut many = whole.clone();
    many.details.revocation_signatures = vec![whole.details.revocation_signatures[0].clone(); 1000];
    let many = bytes(&many);
    crate::keys::CHECKS.with(|c| c.set(0));
    assert!(info(&many).unwrap().revoked.is_some());
    let checked = crate::keys::CHECKS.with(std::cell::Cell::get);
    assert!(checked < 10, "{checked}");
}

/// Found in the twelfth review: what's left unsigned kept its first maker named, whichever key
/// that named. A withdrawal as older programs made it, its maker named only there, another key
/// named first, was kept naming that one alone: passed over as another's from then on, and every
/// honest copy taken for it. The maker kept named is the key's own.
#[test]
fn a_maker_named_falsely_beside_the_real_one_goes() {
    let secret = made(KeyVersion::V4);
    let key = secret.to_public_key();
    let k = &secret.primary_key;
    let mut config = SignatureConfig::from_key(&mut rng(), k, SignatureType::KeyRevocation).unwrap();
    config.hashed_subpackets = vec![Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap()];
    let (other, real) = (pgp::types::KeyId::from([7; 8]), k.legacy_key_id());
    config.unhashed_subpackets =
        vec![Subpacket::regular(SubpacketData::IssuerKeyId(other)).unwrap(), Subpacket::regular(SubpacketData::IssuerKeyId(real)).unwrap()];
    let falsely = config.sign_key(k, &Password::empty(), k.public_key()).unwrap();
    let mut copy = key.clone();
    copy.details.revocation_signatures.push(falsely.clone());
    let kept = own_only(&bytes(&copy)).unwrap();
    assert!(info(&kept).unwrap().revoked.is_some(), "kept, naming its own maker");
    // An honest copy after it is still the withdrawal.
    let mut config = falsely.config().unwrap().clone();
    config.unhashed_subpackets = vec![Subpacket::regular(SubpacketData::IssuerKeyId(real)).unwrap()];
    let honest = Signature::from_config(config, falsely.signed_hash_value().unwrap(), falsely.signature().unwrap().clone()).unwrap();
    let mut copy = key.clone();
    copy.details.revocation_signatures.push(honest);
    assert!(info(&merge(&kept, &bytes(&copy)).unwrap()).unwrap().revoked.is_some(), "merged");
}
