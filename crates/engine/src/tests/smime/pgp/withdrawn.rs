//! An address its owner withdrew from their key (GHSA-h8qq-2hj9-h9vg, found in the sixteenth
//! review): a copy saying so no longer names it, and was left out, so the key kept for it stayed
//! trusted for it. Merged into that key by its fingerprint, the address is no longer its.

use rpgp::composed::{Deserializable as _, SignedPublicKey, SignedSecretKey};
use rpgp::packet::{SignatureConfig, SignatureType, Subpacket, SubpacketData};
use rpgp::types::{KeyDetails as _, Password, SigningKey as _, Tag, Timestamp};

use super::confirmed::ana_key;
use super::*;

const PART: &str = "Content-Type: text/plain; charset=utf-8\r\n\r\nThe proof is approved.";

/// Ana's key, her address withdrawn from it by her: a withdrawal of its user ID, newer than the
/// signature that made it hers.
fn address_withdrawn() -> Vec<u8> {
    let secret = SignedSecretKey::from_bytes(&ana_secret().secret[..]).unwrap();
    let mut copy: SignedPublicKey = secret.to_public_key();
    let k = &secret.primary_key;
    for u in &mut copy.details.users {
        let mut config = SignatureConfig::v4(SignatureType::CertRevocation, k.algorithm(), k.hash_alg());
        config.hashed_subpackets = vec![
            Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).unwrap(),
            Subpacket::regular(SubpacketData::IssuerFingerprint(k.fingerprint())).unwrap(),
        ];
        u.signatures.push(config.sign_certification(k, k.public_key(), &Password::empty(), Tag::UserId, &u.id).unwrap());
    }
    rpgp::ser::Serialize::to_bytes(&copy).unwrap()
}

/// What a message from Ana, signed with her key, has for a seal (its keys learnt first).
fn seal_of(s: &mut Session, uid: u32, extra: &str) -> Option<Seal> {
    open_raw(s, uid, &signed_from(ANA, &format!("Message-ID: <w{uid}@posteo.example>\r\n{extra}"), PART, &ana_secret()));
    open_raw(s, uid, &signed_from(ANA, &format!("Message-ID: <w{uid}@posteo.example>\r\n{extra}"), PART, &ana_secret()));
    security(s).signed.map(|x| x.seal)
}

/// Imported, a copy of her key with her address withdrawn is merged into the one kept for it:
/// her address is no longer its, and her mail isn't trusted by it. A key whose only address is
/// withdrawn isn't refused as naming none when it's one kept; one kept for none still is.
#[test]
fn an_address_withdrawn_and_imported_isnt_trusted() {
    let mut s = session("pgp-address-withdrawn");
    s.run("pgp.importPublic", &json!({"data": ana_public()})).unwrap();
    assert_eq!(seal_of(&mut s, 9841, ""), Some(Seal::Trusted));
    s.run("pgp.importPublic", &json!({"data": address_withdrawn()})).unwrap();
    assert!(ana_key(&s).is_some_and(|k| !k.info.is_for("ana@posteo.example")), "no longer hers");
    assert_ne!(seal_of(&mut s, 9842, ""), Some(Seal::Trusted));
    let mut s = session("pgp-address-withdrawn-none");
    let refused = s.run("pgp.importPublic", &json!({"data": address_withdrawn()})).unwrap_err().to_string();
    assert!(refused.contains("no key in it for an address"), "{refused}");
}

/// The same copy in her mail: merged into the key kept for her, confirmed, which no longer names
/// her, and her mail isn't trusted by it.
#[test]
fn an_address_withdrawn_in_mail_isnt_trusted() {
    let mut s = session("pgp-address-withdrawn-mail");
    let ana = ana_secret();
    let header = pgp::autocrypt::header("ana@posteo.example", &ana.public, false);
    assert!(seal_of(&mut s, 9851, &header).is_some());
    confirm(&mut s, "ana@posteo.example");
    assert_eq!(seal_of(&mut s, 9852, &header), Some(Seal::Trusted));
    let withdrawn = pgp::autocrypt::header("ana@posteo.example", &address_withdrawn(), false);
    let seal = seal_of(&mut s, 9853, &withdrawn);
    assert!(ana_key(&s).is_some_and(|k| !k.info.is_for("ana@posteo.example")), "no longer hers");
    assert_ne!(seal, Some(Seal::Trusted));
}
