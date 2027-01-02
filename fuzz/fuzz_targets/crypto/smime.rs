//! S/MIME as it arrives: BER rewritten as DER, a signature checked (detached, and carrying its
//! content), encrypted mail opened with a test key, a certificate read and checked for a sender
//! and the server names it's for (a mail server's, issue #105);
//! a message told signed or encrypted from its header alone, never wrongly told it isn't; and
//! protected header fields taken from inside, the outer sender put back.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_mime::smime::{Protection, is_protected, protection};
use mailcraft_smime as smime;

/// A small RSA test identity (the crate's test CA's Riley), read once.
fn riley() -> Option<&'static smime::Identity> {
    static ID: std::sync::OnceLock<Option<smime::Identity>> = std::sync::OnceLock::new();
    ID.get_or_init(|| smime::read_p12(include_bytes!("../../../crates/smime/testdata/riley-aes.p12"), "secret").ok()).as_ref()
}

fuzz_target!(|input: &[u8]| {
    let _ = smime::ber::to_der(input);
    let _ = smime::verify(input, Some(b"content"));
    let _ = smime::verify(input, None);
    let _ = smime::cert::info(input);
    let _ = smime::cert::server_names(input);
    let _ = smime::cert::tls_public_key(input);
    let _ = smime::cert::check(input, &[input.to_vec()], &[input.to_vec()], 1_800_000_000, "ana@posteo.example");
    if let Some(id) = riley() {
        let _ = smime::decrypt(input, id, &mut rand_core::UnwrapErr(getrandom::SysRng));
    }
    let _ = smime::read_p12(input, "secret");
    // Protected header fields taken from an entity inside a message (RFC 9788), and the outer
    // sender put back (GHSA-54mx-6wcm-6mjg): the input split in two, a message and its entity.
    let (outer, entity) = input.split_at(input.len() / 2);
    let (shown, _) = mailcraft_mime::smime::with_entity_protected(outer, entity);
    let _ = mailcraft_mime::smime::with_outer_sender(&shown, outer);
    // The input as a message: one its header says isn't protected is not, whatever its body.
    if !is_protected(input) {
        assert_eq!(protection(input), Protection::None);
    }
});
