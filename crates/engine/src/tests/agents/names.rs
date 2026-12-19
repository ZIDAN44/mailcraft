//! What agents' search reads of a message besides its body: its files' names, as the search box does.

use super::*;

/// `body` to Riley with `files` attached (empty files, named so).
fn mail(subject: &str, body: &str, files: &[&str]) -> Vec<u8> {
    let d = mailcraft_mime::Draft {
        to: vec![mailcraft_model::EmailAddress::new("Riley", "riley@studio.example")],
        subject: subject.into(),
        body: body.into(),
        attachments: files
            .iter()
            .map(|n| mailcraft_mime::OutAttachment {
                name: (*n).into(),
                mime: "application/pdf".into(),
                data: b"%PDF-1.4".to_vec(),
                ..Default::default()
            })
            .collect(),
        ..Default::default()
    };
    mailcraft_mime::build(&d, &mailcraft_model::EmailAddress::new("Kai", "kai@archive.example"), NOW, &format!("<{subject}@archive.example>"))
        .unwrap()
}

/// The subjects `search_mail` finds for `query`.
fn found(s: &mut Session, query: &str) -> Vec<String> {
    let r = s.agent_read("search_mail", &json!({"query": query})).unwrap();
    let mut subjects: Vec<String> = r["messages"].as_array().unwrap().iter().map(|m| m["subject"].as_str().unwrap().to_string()).collect();
    subjects.sort();
    subjects
}

#[test]
fn search_reads_the_files_names() {
    let mut s = sample_session("agents-names");
    for (subject, body, files) in [
        ("Named", "Here is the paperwork.", &["invoice-0042.pdf", "ledger.pdf"][..]),
        ("Mentioned", "The invoice is late, please check.", &[][..]),
        ("Other file", "Here is the paperwork.", &["scan.pdf"][..]),
    ] {
        let key = next_key(&s, "sample", "INBOX");
        file_whole(&mut s, key, &mail(subject, body, files));
    }
    // By a file's name, and not by the word in a body alone.
    assert_eq!(found(&mut s, "attachment:invoice"), ["Named"]);
    // A word anywhere finds a name too.
    assert_eq!(found(&mut s, "ledger"), ["Named"]);
    assert_eq!(found(&mut s, "invoice"), ["Mentioned", "Named"]);
    // What the body says is still found.
    assert_eq!(found(&mut s, "paperwork"), ["Named", "Other file"]);
    assert_eq!(found(&mut s, "paperwork -attachment:invoice"), ["Other file"]);
}

/// Lines their sender wrapped softly are read joined.
#[test]
fn search_reads_flowed_text() {
    let mut s = sample_session("agents-names-flowed");
    let key = next_key(&s, "sample", "INBOX");
    // Past the text the list shows, which is searched too.
    let before = "Some words.\r\n".repeat(100);
    let raw = format!(
        "From: Kai <kai@archive.example>\r\nSubject: Flowed\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; format=flowed; delsp=yes\r\n\r\n{before}One para \r\ngraph.\r\n"
    );
    file_whole(&mut s, key, raw.as_bytes());
    assert_eq!(found(&mut s, "paragraph"), ["Flowed"]);
    assert!(found(&mut s, "graph").is_empty(), "nor the half of a word");
}

/// Of a message with more files than the index reads, a name not read isn't taken for missing.
#[test]
fn search_knows_it_hasnt_read_every_name() {
    let mut s = sample_session("agents-names-many");
    let files: Vec<String> = (0..1_100).map(|i| format!("page{i}.pdf")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let key = next_key(&s, "sample", "INBOX");
    file_whole(&mut s, key, &mail("Many", "All of them.", &files));
    assert_eq!(found(&mut s, "attachment:page0"), ["Many"]);
    assert!(found(&mut s, "attachment:page0 -attachment:page1099").is_empty());
    assert_eq!(found(&mut s, "attachment:page0 -body:absent"), ["Many"], "its text is read whole");
}

/// A message of these parts, each with its own headers.
fn of_parts(subject: &str, parts: &[&str]) -> Vec<u8> {
    let parts: String = parts.iter().map(|p| format!("--b\r\n{p}\r\n")).collect();
    format!("From: Kai <kai@archive.example>\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=\"b\"\r\n\r\n{parts}--b--\r\n")
        .into_bytes()
}

/// A forwarded message's files and words are found, as the search box finds them; so is a picture
/// attached that the text doesn't show. One it shows isn't a file, and a file with no name has
/// none made up for it.
#[test]
fn search_reads_the_names_the_search_box_knows() {
    const TEXT: &str = "Content-Type: text/plain\r\n\r\nSee below.";
    const LOGO: &str = "Content-Type: image/png; name=\"logo.png\"\r\nContent-ID: <logo>\r\nContent-Disposition: inline\r\n\r\nx";
    let forwarded = "Content-Type: message/rfc822\r\n\r\nFrom: Ana <ana@archive.example>\r\nSubject: Last quarter\r\nMIME-Version: 1.0\r\n\
                     Content-Type: multipart/mixed; boundary=\"in\"\r\n\r\n--in\r\nContent-Type: text/plain\r\n\r\nReconciled.\r\n--in\r\n\
                     Content-Type: application/pdf; name=\"invoice.pdf\"\r\nContent-Disposition: attachment\r\n\r\nx\r\n--in--";
    let mut s = sample_session("agents-names-box");
    for (subject, parts) in [
        ("Forwarded", [TEXT, forwarded]),
        ("Nameless", [TEXT, "Content-Type: application/pdf\r\nContent-Disposition: attachment\r\n\r\nx"]),
        ("Shown", ["Content-Type: text/html\r\n\r\n<img src=\"cid:logo\">", LOGO]),
        ("Not shown", ["Content-Type: text/html\r\n\r\n<p>Hi</p>", LOGO]),
    ] {
        let key = next_key(&s, "sample", "INBOX");
        file_whole(&mut s, key, &of_parts(subject, &parts));
    }
    assert_eq!(found(&mut s, "attachment:invoice"), ["Forwarded"]);
    assert_eq!(found(&mut s, "reconciled"), ["Forwarded"]);
    assert_eq!(found(&mut s, "attachment:logo"), ["Not shown"]);
    assert!(found(&mut s, "attachment:attachment").is_empty(), "no name made up");
}

/// A phrase is words the message has in a row, not its last one and its first.
#[test]
fn search_reads_a_text_once() {
    let mut s = sample_session("agents-names-once");
    let key = next_key(&s, "sample", "INBOX");
    file_whole(&mut s, key, &mail("Once", "Reconciled figures", &[]));
    assert_eq!(found(&mut s, "\"reconciled figures\""), ["Once"]);
    assert!(found(&mut s, "\"figures reconciled\"").is_empty());
}

/// A message longer than the index keeps is read whole, whatever files it has. Of one attached to
/// it, what's past that isn't known, so leaving out a word doesn't list it.
#[test]
fn search_reads_past_what_the_index_keeps() {
    const FILE: &str = "Content-Type: application/pdf; name=\"scan.pdf\"\r\nContent-Disposition: attachment\r\n\r\nx";
    let mut s = sample_session("agents-names-long");
    let long = format!("Reconciled {}needle", "word ".repeat(210_000));
    let text = format!("Content-Type: text/plain\r\n\r\n{long}");
    let forwarded = format!("Content-Type: message/rfc822\r\n\r\nFrom: Ana <ana@archive.example>\r\nSubject: Figures\r\n\r\n{long}");
    let digest = format!("Content-Type: multipart/digest; boundary=\"d\"\r\n\r\n--d\r\n\r\nFrom: ana@archive.example\r\n\r\n{long}\r\n--d--");
    const NOTE: &str = "Content-Type: text/plain\r\n\r\nSee below.";
    for (subject, parts) in
        [("Long", [text.as_str(), FILE]), ("Long one attached", [NOTE, forwarded.as_str()]), ("Long one in a digest", [NOTE, digest.as_str()])]
    {
        let key = next_key(&s, "sample", "INBOX");
        file_whole(&mut s, key, &of_parts(subject, &parts));
    }
    assert_eq!(found(&mut s, "needle"), ["Long"]);
    assert_eq!(found(&mut s, "reconciled -needle"), [""; 0]);
    assert_eq!(found(&mut s, "reconciled -absent"), ["Long"]);
    assert_eq!(found(&mut s, "attachment:scan -absent"), ["Long"]);
    assert!(found(&mut s, "\"needle reconciled\"").is_empty());
}
