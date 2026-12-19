//! A message's text first on Microsoft 365 (issue #24): its body and its files' list, before the
//! files themselves; a picture the body shows keeps its `contentId` where the server gives it.

use super::*;

/// Issue #24: a message with files comes as its text first (its files named and sized, no
/// bytes), then whole, downloaded on the account's second connection.
#[test]
fn a_message_with_files_comes_as_its_text_first() {
    text_first_comes(Data::default(), "graph-text-first");
}

/// Found in use: Graph refuses a file's `contentId` asked of every attachment (HTTP 400), and no
/// message came as its text first. A server that refuses it asked by the file's type too gives
/// the text first without it.
#[test]
fn a_server_refusing_a_files_content_id_still_gives_the_text_first() {
    text_first_comes(Data { no_cast_select: true, ..Data::default() }, "graph-text-first-no-cast");
}

/// A server that refuses a file's `contentId` asked by its type is asked once: the next
/// message's text comes with one request, where each was asked twice.
#[test]
fn a_content_id_refused_is_not_asked_again() {
    let mut d = Data { no_cast_select: true, ..Data::default() };
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let ids: Vec<String> = (1..=2)
        .map(|n| {
            let raw = format!(
                "From: Sam <sam@contoso.example>\r\nSubject: Files {n}\r\nMessage-ID: <files{n}@x>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nHello {n}\r\n--b\r\nContent-Type: application/pdf; name=a.pdf\r\nContent-Disposition: attachment; filename=a.pdf\r\n\r\nPDF\r\n--b--\r\n"
            );
            d.deliver(&inbox, raw.as_bytes(), false, "2024-05-06T10:00:00Z")
        })
        .collect();
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    for id in &ids {
        assert!(c.download_text(id).unwrap().is_some_and(|t| String::from_utf8_lossy(&t).contains("Hello")));
    }
    let asked = server.data.lock().unwrap().calls.iter().filter(|c| c.contains("expand=attachments")).count();
    assert_eq!(asked, 3, "twice for the first, once for the next");
}

/// Found in review: a picture the body shows comes as one with its text first, its `contentId`
/// asked by the file's type; from a server that refuses that, as a file, till the whole message.
#[test]
fn a_picture_the_body_shows_comes_inline_with_the_text_first() {
    let shown = |refused: bool| {
        let mut d = Data { no_cast_select: refused, ..Data::default() };
        let inbox = d.folder("Inbox", None, Some("inbox"));
        let raw = "From: Sam <sam@contoso.example>\r\nSubject: Logo\r\nMessage-ID: <logo@x>\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n<p>Hi</p><img src=\"cid:logo-1@contoso.example\">\r\n--b\r\nContent-Type: image/png; name=logo.png\r\nContent-Disposition: inline; filename=logo.png\r\nContent-ID: <logo-1@contoso.example>\r\nContent-Transfer-Encoding: base64\r\n\r\niVBORw0KGgo=\r\n--b--\r\n";
        let id = d.deliver(&inbox, raw.as_bytes(), false, "2024-05-06T10:00:00Z");
        let server = serve(d);
        let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
        let text = String::from_utf8(c.download_text(&id).unwrap().unwrap()).unwrap();
        let first = server.data.lock().unwrap().calls.iter().find(|c| c.contains("expand=attachments")).cloned().unwrap_or_default();
        assert!(first.contains("microsoft.graph.fileAttachment/contentId"), "{first}");
        text.contains("Content-ID: <logo-1@contoso.example>")
    };
    assert!(shown(false), "the picture with its Content-ID");
    assert!(!shown(true), "refused: a file till the whole message comes");
}

fn text_first_comes(mut d: Data, name: &str) {
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let big = "A".repeat(3 << 20);
    let raw = format!(
        "From: Sam <sam@contoso.example>\r\nTo: me@contoso.example\r\nSubject: Rushes\r\nMessage-ID: <r1@x>\r\nMIME-Version: 1.0\r\n\
         Content-Type: multipart/mixed; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/plain\r\n\r\nThe notes, to read now.\r\n\
         --B\r\nContent-Type: video/quicktime; name=\"reel.mov\"\r\nContent-Disposition: attachment; filename=\"reel.mov\"\r\n\r\n{big}\r\n--B--\r\n"
    );
    d.deliver(&inbox, raw.as_bytes(), false, "2024-05-06T10:00:00Z");
    let server = serve(d);
    let store = crate::fake::store(name);
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    let account = account("a1", &server.base);
    pool.submit(Job::Start { account, password: Some(Secret(TOKEN.into())) });
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    let st = store.load_folder("a1", "INBOX").unwrap();
    let m = st.messages.first().unwrap();
    assert!(m.has_attachments && !store.has_body(&m.key), "not downloaded ahead");
    let key = m.key.clone();
    pool.submit(Job::FetchBody { key: key.clone() });
    let seen = until(&pool, "the whole of it", |e| matches!(e, Event::Body { key: k, raw } if *k == key && !mailcraft_mime::is_text_first(raw)));
    let first = seen.iter().find_map(|e| match e {
        Event::Body { key: k, raw } if *k == key => Some(raw.clone()),
        _ => None,
    });
    let first = first.unwrap();
    assert!(mailcraft_mime::is_text_first(&first), "its text first");
    let p = mailcraft_mime::parse(&first).unwrap();
    assert!(p.text.contains("The notes, to read now."), "{}", p.text);
    assert_eq!(p.attachments.iter().map(|a| (a.name.as_str(), a.size)).collect::<Vec<_>>(), [("reel.mov", big.len())]);
    assert!(first.len() < 4096, "no bytes of the file: {}", first.len());
    assert!(store.has_body(&key), "the whole of it kept");
    let calls = server.data.lock().unwrap().calls.clone();
    assert!(calls.iter().any(|c| c.contains("$expand=attachments")) && calls.iter().any(|c| c.ends_with("$value")), "{calls:?}");
}
