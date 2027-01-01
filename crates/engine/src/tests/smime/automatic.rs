//! A message whose encryption follows its recipients (the account's option), kept in Drafts before
//! it has any (GHSA-8cfv-w723-3rmf, found in review: in plain text): encrypted to the account's
//! own certificate or key, and following its recipients still once it's opened again.

use super::*;

/// [`with_certificate`], the account a server's, its encryption following each message's
/// recipients, and a message to nobody yet being written from it.
fn to_nobody(name: &str) -> Session {
    let mut s = with_certificate(name);
    on_a_server(&mut s);
    s.run("security.defaults", &json!({"sign": false, "encrypt": false, "autoEncrypt": true})).unwrap();
    write(&mut s);
    s
}

pub(super) fn on_a_server(s: &mut Session) {
    let a = s.accounts.iter_mut().find(|a| a.config.id == "sample").unwrap();
    a.config.imap.host = "imap.studio.example".into();
    a.config.smtp.host = "smtp.studio.example".into();
}

pub(super) fn write(s: &mut Session) {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"subject": "Plans", "body": "for Ann alone"})).unwrap();
    s.encryption_reach();
    let c = s.compose.as_ref().unwrap();
    assert!(c.encrypt_auto && !c.encrypt);
    s.take_jobs();
}

/// The drafts handed out to be filed encrypted, and those to be filed as they are.
fn drafts(s: &mut Session) -> (Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (mut sealed, mut plain) = (Vec::new(), Vec::new());
    for j in s.take_jobs() {
        match j {
            Job::SealDraft { raw, .. } => sealed.push(raw.0),
            Job::SaveDraft { raw, .. } | Job::KeepDraft { raw, .. } => plain.push(raw),
            _ => {}
        }
    }
    (sealed, plain)
}

/// `raw` encrypted to Riley as the network layer encrypts a draft.
fn sealed(raw: &[u8]) -> Vec<u8> {
    let mut encrypt = |e: &[u8]| {
        smime::encrypt(e, &riley().chain[..1], smime::Cipher::Aes256Gcm, &mut rand_core::UnwrapErr(getrandom::SysRng)).map_err(|e| e.to_string())
    };
    mailcraft_mime::smime::protect(raw, None, Some(&mut encrypt), true, false, "=_t").unwrap()
}

/// [`open_raw`], its mail on this computer while it's opened.
fn open_mail(s: &mut Session, uid: u32, raw: &[u8]) -> mailcraft_model::MessageKey {
    s.accounts.iter_mut().find(|a| a.config.id == "sample").unwrap().config.imap.host.clear();
    let key = open_raw(s, uid, raw);
    answer_decrypt(s);
    on_a_server(s);
    key
}

/// `raw`, the server's copy of a draft, opened to be written on; whether it's to be encrypted
/// whoever it's to, and whether its encryption follows its recipients.
fn opened(s: &mut Session, uid: u32, raw: &[u8]) -> (bool, bool) {
    let key = open_mail(s, uid, raw);
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(c.body.contains("for Ann alone"), "{}", c.body);
    (c.encrypt, c.encrypt_auto)
}

/// Saved with Save, on its own, and as MailCraft closes: each time encrypted. An address still
/// being typed is nobody yet.
#[test]
fn a_draft_to_nobody_yet_is_kept_encrypted() {
    let mut s = to_nobody("automatic-nobody");
    let c = s.compose.clone().unwrap();
    assert!(s.kept_here(&c) && !s.draft_refused(&c), "what the close questions go by");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let (encrypted, plain) = drafts(&mut s);
    assert_eq!((encrypted.len(), plain.len()), (1, 0), "Save");
    let saved = s.compose.as_ref().unwrap().draft_id.clone();
    s.apply(Event::DraftSaved { account: "sample".into(), message_id: saved, error: None });
    s.run("compose.update", &json!({"to": "an", "body": "for Ann alone, still"})).unwrap();
    s.tick();
    s.clock.now += 600;
    s.tick();
    let (encrypted, plain) = drafts(&mut s);
    assert_eq!((encrypted.len(), plain.len()), (1, 0), "on its own");
    s.keep_drafts();
    let (encrypted, plain) = drafts(&mut s);
    assert_eq!((encrypted.len(), plain.len()), (1, 0), "as MailCraft closes");
}

/// Opened again, its encryption follows its recipients: off for one who can't receive encrypted
/// mail (and its draft, as the message will go, in plain text), on for one who can.
#[test]
fn a_draft_to_nobody_yet_follows_its_recipients_once_opened_again() {
    let mut s = to_nobody("automatic-again");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let kept = drafts(&mut s).0.remove(0);
    let raw = sealed(&kept);
    assert!(!String::from_utf8_lossy(&raw).contains("for Ann alone"));
    // What a draft says of its signature is inside alone.
    let note = mailcraft_mime::STATE_HEADER;
    assert!(String::from_utf8_lossy(&kept).contains(note) && !String::from_utf8_lossy(&raw).contains(note));
    s.run("compose.discard", &json!({})).unwrap();
    assert_eq!(opened(&mut s, 9381, &raw), (false, true));
    s.run("compose.update", &json!({"to": "bob@posteo.example"})).unwrap();
    s.encryption_reach();
    assert!(!s.compose.as_ref().unwrap().encrypt);
    s.take_jobs();
    s.run("compose.saveDraft", &json!({})).unwrap();
    let (encrypted, plain) = drafts(&mut s);
    assert_eq!((encrypted.len(), plain.len()), (0, 1));
    assert!(!String::from_utf8_lossy(&plain[0]).contains("X-MailCraft-Encryption"));
    s.set_trust_roots(vec![ca()]);
    open_mail(&mut s, 9382, &testdata("signed-clear.eml"));
    s.run("compose.update", &json!({"to": "ana@posteo.example"})).unwrap();
    s.encryption_reach();
    assert!(s.compose.as_ref().unwrap().encrypt, "Ana can");
    // The message itself says nothing of it.
    s.take_jobs();
    s.run("compose.send", &json!({})).unwrap();
    let sent = s.take_jobs().into_iter().find_map(|j| if let Job::Protect { raw, .. } = j { Some(raw.0) } else { None }).unwrap();
    assert!(!String::from_utf8_lossy(&sent).contains("X-MailCraft-Encryption"));
}

/// One to be encrypted whoever it's to stays so once opened again: with recipients when it was
/// kept, with the account's option off since, and whatever its server adds around it.
#[test]
fn only_a_draft_that_followed_its_recipients_does_again() {
    let mut s = to_nobody("automatic-only");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let follows = sealed(&drafts(&mut s).0[0]);
    s.run("compose.discard", &json!({})).unwrap();
    write(&mut s);
    s.run("compose.security", &json!({"encrypt": true})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    let chosen = sealed(&drafts(&mut s).0[0]);
    s.run("compose.discard", &json!({})).unwrap();
    assert_eq!(opened(&mut s, 9383, &chosen), (true, false), "chosen");
    s.run("compose.discard", &json!({})).unwrap();
    let added = [b"X-MailCraft-Encryption: follows-recipients\r\n".as_slice(), &chosen].concat();
    assert_eq!(opened(&mut s, 9384, &added), (true, false), "added by its server");
    s.run("compose.discard", &json!({})).unwrap();
    s.run("security.defaults", &json!({"autoEncrypt": false})).unwrap();
    assert_eq!(opened(&mut s, 9385, &follows), (true, false), "the option off since");
}

/// Its encrypted draft refused (a smart card taken out), it's kept on this computer, as any
/// message to be encrypted is, and follows its recipients still at the next start.
#[test]
fn a_refused_draft_to_nobody_yet_is_kept_here() {
    let mut s = to_nobody("automatic-refused");
    s.run("compose.saveDraft", &json!({})).unwrap();
    let message_id = s.compose.as_ref().unwrap().draft_id.clone();
    s.apply(Event::DraftSaved { account: "sample".into(), message_id, error: Some(mailcraft_model::DRAFT_NOT_ENCRYPTED.into()) });
    assert!(s.compose.as_ref().unwrap().unsealed_here);
    let again = Session::open(s.store.clone(), s.clock);
    let c = again.all_composes().find(|c| c.subject == "Plans").unwrap();
    assert!(c.encrypt_auto && !c.encrypt);
}
