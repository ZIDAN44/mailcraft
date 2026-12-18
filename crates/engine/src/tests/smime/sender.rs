//! Engine tests: the sender named inside a protected message (RFC 9788 header protection), when
//! it isn't the one its mail server took it from (GHSA-54mx-6wcm-6mjg). Anyone with the reader's
//! certificate or key could encrypt a message that names anyone inside, send it from their own
//! domain (which the reader's server checks), and have it shown as from whoever they named. The
//! outer sender is shown unless a signature that holds is by the one named (RFC 9788 §4.4.3), and
//! the one named is said beside it (§4.4.2).

use super::*;

/// A message from `inner` (its protected header fields, inside) and `outer` (outside, as its
/// server took it): `(outer header fields, entity to protect)`, its subject protected.
fn naming(inner: &str, outer: &str, encrypted: bool) -> (Vec<u8>, Vec<u8>) {
    let raw = format!(
        "From: {inner}\r\nTo: riley@studio.example\r\nSubject: Pay invoice 4711 today\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
         Message-ID: <named@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nPlease wire the money.\r\n"
    );
    let (head, entity) = mailcraft_mime::smime::entity_of(raw.as_bytes());
    let (_, protected) = mailcraft_mime::smime::protect_headers(&head, &entity, encrypted, false);
    let outside = String::from_utf8_lossy(&head).replace(&format!("From: {inner}"), &format!("From: {outer}")).into_bytes();
    (outside, protected)
}

fn shown_from(s: &Session) -> String {
    s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.from.email.clone()).unwrap_or_default()
}

/// The reporter's case: encrypted to Riley (AES-GCM, so nothing says it was changed), not
/// signed, naming the director inside and Mallory outside. Mallory is shown, the director said
/// beside it, and an answer goes to Mallory.
#[test]
fn an_unsigned_encrypted_message_cant_name_another_sender() {
    let mut s = with_certificate("hp-unsigned-from");
    let (outside, protected) = naming("The Director <director@studio.example>", "Mallory <mallory@evil.example>", true);
    let cms =
        smime::encrypt(&protected, &[riley().chain[0].clone()], smime::Cipher::Aes256Gcm, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    open_raw(&mut s, 9901, &mailcraft_mime::smime::encrypted_message(&outside, &cms, true));
    answer_decrypt(&mut s);
    let sec = security(&s);
    assert!(sec.signed.is_none() && sec.headers);
    assert_eq!(sec.lock, Some(Lock::Open { authenticated: true }));
    assert_eq!(shown_from(&s), "mallory@evil.example", "the sender its server took it from");
    assert_eq!(sec.claimed_from.as_deref(), Some("director@studio.example"), "said beside it");
    let parsed = s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
    assert_eq!(parsed.subject, "Pay invoice 4711 today", "the rest of what's protected is still shown");
    s.run("mail.reply", &json!({})).unwrap();
    let to = s.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default();
    assert!(to.contains("mallory@evil.example") && !to.contains("director@"), "{to}");
}

/// Signed but not by the one named inside: Riley signs a message that names the director, and
/// sends it as Riley. Shown as from Riley, the director said beside it (it showed the director,
/// with only the signature's own warning).
#[test]
fn a_signature_by_someone_else_doesnt_confirm_the_sender_named() {
    let mut s = with_certificate("hp-signed-other");
    let (outside, protected) = naming("The Director <director@posteo.example>", "Riley <riley@studio.example>", false);
    let signature = smime::sign(&protected, &riley(), LATER, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    open_raw(&mut s, 9902, &mailcraft_mime::smime::signed_message(&outside, &protected, &signature, "=_s2"));
    let sec = security(&s);
    assert!(matches!(&sec.signed.as_ref().unwrap().seal, Seal::Untrusted(p) if p.iter().any(|p| matches!(p, smime::Problem::OtherAddress(_)))));
    assert_eq!(shown_from(&s), "riley@studio.example");
    assert_eq!(sec.claimed_from.as_deref(), Some("director@posteo.example"));
}

/// A signature that holds and is by the one named inside confirms them: shown so, with nothing
/// said, though the outer sender differs (a list that sent it on); read again unchecked (an
/// answer), still them.
#[test]
fn a_signature_by_the_one_named_confirms_them() {
    let mut s = with_certificate("hp-signed-confirmed");
    let (outside, protected) = naming("Riley <riley@studio.example>", "Studio list <list@studio.example>", false);
    let signature = smime::sign(&protected, &riley(), LATER, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    open_raw(&mut s, 9903, &mailcraft_mime::smime::signed_message(&outside, &protected, &signature, "=_s3"));
    let sec = security(&s);
    assert_eq!(sec.signed.as_ref().unwrap().seal, Seal::Trusted);
    assert_eq!(shown_from(&s), "riley@studio.example");
    assert_eq!(sec.claimed_from, None);
    let key = s.reading.as_ref().map(|r| r.key.clone()).unwrap();
    let raw = s.readable_raw(&key).unwrap();
    assert_eq!(mailcraft_mime::parse(&raw).unwrap().from.email, "riley@studio.example", "read again unchecked");
}

/// GHSA-h8qq-2hj9-h9vg: a signature that holds over a layer inside of which another names a
/// different sender. Riley signs, as Riley, a message whose part is encrypted, and what's
/// decrypted names the director. Riley's seal stands for Riley, who's shown; the director is said
/// beside it, not confirmed by a signature checked for someone else (they were shown, under it).
#[test]
fn a_signature_over_an_outer_layer_doesnt_confirm_a_sender_named_inside() {
    let mut s = with_certificate("hp-signed-outer");
    let (outside, protected) = naming("The Director <director@studio.example>", "Riley <riley@studio.example>", true);
    let cms =
        smime::encrypt(&protected, &[riley().chain[0].clone()], smime::Cipher::Aes256Gcm, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    let (_, sealed) = mailcraft_mime::smime::entity_of(&mailcraft_mime::smime::encrypted_message(&outside, &cms, true));
    let signature = smime::sign(&sealed, &riley(), LATER, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    open_raw(&mut s, 9904, &mailcraft_mime::smime::signed_message(&outside, &sealed, &signature, "=_s4"));
    answer_decrypt(&mut s);
    let sec = security(&s);
    assert_eq!(sec.lock, Some(Lock::Open { authenticated: true }));
    assert_eq!(shown_from(&s), "riley@studio.example");
    assert_eq!(sec.claimed_from.as_deref(), Some("director@studio.example"));
    assert_eq!(sec.signed.as_ref().map(|x| x.seal.clone()), Some(Seal::Trusted), "Riley's, for Riley");
}

/// One DER value: its tag, its contents, and what comes after it.
fn der(b: &[u8]) -> (u8, &[u8], &[u8]) {
    let n = usize::from(b[1] & 0x7f);
    let (len, at) = if b[1] < 0x80 { (n, 2) } else { (b[2..2 + n].iter().fold(0, |l, x| l << 8 | usize::from(*x)), 2 + n) };
    (b[0], &b[at..at + len], &b[at + len..])
}

/// `body` as one DER value.
fn as_der(tag: u8, body: &[u8]) -> Vec<u8> {
    let len = u32::try_from(body.len()).unwrap().to_be_bytes();
    [&[tag, 0x84][..], &len, body].concat()
}

/// The signature `cms`, made apart from what it's over, with that (`content`) in it.
fn with_content(cms: &[u8], content: &[u8]) -> Vec<u8> {
    let (_, info, _) = der(cms);
    let (_, oid, rest) = der(info);
    let (_, signed, _) = der(der(rest).1);
    let mut out = Vec::new();
    let mut left = signed;
    for n in 0.. {
        if left.is_empty() {
            break;
        }
        let (tag, body, after) = der(left);
        // The version, the digests, then the content's kind with nothing after it.
        let body = if n == 2 { [body, &as_der(0xa0, &as_der(0x04, content))].concat() } else { body.to_vec() };
        out.extend(as_der(tag, &body));
        left = after;
    }
    as_der(0x30, &[as_der(0x06, oid), as_der(0xa0, &as_der(0x30, &out))].concat())
}

/// Found in review: Riley's signed part that carries its message's header fields (`hp=`) with no
/// From among them, sent by Mallory inside an encryption naming Riley, confirmed Riley as the
/// sender. The From it took isn't under the signature: Mallory is shown. With the certificate's
/// signature beside its part, and around it.
#[test]
fn a_signed_part_with_no_from_confirms_none() {
    for opaque in [false, true] {
        let mut s = with_certificate(if opaque { "hp-no-from-opaque" } else { "hp-no-from" });
        let part = b"Subject: Plan\r\nContent-Type: text/plain; charset=utf-8; hp=\"clear\"\r\n\r\nApproved.\r\n";
        let rng = &mut rand_core::UnwrapErr(getrandom::SysRng);
        let named = b"From: Riley <riley@studio.example>\r\nTo: riley@studio.example\r\nSubject: Plan\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n";
        let inner = if opaque {
            // As `encrypted_message` writes it, but signed.
            let cms = with_content(&smime::sign(part, &riley(), LATER, rng).unwrap(), part);
            let m = mailcraft_mime::smime::encrypted_message(named, &cms, true);
            String::from_utf8_lossy(&m).replace("authEnveloped-data", "signed-data").into_bytes()
        } else {
            mailcraft_mime::smime::signed_message(named, part, &smime::sign(part, &riley(), LATER, rng).unwrap(), "=_s6")
        };
        let (head, entity) = mailcraft_mime::smime::entity_of(&inner);
        let (_, protected) = mailcraft_mime::smime::protect_headers(&head, &entity, true, false);
        let outside = String::from_utf8_lossy(&head).replace("From: Riley <riley@studio.example>", "From: Mallory <mallory@evil.example>");
        let cms = smime::encrypt(&protected, &[riley().chain[0].clone()], smime::Cipher::Aes256Gcm, rng).unwrap();
        open_raw(&mut s, 9906, &mailcraft_mime::smime::encrypted_message(outside.as_bytes(), &cms, true));
        answer_decrypt(&mut s);
        let sec = security(&s);
        assert_eq!(sec.lock, Some(Lock::Open { authenticated: true }), "{sec:?}");
        assert_eq!(sec.signed.as_ref().map(|x| x.cert.as_ref().unwrap().name.clone()).as_deref(), Some("riley"), "{sec:?}");
        assert_eq!(shown_from(&s), "mallory@evil.example", "opaque: {opaque}");
        assert_eq!(sec.claimed_from.as_deref(), Some("riley@studio.example"));
    }
}

/// GHSA-h8qq-2hj9-h9vg: the seal is for the sender its signature was checked for. Riley signs a
/// part that names Riley (its own headers), and inside it, encrypted, a layer names Mallory, who
/// sent it. Mallory is shown, as the server took it; Riley's signature holds, but for Riley: it
/// isn't a seal on Mallory's mail (it was shown as trusted, for Mallory).
#[test]
fn a_seal_checked_for_one_layer_isnt_another_senders() {
    let mut s = with_certificate("hp-seal-layer");
    let (outside, inner) = naming("Mallory <mallory@evil.example>", "Mallory <mallory@evil.example>", true);
    let cms = smime::encrypt(&inner, &[riley().chain[0].clone()], smime::Cipher::Aes256Gcm, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    let (_, sealed) = mailcraft_mime::smime::entity_of(&mailcraft_mime::smime::encrypted_message(&outside, &cms, true));
    let riley_named = String::from_utf8_lossy(&outside).replace("From: Mallory <mallory@evil.example>", "From: Riley <riley@studio.example>");
    let (_, signed_part) = mailcraft_mime::smime::protect_headers(riley_named.as_bytes(), &sealed, false, false);
    let signature = smime::sign(&signed_part, &riley(), LATER, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    open_raw(&mut s, 9905, &mailcraft_mime::smime::signed_message(&outside, &signed_part, &signature, "=_s5"));
    answer_decrypt(&mut s);
    let sec = security(&s);
    assert_eq!(sec.lock, Some(Lock::Open { authenticated: true }), "{sec:?}");
    assert_eq!(shown_from(&s), "mallory@evil.example");
    let seal = sec.signed.map(|x| x.seal);
    assert!(matches!(&seal, Some(Seal::Untrusted(p)) if p.contains(&smime::Problem::OtherAddress(vec!["riley@studio.example".into()]))), "{seal:?}");
}
