//! A received message's subject changed (issue #392): the field replaced in place, the rest of
//! the source as it was.

use super::*;

const MAIL: &[u8] = b"From: Ann <ann@studio.example>\r\nSubject: Invoice\r\nMessage-ID: <i1@studio.example>\r\n\r\nSubject: in the body\r\n";

#[test]
fn the_subject_is_replaced_and_nothing_else() {
    let out = with_subject(MAIL, "[Paid] Invoice");
    assert_eq!(
        String::from_utf8_lossy(&out),
        "From: Ann <ann@studio.example>\r\nSubject: [Paid] Invoice\r\nMessage-ID: <i1@studio.example>\r\n\r\nSubject: in the body\r\n"
    );
    assert_eq!(parse(&out).unwrap().subject, "[Paid] Invoice");
    // Done twice, it's the same as once.
    assert_eq!(with_subject(&out, "[Paid] Invoice"), out);
}

#[test]
fn other_scripts_are_encoded_and_read_back() {
    for s in ["Rückfrage: Angebot", "Счёт оплачен", "請求書 ✅", "a".repeat(400).as_str()] {
        let out = with_subject(MAIL, s);
        let text = String::from_utf8_lossy(&out);
        assert_eq!(parse(&out).unwrap().subject, s, "{text}");
        // Every header line short enough, and the body untouched.
        assert!(text.lines().all(|l| l.len() <= 998), "{text}");
        assert!(out.ends_with(b"\r\n\r\nSubject: in the body\r\n"), "{text}");
    }
}

#[test]
fn line_breaks_and_controls_never_reach_the_header() {
    let out = with_subject(MAIL, "Two\r\nBcc: eve@evil.example\n\tlines\u{0}");
    let p = parse(&out).unwrap();
    assert_eq!(p.subject, "Two  Bcc: eve@evil.example  lines");
    assert!(!String::from_utf8_lossy(&out).contains("\r\nBcc:"));
    assert_eq!(clean_subject("  x  "), "x");
    assert_eq!(clean_subject(&"y".repeat(SUBJECT_MAX + 50)).chars().count(), SUBJECT_MAX);
}

#[test]
fn folded_duplicate_and_missing_subjects() {
    // Folded, written in lower case, and a second one: the first replaced whole, the other gone.
    let raw = b"subject: one\r\n two\r\nTo: b@studio.example\r\nSUBJECT: again\r\n\r\nbody";
    let out = with_subject(raw, "New");
    assert_eq!(String::from_utf8_lossy(&out), "Subject: New\r\nTo: b@studio.example\r\n\r\nbody");
    // None: added at the header's end.
    let out = with_subject(b"To: b@studio.example\r\n\r\nbody", "Added");
    assert_eq!(String::from_utf8_lossy(&out), "To: b@studio.example\r\nSubject: Added\r\n\r\nbody");
    // Bare LFs stay bare.
    let out = with_subject(b"To: b@studio.example\nSubject: old\n\nbody\r\n", "Sch\u{f6}n");
    let text = String::from_utf8_lossy(&out);
    assert!(!text.split("\n\n").next().unwrap_or_default().contains('\r'), "{text}");
    assert_eq!(parse(&out).unwrap().subject, "Sch\u{f6}n");
    assert_eq!(with_subject(b"To: b@studio.example\n\nbody", "Added"), b"To: b@studio.example\nSubject: Added\n\nbody".to_vec());
    // No blank line at all, no line end at the end, or nothing: still a header with a subject.
    assert_eq!(with_subject(b"To: b@studio.example", "x"), b"To: b@studio.example\r\nSubject: x\r\n".to_vec());
    assert_eq!(with_subject(b"", "x"), b"Subject: x\r\n".to_vec());
    // Empty: an empty subject, still one field.
    let out = with_subject(MAIL, "");
    assert_eq!(String::from_utf8_lossy(&out).matches("Subject:").count(), 2, "the header's and the body's");
    assert_eq!(parse(&out).unwrap().subject, "");
}

#[test]
fn the_same_source_whatever_its_line_ends() {
    let lf: Vec<u8> = MAIL.iter().copied().filter(|b| *b != b'\r').collect();
    assert!(same_source(MAIL, &lf));
    assert!(same_source(MAIL, MAIL));
    assert!(!same_source(MAIL, &with_subject(MAIL, "Other")));
    // One letter apart in the body, the same length: not the same.
    let other = String::from_utf8_lossy(MAIL).replace("in the body", "in the bodx");
    assert!(!same_source(MAIL, other.as_bytes()));
    assert!(!same_source(MAIL, &MAIL[..MAIL.len() - 1]));
}
