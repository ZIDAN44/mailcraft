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

/// The index cuts a message's text at a million characters; agents' search reads past it.
#[test]
fn search_reads_a_message_longer_than_the_index_keeps() {
    let mut s = sample_session("agents-names-long");
    let key = next_key(&s, "sample", "INBOX");
    let body = format!("{}deadlock", "filler ".repeat(200_000));
    file_whole(&mut s, key, format!("From: Kai <kai@archive.example>\r\nSubject: Log\r\n\r\n{body}\r\n").as_bytes());
    assert_eq!(found(&mut s, "deadlock"), ["Log"]);
    assert_eq!(found(&mut s, "deadlock -absent"), ["Log"]);
    assert!(found(&mut s, "deadlock attachment:filler").is_empty());
}
