use proptest::prelude::*;

use super::*;
use crate::{attachment_data, index_doc, parse};

/// `data` written with uuencode as `uuencode` writes it: lines of 45 bytes, `` ` `` for 0, a
/// line of no bytes and `end`.
fn encoded(name: &str, data: &[u8]) -> String {
    let ch = |v: u8| if v == 0 { '`' } else { char::from(v + 0x20) };
    let mut out = format!("begin 644 {name}\n");
    for line in data.chunks(45) {
        out.push(ch(u8::try_from(line.len()).unwrap_or(0)));
        for g in line.chunks(3) {
            let [a, b, c] = [g.first().copied().unwrap_or(0), g.get(1).copied().unwrap_or(0), g.get(2).copied().unwrap_or(0)];
            for v in [a >> 2, ((a << 4) | (b >> 4)) & 0x3F, ((b << 2) | (c >> 6)) & 0x3F, c & 0x3F] {
                out.push(ch(v));
            }
        }
        out.push('\n');
    }
    out.push_str("`\nend\n");
    out
}

/// A plain text message whose text is `body`.
fn message(body: &str) -> Vec<u8> {
    format!("From: a@example.com\r\nTo: b@example.com\r\nSubject: Files\r\nMIME-Version: 1.0\r\nContent-Type: text/plain\r\n\r\n{body}").into_bytes()
}

#[test]
fn a_file_is_read_from_its_lines() {
    let text = "Here it is:\n\nbegin 644 cat.txt\n#0V%T\n`\nend\nBye\n";
    assert_eq!(files(text), vec![UuFile { name: "cat.txt".into(), data: b"Cat".to_vec() }]);
    assert_eq!(without(text), "Here it is:\n\nBye\n");
}

#[test]
fn a_file_is_listed_and_its_lines_are_not_shown() {
    let data: Vec<u8> = (0..=255u8).cycle().take(1000).collect();
    let raw = message(&format!("The report, as asked.\r\n\r\n{}\r\nRegards\r\n", encoded("report.bin", &data).replace('\n', "\r\n")));
    let p = parse(&raw).unwrap();
    let names: Vec<&str> = p.attachments.iter().map(|a| a.name.as_str()).collect();
    assert_eq!(names, ["report.bin"]);
    assert_eq!(p.attachments.first().map(|a| (a.size, a.inline)), Some((1000, false)));
    assert_eq!(attachment_data(&raw, 0), Some(data));
    assert!(!p.text.contains("begin 644"), "{}", p.text);
    assert!(p.text.contains("The report, as asked.") && p.text.contains("Regards"), "{}", p.text);
    // The paperclip, its preview, and search's count and names agree.
    let key = mailcraft_model::MessageKey::default();
    let s = crate::summary_from_full(&raw, key, mailcraft_model::Flags::default(), 0, 0);
    assert!(s.has_attachments);
    assert!(!s.preview.contains("begin"), "{}", s.preview);
    let doc = index_doc(&raw);
    assert_eq!((doc.files, doc.names), (1, vec!["report.bin".to_string()]));
    assert!(!doc.text.contains("begin 644"), "{}", doc.text);
}

#[test]
fn files_come_after_the_mime_parts_own() {
    let raw = "From: a@example.com\r\nSubject: x\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"B\"\r\n\r\n\
               --B\r\nContent-Type: text/plain\r\n\r\nbegin 644 cat.txt\r\n#0V%T\r\n`\r\nend\r\n\r\n\
               --B\r\nContent-Type: application/pdf\r\nContent-Disposition: attachment; filename=\"a.pdf\"\r\n\r\n%PDF-1.4\r\n--B--\r\n";
    let p = parse(raw.as_bytes()).unwrap();
    let listed: Vec<(usize, &str)> = p.attachments.iter().map(|a| (a.index, a.name.as_str())).collect();
    assert_eq!(listed, [(0, "a.pdf"), (1, "cat.txt")]);
    assert_eq!(attachment_data(raw.as_bytes(), 1), Some(b"Cat".to_vec()));
}

#[test]
fn text_that_only_looks_like_one_stays_text() {
    for text in [
        // Words, not a block.
        "We begin 644 days from now.\nend\n",
        // No end.
        "begin 644 a.txt\n#0V%T\n`\n",
        // A line between that isn't uuencode (lower case is past its range).
        "begin 644 a.txt\n#0V%T\nhello there\n`\nend\n",
        // Nothing between begin and end.
        "begin 644 a.txt\nend\n",
        // Not a mode.
        "begin 6x4 a.txt\n#0V%T\n`\nend\n",
        // No name.
        "begin 644 \n#0V%T\n`\nend\n",
        // A line saying it holds more than a line can (`M` is 45 bytes, the most).
        "begin 644 a.txt\nN\nend\n",
        // A control character, under uuencode's range (the fuzzer's: its value was worked out
        // all the same, and the subtraction overflowed).
        "begin 644 cat`\n\u{e}b\n#0V%T\n`\nend\n",
    ] {
        assert!(files(text).is_empty(), "{text:?}");
        assert_eq!(without(text), text);
    }
}

#[test]
fn trailing_spaces_taken_off_on_the_way_are_read_as_nothing() {
    // `uuencode` writes 0 as a space in old versions: a mail program that drops trailing spaces
    // leaves the line short and the last line of no bytes empty.
    let text = "begin 644 two.bin\n\"0\n \nend\n";
    assert_eq!(files(text), vec![UuFile { name: "two.bin".into(), data: vec![0x40, 0] }]);
    assert_eq!(files("begin 644 two.bin\n\"0\n\nend\n").len(), 1);
}

#[test]
fn a_name_with_folders_is_kept_to_its_last_part() {
    let raw = message("begin 644 ../../etc/passwd\r\n#0V%T\r\n`\r\nend\r\n");
    let p = parse(&raw).unwrap();
    assert_eq!(p.attachments.first().map(|a| a.name.as_str()), Some("passwd"));
}

#[test]
fn files_read_from_one_text_are_capped() {
    let one = "begin 644 a.txt\n#0V%T\n`\nend\n";
    let text = one.repeat(MAX_FILES + 10);
    assert_eq!(files(&text).len(), MAX_FILES);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(500))]

    /// Whatever file is written into the text comes back as it was, the text around it as it was.
    #[test]
    fn a_file_comes_back_whole(data in proptest::collection::vec(any::<u8>(), 0..400), before in "[a-z ]{0,30}", after in "[a-z ]{0,30}") {
        let text = format!("{before}\n{}{after}\n", encoded("f.bin", &data));
        prop_assert_eq!(files(&text), vec![UuFile { name: "f.bin".into(), data }]);
        prop_assert_eq!(without(&text).into_owned(), format!("{before}\n{after}\n"));
    }

    /// Any text: never a panic, and what's taken out is what was found.
    #[test]
    fn any_text_is_read(text in "(begin 644 x\n|end\n|[ -`]{0,62}\n|[\\x00-\\x7f]{0,8}\n|[a-z]{0,5}\n){0,12}") {
        let found = blocks(&text);
        let kept = without(&text);
        let taken: usize = found.iter().map(|(r, _)| r.len()).sum();
        prop_assert_eq!(kept.len() + taken, text.len());
    }
}
