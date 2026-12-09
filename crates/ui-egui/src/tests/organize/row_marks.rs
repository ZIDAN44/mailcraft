//! What a message's row marks it as, beyond its words: a meeting's mail (#424).

use super::*;

/// What a screen reader is told of the row whose subject is `subject`.
fn said(ctx: &egui::Context, a: &mut MailApp, subject: &str) -> String {
    named(ctx, a, egui::vec2(1280.0, 800.0))
        .into_iter()
        .filter(|n| n.role == egui::accesskit::Role::ListItem)
        .filter_map(|n| n.label)
        .find(|l| l.contains(&format!(", {subject}, ")))
        .unwrap_or_default()
}

/// Issue #424: an invitation, a cancellation and a guest's answer are each marked in the list,
/// as Outlook marks them, and said to a screen reader; other mail isn't.
#[test]
fn a_meetings_mail_is_marked_in_the_list() {
    let (mut a, _) = app("row-meeting");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mail = |subject: &str, method: &str| {
        format!(
            "From: Ana <ana@studio.example>\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/calendar; charset=utf-8; method={method}\r\n\r\n\
             BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:{method}\r\nBEGIN:VEVENT\r\nUID:{subject}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
        )
    };
    for (uid, subject, method) in
        [(9801, "Review asked", "REQUEST"), (9802, "Review off", "CANCEL"), (9803, "Review answered", "REPLY"), (9804, "Review notes", "PUBLISH")]
    {
        with_raw(&mut a, uid, mail(subject, method).as_bytes());
    }
    frame(&ctx, &mut a, vec![]);
    for (subject, word) in [
        ("Review asked", Some("Meeting request")),
        ("Review off", Some("Meeting cancelled")),
        ("Review answered", Some("Meeting response")),
        ("Review notes", None),
    ] {
        let said = said(&ctx, &mut a, subject);
        assert!(!said.is_empty(), "{subject}: its row is there");
        for w in ["Meeting request", "Meeting cancelled", "Meeting response"] {
            assert_eq!(said.contains(w), word == Some(w), "{subject}: {said}");
        }
    }
}
