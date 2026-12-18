//! A key kept for someone near the size kept (GHSA-h8qq-2hj9-h9vg): its owner's withdrawal is
//! taken, never refused for its size.

use rpgp::composed::{Deserializable as _, SignedSecretKey};
use rpgp::packet::{Signature, SignatureConfig, SignatureType, Subpacket, SubpacketData};
use rpgp::types::{KeyDetails as _, Password, SigningKey as _, Timestamp};

use super::confirmed::ana_key;
use super::*;

/// How many signatures were made here.
static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

/// A signature of `typ` over Ana's own key, made by it, `padding` characters in what it signs.
pub(super) fn signed(secret: &SignedSecretKey, typ: SignatureType, padding: usize) -> Signature {
    let k = &secret.primary_key;
    let mut config = SignatureConfig::v4(typ, k.algorithm(), k.hash_alg());
    config.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap(),
        Subpacket::regular(SubpacketData::IssuerFingerprint(k.fingerprint())).unwrap(),
    ];
    // Each its own (two made alike in a second are one).
    let n = MADE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("{n:05}{}", "k".repeat(padding)))).unwrap());
    config.sign_key(k, &Password::empty(), k.public_key()).unwrap()
}

/// `secret`'s public key with its owner's own signatures, to within 40 bytes of the most kept
/// (1 MiB).
fn near_the_size_kept(secret: &SignedSecretKey) -> Vec<u8> {
    let mut big = secret.to_public_key();
    let mut last = 50_000;
    let mut data = Vec::new();
    let target = KEPT - 40;
    for _ in 0..4 {
        big.details.direct_signatures = (0..16).map(|_| signed(secret, SignatureType::Key, 62_000)).collect();
        big.details.direct_signatures.push(signed(secret, SignatureType::Key, last));
        data = rpgp::ser::Serialize::to_bytes(&big).unwrap();
        if data.len() == target {
            break;
        }
        last = (last + target).saturating_sub(data.len());
    }
    assert!(data.len() <= KEPT && data.len() > KEPT - 100, "{}", data.len());
    data
}

/// `secret`'s public key withdrawn by its owner, as its copy would come.
fn withdrawn(secret: &SignedSecretKey) -> rpgp::composed::SignedPublicKey {
    let mut copy = secret.to_public_key();
    copy.details.revocation_signatures.push(signed(secret, SignatureType::KeyRevocation, 0));
    copy
}

/// The most a key kept takes (1 MiB).
const KEPT: usize = 1 << 20;

/// Found in the eleventh review: a key kept within a few bytes of the most kept (1 MiB), its
/// owner's withdrawal merged in made it bigger, and was refused: the key withdrawn stayed in use.
/// It's made to fit, its oldest signatures that withdraw nothing going first.
#[test]
fn a_withdrawal_past_the_size_kept_is_taken() {
    let secret = SignedSecretKey::from_bytes(&ana_secret().secret[..]).unwrap();
    let mut s = session("pgp-withdrawal-past-size");
    s.run("pgp.importPublic", &json!({"data": near_the_size_kept(&secret)})).unwrap();
    assert!(ana_key(&s).is_some_and(|k| k.info.revoked.is_none()), "kept whole");
    s.run("pgp.importPublic", &json!({"data": rpgp::ser::Serialize::to_bytes(&withdrawn(&secret)).unwrap()})).unwrap();
    let kept = ana_key(&s).unwrap();
    assert!(kept.info.revoked.is_some() && kept.key.len() <= KEPT, "{}", kept.key.len());
}

/// A message from Ana with `key` attached: Import key takes it for her.
pub(super) fn bringing(s: &mut Session, uid: u32, key: &rpgp::composed::SignedPublicKey) {
    let armored = key.to_armored_string(Default::default()).unwrap();
    let raw = format!(
        "From: Ana Lima <ana@posteo.example>\r\nTo: riley@studio.example\r\nSubject: My key\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nMy key.\r\n--mix\r\n\
         Content-Type: application/pgp-keys; name=\"key.asc\"\r\nContent-Disposition: attachment; filename=\"key.asc\"\r\n\r\n{}\r\n--mix--\r\n",
        armored.trim_end()
    );
    open_raw(s, uid, raw.as_bytes());
    let index = s.reading.as_ref().and_then(|r| r.parsed.as_ref()).and_then(|p| p.attachments.iter().position(|a| a.name == "key.asc")).unwrap();
    s.run("pgp.importAttached", &json!({"index": index})).unwrap();
}

/// The same for a key offered beside Ana's confirmed one, a copy of it withdrawn coming later.
#[test]
fn a_withdrawal_past_the_size_kept_is_taken_into_a_key_offered() {
    let mut s = session("pgp-withdrawal-past-size-offered");
    let ana = ana_secret();
    open_raw(&mut s, 9801, &super::confirmed::from_ana_bringing("a1@posteo.example", &ana, &ana));
    confirm(&mut s, "ana@posteo.example");
    let mallory = SignedSecretKey::from_bytes(&mallory_secret().secret[..]).unwrap();
    let big: rpgp::composed::SignedPublicKey = rpgp::composed::Deserializable::from_bytes(&near_the_size_kept(&mallory)[..]).unwrap();
    bringing(&mut s, 9802, &big);
    let offered = ana_key(&s).and_then(|k| k.offered).unwrap();
    assert!(offered.info.revoked.is_none() && offered.key.len() > KEPT - 100, "{}", offered.key.len());
    bringing(&mut s, 9803, &withdrawn(&mallory));
    let offered = ana_key(&s).and_then(|k| k.offered).unwrap();
    assert!(offered.info.revoked.is_some() && offered.key.len() <= KEPT, "{}", offered.key.len());
}

/// Bo's key with `n` copies of its self-signature, each with 60,000 more characters in what it
/// doesn't sign: about `n` × 60 KB to read.
fn heavy(n: usize) -> String {
    let bo: rpgp::composed::SignedPublicKey = rpgp::composed::Deserializable::from_armor_single(&pgpdata("bo.asc")[..]).unwrap().0;
    let s = bo.details.users[0].signatures[0].clone();
    let mut big = bo.clone();
    big.details.users[0].signatures = (0..n)
        .map(|i| {
            let mut config = s.config().unwrap().clone();
            config.unhashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("{i:05}{}", "p".repeat(60_000)))).unwrap());
            Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
        })
        .collect();
    big.to_armored_string(Default::default()).unwrap()
}

/// A signed message from Ana with these keys attached, in order.
fn from_ana_with_keys(keys: &[String]) -> Vec<u8> {
    let mut part =
        String::from("Content-Type: multipart/mixed; boundary=\"keys\"\r\n\r\n--keys\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nMy keys.\r\n");
    for k in keys {
        part.push_str(&format!(
            "--keys\r\nContent-Type: application/pgp-keys; name=\"key.asc\"\r\nContent-Disposition: attachment; filename=\"key.asc\"\r\n\r\n{}\r\n",
            k.trim_end()
        ));
    }
    part.push_str("--keys--");
    super::signed_from(super::ANA, "", &part, &ana_secret())
}

/// Found in the eleventh review: every key a message brings was read as it opened, each three
/// times, eight of a megabyte holding it up for seconds. A megabyte of them is read, each once:
/// those past it aren't.
#[test]
fn a_message_brings_a_megabyte_of_keys_at_most() {
    let ana = String::from_utf8(pgpdata("ana.asc")).unwrap();
    let mut s = session("pgp-keys-read-capped");
    open_raw(&mut s, 9811, &from_ana_with_keys(&[heavy(12), heavy(12), ana.clone()]));
    assert!(ana_key(&s).is_none(), "Ana's past a megabyte of others' left unread");
    let mut s = session("pgp-keys-read-within");
    open_raw(&mut s, 9812, &from_ana_with_keys(&[heavy(12), ana]));
    assert!(ana_key(&s).is_some(), "within it, read");
}

/// Bo's key with `n` withdrawals that claim to be his and don't hold: a check each to find so.
fn withdrawn_in_vain(n: usize) -> String {
    let bo: rpgp::composed::SignedPublicKey = rpgp::composed::Deserializable::from_armor_single(&pgpdata("bo.asc")[..]).unwrap().0;
    let s = bo.details.users[0].signatures[0].clone();
    let mut big = bo.clone();
    big.details.revocation_signatures = (0..n)
        .map(|i| {
            let mut config = s.config().unwrap().clone();
            config.typ = SignatureType::KeyRevocation;
            config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).unwrap());
            Signature::from_config(config, s.signed_hash_value().unwrap(), s.signature().unwrap().clone()).unwrap()
        })
        .collect();
    big.to_armored_string(Default::default()).unwrap()
}

/// Found in the thirteenth review: each key a message brought was read with checks of its own,
/// as many as there were signatures that might be its owner's, so a key of thousands that each
/// took a whole check to fail held the message up for a minute and more, every time it opened.
/// The keys of a message share its checks: once they're spent, a key after them isn't taken.
#[test]
fn a_messages_keys_share_its_checks() {
    let ana = String::from_utf8(pgpdata("ana.asc")).unwrap();
    let mut s = session("pgp-keys-checks-spent");
    open_raw(&mut s, 9813, &from_ana_with_keys(&[withdrawn_in_vain(300), ana.clone()]));
    assert!(ana_key(&s).is_none(), "Ana's after the message's checks were spent");
    let mut s = session("pgp-keys-checks-left");
    open_raw(&mut s, 9814, &from_ana_with_keys(&[withdrawn_in_vain(100), ana]));
    assert!(ana_key(&s).is_some(), "with checks left, taken");
}
