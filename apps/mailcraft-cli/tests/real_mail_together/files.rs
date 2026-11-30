//! Files saved byte for byte from mail on a real server on this computer (never a real account),
//! issue #260: a Word document came out damaged. Run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_FILES="127.0.0.1:31143" \
//!   cargo test -p mailcraft-cli --test real_mail_together real_files -- --ignored --nocapture
//! ```
//!
//! Dovecot (any user, password `pw`, cleartext allowed; `servers.md` in the issues skill has the
//! line), over IMAP, and over POP3 with `MAILCRAFT_REAL_FILES_POP="127.0.0.1:31110"` too. Or
//! Stalwart's IMAP with `MAILCRAFT_REAL_FILES_USER="ann@st.test <password>"`. Each message's
//! file is saved as Save As saves it (`attachment.save`) and compared with the one sent: files
//! of every size modulo three (with padding and without), base64 in lines of 76, 72 and one long
//! line, CR LF and LF alone, with a gateway's footer after the base64 ("Scanned by …", which
//! came out on the end of a file without padding) and without, and one big enough to come text
//! first (issue #24).

use super::servers::{self, App, Imap};
use serde_json::json;

/// `n` bytes no compression shrinks, as a document's pictures are.
fn file(n: u32, seed: u32) -> Vec<u8> {
    (0..n).map(|i| (i.wrapping_add(seed).wrapping_mul(2_654_435_761) >> 24) as u8).collect()
}

/// A message with a text and `data` as a `.docx`, in base64 lines of `width` (0: one line)
/// ended by `eol`, with `footer` after the base64.
fn message(subject: &str, data: &[u8], width: usize, eol: &str, footer: &str) -> Vec<u8> {
    let b64 = servers::base64(data);
    let lines: Vec<&str> =
        if width == 0 { vec![b64.as_str()] } else { b64.as_bytes().chunks(width).map(|c| std::str::from_utf8(c).unwrap()).collect() };
    let docx = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    let id = format!("{}.{}", subject.replace(' ', "-"), std::process::id());
    let text = [
        "From: Ana <ana@sender.example>".to_string(),
        "To: kim@test.example".into(),
        format!("Subject: {subject}"),
        "Date: Mon, 30 Nov 2026 10:00:00 +0300".into(),
        format!("Message-ID: <{id}@sender.example>"),
        "MIME-Version: 1.0".into(),
        "Content-Type: multipart/mixed; boundary=\"b1\"".into(),
        String::new(),
        "--b1".into(),
        "Content-Type: text/plain; charset=utf-8".into(),
        String::new(),
        "The document.".into(),
        "--b1".into(),
        format!("Content-Type: {docx}; name=\"{subject}.docx\""),
        format!("Content-Disposition: attachment; filename=\"{subject}.docx\""),
        "Content-Transfer-Encoding: base64".into(),
        String::new(),
        format!("{}{}", lines.join(eol), footer.replace("\r\n", eol)),
        "--b1--".into(),
        String::new(),
    ];
    text.join(eol).into_bytes()
}

#[test]
#[ignore = "needs a real IMAP server in MAILCRAFT_REAL_FILES"]
fn real_files_are_saved_as_they_were_sent() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_FILES") else {
        eprintln!("MAILCRAFT_REAL_FILES isn't set: skipped");
        return;
    };
    let imap = imap.trim().to_string();
    let (user, password) = match std::env::var("MAILCRAFT_REAL_FILES_USER") {
        Ok(v) => {
            let (u, p) = v.trim().split_once(' ').expect("\"user password\"");
            (u.to_string(), p.to_string())
        }
        Err(_) => (format!("kim{}", std::process::id()), "pw".to_string()),
    };
    let footer = "\r\n\r\n-- \r\nScanned by Gateway. Проверено антивирусом.\r\n";
    let mut sent: Vec<(String, Vec<u8>)> = Vec::new();
    let mut raws = Vec::new();
    // Sizes 0, 2 and 1 modulo three, every line full, and the reporter's log.docx's size.
    for (n, size) in [(1, 36_819), (2, 36_820), (3, 36_821), (4, 57 * 600), (5, 14_382)] {
        let data = file(size, n);
        for (style, width, eol, after) in
            [("plain", 76, "\r\n", ""), ("footer", 76, "\r\n", footer), ("lf footer", 72, "\n", footer), ("one line footer", 0, "\r\n", footer)]
        {
            let subject = format!("File {n} {style}");
            raws.push(message(&subject, &data, width, eol, after));
            sent.push((subject, data.clone()));
        }
    }
    let big = file(700_001, 9);
    raws.push(message("File big footer", &big, 76, "\r\n", footer));
    sent.push(("File big footer".into(), big));

    let mut server = Imap::connect(&imap, &user, &password);
    for raw in &raws {
        server.append("INBOX", "", raw);
    }
    let mut app = App::open("files", &password);
    let smtp = format!("{}:1", imap.rsplit_once(':').unwrap().0);
    let mut more = json!({"email": "kim@test.example", "username": user, "name": "Kim", "password": password});
    if let Ok(pop) = std::env::var("MAILCRAFT_REAL_FILES_POP") {
        let (h, p) = pop.trim().rsplit_once(':').unwrap();
        more["pop"] = json!(true);
        more["popHost"] = json!(h);
        more["popPort"] = json!(p.parse::<u16>().unwrap());
        more["popSecurity"] = json!("none");
    }
    let a = app.add_plain(&imap, &smtp, more);
    let n = sent.len();
    app.pump(300, "the Inbox", |s, _| s.folder_state(&a, "INBOX").messages.len() >= n);
    let out = app.dir.join("saved");
    std::fs::create_dir_all(&out).unwrap();
    let mut different = Vec::new();
    for (subject, data) in &sent {
        let key = app.key(&a, "INBOX", subject);
        app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        app.pump(300, "the message read", |s, _| s.reading.as_ref().is_some_and(|r| r.parsed.is_some() && !r.text_first));
        let parsed = app.s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
        let doc = parsed.attachments.iter().find(|f| f.name.ends_with(".docx")).unwrap_or_else(|| panic!("{subject}: no document"));
        let path = out.join(format!("{subject}.docx"));
        app.s.run("attachment.save", &json!({"index": doc.index, "path": path.to_string_lossy()})).unwrap();
        let saved = std::fs::read(&path).unwrap();
        eprintln!("{subject}: {} bytes saved, {} sent", saved.len(), data.len());
        if saved != *data {
            different.push(subject.clone());
        }
    }
    assert!(different.is_empty(), "saved changed: {different:?}");
}
