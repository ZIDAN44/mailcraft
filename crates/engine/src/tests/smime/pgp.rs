//! Engine tests: OpenPGP on the sample mailbox (Riley's address), with GnuPG's keys and mail
//! (`crates/pgp/testdata`: Riley's key, and Ana's, who writes to Riley). The network layer's part
//! (the keychain, decrypting, signing) is played here with the pgp crate itself, as the pool does.

use super::*;
use mailcraft_model::{PgpSignature, PgpWork, Private};
use mailcraft_pgp as pgp;

/// After GnuPG made the test keys (and before the S/MIME test certificates run out).
const PGP_NOW: i64 = 1_800_000_000;

/// The sample session, at [`PGP_NOW`].
fn session(name: &str) -> Session {
    let mut s = sample_session(name);
    s.clock.now = PGP_NOW;
    s
}

fn pgpdata(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name)).unwrap()
}

fn pgppath(name: &str) -> String {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../pgp/testdata").join(name).display().to_string()
}

fn riley_key() -> pgp::Unlocked {
    pgp::read_secret_key(&pgpdata("riley-secret.asc"), "").unwrap()
}

fn ana_public() -> Vec<u8> {
    pgp::public_keys(&pgpdata("ana.asc")).unwrap().remove(0)
}

/// The sample session with Riley's OpenPGP key imported (the network layer's answer played).
fn with_key(name: &str) -> Session {
    let mut s = session(name);
    s.run("pgp.import", &json!({"path": pgppath("riley-secret.asc")})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::Pgp { work: PgpWork::Import { file, .. }, .. }) = jobs.into_iter().find(|j| matches!(j, Job::Pgp { .. })) else { panic!() };
    let k = pgp::read_secret_key(&file.0, "").unwrap();
    s.apply(Event::PgpKeys { account: "sample".into(), keys: vec![k.public], imported: Some(k.info.fingerprint), error: None });
    assert_eq!(s.pgp_key("sample").unwrap().emails, ["riley@studio.example"]);
    assert!(s.smime_settings("sample").sign, "imported to be used: new messages are signed");
    s
}

/// Ana's mail: `body` (a MIME entity's header and body), from her, with her key in an
/// `Autocrypt:` header when `autocrypt`.
fn from_ana(autocrypt: bool, content_type: &str, body: &str) -> Vec<u8> {
    let mut m = String::from(
        "From: Ana Lima <ana@posteo.example>\r\nTo: riley@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n",
    );
    if autocrypt {
        let small = pgp::minimal(&ana_public(), "ana@posteo.example").unwrap();
        m.push_str(&pgp::autocrypt::header("ana@posteo.example", &small, true));
    }
    m.push_str(&format!("MIME-Version: 1.0\r\nContent-Type: {content_type}\r\n\r\n{body}"));
    m.into_bytes()
}

/// Ana's PGP/MIME signed message (GnuPG's detached signature over the part, which is all that's
/// before the line break ahead of the next boundary).
fn signed_by_ana(autocrypt: bool, part: &[u8]) -> Vec<u8> {
    let body = format!(
        "--sig\r\n{}\r\n--sig\r\nContent-Type: application/pgp-signature; name=\"signature.asc\"\r\n\r\n{}\r\n--sig--\r\n",
        String::from_utf8_lossy(part),
        String::from_utf8_lossy(&pgpdata("ana-part.sig"))
    );
    from_ana(autocrypt, "multipart/signed; micalg=pgp-sha512; protocol=\"application/pgp-signature\"; boundary=\"sig\"", &body)
}

/// Plays the network layer: decrypts what was asked for with Riley's key.
fn answer_decrypt(s: &mut Session) {
    let riley = riley_key();
    for j in s.take_jobs() {
        if let Job::Pgp { work: PgpWork::Decrypt { key, data, inline, charset, verify_with }, .. } = j {
            let keys: Vec<&[u8]> = verify_with.iter().map(Vec::as_slice).collect();
            let event = match pgp::decrypt(&data, &[&riley.secret], &keys) {
                Ok(d) => Event::PgpDecrypted {
                    key,
                    content: Some(Private(if inline { mailcraft_mime::pgp::text_entity(&d.data, &charset) } else { d.data })),
                    signature: d.check.map(|c| match c {
                        pgp::Check::Good { key, at, weak } => PgpSignature::Good { key, at, weak },
                        pgp::Check::Bad => PgpSignature::Bad,
                        pgp::Check::Unknown(key_id) => PgpSignature::Unknown { key_id },
                    }),
                    error: None,
                },
                Err(e) => Event::PgpDecrypted { key, content: None, signature: None, error: Some(e.to_string()) },
            };
            s.apply(event);
        }
    }
}

fn text(s: &Session) -> String {
    s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.text.clone()).unwrap_or_default()
}

#[test]
fn pgp_mime_signatures_say_who_signed() {
    let mut s = session("pgp-signed");
    let part = pgpdata("ana-part.txt");
    // Without Ana's key: signed, but it can't be checked.
    open_raw(&mut s, 9501, &signed_by_ana(false, &part));
    let sec = security(&s);
    assert!(sec.pgp);
    assert!(matches!(sec.signed.as_ref().unwrap().seal, Seal::UnknownKey(_)), "{sec:?}");
    assert!(text(&s).contains("the proof is approved"), "the signed text shows");
    assert!(s.reading.as_ref().unwrap().parsed.as_ref().unwrap().attachments.is_empty(), "signature.asc isn't an attachment");
    // Her mail brings her key (Autocrypt): kept, and the signature holds.
    open_raw(&mut s, 9502, &signed_by_ana(true, &part));
    let signed = security(&s).signed.unwrap();
    assert_eq!(signed.seal, Seal::Trusted);
    assert_eq!(signed.key.unwrap().emails, ["ana@posteo.example"]);
    let known = &s.pgp_settings("sample").known;
    assert!(known.get("ana@posteo.example").is_some_and(|k| k.mutual && k.from == crate::KeySource::Autocrypt));
    // Changed after it was signed.
    let changed = String::from_utf8(signed_by_ana(false, &part)).unwrap().replace("is approved", "is rejected");
    open_raw(&mut s, 9503, changed.as_bytes());
    assert!(matches!(security(&s).signed.unwrap().seal, Seal::Broken(_)));
    // Someone else with Ana's signature on their mail: not for that sender.
    let posing =
        String::from_utf8(signed_by_ana(false, &part)).unwrap().replace("From: Ana Lima <ana@posteo.example>", "From: Boss <boss@posteo.example>");
    open_raw(&mut s, 9504, posing.as_bytes());
    assert!(matches!(security(&s).signed.unwrap().seal, Seal::UnknownKey(_)), "Boss has no key: Ana's isn't his");
    // An Autocrypt header for another address than the sender's is ignored.
    let other = String::from_utf8(from_ana(true, "text/plain", "hi\r\n"))
        .unwrap()
        .replace("From: Ana Lima <ana@posteo.example>", "From: Eve <eve@posteo.example>");
    open_raw(&mut s, 9505, other.as_bytes());
    assert!(!s.pgp_settings("sample").known.contains_key("eve@posteo.example"));
}

#[test]
fn pgp_mail_is_decrypted_and_its_signature_checked() {
    let mut s = with_key("pgp-encrypted");
    let armored = String::from_utf8(pgpdata("ana-to-riley.asc")).unwrap();
    let body = format!(
        "--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--enc\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n{armored}\r\n--enc--\r\n"
    );
    let raw = from_ana(true, "multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"", &body);
    let key = open_raw(&mut s, 9511, &raw);
    assert_eq!(security(&s).lock, Some(Lock::Opening));
    assert!(!text(&s).contains("approved"), "nothing shows before it's decrypted");
    answer_decrypt(&mut s);
    let sec = security(&s);
    assert_eq!(sec.lock, Some(Lock::Open { authenticated: true }));
    assert_eq!(sec.signed.as_ref().unwrap().seal, Seal::Trusted, "signed inside by Ana, whose key came with it");
    assert!(text(&s).contains("the proof is approved"));
    // Not asked for again, nothing decrypted on disk, nothing from the web.
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::Pgp { .. })));
    assert_eq!(s.store.as_ref().unwrap().read_body(&key).unwrap(), raw);
    assert!(s.remote_pictures().is_empty());
    // A reply is encrypted and signed, with OpenPGP, to Ana.
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.encrypt && c.sign && c.scheme == Some(crate::Scheme::Pgp));
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Everyone(crate::Scheme::Pgp)));
    s.run("compose.discard", &json!({})).unwrap();
    // Inline: Ana's encrypted text, and her cleartext-signed one.
    open_raw(&mut s, 9512, &from_ana(false, "text/plain; charset=us-ascii", &String::from_utf8(pgpdata("ana-inline.asc")).unwrap()));
    answer_decrypt(&mut s);
    assert_eq!(security(&s).lock, Some(Lock::Open { authenticated: true }));
    assert_eq!(security(&s).signed.unwrap().seal, Seal::Trusted);
    assert!(text(&s).contains("signed in the text itself"), "{}", text(&s));
    open_raw(&mut s, 9513, &from_ana(false, "text/plain; charset=us-ascii", &String::from_utf8(pgpdata("ana-clearsigned.txt")).unwrap()));
    assert_eq!(security(&s).signed.unwrap().seal, Seal::Trusted);
    assert!(text(&s).contains("signed in the text itself") && !text(&s).contains("BEGIN PGP"));
}

#[test]
fn pgp_mail_for_someone_else_says_why() {
    let mut s = session("pgp-nokey");
    let body = String::from_utf8(pgpdata("to-bo.asc")).unwrap();
    open_raw(&mut s, 9521, &from_ana(false, "text/plain", &body));
    assert!(matches!(security(&s).lock, Some(Lock::Failed(e)) if e.contains("no OpenPGP key")));
    // With Riley's key, the network layer's answer says it went to someone else.
    let mut s = with_key("pgp-other");
    open_raw(&mut s, 9522, &from_ana(false, "text/plain", &body));
    answer_decrypt(&mut s);
    assert!(matches!(security(&s).lock, Some(Lock::Failed(_))));
    assert!(!text(&s).contains("The plan"));
}

#[test]
fn sending_with_pgp_encrypts_to_known_keys_and_self() {
    let mut s = with_key("pgp-send");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ana@posteo.example", "subject": "Plan"})).unwrap();
    // No key for Ana yet: the compose window says so, and encrypting is refused naming her.
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Missing { scheme: crate::Scheme::Pgp, who: vec!["ana@posteo.example".into()] }));
    s.run("compose.security", &json!({"encrypt": true})).unwrap();
    let err = s.run("compose.send", &json!({})).unwrap_err().to_string();
    assert!(err.contains("ana@posteo.example") && err.contains("OpenPGP"), "{err}");
    // Her key imported from a file: reachable, and it goes signed and encrypted to her and Riley.
    s.run("pgp.importPublic", &json!({"path": pgppath("ana.asc")})).unwrap();
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Everyone(crate::Scheme::Pgp)));
    let sent = s.run("compose.send", &json!({})).unwrap();
    assert!(sent.get("protecting").is_some(), "{sent}");
    let job = s.take_jobs().into_iter().find(|j| matches!(j, Job::Pgp { work: PgpWork::Protect { .. }, .. })).unwrap();
    let Job::Pgp { work: PgpWork::Protect { id, raw, sign, encrypt_to, hide_subject, .. }, .. } = job else { panic!() };
    assert!(sign && hide_subject);
    assert_eq!(encrypt_to.len(), 2, "Ana, and Riley for the Sent copy");
    let head = String::from_utf8_lossy(&raw.0).to_string();
    assert!(head.starts_with("Autocrypt: addr=riley@studio.example; keydata="), "Riley's key goes along: {head}");
    // Played as the pool does it: Ana reads it, and the signature inside holds by Riley's key.
    let riley = riley_key();
    let keys: Vec<&[u8]> = encrypt_to.iter().map(Vec::as_slice).collect();
    let mut sig = |e: &[u8]| {
        pgp::sign(e, &riley.secret, PGP_NOW, &mut rand_core::UnwrapErr(getrandom::SysRng)).map(String::into_bytes).map_err(|e| e.to_string())
    };
    let mut enc = |e: &[u8]| {
        pgp::encrypt(e, &keys, None, PGP_NOW, &mut rand_core::UnwrapErr(getrandom::SysRng)).map(String::into_bytes).map_err(|e| e.to_string())
    };
    let sealed = mailcraft_mime::pgp::protect(&raw.0, Some(&mut sig), Some(&mut enc), hide_subject, "=_t").unwrap();
    assert!(String::from_utf8_lossy(&sealed).contains("Subject: [...]"));
    s.apply(Event::Protected { account: "sample".into(), id, raw: Some(Private(sealed)), error: None });
    assert!(s.compose.as_ref().is_none_or(|c| c.id != id), "it went");
    // Another recipient without a key: the window names them, and encryption that followed the
    // recipients (the account's option) turns off by itself.
    s.run("security.defaults", &json!({"autoEncrypt": true})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ana@posteo.example"})).unwrap();
    s.encryption_reach();
    assert!(s.compose.as_ref().unwrap().encrypt, "everyone can receive it: encrypted by itself");
    s.run("compose.update", &json!({"to": "ana@posteo.example; zoe@posteo.example"})).unwrap();
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Missing { scheme: crate::Scheme::Pgp, who: vec!["zoe@posteo.example".into()] }));
    assert!(!s.compose.as_ref().unwrap().encrypt);
    // Chosen by hand, it stays as chosen.
    s.run("compose.security", &json!({"encrypt": true})).unwrap();
    s.encryption_reach();
    assert!(s.compose.as_ref().unwrap().encrypt && !s.compose.as_ref().unwrap().encrypt_auto);
    // A draft of it (on a server) is encrypted to Riley's key before it's saved.
    s.run("compose.update", &json!({"to": "ana@posteo.example"})).unwrap();
    assert!(s.seals_with_pgp(s.compose.as_ref().unwrap()));
}

/// A message to nobody yet, its encryption following its recipients, is kept in Drafts encrypted
/// with the account's OpenPGP key ([`super::automatic`], with a certificate).
#[test]
fn a_draft_to_nobody_yet_is_kept_encrypted_with_openpgp() {
    let mut s = with_key("pgp-automatic-nobody");
    super::automatic::on_a_server(&mut s);
    s.run("security.defaults", &json!({"sign": false, "encrypt": false, "autoEncrypt": true})).unwrap();
    super::automatic::write(&mut s);
    s.run("compose.saveDraft", &json!({})).unwrap();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::Pgp { work: PgpWork::SealDraft { .. }, .. })), "{jobs:?}");
    assert!(!jobs.iter().any(|j| matches!(j, Job::SaveDraft { .. } | Job::KeepDraft { .. })));
}

#[test]
fn with_both_the_recipients_choose() {
    let mut s = with_key("pgp-both");
    s.set_trust_roots(vec![ca()]);
    s.run("security.import", &json!({"path": path("riley-aes.p12"), "password": "secret"})).unwrap();
    s.take_jobs();
    s.apply(Event::Identity { account: "sample".into(), chain: riley().chain, older: Vec::new(), for_reading: false, error: None });
    // Ana has a certificate (her signed mail) and an OpenPGP key; Bo only a key.
    open_raw(&mut s, 9531, &testdata("signed-clear.eml"));
    s.run("pgp.importPublic", &json!({"path": pgppath("ana.asc")})).unwrap();
    s.run("pgp.importPublic", &json!({"path": pgppath("bo.asc")})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ana@posteo.example"})).unwrap();
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Everyone(crate::Scheme::Smime)), "both reach her: S/MIME");
    s.run("compose.update", &json!({"to": "ana@posteo.example, bo@studio.example"})).unwrap();
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Everyone(crate::Scheme::Pgp)), "only OpenPGP reaches Bo");
    // Chosen by hand: S/MIME, which Bo can't receive.
    s.run("compose.security", &json!({"scheme": "smime"})).unwrap();
    assert_eq!(s.encryption_reach(), Some(crate::Reach::Missing { scheme: crate::Scheme::Smime, who: vec!["bo@studio.example".into()] }));
    assert!(s.run("compose.security", &json!({"scheme": "quantum"})).is_err());
    let r = s.run("compose.encryption", &json!({})).unwrap();
    assert_eq!(r["missing"], json!(["bo@studio.example"]));
}

#[test]
fn keys_are_listed_kept_and_forgotten() {
    let mut s = with_key("pgp-keys");
    let keys = s.run("pgp.keys", &json!({})).unwrap();
    assert_eq!(keys["inUse"]["emails"], json!(["riley@studio.example"]));
    assert!(s.run("pgp.importPublic", &json!({"path": pgppath("part.txt")})).is_err(), "no key in it");
    // Expired, withdrawn and sign-only keys are kept, but can't be encrypted to.
    for f in ["expired.asc", "revoked.asc", "sign-only.asc"] {
        s.run("pgp.importPublic", &json!({"path": pgppath(f)})).unwrap();
    }
    let known = s.run("pgp.known", &json!({})).unwrap();
    let list = known["known"].as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert!(list.iter().all(|k| k["canEncrypt"] == json!(false)), "{known}");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "old@studio.example"})).unwrap();
    assert!(matches!(s.encryption_reach(), Some(crate::Reach::Missing { .. })));
    s.run("compose.discard", &json!({})).unwrap();
    s.run("pgp.forgetPublic", &json!({"email": "OLD@studio.example"})).unwrap();
    assert!(s.run("pgp.forgetPublic", &json!({"email": "old@studio.example"})).is_err());
    // A key imported by hand isn't replaced by one from mail.
    s.run("pgp.importPublic", &json!({"path": pgppath("ana.asc")})).unwrap();
    let mine = s.pgp_settings("sample").known["ana@posteo.example"].clone();
    assert_eq!(mine.from, crate::KeySource::Imported);
    // The account's own key: forgotten (and signing goes off, with nothing left to sign with).
    let fp = s.pgp_key("sample").unwrap().fingerprint;
    s.run("pgp.forget", &json!({"fingerprint": fp})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Pgp { work: PgpWork::Forget { .. }, .. })));
    assert!(s.pgp_key("sample").is_none());
    assert!(!s.smime_settings("sample").sign);
    // Nothing secret in what MailCraft keeps, read where the store keeps it, which must be there
    // (a path with a folder the store doesn't have read nothing, and found nothing secret
    // whatever was written).
    let doc = s.store.as_ref().unwrap().load_account_doc_bytes("sample", crate::PGP_DOC).unwrap().expect("the account's OpenPGP settings are kept");
    let doc = String::from_utf8_lossy(&doc);
    assert!(doc.contains("ana@posteo.example"), "the keys known are in it: {doc}");
    assert!(!doc.contains("PRIVATE"), "{doc}");
}

/// Issue #81: mail from another of the account's addresses is signed with the key that names
/// it, kept beside the one in use, which goes along in its Autocrypt header; with none that
/// does it isn't signed, and carries no key.
#[test]
fn mail_from_another_address_is_signed_with_its_own_key() {
    let mut s = with_key("pgp-addresses");
    s.run("account.setAddress", &json!({"account": "sample", "address": "ana@posteo.example"})).unwrap();
    assert!(s.pgp_key_from("sample", "ana@posteo.example").is_none());
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"from": "ana@posteo.example", "to": "bo@posteo.example", "subject": "Hello"})).unwrap();
    assert!(!s.compose.as_ref().unwrap().sign, "nothing signs for that address");
    s.compose.as_mut().unwrap().sign = true;
    let err = s.run("compose.send", &json!({})).unwrap_err().to_string();
    assert!(err.contains("no OpenPGP key for ana@posteo.example"), "{err}");
    s.run("compose.discard", &json!({})).unwrap();
    // Unsigned from it: no key of another address goes along.
    let plain = b"From: Ana <ana@posteo.example>\r\nTo: bo@posteo.example\r\nSubject: x\r\n\r\nHi\r\n".to_vec();
    assert_eq!(s.with_autocrypt("sample", plain.clone()), plain);

    // Its key comes: kept beside Riley's, it signs mail from that address.
    let riley = riley_key();
    let ana = ana_public();
    let ana_info = pgp::info(&ana).unwrap();
    s.apply(Event::PgpKeys { account: "sample".into(), keys: vec![riley.public.clone(), ana.clone()], imported: None, error: None });
    assert_eq!(s.pgp_key_from("sample", "ana@posteo.example").unwrap().fingerprint, ana_info.fingerprint);
    assert_eq!(s.pgp_key_from("sample", "").unwrap().fingerprint, riley.info.fingerprint);
    assert_eq!(s.signed_by_key("sample", &ana_info.fingerprint), ["ana@posteo.example"]);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"from": "ana@posteo.example", "to": "bo@posteo.example", "subject": "Hello"})).unwrap();
    assert!(s.compose.as_ref().unwrap().sign);
    s.run("compose.send", &json!({})).unwrap();
    let job = s.take_jobs().into_iter().find(|j| matches!(j, Job::Pgp { work: PgpWork::Protect { .. }, .. })).unwrap();
    let Job::Pgp { work: PgpWork::Protect { raw, sign, signer, .. }, .. } = job else { panic!() };
    assert!(sign);
    assert_eq!(signer.as_deref(), Some(ana_info.fingerprint.as_str()), "the key that names the address it's from");
    let head = String::from_utf8_lossy(&raw.0).to_string();
    assert!(head.starts_with("Autocrypt: addr=ana@posteo.example; keydata="), "that address's key goes along: {head}");
}

/// Found in review: a key from mail takes the place of one from older mail, by the messages'
/// dates as they were written. One dated years ahead stayed for good, whatever the person's
/// real mail brought after. A key is never newer than the day it came.
#[test]
fn a_key_from_mail_dated_ahead_is_no_newer_than_today() {
    let mut s = with_key("pgp-ahead");
    let ahead = String::from_utf8(from_ana(true, "text/plain", "Hello\r\n")).unwrap().replace("24 Oct 2026", "24 Oct 2099");
    open_raw(&mut s, 9501, ahead.as_bytes());
    let kept = s.pgp_settings("sample").known["ana@posteo.example"].clone();
    assert!(kept.seen <= s.clock.now, "{} is after {}", kept.seen, s.clock.now);
    // No date at all is today's too.
    let mut s2 = with_key("pgp-undated");
    let undated = String::from_utf8(from_ana(true, "text/plain", "Hello\r\n")).unwrap().replace("Date: Sat, 24 Oct 2026 09:00:00 +0000\r\n", "");
    open_raw(&mut s2, 9502, undated.as_bytes());
    assert_eq!(s2.pgp_settings("sample").known["ana@posteo.example"].seen, s2.clock.now);
}

/// Found in a second review: a draft in plain text with an encrypted block pasted into it (one
/// made elsewhere, for someone else) was taken for a draft kept encrypted, which opens once
/// it's been decrypted: never. It's text, and opens as that.
#[test]
fn a_draft_with_an_encrypted_block_in_its_text_opens() {
    let mut s = with_key("pgp-pasted");
    let block = String::from_utf8(pgpdata("to-bo.asc")).unwrap();
    let raw = format!(
        "From: Riley <riley@studio.example>\r\nTo: bo@posteo.example\r\nSubject: For you\r\nMessage-ID: <pasted@studio.example>\r\n\
Content-Type: text/plain; charset=utf-8\r\n\r\n{}\r\n",
        block.trim().replace("\r\n", "\n").replace('\n', "\r\n")
    );
    let key = open_raw(&mut s, 9601, raw.as_bytes());
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(c.body.contains("BEGIN PGP MESSAGE") && !c.encrypt, "{}", c.body);
}

/// A key file given as its bytes (`data`, the browser's picker) has the cap a file named by its
/// path has: someone's keys at most 8 MB, an own key or a certificate 1 MB. One past it is too
/// big, said before anything reads it (someone's keys went to the key reader whatever their
/// size); bytes that aren't bytes are refused.
#[test]
fn key_files_given_as_bytes_have_the_caps_of_files() {
    let mut s = with_key("pgp-caps");
    let too_big = |n: usize| json!({"data": vec![0u8; n + 1]});
    for (id, max) in [("pgp.importPublic", 8 << 20), ("pgp.import", 1 << 20), ("security.import", 1 << 20)] {
        let e = s.run(id, &too_big(max)).unwrap_err().to_string();
        assert!(e.contains("too big"), "{id}: {e}");
    }
    let e = s.run("pgp.importPublic", &json!({"data": [1, 2, 300]})).unwrap_err().to_string();
    assert!(e.contains("bytes"), "{e}");
}

/// A stored key that can't be read (a damaged `pgp.json`) before the others: each of the rest
/// still signs with its own key. Paired with the infos of those that read, every later key went
/// with the next one's info, so mail from Ana's address was signed with Riley's key.
#[test]
fn a_key_that_cant_be_read_leaves_the_others_their_own() {
    let mut s = with_key("pgp-damaged-key");
    s.run("account.setAddress", &json!({"account": "sample", "address": "ana@posteo.example"})).unwrap();
    let (riley, ana) = (riley_key(), ana_public());
    let damaged = b"not a key".to_vec();
    s.apply(Event::PgpKeys { account: "sample".into(), keys: vec![damaged, riley.public.clone(), ana.clone()], imported: None, error: None });
    let (key, info) = s.own_pgp_for("sample", "ana@posteo.example").unwrap();
    assert_eq!((key, info.fingerprint), (ana.clone(), pgp::info(&ana).unwrap().fingerprint));
    let (key, info) = s.own_pgp_for("sample", "").unwrap();
    assert_eq!((key, info.fingerprint), (riley.public.clone(), riley.info.fingerprint.clone()));
    assert_eq!(s.pgp_key("sample").unwrap().fingerprint, riley.info.fingerprint, "the first that reads is in use");
    assert_eq!(s.pgp_older_keys("sample").len(), 1);
}

/// Writing from an address only an OpenPGP key names, on an account that has a certificate too:
/// what the message bar says reaches the recipients is OpenPGP's, the protection it's sent with.
/// It was worked out from the account's (S/MIME reached Ana, whose certificate came with her
/// signed mail), turned encryption on by itself, and sending with OpenPGP then failed.
#[test]
fn the_reach_shown_is_what_the_message_is_sent_with() {
    let mut s = super::with_certificate("pgp-reach-from");
    s.clock.now = PGP_NOW;
    s.set_trust_roots(vec![super::ca()]);
    super::open_raw(&mut s, 9331, &super::testdata("signed-clear.eml"));
    s.run("account.setAddress", &json!({"account": "sample", "address": "ana@posteo.example"})).unwrap();
    s.apply(Event::PgpKeys { account: "sample".into(), keys: vec![ana_public()], imported: None, error: None });
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"from": "ana@posteo.example", "to": "ana@posteo.example", "subject": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!(s.scheme_for(&c, &["ana@posteo.example".to_string()]), crate::Scheme::Pgp);
    let reach = s.encryption_reach().unwrap();
    assert!(matches!(reach, crate::Reach::Everyone(crate::Scheme::Pgp) | crate::Reach::Missing { scheme: crate::Scheme::Pgp, .. }), "{reach:?}");
}

/// A message's OpenPGP protection taken off as it reads (to reply, print or export it) says
/// what it took off: a signature (PGP/MIME, or in the text itself), an encryption once it's
/// decrypted (PGP/MIME or in the text; before, and for someone else's, it stays as it came),
/// and neither for mail with none.
#[test]
fn pgp_mail_as_written_says_whether_it_was_signed_and_encrypted() {
    let mut s = with_key("pgp-as-written");
    let asc = |name: &str| String::from_utf8(pgpdata(name)).unwrap();
    let pgp_mime = format!(
        "--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--enc\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n{}\r\n--enc--\r\n",
        asc("ana-to-riley.asc")
    );
    let inline = "text/plain; charset=us-ascii";
    // (the message, the text it reads as once its protection is off, signed, encrypted)
    let table: [(&str, Vec<u8>, &str, bool, bool); 6] = [
        ("PGP/MIME signed", signed_by_ana(true, &pgpdata("ana-part.txt")), "the proof is approved", true, false),
        (
            "PGP/MIME encrypted",
            from_ana(true, "multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"", &pgp_mime),
            "the proof is approved",
            false,
            true,
        ),
        ("encrypted in its text", from_ana(false, inline, &asc("ana-inline.asc")), "signed in the text itself", false, true),
        ("signed in its text", from_ana(false, inline, &asc("ana-clearsigned.txt")), "signed in the text itself", true, false),
        ("encrypted to someone else", from_ana(false, "text/plain", &asc("to-bo.asc")), "", false, false),
        ("neither", from_ana(false, "text/plain", "Just words.\r\n"), "Just words.", false, false),
    ];
    for (n, (what, raw, reads, signed, encrypted)) in table.into_iter().enumerate() {
        let key = open_raw(&mut s, 9700 + u32::try_from(n).unwrap(), &raw);
        if encrypted {
            // Not decrypted yet: as it came, nothing taken off.
            assert_eq!(s.as_written(&key, raw.clone()), (raw.clone(), false, false), "{what}, before it's decrypted");
        }
        answer_decrypt(&mut s);
        let (written, was_signed, was_encrypted) = s.as_written(&key, raw.clone());
        assert_eq!((was_signed, was_encrypted), (signed, encrypted), "{what}");
        assert_eq!(written == raw, !signed && !encrypted, "{what}: as it came only when nothing came off");
        let text = mailcraft_mime::parse(&written).map(|p| p.text).unwrap_or_default();
        assert!(text.contains(reads) && (reads.is_empty() || !text.contains("BEGIN PGP")), "{what}: {text}");
    }
}

/// Audit #274: a message's protection taken off as it reads (to reply, print or export it),
/// timed for a big PGP/MIME signed one. Run in release: `cargo test --release -p
/// mailcraft-engine --lib big_signed_message_as_written -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn big_signed_message_as_written() {
    let mut s = with_key("pgp-big-written");
    let line = "The proof is approved; print the festival poster as it stands.\r\n".repeat(160_000);
    let part = format!("Content-Type: text/plain; charset=us-ascii\r\n\r\n{line}");
    let raw = signed_by_ana(false, part.as_bytes());
    let key = open_raw(&mut s, 9601, &raw);
    let (written, signed, encrypted) = s.as_written(&key, raw.clone());
    assert!(signed && !encrypted && written.len() > 9 << 20, "{}", written.len());
    const ROUNDS: u32 = 10;
    let t = std::time::Instant::now();
    for _ in 0..ROUNDS {
        let _ = s.as_written(&key, raw.clone());
    }
    println!("MEASURE a {} MB PGP/MIME signed message as written: {:.1} ms", raw.len() >> 20, t.elapsed().as_secs_f64() * 1000.0 / f64::from(ROUNDS));
}

/// GHSA-54mx-6wcm-6mjg with OpenPGP: Mallory encrypts to Riley, unsigned, a message that names
/// Ana inside, with Ana's key put in it (any key could be put there). Mallory is shown, Ana said
/// beside it, and no key is learned for Ana from it: a later message signed with a key brought
/// so would have read as hers.
#[test]
fn an_unsigned_pgp_message_cant_name_another_sender_nor_bring_their_key() {
    let mut s = with_key("pgp-hp-unsigned");
    let raw = format!(
        "From: Ana Lima <ana@posteo.example>\r\nTo: riley@studio.example\r\nSubject: Proof\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
         Message-ID: <named@x.example>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"in\"\r\n\r\n\
         --in\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nApproved.\r\n\
         --in\r\nContent-Type: application/pgp-keys; name=\"ana.asc\"\r\n\r\n{}\r\n--in--\r\n",
        String::from_utf8_lossy(&pgpdata("ana.asc"))
    );
    let (head, entity) = mailcraft_mime::smime::entity_of(raw.as_bytes());
    let (_, protected) = mailcraft_mime::smime::protect_headers(&head, &entity, true, false);
    let outside = String::from_utf8_lossy(&head).replace("From: Ana Lima <ana@posteo.example>", "From: Mallory <mallory@evil.example>");
    let riley = riley_key();
    let armored = pgp::encrypt(&protected, &[riley.public.as_slice()], None, PGP_NOW, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    let body = format!(
        "--enc\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\r\n--enc\r\nContent-Type: application/octet-stream; name=\"encrypted.asc\"\r\n\r\n{armored}\r\n--enc--\r\n"
    );
    let sent = format!(
        "{}MIME-Version: 1.0\r\nContent-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"enc\"\r\n\r\n{body}",
        outside.split("MIME-Version").next().unwrap_or_default()
    );
    open_raw(&mut s, 9520, sent.as_bytes());
    answer_decrypt(&mut s);
    let sec = security(&s);
    assert!(sec.pgp && sec.signed.is_none() && sec.headers, "{sec:?}");
    let shown = s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.from.email.clone()).unwrap_or_default();
    assert_eq!(shown, "mallory@evil.example");
    assert_eq!(sec.claimed_from.as_deref(), Some("ana@posteo.example"));
    assert!(!s.pgp_settings("sample").known.contains_key("ana@posteo.example"), "no key kept for the one it named");
}
