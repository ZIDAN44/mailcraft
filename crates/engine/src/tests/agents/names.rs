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
    let raw = "From: Kai <kai@archive.example>\r\nSubject: Flowed\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; format=flowed; delsp=yes\r\n\r\nOne para \r\ngraph.\r\n";
    file_whole(&mut s, key, raw.as_bytes());
    assert_eq!(found(&mut s, "paragraph"), ["Flowed"]);
}

/// Every file's name is read, however many there are.
#[test]
fn search_reads_every_files_name() {
    let mut s = sample_session("agents-names-many");
    let files: Vec<String> = (0..1_100).map(|i| format!("page{i}.pdf")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let key = next_key(&s, "sample", "INBOX");
    file_whole(&mut s, key, &mail("Many", "All of them.", &files));
    assert_eq!(found(&mut s, "attachment:page1099"), ["Many"]);
    assert!(found(&mut s, "attachment:page0 -attachment:page1099").is_empty());
}
