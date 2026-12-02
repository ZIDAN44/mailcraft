//! Text files saved as they came ([`attachment_data`]): the parser hands a `text/*` part out as
//! text, so a file in Latin-1 or Windows-1252 was saved, forwarded and sized as UTF-8 with its
//! other bytes replaced. Shown, it's still read in the charset it names ([`attachment_text`]).

use super::*;
use proptest::prelude::*;

/// A short file in Windows-1252: an accent, curly quotes, a pound sign, CR LF line ends.
const LATIN: &[u8] = b"Caf\xe9 au lait\r\n\x93quoted\x94 costs \xa35\r\nlast line\r\n";

/// Base64 in lines of 76.
fn base64(data: &[u8]) -> String {
    let text = encodify::base64::STANDARD.encode(data);
    text.as_bytes().chunks(76).map(String::from_utf8_lossy).collect::<Vec<_>>().join("\r\n")
}

/// Quoted-printable with every byte that isn't plain ASCII escaped (line ends too), in lines
/// kept short by soft breaks.
fn quoted_printable(data: &[u8]) -> String {
    let mut out = String::new();
    let mut line = 0;
    for &b in data {
        let piece = if (33..=126).contains(&b) && b != b'=' { char::from(b).to_string() } else { format!("={b:02X}") };
        if line + piece.len() > 72 {
            out.push_str("=\r\n");
            line = 0;
        }
        line += piece.len();
        out.push_str(&piece);
    }
    out
}

/// Found in review: a file with a Content-ID and nothing on how it's shown (as some invoicing
/// programs attach a PDF) was taken for a picture in the text: counted (the paperclip), and
/// then listed nowhere. It's a file. A picture like that is still the text's.
#[test]
fn a_file_with_a_content_id_is_still_a_file() {
    let raw = message(&[
        ("Content-Type: application/pdf; name=\"invoice.pdf\"\r\nContent-ID: <inv@x>".into(), b"%PDF-1.4 not really".to_vec()),
        ("Content-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo@x>".into(), b"\x89PNG\r\n\x1a\n".to_vec()),
    ]);
    let p = parse(&raw).unwrap();
    let listed: Vec<(&str, bool)> = p.attachments.iter().map(|a| (a.name.as_str(), a.inline)).collect();
    assert_eq!(listed, [("invoice.pdf", false), ("logo.png", true)]);
}

/// A message with a short text body and these parts after it, each `(headers, body)`.
fn message(parts: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut raw = b"From: Sam <sam@studio.example>\r\nTo: Lee <lee@studio.example>\r\nSubject: Files\r\nMIME-Version: 1.0\r\n\
        Content-Type: multipart/mixed; boundary=\"b1\"\r\n\r\n--b1\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nHere.\r\n"
        .to_vec();
    for (headers, body) in parts {
        raw.extend_from_slice(b"--b1\r\n");
        raw.extend_from_slice(headers.as_bytes());
        raw.extend_from_slice(b"\r\n\r\n");
        raw.extend_from_slice(body);
        raw.extend_from_slice(b"\r\n");
    }
    raw.extend_from_slice(b"--b1--\r\n");
    raw
}

/// A text file's headers: its type (with any charset), name and transfer encoding.
fn file(ctype: &str, name: &str, encoding: &str) -> String {
    format!("Content-Type: {ctype}; name=\"{name}\"\r\nContent-Disposition: attachment; filename=\"{name}\"\r\nContent-Transfer-Encoding: {encoding}")
}

/// The four transfer encodings, without a charset and with one, and an `.htm` file (the
/// Rich Text items of a data file carry those), each come out byte for byte.
#[test]
fn text_files_in_every_encoding_are_saved_byte_for_byte() {
    let raw = message(&[
        (file("text/plain", "seven.txt", "7bit"), LATIN.to_vec()),
        (file("text/plain", "eight.txt", "8bit"), LATIN.to_vec()),
        (file("text/plain; charset=windows-1252", "base64.txt", "base64"), base64(LATIN).into_bytes()),
        (file("text/plain; charset=iso-8859-1", "qp.txt", "quoted-printable"), quoted_printable(LATIN).into_bytes()),
        (file("text/html", "page.htm", "base64"), base64(b"<p>R\xe9sum\xe9</p>\r\n").into_bytes()),
    ]);
    let p = parse(&raw).unwrap();
    let names: Vec<&str> = p.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["seven.txt", "eight.txt", "base64.txt", "qp.txt", "page.htm"]);
    for a in &p.attachments[..4] {
        assert_eq!(attachment_data(&raw, a.index).as_deref(), Some(LATIN), "{}", a.name);
    }
    assert_eq!(attachment_data(&raw, 4).as_deref(), Some(&b"<p>R\xe9sum\xe9</p>\r\n"[..]));
    // From one parse too, as the reading pane takes them.
    let all = attachments_data(&raw, &[0, 1, 2, 3], usize::MAX, usize::MAX);
    assert!(all.len() == 4 && all.iter().all(|(_, d)| d == LATIN));
    // Shown, a file that names its charset is read in it; one that doesn't, as UTF-8 can.
    assert_eq!(attachment_text(&raw, 2).as_deref(), Some("Caf\u{e9} au lait\r\n\u{201c}quoted\u{201d} costs \u{a3}5\r\nlast line\r\n"));
    // (Latin-1 is read as Windows-1252, as browsers read it.)
    assert_eq!(attachment_text(&raw, 3), attachment_text(&raw, 2));
    assert!(attachment_text(&raw, 0).is_some_and(|t| t.starts_with("Caf\u{fffd} au lait")));
    assert_eq!(attachment_text(&raw, 9), None);
}

/// A text file inside an attached message comes out of it as it came too.
#[test]
fn a_text_file_inside_an_attached_message_is_saved_byte_for_byte() {
    let inner = message(&[(file("text/plain; charset=windows-1252", "inner.txt", "quoted-printable"), quoted_printable(LATIN).into_bytes())]);
    // Its own boundary.
    let inner = String::from_utf8_lossy(&inner).replace("b1", "b2").into_bytes();
    let raw = message(&[("Content-Type: message/rfc822\r\nContent-Disposition: attachment; filename=\"fwd.eml\"".into(), inner.clone())]);
    let eml = attachment_data(&raw, 0).unwrap();
    assert_eq!(eml, inner);
    assert_eq!(attachment_data(&eml, 0).as_deref(), Some(LATIN));
}

/// Sent again (a forward, the Outbox), a text file keeps the charset it names, so the copy reads
/// as the original did; one without a charset stays without, and a charset that isn't a token
/// is left off rather than written into the header.
#[test]
fn a_text_file_sent_again_keeps_its_charset() {
    let raw = message(&[
        (file("text/plain; charset=windows-1252", "latin.txt", "quoted-printable"), quoted_printable(LATIN).into_bytes()),
        (file("text/plain", "plain.txt", "8bit"), LATIN.to_vec()),
        (file("text/plain; charset=\"x\\r\\nBcc: a@b\"", "odd.txt", "8bit"), b"odd\r\n".to_vec()),
    ]);
    let out: Vec<crate::OutAttachment> = (0..3).map(|i| attachment_out(&raw, i).unwrap()).collect();
    assert_eq!(out[0].mime, "text/plain; charset=windows-1252");
    assert_eq!(out[0].data, LATIN);
    assert_eq!((out[1].mime.as_str(), out[1].name.as_str()), ("text/plain", "plain.txt"));
    assert_eq!(out[2].mime, "text/plain");
    assert_eq!(attachment_out(&raw, 9), None);
    let d = crate::Draft { subject: "Fwd: Files".into(), body: "Here.".into(), attachments: out, ..Default::default() };
    let again = crate::build(&d, &EmailAddress::new("Lee", "lee@studio.example"), 0, "<again@x>").unwrap();
    assert_eq!(attachment_data(&again, 0).as_deref(), Some(LATIN));
    assert!(attachment_text(&again, 0).is_some_and(|t| t.starts_with("Caf\u{e9} au lait")));
    assert!(!String::from_utf8_lossy(&again).contains("Bcc:"));
}

/// UTF-8 text, a file with an empty body and a part whose base64 the parser can't read are
/// what they were.
#[test]
fn other_text_files_are_what_they_were() {
    let utf8 = "na\u{ef}ve \u{2603}\r\n".as_bytes();
    let raw = message(&[
        (file("text/plain; charset=utf-8", "u.txt", "base64"), base64(utf8).into_bytes()),
        (file("text/plain", "empty.txt", "7bit"), Vec::new()),
        (file("text/plain", "broken.txt", "base64"), b"@@not base64@@".to_vec()),
    ]);
    assert_eq!(attachment_data(&raw, 0).as_deref(), Some(utf8));
    assert_eq!(attachment_data(&raw, 1).as_deref(), Some(&b""[..]));
    assert_eq!(attachment_data(&raw, 2).as_deref(), Some(&b"@@not base64@@"[..]));
}

/// A file moved out of its parse ([`attachments_moved`], for big files) is what
/// [`attachment_data`] copies out: a decoded file, a file sent as it is, a text file, an attached
/// message, an empty file; and nothing for an attachment the message doesn't have.
#[test]
fn a_file_moved_out_of_its_parse_is_the_file() {
    let inner = message(&[(file("text/plain", "inner.txt", "7bit"), LATIN.to_vec())]);
    let bin: Vec<u8> = (0..=255u8).cycle().take(5000).collect();
    let raw = message(&[
        (file("application/octet-stream", "b64.bin", "base64"), base64(&bin).into_bytes()),
        (file("application/octet-stream", "raw.bin", "8bit"), b"as it is \xff".to_vec()),
        (file("text/plain; charset=windows-1252", "latin.txt", "quoted-printable"), quoted_printable(LATIN).into_bytes()),
        ("Content-Type: message/rfc822\r\nContent-Disposition: attachment; filename=\"in.eml\"".to_string(), inner),
        (file("application/octet-stream", "empty.bin", "base64"), Vec::new()),
    ]);
    let p = parse(&raw).unwrap();
    assert_eq!(p.attachments.len(), 5, "{:?}", p.attachments);
    let moved = |index: usize| {
        let mut out = None;
        attachments_moved(&raw, &[index], &mut |_, data| out = Some(data));
        out
    };
    for a in &p.attachments {
        assert_eq!(moved(a.index), attachment_data(&raw, a.index), "{}", a.name);
    }
    assert_eq!(moved(0).as_deref(), Some(&bin[..]));
    assert_eq!(moved(9), None);
    // All of them from one parse, each once: an index asked twice, and one it doesn't have.
    let mut all = Vec::new();
    attachments_moved(&raw, &[4, 0, 3, 1, 2, 0, 9], &mut |index, data| all.push((index, data)));
    all.sort();
    let each: Vec<_> = p.attachments.iter().map(|a| (a.index, attachment_data(&raw, a.index).unwrap())).collect();
    assert_eq!(all, each);
}

proptest! {
    /// Any bytes sent as a text file, in base64 or quoted-printable, come back as they were.
    #[test]
    fn any_text_file_round_trips(data in proptest::collection::vec(any::<u8>(), 0..600), qp in any::<bool>()) {
        let (encoding, body) = if qp { ("quoted-printable", quoted_printable(&data)) } else { ("base64", base64(&data)) };
        let raw = message(&[(file("text/plain; charset=iso-8859-1", "f.txt", encoding), body.into_bytes())]);
        prop_assert_eq!(attachment_data(&raw, 0), Some(data));
    }
}

proptest! {
    /// Any file of 12 bytes or more, in base64 with or without a gateway's footer after it, comes
    /// back as it was sent, as a file or as text (#260).
    #[test]
    fn any_file_with_a_footer_round_trips(
        data in proptest::collection::vec(any::<u8>(), 12..2000),
        footer in proptest::sample::select(vec!["", "\r\n", "\r\n\r\n-- \r\nScanned by Gateway.", "\r\nScanned\r\nby Gateway", "\r\n=== Checked: 0 threats ===", "\r\n_____\r\nSent from my phone"]),
        text in any::<bool>(),
    ) {
        let ctype = if text { "text/plain; charset=iso-8859-1" } else { "application/octet-stream" };
        let raw = message(&[(file(ctype, "f.bin", "base64"), format!("{}{footer}", base64(&data)).into_bytes())]);
        prop_assert_eq!(attachment_data(&raw, 0), Some(data));
    }
}

/// Found working on #260: a mail gateway that writes its footer into the message's last part
/// ("Scanned by …") wrote it after a file's base64, and the file came out with the footer's
/// letters decoded onto its end (a document Word then wouldn't open). Base64 ends at its
/// padding (RFC 2045: "=" is used only at the end of the data), so what follows isn't the file.
/// A file sent with no type (taken for text) came out as its base64 source instead.
#[test]
fn a_footer_after_a_files_base64_isnt_the_file() {
    // 300,001 bytes: padded with one "=".
    let data: Vec<u8> = (0..300_001u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
    let body = format!("{}\r\n\r\nScanned by Gateway", base64(&data));
    let docx =
        "Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document; name=\"r.docx\"\r\nContent-Transfer-Encoding: base64";
    let raw = message(&[(docx.into(), body.clone().into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(data.clone()), "the file as sent");
    let mut moved = Vec::new();
    attachments_moved(&raw, &[0], &mut |_, d| moved.push(d));
    assert!(moved == [data.clone()], "saved with the others");
    // No type at all: text, as RFC 2045 has it, and still the file.
    let untyped = "Content-Disposition: attachment; filename=\"r.docx\"\r\nContent-Transfer-Encoding: base64";
    let raw = message(&[(untyped.into(), body.into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(data.clone()), "an untyped file as sent");
    // Text sent as base64 by mistake, an "=" in its words, is left to the reading it had.
    let mistaken = "Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: base64";
    let raw = message(&[(mistaken.into(), b"Total = 12 boxes, see you Monday".to_vec())]);
    let m = mail_parser::MessageParser::default().parse(&raw[..]).unwrap();
    let part = m.parts().find(|p| p.raw_body().starts_with(b"Total")).unwrap();
    assert_eq!(crate::parts::base64_before_footer(part), None, "not base64 before its \"=\"");
    // Base64 in padded pieces, one after another, is still read whole.
    let pieces = format!("{}\r\n{}", base64(b"one"), base64(b"two!"));
    let raw = message(&[(docx.into(), pieces.into_bytes())]);
    assert_eq!(attachment_data(&raw, 0).as_deref(), Some(&b"onetwo!"[..]));
    // Base64 with nothing after it, unpadded, is read as it was.
    let even: Vec<u8> = data[..300_000].to_vec();
    let raw = message(&[(docx.into(), base64(&even).into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(even), "unpadded");
}

/// #260 again: a file whose base64 has no padding (its size a multiple of three, one file in
/// three: the reporter's own log.docx is one) with a gateway's footer after it still came out
/// with the footer's letters on its end, and Word said the document was damaged. The base64 ends
/// where its lines do: a line of words isn't one of them, nor is one after the last, shorter
/// line, unless it starts another padded piece.
#[test]
fn a_footer_after_unpadded_base64_isnt_the_file() {
    let docx =
        "Content-Type: application/vnd.openxmlformats-officedocument.wordprocessingml.document; name=\"r.docx\"\r\nContent-Transfer-Encoding: base64";
    let bytes = |n: u32| -> Vec<u8> { (0..n).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect() };
    // 36,819 bytes (no padding, the last line short), and 57 × 600 (no padding, every line full).
    for data in [bytes(36_819), bytes(57 * 600)] {
        for footer in [
            "\r\n\r\n-- \r\nScanned by Gateway. Проверено антивирусом.",
            "\r\nScanned by Gateway",
            "\r\n_______________\r\nScanned\r\n",
            // An "=" in the footer.
            "\r\nScore = 5 of 5",
        ] {
            let raw = message(&[(docx.into(), format!("{}{footer}", base64(&data)).into_bytes())]);
            assert!(attachment_data(&raw, 0) == Some(data.clone()), "{} bytes, footer {footer:?}", data.len());
        }
    }
    // A word alone on its line, as long as base64 comes in, after the file's last, shorter
    // line. (After a last line as long as the others, it could be the file's own last line.)
    let data = bytes(36_819);
    let raw = message(&[(docx.into(), format!("{}\r\nConfidential\r\nFor its addressee alone.", base64(&data)).into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(data.clone()), "a word after the last line");
    // Padded, then a word alone on its line before the rest of the footer.
    let data = bytes(36_820);
    let raw = message(&[(docx.into(), format!("{}\r\nScanned\r\nby Gateway", base64(&data)).into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(data.clone()), "padded, then a word");
    // Padded pieces, one after another, then a footer: every piece is the file's.
    let data = bytes(36_821);
    let pieces = format!("{}\r\n{}\r\nScanned by Gateway", base64(&data[..1000]), base64(&data[1000..]));
    let raw = message(&[(docx.into(), pieces.into_bytes())]);
    assert!(attachment_data(&raw, 0) == Some(data.clone()), "padded pieces, then a footer");
    // A damaged line in the middle with more of the file after it isn't a footer: left to the
    // reading it had (which passes over what isn't base64).
    let lines = base64(&data);
    let mut damaged: Vec<&str> = lines.split("\r\n").collect();
    damaged.insert(10, "not base64 at all");
    let raw = message(&[(docx.into(), damaged.join("\r\n").into_bytes())]);
    let m = mail_parser::MessageParser::default().parse(&raw[..]).unwrap();
    let part = m.parts().find(|p| p.raw_body().starts_with(&lines.as_bytes()[..20])).unwrap();
    assert_eq!(crate::parts::base64_before_footer(part), None, "more of the file after the line");
}
