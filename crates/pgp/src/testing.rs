//! Keys made for tests, other crates' too (the `test-support` feature): one that's slow to read
//! whole, and one whose part that signs is withdrawn (GHSA-h8qq-2hj9-h9vg).

use pgp::composed::{Deserializable as _, EncryptionCaps, KeyType, SecretKeyParamsBuilder, SignedPublicKey, SubkeyParamsBuilder};
use pgp::packet::{Signature, SignatureConfig, SignatureType, Subpacket, SubpacketData};
use pgp::ser::Serialize as _;
use pgp::types::{KeyDetails as _, Password, Timestamp};

/// `s` claiming more in what it signs (each `i` its own): its quick check the same, and it
/// doesn't hold.
fn forged(s: &Signature, i: usize) -> Option<Signature> {
    let mut config = s.config()?.clone();
    config.hashed_subpackets.push(Subpacket::regular(SubpacketData::PreferredKeyServer(format!("https://keys{i}.example/"))).ok()?);
    Signature::from_config(config, s.signed_hash_value()?, s.signature()?.clone()).ok()
}

/// `key` (a binary public key its owner withdrew) with its owner's withdrawal after
/// `false_ones` that claim to be theirs and don't hold, each a check to find so: `None` for a key
/// that isn't withdrawn.
pub fn withdrawn_past(key: &[u8], false_ones: usize) -> Option<Vec<u8>> {
    let mut k = SignedPublicKey::from_bytes(key).ok()?;
    let withdrawal = k.details.revocation_signatures.first()?.clone();
    let mut all = (0..false_ones).map(|i| forged(&withdrawal, i)).collect::<Option<Vec<_>>>()?;
    all.append(&mut k.details.revocation_signatures);
    k.details.revocation_signatures = all;
    k.to_bytes().ok()
}

/// A key for `uid` made now that signs with a part of its own (a subkey), as many made since
/// GnuPG 2.3 do: its secret key (binary, no passphrase), and its public key with that part
/// withdrawn by its owner, the key itself not.
pub fn signing_part(uid: &str, rng: impl rand_core::CryptoRng) -> Option<(Vec<u8>, Vec<u8>)> {
    let mut rng = crate::rng::Compat(rng);
    let signs = SubkeyParamsBuilder::default().key_type(KeyType::Ed25519Legacy).can_sign(true).build().ok()?;
    let encrypts = SubkeyParamsBuilder::default().key_type(KeyType::X25519).can_encrypt(EncryptionCaps::All).build().ok()?;
    let mut made = SecretKeyParamsBuilder::default();
    made.key_type(KeyType::Ed25519Legacy).can_certify(true).can_sign(false).primary_user_id(uid.into()).subkeys(vec![signs, encrypts]);
    let secret = made.build().ok()?.generate(&mut rng).ok()?;
    let mut public = secret.to_public_key();
    let k = &secret.primary_key;
    let mut config = SignatureConfig::from_key(&mut rng, k, SignatureType::SubkeyRevocation).ok()?;
    config.hashed_subpackets = vec![
        Subpacket::regular(SubpacketData::SignatureCreationTime(Timestamp::now())).ok()?,
        Subpacket::regular(SubpacketData::IssuerFingerprint(k.fingerprint())).ok()?,
    ];
    let part = public.public_subkeys.first_mut()?;
    part.signatures.push(config.sign_subkey_binding(k, k.public_key(), &Password::empty(), &part.key).ok()?);
    Some((secret.to_bytes().ok()?, public.to_bytes().ok()?))
}
