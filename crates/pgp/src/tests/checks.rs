//! What reading a key costs (GHSA-h8qq-2hj9-h9vg, found in the thirteenth review): a key of
//! thousands of signatures that each take a whole check to fail, read as a message opens.

use pgp::composed::{Deserializable as _, SignedPublicKey};
use pgp::crypto::hash::HashAlgorithm;
use pgp::crypto::public_key::PublicKeyAlgorithm;
use pgp::packet::{Signature, SignatureConfig, SignatureType, Subpacket, SubpacketData};
use pgp::types::{KeyDetails as _, Mpi, SignatureBytes, Timestamp};

use super::*;

/// An RSA key of `bits` (a made-up modulus: nothing it signs is needed) with `n` withdrawals,
/// each its own, naming no maker, made with `alg`, their quick check right and their signature
/// the numbers `signature`: each made with RSA takes a whole RSA check to fail.
fn withdrawn_in_vain(bits: usize, n: usize, signature: &[&[u8]], alg: PublicKeyAlgorithm) -> Vec<u8> {
    // The modulus: odd, its top bit set; then e = 65537.
    let mut modulus: Vec<u8> = (0..bits / 8).map(|i| (i as u8).wrapping_mul(151).wrapping_add(17)).collect();
    if let Some(top) = modulus.first_mut() {
        *top |= 0x80;
    }
    if let Some(low) = modulus.last_mut() {
        *low |= 1;
    }
    let mpi = |b: &[u8]| {
        // Its length in bits, from its top byte's highest bit set.
        let bits = b.len() * 8 - b.first().map_or(8, |t| t.leading_zeros() as usize);
        let mut out = u16::try_from(bits).unwrap().to_be_bytes().to_vec();
        out.extend_from_slice(b);
        out
    };
    let mut body = vec![4, 0x60, 0, 0, 0, 1];
    body.extend(mpi(&modulus));
    body.extend(mpi(&[1, 0, 1]));
    let mut packet = vec![0xC6, 0xFF];
    packet.extend(u32::try_from(body.len()).unwrap().to_be_bytes());
    packet.extend(&body);
    let mut key = SignedPublicKey::from_bytes(&packet[..]).unwrap();
    let hashed = |config: &SignatureConfig| {
        let mut h = config.hash_alg.new_hasher().unwrap();
        h.update(&[0x99]);
        h.update(&u16::try_from(body.len()).unwrap().to_be_bytes());
        h.update(&body);
        let len = config.hash_signature_data(&mut h).unwrap();
        h.update(&config.trailer(len).unwrap());
        let d = h.finalize();
        [d[0], d[1]]
    };
    key.details.revocation_signatures = (0..n)
        .map(|i| {
            let mut config = SignatureConfig::v4(SignatureType::KeyRevocation, alg, HashAlgorithm::Sha256);
            config.hashed_subpackets =
                vec![Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::from_secs(0x6000_0000 + i as u32))).unwrap()];
            let quick = hashed(&config);
            Signature::from_config(config, quick, SignatureBytes::Mpis(signature.iter().map(|m| Mpi::from_slice(m)).collect())).unwrap()
        })
        .collect();
    key.to_bytes().unwrap()
}

/// How long reading a key of RSA-8192 withdrawals made in vain takes, a megabyte of them, as a
/// message opens and as the user imports it, in a release build: `cargo test -p mailcraft-pgp --release --lib withdrawals_in_vain_take --
/// --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn withdrawals_in_vain_take() {
    let key = withdrawn_in_vain(8192, 40_000, &[&[0xFF]], PublicKeyAlgorithm::RSA);
    crate::keys::CHECKS.with(|c| c.set(0));
    let t = std::time::Instant::now();
    let read = info(&key).map(|i| i.revoked);
    let took = t.elapsed();
    let checked = crate::keys::CHECKS.with(std::cell::Cell::get);
    let t = std::time::Instant::now();
    let kept = own_only(&key).map(|k| k.len());
    let kept_took = t.elapsed();
    println!("TOOK {} bytes: read {took:?} ({checked} checked, revoked {read:?}); kept only its own {kept_took:?} ({kept:?} bytes)", key.len());
    // A message bringing two of them, read as it opens: each kept only its own, then read.
    let checks = Checks::new(MESSAGE_CHECKS_MAX);
    crate::keys::CHECKS.with(|c| c.set(0));
    let t = std::time::Instant::now();
    for _ in 0..2 {
        if let Ok(own) = own_only_within(&key, &checks) {
            let _ = info_within(&own, &checks);
        }
    }
    let checked = crate::keys::CHECKS.with(std::cell::Cell::get);
    println!("MESSAGE two of them: {:?} ({checked} checked)", t.elapsed());
    // The user imports it: read in the window as a message's is, then, its withdrawals left
    // unchecked, every one checked away from it.
    let checks = Checks::new(MESSAGE_CHECKS_MAX);
    let t = std::time::Instant::now();
    let own = own_only_within(&key, &checks).unwrap();
    let _ = info(&own);
    println!("IMPORT in the window: {:?} (every withdrawal checked: {})", t.elapsed(), checks.every_withdrawal_checked());
    crate::keys::CHECKS.with(|c| c.set(0));
    let t = std::time::Instant::now();
    let kept = own_only_in_full(&key).map(|k| k.len());
    let checked = crate::keys::CHECKS.with(std::cell::Cell::get);
    println!("IMPORT away from it, in full: {:?} ({checked} checked, {kept:?} bytes kept)", t.elapsed());
}

/// Checks made reading `data` with `read`.
fn checks_made(read: impl FnOnce()) -> usize {
    crate::keys::CHECKS.with(|c| c.set(0));
    read();
    crate::keys::CHECKS.with(std::cell::Cell::get)
}

/// Found in the thirteenth review: every withdrawal that might be the owner's was checked, so a
/// key of tens of thousands made in vain, each taking a whole RSA check to fail, took a minute
/// and more to read, and a message that brought it, as long each time it opened. A read checks
/// a few hundred at most.
#[test]
fn a_key_of_withdrawals_in_vain_is_read_in_a_few_hundred_checks() {
    let key = withdrawn_in_vain(2048, 5000, &[&[0xFF]], PublicKeyAlgorithm::RSA);
    let made = checks_made(|| assert_eq!(info(&key).unwrap().revoked, None));
    assert!(made <= crate::keys::KEY_CHECKS_MAX, "{made}");
    let made = checks_made(|| _ = own_only(&key).unwrap());
    assert!(made <= crate::keys::KEY_CHECKS_MAX, "{made}");
    // Made with another algorithm than the key's, they can't hold, and aren't checked.
    let other = withdrawn_in_vain(2048, 50, &[&[0xFF], &[0xFF]], PublicKeyAlgorithm::DSA);
    let key: SignedPublicKey = SignedPublicKey::from_bytes(&other[..]).unwrap();
    assert_eq!(key.details.revocation_signatures.len(), 50, "read");
    assert_eq!(checks_made(|| _ = info(&other).unwrap()), 0);
}

/// Found in the thirteenth review: the keys a message brings were each read with checks of
/// their own, so several keys each of as many as a read makes took as long as all of them. They
/// share a message's: once spent, a key after them is read with none, its owner's signatures
/// unchecked, and is taken for nothing.
#[test]
fn a_messages_keys_share_its_checks() {
    let checks = Checks::new(MESSAGE_CHECKS_MAX);
    let key = withdrawn_in_vain(2048, 1000, &[&[0xFF]], PublicKeyAlgorithm::RSA);
    let made = checks_made(|| {
        for _ in 0..4 {
            _ = own_only_within(&key, &checks).unwrap();
        }
    });
    assert!(made <= MESSAGE_CHECKS_MAX, "{made}");
    let revoked = super::gnupg::public("revoked.asc");
    assert!(info(&revoked).unwrap().revoked.is_some(), "with checks of its own");
    let read = info_within(&revoked, &checks).unwrap();
    assert!(read.revoked.is_none() && read.user_ids.is_empty(), "{read:?}");
}

/// Found in the thirteenth review, with a read's checks counted: what one part carries could
/// spend them all before a withdrawal of another's was checked. Withdrawals are checked first,
/// the whole key's: a subkey's withdrawal after user IDs each with as many certifications as a
/// part checks, more than a read makes between them, still counts.
#[test]
fn withdrawals_are_checked_first() {
    let (key, withdrawn) = super::gnupg::with_subkey_withdrawn();
    let before = key.to_bytes().unwrap();
    let mut flooded = withdrawn.clone();
    let own = flooded.details.users[0].clone();
    let user = |n: usize| {
        let mut u = own.clone();
        u.signatures = (0..64).map(|i| super::gnupg::forged(&own.signatures[0], n * 64 + i)).chain([own.signatures[0].clone()]).collect();
        u
    };
    let parts = crate::keys::KEY_CHECKS_MAX / 64 + 1;
    flooded.details.users = (0..parts).map(user).collect();
    let flooded = flooded.to_bytes().unwrap();
    assert!(!info(&merge(&before, &flooded).unwrap()).unwrap().encrypts, "merged");
    assert!(!info(&own_only(&flooded).unwrap()).unwrap().encrypts, "kept");
}

/// Found in the thirteenth review: a subkey's binding was checked whatever its signature back
/// from the subkey was made with, two checks spent on one that can't hold. One whose signature
/// back isn't made with the subkey's algorithm isn't checked.
#[test]
fn a_binding_backed_with_another_algorithm_isnt_checked() {
    let file = make("Bo <bo@studio.example>", None, true);
    let (secret, _) = <pgp::composed::SignedSecretKey as pgp::composed::Deserializable>::from_armor_single(&file[..]).unwrap();
    let key = secret.to_public_key();
    let plain = key.to_bytes().unwrap();
    let before = checks_made(|| _ = info(&plain).unwrap());
    let mut back = SignatureConfig::v4(SignatureType::KeyBinding, PublicKeyAlgorithm::DSA, HashAlgorithm::Sha256);
    back.hashed_subpackets = vec![Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::from_secs(0x6000_0000))).unwrap()];
    let back = Signature::from_config(back, [0, 0], SignatureBytes::Mpis(vec![Mpi::from_slice(&[1]), Mpi::from_slice(&[1])])).unwrap();
    let alg = key.primary_key.algorithm();
    let mut binding = SignatureConfig::v4(SignatureType::SubkeyBinding, alg, HashAlgorithm::Sha256);
    binding.hashed_subpackets = vec![Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::from_secs(0x6000_0001))).unwrap()];
    binding.unhashed_subpackets = vec![Subpacket::regular(SubpacketData::EmbeddedSignature(Box::new(back))).unwrap()];
    let binding = Signature::from_config(binding, [0, 0], SignatureBytes::Mpis(vec![Mpi::from_slice(&[1]), Mpi::from_slice(&[1])])).unwrap();
    let mut backed = key.clone();
    backed.public_subkeys[0].signatures.push(binding);
    let backed = backed.to_bytes().unwrap();
    let read: SignedPublicKey = SignedPublicKey::from_bytes(&backed[..]).unwrap();
    assert_eq!(read.public_subkeys[0].signatures.len(), 2, "read");
    assert_eq!(checks_made(|| _ = info(&backed).unwrap()), before);
}

/// `revoked.asc`, its withdrawal after `false_ones` that claim to be its owner's and don't hold.
fn withdrawn_past(false_ones: usize) -> Vec<u8> {
    crate::testing::withdrawn_past(&super::gnupg::public("revoked.asc"), false_ones).unwrap()
}

/// Found in the thirteenth review, a read's checks counted: a withdrawal after more false ones
/// than a read checks went unchecked in a key the user imports too, and the key stayed in use
/// (the tenth review's, again). One the user imports is read away from the window with every
/// withdrawal checked, however many come first; one that comes in mail, within a read's.
#[test]
fn a_key_imported_has_every_withdrawal_checked() {
    let key = withdrawn_past(1100);
    let checks = Checks::new(MESSAGE_CHECKS_MAX);
    let in_mail = checks_made(|| assert!(info(&own_only_within(&key, &checks).unwrap()).unwrap().revoked.is_none(), "as mail brings it"));
    assert!(in_mail <= MESSAGE_CHECKS_MAX, "{in_mail}");
    assert!(!checks.every_withdrawal_checked(), "said to be left unchecked");
    let imported = checks_made(|| assert!(info(&own_only_in_full(&key).unwrap()).unwrap().revoked.is_some(), "imported"));
    assert!(imported > 1100, "{imported}");
    // One with none past a read's checks is read whole within them.
    let checks = Checks::new(MESSAGE_CHECKS_MAX);
    assert!(info(&own_only_within(&withdrawn_past(10), &checks).unwrap()).unwrap().revoked.is_some());
    assert!(checks.every_withdrawal_checked());
}

/// Only withdrawals are checked past a read's checks in a key the user imports: what withdraws
/// nothing keeps a part's and a read's, as in mail.
#[test]
fn a_key_imported_checks_what_withdraws_nothing_as_mail_does() {
    let revoked = super::gnupg::public("revoked.asc");
    let mut key = SignedPublicKey::from_bytes(&revoked[..]).unwrap();
    let own = key.details.users[0].signatures[0].clone();
    key.details.users[0].signatures = (0..1000).map(|i| super::gnupg::forged(&own, i)).chain([own.clone()]).collect();
    // More parts than a read's checks cover, each with as many as a part checks.
    key.details.users = vec![key.details.users[0].clone(); 3];
    let key = key.to_bytes().unwrap();
    // A read's, and its one withdrawal.
    let made = checks_made(|| _ = own_only_in_full(&key).unwrap());
    assert!(made <= crate::keys::KEY_CHECKS_MAX + 1, "{made}");
}

/// The thirteenth review's, for the user's own key: imported, its public part is read with every
/// withdrawal checked, and the key kept with only what its owner made, so read again within a
/// read's checks (to sign, to decrypt) it's withdrawn still.
#[test]
fn a_key_of_ones_own_imported_has_every_withdrawal_checked() {
    let mut secret = super::room::made(pgp::types::KeyVersion::V4);
    let withdrawal = super::room::own(&secret, SignatureType::KeyRevocation, 0);
    secret.details.revocation_signatures = (0..1100).map(|i| super::gnupg::forged(&withdrawal, i)).chain([withdrawal.clone()]).collect();
    let file = secret.to_bytes().unwrap();
    assert!(read_secret_key(&file, "").unwrap().info.revoked.is_none(), "read within a read's checks");
    let imported = import_secret_key(&file, "").unwrap();
    assert!(imported.info.revoked.is_some(), "imported");
    assert!(read_secret_key(&imported.secret, "").unwrap().info.revoked.is_some(), "read again as kept");
    assert!(info(&imported.public).unwrap().revoked.is_some(), "its public part");
    let kept: pgp::composed::SignedSecretKey = pgp::composed::Deserializable::from_bytes(&imported.secret[..]).unwrap();
    assert_eq!((kept.details.revocation_signatures.len(), kept.secret_subkeys.len()), (1, 1), "only its owner's, its subkey kept");
    assert_eq!(kept.secret_subkeys[0].signatures.len(), 1, "the subkey still bound");
}
