//! Engine tests: an encrypted message's subject changed here (issue #392). Its subject outside
//! is what's changed; with its header fields protected (RFC 9788) the one inside is shown, so
//! what was changed here is remembered, and shown while the subject outside is still it. One
//! changed outside by anyone else (on the way) is still not shown over the one protected.

use super::*;

const SUBJECT: &str = "Pay invoice 4711 today";

/// Encrypted to Riley with its subject protected (`[...]` outside), or with `outside` written
/// there instead (as anyone on the way could).
fn protected_mail(outside: Option<&str>) -> Vec<u8> {
    let raw = format!(
        "From: Ana <ana@studio.example>\r\nTo: riley@studio.example\r\nSubject: {SUBJECT}\r\nDate: Sat, 24 Oct 2026 09:00:00 +0000\r\n\
         Message-ID: <protected-subject@studio.example>\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nThe invoice.\r\n"
    );
    let (head, entity) = mailcraft_mime::smime::entity_of(raw.as_bytes());
    let (outer, protected) = mailcraft_mime::smime::protect_headers(&head, &entity, true, true);
    let outer = match outside {
        Some(subject) => String::from_utf8_lossy(&outer).replace("Subject: [...]", &format!("Subject: {subject}")).into_bytes(),
        None => outer,
    };
    let cms =
        smime::encrypt(&protected, &[riley().chain[0].clone()], smime::Cipher::Aes256Gcm, &mut rand_core::UnwrapErr(getrandom::SysRng)).unwrap();
    mailcraft_mime::smime::encrypted_message(&outer, &cms, true)
}

fn shown_subject(s: &Session) -> String {
    s.reading.as_ref().and_then(|r| r.parsed.as_ref()).map(|p| p.subject.clone()).unwrap_or_default()
}

/// Changed here: shown at once, in the list and the message, and still once it's opened again
/// (the one protected inside would be shown otherwise).
#[test]
fn an_encrypted_messages_subject_is_changed_and_stays_shown() {
    let mut s = with_certificate("hp-subject-edited");
    let key = open_raw(&mut s, 9911, &protected_mail(None));
    answer_decrypt(&mut s);
    assert!(security(&s).headers);
    assert_eq!(shown_subject(&s), SUBJECT, "the one protected inside");
    s.run("mail.editSubject", &json!({"subject": "Paid: invoice 4711"})).unwrap();
    assert_eq!(shown_subject(&s), "Paid: invoice 4711");
    assert!(s.list.iter().any(|m| m.key == key && m.subject == "Paid: invoice 4711"));

    let other = s.list.iter().find(|m| m.key != key).map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": other.to_id()})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    answer_decrypt(&mut s);
    assert_eq!(shown_subject(&s), "Paid: invoice 4711", "opened again");

    // Undo: the one it had, shown again.
    s.run("edit.undo", &json!({})).unwrap();
    s.run("list.open", &json!({"key": other.to_id()})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    answer_decrypt(&mut s);
    assert_eq!(shown_subject(&s), SUBJECT);
    // Outside, `[...]` again: the subject protected inside is never written out in the clear.
    assert!(s.list.iter().any(|m| m.key == key && m.subject == "[...]"), "{:?}", s.list.iter().map(|m| &m.subject).collect::<Vec<_>>());
    let source = s.store.as_ref().unwrap().read_body(&key).unwrap();
    assert!(!String::from_utf8_lossy(&source).contains(SUBJECT), "not in the clear");
}

/// A subject written outside by someone else (on the way, another program) isn't shown over the
/// one protected inside: only what was changed here is.
#[test]
fn a_subject_changed_elsewhere_isnt_shown_over_the_protected_one() {
    let mut s = with_certificate("hp-subject-elsewhere");
    open_raw(&mut s, 9912, &protected_mail(Some("New bank details")));
    answer_decrypt(&mut s);
    assert!(security(&s).headers);
    assert_eq!(shown_subject(&s), SUBJECT);
}
