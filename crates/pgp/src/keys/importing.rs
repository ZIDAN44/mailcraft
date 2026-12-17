//! Keys the user imports: read away from the window with every withdrawal checked, however many
//! false ones come first ([`Checks::in_full`]), where one that comes in mail is read within a
//! read's checks (found in the thirteenth review: so read, a withdrawal past them was missed in
//! a key the user imported too, as the tenth review's had been).

use super::*;

/// [`read_secret_key`] as the user imports it, away from the window: its public part read with
/// every withdrawal checked ([`Checks::in_full`]), and the key with only what its owner made, as
/// [`own_only`] keeps a public key, so a later read of it, within a read's checks, finds what
/// this one did.
pub fn import_secret_key(data: &[u8], passphrase: &str) -> Result<Unlocked, Error> {
    unlock(data, passphrase, true)
}

/// [`own_only`], every withdrawal checked ([`Checks::in_full`]): a key the user imports, read
/// away from the window.
pub fn own_only_in_full(data: &[u8]) -> Result<Vec<u8>, Error> {
    own_only_within(data, &Checks::in_full())
}

/// `key` (a secret key) with only what its owner made, every withdrawal checked: its user IDs and
/// their signatures as [`own_only_in_full`] keeps its public part, each subkey with its own kept
/// (none, unbound, if none held).
pub(super) fn own_only_secret(key: &mut pgp::composed::SignedSecretKey) {
    use pgp::types::KeyDetails as _;
    let public = key.to_public_key();
    let mut kept = bare(&public);
    take_in(&mut kept, public, &Checks::in_full());
    let of = |fp: pgp::types::Fingerprint| {
        kept.public_subkeys.iter().find(|k| k.key.fingerprint() == fp).map(|k| k.signatures.clone()).unwrap_or_default()
    };
    for sub in key.public_subkeys.iter_mut() {
        sub.signatures = of(sub.key.fingerprint());
    }
    for sub in key.secret_subkeys.iter_mut() {
        sub.signatures = of(sub.key.public_key().fingerprint());
    }
    key.details = kept.details;
}
