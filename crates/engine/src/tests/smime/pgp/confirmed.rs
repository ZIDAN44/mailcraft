//! A key that came with mail gives a trusted seal once the user confirms it, and a newer one
//! from mail never takes a confirmed one's place by itself (GHSA-h8qq-2hj9-h9vg, found in the
//! fresh review: one from an Autocrypt header was trusted from its second message on, and a newer
//! forged one replaced a real one).

use super::*;

const PART: &str = "Content-Type: text/plain; charset=utf-8\r\n\r\nThe proof is approved.";

/// A message from Ana signed with `key`, its Autocrypt header bringing `brings` for her address.
pub(super) fn from_ana_bringing(id: &str, key: &pgp::Unlocked, brings: &pgp::Unlocked) -> Vec<u8> {
    let header = pgp::autocrypt::header("ana@posteo.example", &brings.public, false);
    signed_from(ANA, &format!("Message-ID: <{id}>\r\n{header}"), PART, key)
}

pub(super) fn ana_key(s: &Session) -> Option<crate::KnownKey> {
    s.pgp_settings("sample").known.get("ana@posteo.example").cloned()
}

fn seal(s: &Session) -> Option<Seal> {
    security(s).signed.map(|x| x.seal)
}

/// Confirmed, Ana's key stays hers when a message brings another for her address: that one is
/// kept beside it, offered, and its signature can't be checked; hers still holds. Confirmed in
/// its turn (by its fingerprint, not another), it takes her key's place.
#[test]
fn a_key_from_mail_never_replaces_a_confirmed_one() {
    let mut s = session("pgp-confirmed-kept");
    let (ana, mallory) = (ana_secret(), mallory_secret());
    open_raw(&mut s, 9701, &from_ana_bringing("a1@posteo.example", &ana, &ana));
    confirm(&mut s, "ana@posteo.example");
    let hers = ana_key(&s).unwrap();
    assert!(hers.confirmed && hers.trusted());
    open_raw(&mut s, 9702, &from_ana_bringing("f1@evil.example", &mallory, &mallory));
    let kept = ana_key(&s).unwrap();
    assert_eq!(kept.info.fingerprint, hers.info.fingerprint, "hers stays");
    assert_eq!(kept.offered.as_ref().map(|o| o.info.fingerprint.clone()), Some(mallory.info.fingerprint.clone()), "the other offered");
    assert!(matches!(seal(&s), Some(Seal::UnknownKey(_))), "{:?}", seal(&s));
    open_raw(&mut s, 9701, &from_ana_bringing("a1@posteo.example", &ana, &ana));
    assert_eq!(seal(&s), Some(Seal::Trusted), "hers still holds");
    // Confirmed by another fingerprint: refused, nothing changes.
    assert!(s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": "0123456789ABCDEF"})).is_err());
    assert_eq!(ana_key(&s).unwrap().info.fingerprint, hers.info.fingerprint);
    // The one offered, confirmed: in her key's place.
    s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": mallory.info.fingerprint})).unwrap();
    let now = ana_key(&s).unwrap();
    assert!(now.info.fingerprint == mallory.info.fingerprint && now.confirmed && now.offered.is_none());
}

/// Not confirmed, a key from a newer message takes its place, as Autocrypt says, and it isn't
/// confirmed either.
#[test]
fn an_unconfirmed_key_is_replaced_by_one_still_unconfirmed() {
    let mut s = session("pgp-unconfirmed-replaced");
    let (ana, mallory) = (ana_secret(), mallory_secret());
    open_raw(&mut s, 9711, &from_ana_bringing("a1@posteo.example", &ana, &ana));
    open_raw(&mut s, 9712, &from_ana_bringing("f1@evil.example", &mallory, &mallory));
    let now = ana_key(&s).unwrap();
    assert!(now.info.fingerprint == mallory.info.fingerprint && !now.confirmed && now.offered.is_none());
    assert_eq!(seal(&s), Some(Seal::Untrusted(vec![smime::Problem::UnknownIssuer])));
}

/// A key an earlier version kept from mail (no `confirmed` in it) isn't confirmed; one imported
/// from a file is trusted as before. Kept, an unconfirmed key says nothing of it.
#[test]
fn keys_kept_from_mail_before_start_unconfirmed() {
    let mut s = session("pgp-earlier-unconfirmed");
    open_raw(&mut s, 9721, &from_ana_bringing("a1@posteo.example", &ana_secret(), &ana_secret()));
    let kept = serde_json::to_value(ana_key(&s).unwrap()).unwrap();
    assert!(kept.get("confirmed").is_none() && kept.get("offered").is_none(), "{kept}");
    for (from, trusted) in [("autocrypt", false), ("attached", false), ("imported", true)] {
        let mut earlier = kept.clone();
        earlier["from"] = json!(from);
        let k: crate::KnownKey = serde_json::from_value(earlier).unwrap();
        assert_eq!(k.trusted(), trusted, "{from}");
    }
}

/// Confirming a key is the user's own look at its fingerprint: agents can't run it, even asking,
/// even with every command allowed.
#[test]
fn agents_cant_confirm_a_key() {
    let mut s = session("pgp-confirm-not-agents");
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    s.prefs.agents_always_all = true;
    let refused = s.agent_may_run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": "00"}));
    assert!(refused.as_ref().is_err_and(|e| e.contains("the user's own")), "{refused:?}");
}

/// A message from Ana, by Mallory, with Mallory's key attached naming Ana.
fn forged_with_key(s: &mut Session, uid: u32) -> usize {
    let armored = String::from_utf8(pgpdata("mallory.asc")).unwrap();
    let raw = format!(
        "From: {ANA}\r\nTo: riley@studio.example\r\nSubject: My new key\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"mix\"\r\n\r\n--mix\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nMy key.\r\n--mix\r\n\
         Content-Type: application/pgp-keys; name=\"key.asc\"\r\nContent-Disposition: attachment; filename=\"key.asc\"\r\n\r\n{}\r\n--mix--\r\n",
        armored.trim_end()
    );
    open_raw(s, uid, raw.as_bytes());
    s.reading.as_ref().and_then(|r| r.parsed.as_ref()).and_then(|p| p.attachments.iter().position(|a| a.name == "key.asc")).unwrap()
}

/// Found in the fifth review: Import OpenPGP key on a key attached to a message kept it as
/// imported, trusted: a forged message from Ana with a key naming her, one click on it, and
/// every message signed with that key showed a trusted seal; with Ana's key confirmed, it took
/// its place. It's kept as one that came with mail, not confirmed, and offered beside a
/// confirmed one; and agents can't keep it at all.
#[test]
fn a_key_imported_from_an_attachment_isnt_confirmed() {
    let mallory = mallory_secret();
    assert!(mallory.info.emails.iter().any(|e| e == "ana@posteo.example"), "Mallory's key names Ana too");
    let mut s = session("pgp-import-attached-unconfirmed");
    let index = forged_with_key(&mut s, 9711);
    s.run("pgp.importAttached", &json!({"index": index})).unwrap();
    let kept = ana_key(&s).unwrap();
    assert!(!kept.trusted() && kept.info.fingerprint == mallory.info.fingerprint, "kept, not confirmed");
    open_raw(&mut s, 9712, &from_ana_bringing("f2@evil.example", &mallory, &mallory));
    assert!(matches!(seal(&s), Some(Seal::Untrusted(p)) if p.contains(&smime::Problem::UnknownIssuer)), "{:?}", seal(&s));
    // Ana's own key confirmed: the attached one is offered, never in its place.
    let mut s = session("pgp-import-attached-offered");
    let ana = ana_secret();
    open_raw(&mut s, 9713, &from_ana_bringing("a3@posteo.example", &ana, &ana));
    confirm(&mut s, "ana@posteo.example");
    let index = forged_with_key(&mut s, 9714);
    s.run("pgp.importAttached", &json!({"index": index})).unwrap();
    let kept = ana_key(&s).unwrap();
    assert!(kept.confirmed && kept.info.fingerprint == ana.info.fingerprint, "hers stays");
    assert_eq!(kept.offered.map(|o| o.info.fingerprint), Some(mallory.info.fingerprint.clone()));
    // Ana's key imported from a file: the same.
    let mut s = session("pgp-import-attached-beside-imported");
    s.run("pgp.importPublic", &json!({"path": pgppath("ana.asc")})).unwrap();
    let index = forged_with_key(&mut s, 9715);
    s.run("pgp.importAttached", &json!({"index": index})).unwrap();
    let kept = ana_key(&s).unwrap();
    assert!(kept.from == crate::KeySource::Imported && kept.info.fingerprint == ana.info.fingerprint, "hers stays");
    assert_eq!(kept.offered.map(|o| o.info.fingerprint), Some(mallory.info.fingerprint.clone()));
    // An agent can't.
    let err = s.agent_command("pgp.importAttached").unwrap_err();
    assert!(err.contains("the user's own"), "{err}");
}

/// Found in the fifth review: a signature was taken as trusted unless the key kept for its
/// sender was that very key and unconfirmed: a key forgotten between the decryption asked for
/// and its answer (or changed meanwhile) gave a trusted seal. Trusted only as the key kept now,
/// confirmed or imported, or the account's own.
#[test]
fn a_key_forgotten_while_decrypting_gives_no_trusted_seal() {
    let mut s = with_key("pgp-forgotten-meanwhile");
    let armored = String::from_utf8(pgpdata("ana-to-riley.asc")).unwrap();
    let body = format!(
        "--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--enc\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n{armored}\r\n--enc--\r\n"
    );
    let raw = from_ana(true, "multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"", &body);
    open_raw(&mut s, 9721, &raw);
    s.run("pgp.forgetPublic", &json!({"email": "ana@posteo.example"})).unwrap();
    answer_decrypt(&mut s);
    let seal = security(&s).signed.map(|x| x.seal);
    assert!(matches!(&seal, Some(Seal::Untrusted(p)) if p.contains(&smime::Problem::UnknownIssuer)), "{seal:?}");
}

/// Found in the sixth review: an agent could import someone's key from a file (one a message
/// brought, saved there), kept as the user's own choice and trusted. It's the user's own, as
/// confirming one is: agents can't run it, even asking.
#[test]
fn agents_cant_import_someones_key() {
    let mut s = session("pgp-import-not-agents");
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsRun", &json!({"on": true})).unwrap();
    let refused = s.agent_may_run("pgp.importPublic", &json!({"path": pgppath("ana.asc")}));
    assert!(refused.as_ref().is_err_and(|e| e.contains("the user's own")), "{refused:?}");
    // Nor the user's own secret key, whose signatures it trusts as theirs (found in the seventh
    // review).
    let refused = s.agent_may_run("pgp.import", &json!({"path": pgppath("ana-secret.asc")}));
    assert!(refused.as_ref().is_err_and(|e| e.contains("the user's own")), "{refused:?}");
    // Nor an S/MIME certificate of the user's, nor one found to use (found in the eighth review:
    // a .p12 whose chain ends in its own authority made it trusted for every sender's seal).
    for (id, params) in [("security.import", json!({"path": "C:/elsewhere/id.p12", "password": "pw"})), ("security.useKey", json!({"index": 0}))] {
        let refused = s.agent_may_run(id, &params);
        assert!(refused.as_ref().is_err_and(|e| e.contains("the user's own")), "{id}: {refused:?}");
    }
}

/// `key` (binary) without its first signature packet after the primary key's: a copy that leaves
/// out what the key's first signature says (its withdrawal, in the GnuPG test key withdrawn).
fn without_first_signature(key: &[u8]) -> Vec<u8> {
    first_signature_as(key, |_| Vec::new())
}

/// `key` (binary) with its first signature packet after the primary key's as `with` makes it
/// from that packet's bytes.
fn first_signature_as(key: &[u8], with: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
    // Each packet's place and length (RFC 9580 §4.2: new and old formats).
    let mut packets = Vec::new();
    let mut at = 0;
    while let Some(&tag) = key.get(at) {
        let (head, len) = if tag & 0x40 != 0 {
            match key[at + 1] {
                n @ 0..=191 => (2, usize::from(n)),
                n @ 192..=223 => (3, ((usize::from(n) - 192) << 8) + usize::from(key[at + 2]) + 192),
                _ => (6, u32::from_be_bytes([key[at + 2], key[at + 3], key[at + 4], key[at + 5]]) as usize),
            }
        } else {
            match tag & 3 {
                0 => (2, usize::from(key[at + 1])),
                1 => (3, usize::from(u16::from_be_bytes([key[at + 1], key[at + 2]]))),
                _ => (5, u32::from_be_bytes([key[at + 1], key[at + 2], key[at + 3], key[at + 4]]) as usize),
            }
        };
        let kind = if tag & 0x40 != 0 { tag & 0x3f } else { (tag >> 2) & 0x0f };
        packets.push((at, head + len, kind));
        at += head + len;
    }
    let (sig_at, sig_len, kind) = packets[1];
    assert_eq!(kind, 2, "a signature after the primary key");
    [&key[..sig_at], &with(&key[sig_at..sig_at + sig_len]), &key[sig_at + sig_len..]].concat()
}

/// Found in the sixth review: a copy in mail of a key the user confirmed, the same key without
/// its withdrawal, took its place: the key withdrawn read as good again. A copy from mail adds
/// to a confirmed key, never takes from it.
#[test]
fn a_confirmed_keys_copy_from_mail_takes_nothing_away() {
    let mut s = session("pgp-confirmed-copy");
    let revoked = pgp::public_keys(&pgpdata("revoked.asc")).unwrap().remove(0);
    let unrevoked = without_first_signature(&revoked);
    let info = pgp::info(&revoked).unwrap();
    assert!(info.revoked.is_some() && pgp::info(&unrevoked).unwrap().revoked.is_none());
    let email = info.emails[0].clone();
    let from = |id: &str, key: &[u8]| {
        format!(
            "From: <{email}>\r\nTo: riley@studio.example\r\nSubject: Hello\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\nMessage-ID: <{id}>\r\n{}\
             MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
            pgp::autocrypt::header(&email, key, false)
        )
    };
    open_raw(&mut s, 9731, from("r1@example.org", &revoked).as_bytes());
    confirm(&mut s, &email);
    open_raw(&mut s, 9732, from("r2@example.org", &unrevoked).as_bytes());
    let kept = s.pgp_settings("sample").known.get(&email).cloned().unwrap();
    assert!(kept.confirmed && kept.info.revoked.is_some(), "{:?}", kept.info);
    assert_eq!(pgp::info(&kept.key).unwrap().revoked, info.revoked);
    // Not confirmed, the same: a newer copy adds to it, never takes from it (found in the
    // seventh review: it took its place, withdrawal and all).
    let mut s = session("pgp-unconfirmed-copy");
    open_raw(&mut s, 9733, from("r3@example.org", &revoked).as_bytes());
    open_raw(&mut s, 9734, from("r4@example.org", &unrevoked).as_bytes());
    let kept = s.pgp_settings("sample").known.get(&email).cloned().unwrap();
    assert!(!kept.confirmed && kept.info.revoked.is_some() && pgp::info(&kept.key).unwrap().revoked.is_some(), "{:?}", kept.info);
    // Imported, it learns its withdrawal from mail and stays the user's (found in the seventh
    // review: a key imported took nothing from mail, its withdrawal neither).
    let mut s = session("pgp-imported-copy");
    s.run("pgp.importPublic", &json!({"path": "key.asc", "data": unrevoked})).unwrap();
    assert_eq!(s.pgp_settings("sample").known.get(&email).map(|k| k.from), Some(crate::KeySource::Imported));
    open_raw(&mut s, 9735, from("r5@example.org", &revoked).as_bytes());
    let kept = s.pgp_settings("sample").known.get(&email).cloned().unwrap();
    assert!(kept.from == crate::KeySource::Imported && kept.info.revoked.is_some(), "{:?}", kept.info);
    // Another key for the address still waits to be confirmed beside it.
    assert!(kept.offered.is_none());
}

/// Found in the seventh review: Confirm took a key for any address it was kept for, whether
/// or not the key was made out to it. Only one for that address is confirmed.
#[test]
fn a_key_is_confirmed_only_for_an_address_it_names() {
    let mut s = session("pgp-confirm-other-address");
    let bo = pgp::public_keys(&pgpdata("bo.asc")).unwrap().remove(0);
    let info = pgp::info(&bo).unwrap();
    assert!(!info.is_for("ana@posteo.example"));
    // Kept for Ana's address as a file from before might have it.
    let known = crate::KnownKey { key: bo, info: info.clone(), from: crate::KeySource::Attached, seen: PGP_NOW, ..Default::default() };
    let mut kept = s.pgp_settings("sample").clone();
    kept.known.insert("ana@posteo.example".into(), known);
    let store = s.store.clone().unwrap();
    store.save_account_doc("sample", crate::PGP_DOC, &kept).unwrap();
    s.load_pgp();
    let e = s.run("pgp.confirmKnown", &json!({"email": "ana@posteo.example", "fingerprint": info.fingerprint})).unwrap_err().to_string();
    assert!(e.contains("isn't made out to"), "{e}");
    assert!(!s.pgp_settings("sample").known["ana@posteo.example"].confirmed);
}

/// Found in the sixth review: an Autocrypt header's key was kept for the address it came from
/// whatever addresses the key itself named. Only one that names it is.
#[test]
fn an_autocrypt_key_for_other_addresses_isnt_kept() {
    let mut s = session("pgp-autocrypt-other");
    let bo = pgp::public_keys(&pgpdata("bo.asc")).unwrap().remove(0);
    assert!(!pgp::info(&bo).unwrap().is_for("ana@posteo.example"));
    let raw = format!(
        "From: {ANA}\r\nTo: riley@studio.example\r\nSubject: Hello\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n{}\
         MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
        pgp::autocrypt::header("ana@posteo.example", &bo, false)
    );
    open_raw(&mut s, 9741, raw.as_bytes());
    assert!(!s.pgp_settings("sample").known.contains_key("ana@posteo.example"));
}

/// Found in the sixth review: the seal of a message decrypted was worked out once, as the keys
/// were then: Ana's key forgotten after, it still showed trusted. It's worked out as the
/// message is shown, from the keys kept now.
#[test]
fn a_decrypted_messages_seal_follows_the_keys_kept() {
    let mut s = with_key("pgp-seal-follows");
    s.run("pgp.importPublic", &json!({"path": pgppath("ana.asc")})).unwrap();
    let armored = String::from_utf8(pgpdata("ana-to-riley.asc")).unwrap();
    let body = format!(
        "--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--enc\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n{armored}\r\n--enc--\r\n"
    );
    let raw = from_ana(false, "multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"", &body);
    let key = open_raw(&mut s, 9751, &raw);
    answer_decrypt(&mut s);
    assert_eq!(seal(&s), Some(Seal::Trusted));
    s.run("pgp.forgetPublic", &json!({"email": "ana@posteo.example"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    let now = seal(&s);
    assert!(matches!(&now, Some(Seal::Untrusted(p)) if p.contains(&smime::Problem::UnknownIssuer)), "{now:?}");
}

/// Ana's message, encrypted to Riley and signed by `key` in one go.
fn sealed_by(key: &pgp::Unlocked) -> Vec<u8> {
    let raw = format!(
        "From: {ANA}\r\nTo: riley@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 10:00:00 +0000\r\nMessage-ID: <sealed@posteo.example>\r\n\
         MIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe proof is approved.\r\n"
    );
    encrypted_from(&raw, ANA, ANA, Some(key))
}

/// Found in review: the key a decrypted message's signature was checked with was compared byte
/// for byte with the one kept, so once her mail brought a newer copy of a key confirmed, the seal
/// turned amber, and confirming it again changed nothing. It's the same key; withdrawn since, it
/// isn't trusted, as the key is kept now.
#[test]
fn a_confirmed_key_that_gained_a_signature_keeps_its_seals() {
    use super::room::signed;
    use rpgp::packet::SignatureType;
    let mut s = with_key("pgp-seal-same-key");
    let ana = ana_secret();
    let secret = <rpgp::composed::SignedSecretKey as rpgp::composed::Deserializable>::from_bytes(&ana.secret[..]).unwrap();
    open_raw(&mut s, 9761, &from_ana_bringing("k1@posteo.example", &ana, &ana));
    confirm(&mut s, "ana@posteo.example");
    let key = open_raw(&mut s, 9762, &sealed_by(&ana));
    answer_decrypt(&mut s);
    assert_eq!(seal(&s), Some(Seal::Trusted));
    let before = ana_key(&s).unwrap().key;
    let mut copy = secret.to_public_key();
    copy.details.direct_signatures.push(signed(&secret, SignatureType::Key, 0));
    super::room::bringing(&mut s, 9763, &copy);
    assert_ne!(ana_key(&s).unwrap().key, before, "the key kept has more now");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(seal(&s), Some(Seal::Trusted), "still the key confirmed");
    copy.details.revocation_signatures.push(signed(&secret, SignatureType::KeyRevocation, 0));
    super::room::bringing(&mut s, 9764, &copy);
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    let now = seal(&s);
    assert!(matches!(&now, Some(Seal::Untrusted(p)) if matches!(p[..], [smime::Problem::Revoked(_)])), "withdrawn since: {now:?}");
}

/// The part of the key that signed withdrawn since, the key itself not: no seal by it, as a
/// check made now says of it.
#[test]
fn a_signing_part_withdrawn_since_gives_no_seal() {
    let (secret, withdrawn) = pgp::testing::signing_part(ANA, rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    let ana = pgp::read_secret_key(&secret, "").unwrap();
    let mut s = with_key("pgp-seal-part-withdrawn");
    s.clock.now = ana.info.created + 60;
    s.run("pgp.importPublic", &json!({"data": ana.public})).unwrap();
    let key = open_raw(&mut s, 9771, &sealed_by(&ana));
    answer_decrypt(&mut s);
    assert_eq!(seal(&s), Some(Seal::Trusted));
    s.run("pgp.importPublic", &json!({"data": withdrawn})).unwrap();
    assert!(ana_key(&s).is_some_and(|k| k.trusted() && k.info.revoked.is_none() && !k.info.signs));
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert!(matches!(seal(&s), Some(Seal::UnknownKey(_))), "{:?}", seal(&s));
}

/// Found in the eighth review: a copy of the key offered beside a confirmed one took the offered
/// key's place: without its withdrawal, the user could confirm a key withdrawn. It's merged into
/// the offered key, which keeps its withdrawal.
#[test]
fn a_copy_of_the_key_offered_takes_nothing_from_it() {
    let mut s = session("pgp-offered-copy");
    let revoked = pgp::public_keys(&pgpdata("revoked.asc")).unwrap().remove(0);
    let unrevoked = without_first_signature(&revoked);
    let email = pgp::info(&revoked).unwrap().emails[0].clone();
    // A confirmed key for the address already, as a settings file has it.
    let ana = pgp::public_keys(&pgpdata("ana.asc")).unwrap().remove(0);
    let confirmed = crate::KnownKey {
        info: pgp::info(&ana).unwrap(),
        key: ana,
        from: crate::KeySource::Autocrypt,
        seen: 0,
        confirmed: true,
        ..Default::default()
    };
    let mut kept = s.pgp_settings("sample").clone();
    kept.known.insert(email.clone(), confirmed);
    s.store.clone().unwrap().save_account_doc("sample", crate::PGP_DOC, &kept).unwrap();
    s.load_pgp();
    let from = |id: &str, key: &[u8]| {
        format!(
            "From: <{email}>\r\nTo: riley@studio.example\r\nSubject: Hello\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\nMessage-ID: <{id}>\r\n{}\
             MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
            pgp::autocrypt::header(&email, key, false)
        )
    };
    open_raw(&mut s, 9741, from("o1@example.org", &revoked).as_bytes());
    let offered = s.pgp_settings("sample").known[&email].offered.clone().expect("offered beside it");
    assert!(offered.info.revoked.is_some());
    open_raw(&mut s, 9742, from("o2@example.org", &unrevoked).as_bytes());
    let k = s.pgp_settings("sample").known[&email].clone();
    let offered = k.offered.expect("still offered");
    assert!(offered.info.revoked.is_some() && pgp::info(&offered.key).unwrap().revoked.is_some(), "{:?}", offered.info);
    assert!(k.confirmed && k.info.emails.contains(&"ana@posteo.example".to_string()), "the confirmed key stays");
}

/// Found in the ninth review: a key was kept as its first copy came, so 64 withdrawals claiming
/// to be its owner's, none of which holds, stayed in it; and a key offered beside a confirmed
/// one was kept so too, then took its place as it was confirmed. Kept, and confirmed, a key has
/// only what its owner made, and its owner's withdrawal still comes in.
#[test]
fn a_key_is_kept_with_only_what_its_owner_made() {
    let mut s = session("pgp-kept-own");
    let revoked = pgp::public_keys(&pgpdata("revoked.asc")).unwrap().remove(0);
    let unrevoked = without_first_signature(&revoked);
    // The withdrawal 64 times over, each with its last byte changed: none holds.
    let planted =
        first_signature_as(&revoked, |p| (0..64u8).flat_map(|i| [&p[..p.len() - 1], &[p[p.len() - 1] ^ i.wrapping_add(1)]].concat()).collect());
    assert!(pgp::info(&planted).unwrap().revoked.is_none());
    let email = pgp::info(&revoked).unwrap().emails[0].clone();
    let from = |id: &str, key: &[u8]| {
        format!(
            "From: <{email}>\r\nTo: riley@studio.example\r\nSubject: Hello\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\nMessage-ID: <{id}>\r\n{}\
             MIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\nHello.\r\n",
            pgp::autocrypt::header(&email, key, false)
        )
    };
    open_raw(&mut s, 9751, from("k1@example.org", &planted).as_bytes());
    assert_eq!(s.pgp_settings("sample").known[&email].key, unrevoked, "kept with none of them");
    open_raw(&mut s, 9752, from("k2@example.org", &revoked).as_bytes());
    assert!(s.pgp_settings("sample").known[&email].info.revoked.is_some(), "the owner's comes in");

    // Offered as an earlier version kept it, then confirmed: kept with its owner's own alone.
    let mut s = session("pgp-confirmed-own");
    let ana = pgp::public_keys(&pgpdata("ana.asc")).unwrap().remove(0);
    let offered =
        crate::KnownKey { info: pgp::info(&planted).unwrap(), key: planted.clone(), from: crate::KeySource::Autocrypt, ..Default::default() };
    let known = crate::KnownKey {
        info: pgp::info(&ana).unwrap(),
        key: ana,
        from: crate::KeySource::Autocrypt,
        confirmed: true,
        offered: Some(Box::new(offered.clone())),
        ..Default::default()
    };
    let mut kept = s.pgp_settings("sample").clone();
    kept.known.insert(email.clone(), known);
    s.store.clone().unwrap().save_account_doc("sample", crate::PGP_DOC, &kept).unwrap();
    s.load_pgp();
    s.run("pgp.confirmKnown", &json!({"email": email, "fingerprint": offered.info.fingerprint})).unwrap();
    assert_eq!(s.pgp_settings("sample").known[&email].key, unrevoked, "confirmed with none of them");
}
