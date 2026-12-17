//! Engine tests: what the system hands MailCraft as its mail app, `mailto:` links and the
//! `.eml`, `.ics` and `.vcf` files a user opens with it.

use super::*;

/// A scratch folder for one test, emptied when the test is over (pass or fail).
struct TempFolder(std::path::PathBuf);

impl TempFolder {
    fn new(label: &str) -> TempFolder {
        let folder = std::env::temp_dir().join(format!("mailcraft-open-{}-{label}", std::process::id()));
        if folder.exists() {
            std::fs::remove_dir_all(&folder).unwrap();
        }
        std::fs::create_dir_all(&folder).unwrap();
        TempFolder(folder)
    }

    /// Writes `contents` to `file_name` in the folder, and hands back where it went.
    fn put(&self, file_name: &str, contents: &[u8]) -> std::path::PathBuf {
        let at = self.0.join(file_name);
        std::fs::write(&at, contents).unwrap();
        at
    }
}

impl Drop for TempFolder {
    fn drop(&mut self) {
        // Leftovers in the temporary folder are harmless; a failed clean-up isn't a failed test.
        std::fs::remove_dir_all(&self.0).ok();
    }
}

/// Runs `file.open` on `path`.
fn open_path(s: &mut Session, path: &std::path::Path) -> Result<Value, CmdError> {
    s.run("file.open", &json!({ "path": path.display().to_string() }))
}

#[test]
fn a_mailto_link_starts_a_message_and_attaches_nothing() {
    let mut s = sample_session("mailto");
    let link = "mailto:lee@greenhouse.example?subject=Seed%20order&cc=mo@farm.example&body=Dear%20Lee%2C%0D%0Athanks&bcc=ned@farm.example&attach=%2Fetc%2Fpasswd";
    let r = s.run("mail.mailto", &json!({ "url": link })).unwrap();
    let draft = s.compose.as_ref().unwrap();
    assert_eq!(r["compose"], draft.id);
    assert_eq!(draft.to, "lee@greenhouse.example");
    assert_eq!(draft.cc, "mo@farm.example");
    assert_eq!(draft.bcc, "ned@farm.example");
    assert_eq!(draft.subject, "Seed order");
    assert!(draft.body.starts_with("Dear Lee,\nthanks"), "{:?}", draft.body);
    assert!(draft.show_bcc, "the copy lines are shown when the link fills them");
    assert!(draft.attachments.is_empty(), "`attach=` in a link is ignored");

    for bad in [json!({ "url": "ftp://farm.example/seeds" }), json!({})] {
        assert!(s.run("mail.mailto", &bad).is_err(), "{bad}");
    }
    let sending = s.take_jobs().into_iter().filter(|j| matches!(j, Job::Send { .. })).count();
    assert_eq!(sending, 0, "the draft waits for the user");
}

#[test]
fn a_message_file_is_shown() {
    let mut s = sample_session("open-eml");
    let scratch = TempFolder::new("eml");
    let source = concat!(
        "Date: Sat, 7 Nov 2026 14:15:00 +0100\r\n",
        "Subject: Greenhouse keys\r\n",
        "From: Lee Park <lee@greenhouse.example>\r\n",
        "To: pat@studio.example\r\n",
        "\r\n",
        "Under the blue pot.\r\n",
    );
    let path = scratch.put("Greenhouse keys.eml", source.as_bytes());
    let shown = open_path(&mut s, &path).unwrap();
    assert_eq!(shown["kind"], "message");
    assert_eq!(shown["name"], "Greenhouse keys.eml");
    assert_eq!(shown["subject"], "Greenhouse keys");
    assert!(shown["from"].as_str().unwrap().contains("lee@greenhouse.example"), "{shown}");
    assert!(shown["text"].as_str().unwrap().contains("blue pot"), "{shown}");

    // Not there, a folder, or nothing at all: each is an error, not a crash.
    assert!(open_path(&mut s, &path.with_file_name("gone.eml")).is_err());
    assert!(open_path(&mut s, &scratch.0).is_err());
    assert!(s.run("file.open", &json!({ "path": "   " })).is_err());
}

#[test]
fn calendar_and_contacts_files_are_added() {
    let mut s = sample_session("open-pim");
    let scratch = TempFolder::new("pim");
    let calendar = [
        "BEGIN:VCALENDAR",
        "VERSION:2.0",
        "BEGIN:VEVENT",
        "UID:harvest@farm.example",
        "SUMMARY:Harvest day",
        "DTSTART:20261112T120000Z",
        "DTEND:20261112T150000Z",
        "END:VEVENT",
        // An event with nothing but a start is passed over and counted.
        "BEGIN:VEVENT",
        "UID:bare@farm.example",
        "DTSTART:20261113T120000Z",
        "END:VEVENT",
        "END:VCALENDAR",
        "",
    ]
    .join("\r\n");
    // The extension is matched whatever its case.
    let added = open_path(&mut s, &scratch.put("harvest.Ics", calendar.as_bytes())).unwrap();
    assert_eq!(added["kind"], "calendar", "{added}");
    assert_eq!((added["added"].as_u64(), added["skipped"].as_u64()), (Some(1), Some(1)), "{added}");
    assert!(s.find_event("harvest@farm.example").is_some());
    let on_screen = s.run("calendar.goto", &json!({})).unwrap();
    assert_eq!(on_screen["date"], "2026-11-12", "the calendar moves to the first added event");

    let cards = [
        "BEGIN:VCARD",
        "VERSION:3.0",
        "FN:Mo Ortiz",
        "EMAIL:mo@farm.example",
        "END:VCARD",
        "BEGIN:VCARD",
        "VERSION:3.0",
        "FN:Nobody",
        "EMAIL:no at sign here",
        "END:VCARD",
        "",
    ]
    .join("\r\n");
    // A name that says nothing: the first line tells what the file is.
    let added = open_path(&mut s, &scratch.put("export.dat", cards.as_bytes())).unwrap();
    assert_eq!(added["kind"], "contacts", "{added}");
    assert_eq!((added["added"].as_u64(), added["skipped"].as_u64()), (Some(1), Some(1)), "{added}");
    assert!(s.people("Ortiz").iter().any(|p| p.card.display() == "Mo Ortiz"));
}

/// With no account there's nowhere to put them: said, not crashed.
#[test]
fn without_an_account_nothing_is_added() {
    let mut s = Session::open(None, mailcraft_model::dates::Clock::new(NOW, 0));
    let scratch = TempFolder::new("no-account");
    let card = scratch.put("one.vcf", b"BEGIN:VCARD\r\nFN:Solo\r\nEND:VCARD\r\n");
    assert!(matches!(open_path(&mut s, &card), Err(CmdError::Disabled(_))));
    let link = s.run("mail.mailto", &json!({ "url": "mailto:solo@farm.example" }));
    assert!(matches!(link, Err(CmdError::Disabled(_))));
}

/// Issue #38: message files dropped on the window go into the folder open, filed by the network
/// layer, which says how many went in; anything but a folder open (All Inboxes), or no files,
/// is refused. An Outlook `.msg` opened with MailCraft is read by the network layer and shown
/// when it comes.
#[test]
fn message_files_go_into_the_folder_open_and_a_msg_is_shown_when_read() {
    let mut s = sample_session("message-files");
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    let r = s.run("file.addToFolder", &json!({"paths": ["C:/mail/Quarterly figures.msg", "  ", "C:/mail/hello.eml"]})).unwrap();
    assert_eq!((r["folder"].as_str(), r["files"].as_u64()), (Some("INBOX"), Some(2)));
    let jobs = s.take_jobs();
    assert!(
        jobs.iter()
            .any(|j| matches!(j, Job::FileMessages { account, folder, paths } if account == "sample" && folder == "INBOX" && paths.len() == 2)),
        "{jobs:?}"
    );
    assert!(s.run("file.addToFolder", &json!({"paths": []})).is_err());
    assert!(s.run("file.addToFolder", &json!({"paths": ["a.msg"], "folder": "Nowhere"})).is_err());
    s.run("folder.unified", &json!({"role": "inbox"})).unwrap();
    assert!(s.run("file.addToFolder", &json!({"paths": ["a.msg"]})).is_err(), "no one folder open");
    s.apply(Event::MessagesFiled {
        account: "sample".into(),
        folder: "INBOX".into(),
        added: 1,
        failed: vec![("hello.eml".into(), "not a message".into())],
    });
    assert_eq!(s.take_filed().iter().map(|f| (f.added, f.failed.len())).collect::<Vec<_>>(), [(1, 1)]);
    assert!(s.take_filed().is_empty());
    assert!(crate::cmd::is_message_file("x.MSG") && crate::cmd::is_message_file("y.eml") && !crate::cmd::is_message_file("z.pdf"));

    // A .msg opened: read elsewhere, then shown.
    let t = TempFolder::new("msg");
    let at = t.put("Quarterly figures.msg", &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]);
    let r = open_path(&mut s, &at).unwrap();
    assert_eq!(r["kind"], "reading");
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::ReadMessageFile { path } if path.ends_with("Quarterly figures.msg"))));
    let raw = b"From: Sam <sam@studio.test>\r\nTo: me@studio.test\r\nSubject: Quarterly figures\r\n\r\nHello.\r\n".to_vec();
    s.apply(Event::MessageFileRead { path: at.display().to_string(), raw: Ok(raw) });
    let shown = s.opened_file.take().unwrap().unwrap();
    assert_eq!(
        (shown["kind"].as_str(), shown["subject"].as_str(), shown["name"].as_str()),
        (Some("message"), Some("Quarterly figures"), Some("Quarterly figures.msg"))
    );
    // In a message window of its own, as one opened from a folder is (issue #56).
    let key = shown["key"].as_str().and_then(mailcraft_model::MessageKey::from_id).unwrap();
    assert_eq!(s.opened_file_name(&key), Some("Quarterly figures.msg"));
    assert!(s.windows.iter().any(|w| w.key == key && w.parsed.as_ref().is_some_and(|p| p.text.contains("Hello."))));
    s.apply(Event::MessageFileRead { path: at.display().to_string(), raw: Err("the file is damaged".into()) });
    assert!(s.opened_file.take().unwrap().is_err());
}

/// A file opened is told by its first bytes whatever its size: an Outlook message file over
/// 16 MB without its extension goes to be read as one (it was taken for a plain message), and a
/// calendar that big is refused as too big (it was read as a message). One that isn't there is
/// refused at once, even with a `.msg` name.
#[test]
fn big_files_opened_are_told_by_their_first_bytes() {
    let mut s = sample_session("open-big");
    let t = TempFolder::new("big");
    let big = |name: &str, head: &[u8]| {
        let at = t.put(name, head);
        std::fs::OpenOptions::new().write(true).open(&at).unwrap().set_len(17 << 20).unwrap();
        at
    };
    let outlook = big("figures", &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1, 0, 0]);
    let r = open_path(&mut s, &outlook);
    assert_eq!(r.as_ref().ok().map(|r| r["kind"].clone()), Some(json!("reading")), "{r:?}");
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::ReadMessageFile { path } if path.ends_with("figures"))));
    let calendar = big("plans", b"BEGIN:VCALENDAR\r\nVERSION:2.0\r\n");
    let r = open_path(&mut s, &calendar);
    assert!(matches!(&r, Err(CmdError::Params(m)) if m.ends_with("is too big")), "{r:?}");
    assert!(open_path(&mut s, &t.0.join("gone.msg")).is_err());
    assert!(s.take_jobs().is_empty());
}

/// Issue #56: a message file opens in a message window of its own, as one double-clicked in a
/// folder does, in no account and no folder. Who else it went to, what's attached and where its
/// links really go are shown; nothing in it reaches the web until its pictures are asked for,
/// even from a sender whose pictures always load; and once its window closes, nothing of it is
/// kept.
#[test]
fn a_message_file_opens_in_a_window_of_its_own_and_leaves_no_trace() {
    let mut s = sample_session("open-window");
    let scratch = TempFolder::new("window");
    let source = concat!(
        "From: Billing <billing@paypa1.example>\r\n",
        "To: Ana <ana@x.example>\r\n",
        "Cc: Ben <ben@x.example>\r\n",
        "Subject: Invoice\r\n",
        "MIME-Version: 1.0\r\n",
        "Content-Type: multipart/mixed; boundary=b\r\n\r\n",
        "--b\r\nContent-Type: text/html\r\n\r\n",
        "<p>Dear <b>customer</b>, <a href=\"https://evil.example/login\">https://bank.example/<b>login</b></a>",
        " or <a href=\"https://bank.example/help/\">bank.example/help</a>, <a href=\"https://shop.example/t\">Track package</a></p><img src=\"https://t.example/o.gif\" width=300 alt=\"logo\">\r\n",
        "--b\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=update.exe\r\n\r\nMZ\r\n--b--\r\n",
    );
    let path = scratch.put("inspect me.eml", source.as_bytes());
    let messages = s.list.len();
    let reading = s.reading.as_ref().map(|r| r.key.clone());
    s.prefs.trusted_senders.insert("billing@paypa1.example".into());
    s.take_jobs();

    let shown = open_path(&mut s, &path).unwrap();
    let key = shown["key"].as_str().and_then(mailcraft_model::MessageKey::from_id).unwrap();
    assert_eq!(s.opened_file_name(&key), Some("inspect me.eml"));
    let w = s.windows.iter().find(|w| w.key == key).cloned().unwrap();
    let p = w.parsed.clone().unwrap();
    assert_eq!((p.subject.as_str(), p.cc.len()), ("Invoice", 1));
    assert!(p.attachments.iter().any(|a| a.name == "update.exe"));
    // A link whose words name another place says where it goes, once, after its last word; one
    // whose words name it, or name no place ("Track package"), doesn't.
    let all: String = p.layout.iter().flat_map(texts).chain(p.rich.iter().flatten().map(|sp| sp.text.clone())).collect();
    assert!(all.contains("https://bank.example/login <https://evil.example/login>"), "{all}");
    assert!(!all.contains("<https://bank.example/help/>") && !all.contains("<https://shop.example/t>"), "{all}");
    assert!(p.text.contains("https://evil.example/login"), "shown as plain text, it says so too: {}", p.text);
    assert_eq!(s.list.len(), messages, "nothing added to a folder");
    assert_eq!(s.reading.as_ref().map(|r| r.key.clone()), reading, "the reading pane is as it was");

    // As the open message (what its window's buttons act on): its source, its files, its PDF.
    s.reading = Some(w);
    // Its pictures from the web: only when asked for this one. Its sender's pictures always
    // load and the setting loads them by themselves, and still nothing is fetched: who it says
    // it's from may be anyone.
    s.prefs.auto_pictures = true;
    assert_eq!(s.remote_pictures(), ["https://t.example/o.gif"]);
    assert!(!s.pictures_allowed(), "not on its sender's standing, nor by the setting");
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })));
    assert_eq!(s.attachment_bytes(p.attachments.iter().find(|a| a.name == "update.exe").unwrap().index).unwrap(), b"MZ");
    assert!(s.message_source().unwrap().starts_with(b"From: Billing"));
    assert!(s.message_pdf().is_ok());
    s.reading = None;
    let shown_source = s.run("message.source", &json!({"key": key.to_id()})).unwrap();
    assert!(shown_source["text"].as_str().unwrap().contains("Subject: Invoice"), "{shown_source}");
    let asked = s.take_jobs();
    assert!(!asked.iter().any(|j| matches!(j, Job::FetchUrl { .. } | Job::FetchBody { .. })), "nothing asked of a server: {asked:?}");
    // Asked for (Show pictures): this message's are fetched, and its sender gains nothing by it,
    // even asked to always show theirs.
    s.prefs.trusted_senders.clear();
    s.reading = s.windows.iter().find(|w| w.key == key).cloned();
    let shown_pictures = s.run("message.showPictures", &json!({"always": true})).unwrap();
    assert_eq!((shown_pictures["pictures"].as_u64(), shown_pictures["trusted"].as_str()), (Some(1), None), "{shown_pictures}");
    assert!(s.pictures_allowed() && s.prefs.trusted_senders.is_empty());
    let asked = s.take_jobs();
    assert!(asked.iter().any(|j| matches!(j, Job::FetchUrl { url } if url == "https://t.example/o.gif")), "{asked:?}");
    s.reading = None;
    // It's in no list: the list's commands don't reach it.
    assert!(s.run("list.open", &json!({"key": key.to_id()})).is_err());

    // Closed: nothing of it is kept, and it can't be opened again by its key.
    s.run("message.closeWindow", &json!({"key": key.to_id()})).unwrap();
    assert!(s.opened_files.is_empty() && s.windows.is_empty());
    assert!(s.run("message.popOut", &json!({"key": key.to_id()})).is_err());

    // Past the windows open at once, the oldest goes, and its file with it.
    use crate::session::MAX_WINDOWS;
    for n in 0..=MAX_WINDOWS {
        open_path(&mut s, &scratch.put(&format!("{n}.eml"), source.as_bytes())).unwrap();
    }
    assert_eq!((s.windows.len(), s.opened_files.len()), (MAX_WINDOWS, MAX_WINDOWS));
    assert!(s.windows.iter().all(|w| s.opened_file_name(&w.key).is_some()));
}

/// The words of laid-out blocks, table cells included.
fn texts(b: &mailcraft_mime::layout::Block) -> Vec<String> {
    match b {
        mailcraft_mime::layout::Block::Text(lines) => lines.iter().flatten().map(|sp| sp.text.clone()).collect(),
        mailcraft_mime::layout::Block::Table(t) => t.rows.iter().flatten().flat_map(|c| c.blocks.iter().flat_map(texts)).collect(),
    }
}

/// Print and Save as PDF lay a message out as it's read (it came out as lines of text, its
/// tables drawn with dashes and its pictures as their names): its pictures are in the PDF, the
/// one it carries always, one from the web once it has been shown, a tracking picture never;
/// its links can be clicked.
#[test]
fn a_message_prints_as_it_is_laid_out() {
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    let mut s = sample_session("print-layout");
    let scratch = TempFolder::new("print");
    let source = format!(
        concat!(
            "From: Shop <orders@shop.example>\r\nTo: Ana <ana@x.example>\r\nSubject: Shipped\r\nMIME-Version: 1.0\r\n",
            "Content-Type: multipart/related; boundary=b\r\n\r\n",
            "--b\r\nContent-Type: text/html; charset=utf-8\r\n\r\n",
            "<table width=\"600\" bgcolor=\"#f3f3f3\"><tr><td width=\"150\"><img src=\"cid:logo@shop\" width=\"40\" height=\"40\" alt=\"logo\"></td>",
            "<td><a href=\"https://shop.example/track\">Track package</a></td></tr>",
            "<tr><td colspan=\"2\"><img src=\"https://cdn.shop.example/item.png\" width=\"90\" height=\"90\" alt=\"the item\">",
            "<img src=\"https://t.shop.example/open.gif?id=1\" width=\"1\" height=\"1\"></td></tr></table>\r\n",
            "--b\r\nContent-Type: image/png\r\nContent-ID: <logo@shop>\r\nContent-Transfer-Encoding: base64\r\n",
            "Content-Disposition: inline; filename=logo.png\r\n\r\n{dot}\r\n--b--\r\n",
        ),
        dot = DOT
    );
    let path = scratch.put("shipped.eml", source.as_bytes());
    let shown = open_path(&mut s, &path).unwrap();
    let key = shown["key"].as_str().and_then(mailcraft_model::MessageKey::from_id).unwrap();
    s.reading = s.windows.iter().find(|w| w.key == key).cloned();
    let p = s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
    assert!(!p.layout.is_empty(), "laid out in columns");
    let pictures = |pdf: &[u8]| {
        let text = String::from_utf8_lossy(pdf).to_string();
        let dict = text.split("/XObject <<").nth(1).and_then(|r| r.split(">>").next()).unwrap_or("").to_string();
        (dict.matches("/Im").count(), text.matches("/URI (https://shop.example/track)").count())
    };
    // The picture it carries is in it, and its link; the one from the web isn't fetched for it.
    let pdf = s.message_pdf().unwrap();
    assert!(pdf.starts_with(b"%PDF-") && pdf.ends_with(b"%%EOF\n"));
    assert_eq!(pictures(&pdf), (1, 1));
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::FetchUrl { .. })), "a PDF fetches nothing");
    // Shown (the reader asked), it's in it too; the tracking picture never is.
    s.run("message.showPictures", &json!({})).unwrap();
    let png = base64_decode(DOT);
    s.apply(Event::Fetched { url: "https://cdn.shop.example/item.png".into(), data: Some(png.clone()), error: None });
    s.apply(Event::Fetched { url: "https://t.shop.example/open.gif?id=1".into(), data: Some(png), error: None });
    assert_eq!(pictures(&s.message_pdf().unwrap()), (2, 1));
    // A picture that can't be read isn't one: the PDF is made without it.
    s.apply(Event::Fetched { url: "https://cdn.shop.example/item.png".into(), data: Some(b"not a picture".to_vec()), error: None });
    assert_eq!(pictures(&s.message_pdf().unwrap()), (1, 1));
    s.reading = None;
}

fn base64_decode(text: &str) -> Vec<u8> {
    let value = |c: u8| match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    };
    let bits: Vec<u8> = text.bytes().filter_map(value).collect();
    bits.chunks(4)
        .flat_map(|c| {
            let n = c.iter().fold(0u32, |n, b| (n << 6) | u32::from(*b)) << (6 * (4 - c.len()));
            [(n >> 16) as u8, (n >> 8) as u8, n as u8].into_iter().take(c.len().saturating_sub(1))
        })
        .collect()
}

/// Save all attachments of a message with 30 files of 600 KB, and the PDF of one with 40
/// pictures of its own beside a 12 MB file, timed (a parse per file, or per picture, before).
/// Run under the heavy lock:
/// `cargo test -p mailcraft-engine --lib measure_attachments_parsed_once -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement"]
fn measure_attachments_parsed_once() {
    use std::fmt::Write as _;
    const DOT: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";
    // `n` bytes as base64 lines (any letters will do).
    let b64 = |n: usize, seed: u8| {
        let line: String = (0..76u8).map(|i| char::from(b'A' + i.wrapping_add(seed) % 26)).collect();
        let mut out = String::new();
        for _ in 0..n / 57 {
            out.push_str(&line);
            out.push_str("\r\n");
        }
        out
    };
    let mut s = sample_session("measure-parse");
    let scratch = TempFolder::new("measure");
    let open = |s: &mut Session, name: &str, source: &str| {
        let path = scratch.put(name, source.as_bytes());
        let key = open_path(s, &path).unwrap()["key"].as_str().and_then(mailcraft_model::MessageKey::from_id).unwrap();
        s.reading = s.windows.iter().find(|w| w.key == key).cloned();
        scratch.0.clone()
    };
    let mut files = String::from(
        "From: a@x.example\r\nTo: b@x.example\r\nSubject: Files\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain\r\n\r\nhi\r\n",
    );
    for i in 0..30u8 {
        let _ = write!(
            files,
            "--b\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=f{i}.bin\r\n\r\n{}",
            b64(600 << 10, i)
        );
    }
    files.push_str("--b--\r\n");
    let out = open(&mut s, "files.eml", &files).join("out");
    std::fs::create_dir_all(&out).unwrap();
    let t = std::time::Instant::now();
    let r = s.run("attachment.saveAll", &json!({"dir": out.to_string_lossy()})).unwrap();
    let save_ms = t.elapsed().as_millis();
    assert_eq!(r["saved"].as_array().map(Vec::len), Some(30));
    let (mut html, mut parts) = (String::from("<p>"), String::new());
    for i in 0..40 {
        let _ = write!(html, "<img src=\"cid:p{i}@x\" width=\"8\" height=\"8\">");
        let _ = write!(parts, "--b\r\nContent-Type: image/png\r\nContent-ID: <p{i}@x>\r\nContent-Transfer-Encoding: base64\r\n\r\n{DOT}\r\n");
    }
    let pictures = format!(
        "From: a@x.example\r\nTo: b@x.example\r\nSubject: Pictures\r\nMIME-Version: 1.0\r\nContent-Type: multipart/mixed; boundary=m\r\n\r\n\
         --m\r\nContent-Type: multipart/related; boundary=b\r\n\r\n--b\r\nContent-Type: text/html\r\n\r\n{html}</p>\r\n{parts}--b--\r\n\
         --m\r\nContent-Type: application/octet-stream\r\nContent-Transfer-Encoding: base64\r\nContent-Disposition: attachment; filename=big.bin\r\n\r\n{}--m--\r\n",
        b64(12 << 20, 7)
    );
    open(&mut s, "pictures.eml", &pictures);
    let t = std::time::Instant::now();
    let pdf = s.message_pdf().unwrap();
    let pdf_ms = t.elapsed().as_millis();
    let text = String::from_utf8_lossy(&pdf).to_string();
    let shown = text.split("/XObject <<").nth(1).and_then(|r| r.split(">>").next()).unwrap_or("").matches("/Im").count();
    assert_eq!(shown, 40, "every picture in the PDF");
    println!("MEASURE saveAll 30 files: {save_ms} ms; PDF with 40 pictures: {pdf_ms} ms");
    s.reading = None;
}

/// Issue #506: a calendar file's events went to the default calendar of the account whose folder
/// was last open, whatever calendar was meant. It names the account and the calendar now; one
/// that's in the account already is changed there, its item on the server kept, or moved; a
/// series comes with the occurrences changed on their own (only the last of them was left).
#[test]
fn a_calendar_file_goes_to_the_calendar_named() {
    use mailcraft_model::pim::{CalendarInfo, LOCAL};
    let mut s = sample_session("open-ics-where");
    let b = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let info = |id: &str, name: &str, read_only| CalendarInfo { id: id.into(), name: name.into(), read_only, ..Default::default() };
    let p = s.pim_mut(&b);
    p.caldav_home = Some("https://d.example/cal/".into());
    p.calendars = vec![
        info("https://d.example/cal/own/", "Own", false),
        info("https://d.example/cal/trips/", "Trips", false),
        info("https://d.example/cal/team/", "Team", true),
    ];
    let scratch = TempFolder::new("ics-where");
    let file = |title: &str| {
        let event = |extra: &str| format!("BEGIN:VEVENT\r\nUID:train@rail.example\r\nSUMMARY:{title}\r\n{extra}END:VEVENT\r\n");
        let whole = event("DTSTART:20261112T120000Z\r\nDTEND:20261112T150000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\n");
        let one = event("RECURRENCE-ID:20261113T120000Z\r\nDTSTART:20261113T140000Z\r\nDTEND:20261113T150000Z\r\n");
        scratch.put("train.ics", format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{whole}{one}END:VCALENDAR\r\n").as_bytes()).display().to_string()
    };
    let there = |s: &Session, account: &str| -> Vec<(String, String, String, bool)> {
        let parts = s.pim[account].events.iter().filter(|e| e.event.uid == "train@rail.example");
        parts.map(|e| (e.calendar.clone(), e.event.summary.clone(), e.href.clone(), e.dirty)).collect()
    };
    let path = file("Train");
    for bad in [
        json!({"path": path, "account": "nobody"}),
        json!({"path": path, "account": b, "calendar": "Team"}),
        json!({"path": path, "account": b, "calendar": "Gone"}),
    ] {
        assert!(s.run("file.open", &bad).is_err(), "{bad}");
    }
    assert!(there(&s, &b).is_empty());

    let r = s.run("file.open", &json!({"path": path, "account": b, "calendar": "Trips"})).unwrap();
    assert_eq!((r["added"].as_u64(), r["skipped"].as_u64(), r["stayed"].as_u64()), (Some(1), Some(0), Some(0)), "{r}");
    let trips = "https://d.example/cal/trips/".to_string();
    assert_eq!(there(&s, &b), vec![(trips.clone(), "Train".to_string(), String::new(), true); 2], "the series and the occurrence changed on its own");
    assert!(there(&s, "sample").is_empty(), "not in the account on screen");
    assert!(s.take_jobs().contains(&Job::SyncDav { account: b.clone() }));

    // On the server since, and opened again with another title: changed there, wherever it is.
    for e in &mut s.pim_mut(&b).events {
        (e.href, e.etag, e.dirty) = (format!("{trips}train.ics"), "7".into(), false);
    }
    let path = file("Train, later");
    s.run("file.open", &json!({"path": path, "account": b})).unwrap();
    assert_eq!(there(&s, &b), vec![(trips.clone(), "Train, later".to_string(), format!("{trips}train.ics"), true); 2]);
    // Another calendar of the account picked: moved there, its item known by where it was.
    s.run("file.open", &json!({"path": path, "account": b, "calendar": "Own"})).unwrap();
    let own = "https://d.example/cal/own/".to_string();
    assert_eq!(there(&s, &b), vec![(own, "Train, later".to_string(), format!("{trips}train.ics"), true); 2]);
    // Another account: its own copy, the other as it was.
    s.run("file.open", &json!({"path": path, "account": "sample", "calendar": LOCAL})).unwrap();
    assert_eq!((there(&s, &b).len(), there(&s, "sample").len()), (2, 2));

    // In two of the account's calendars (another app's doing): the one picked is changed, and
    // the other isn't moved onto it.
    let mut copies: Vec<_> = s.pim[&b].events.iter().filter(|e| e.event.uid == "train@rail.example").cloned().collect();
    for e in &mut copies {
        (e.calendar, e.href, e.dirty) = (trips.clone(), format!("{trips}other.ics"), false);
    }
    s.pim_mut(&b).events.splice(0..0, copies);
    let path = file("Train, own");
    s.run("file.open", &json!({"path": path, "account": b, "calendar": "Own"})).unwrap();
    let mut now: Vec<_> = there(&s, &b).into_iter().map(|(c, title, _, _)| (c.contains("/own/"), title)).collect();
    now.sort();
    assert_eq!(now, [(false, "Train, later"), (false, "Train, later"), (true, "Train, own"), (true, "Train, own")].map(|(o, t)| (o, t.to_string())));

    // The default one can't be changed: the one picked still can.
    let p = s.pim_mut(&b);
    p.calendars.rotate_right(1);
    p.chosen_calendar = Some("https://d.example/cal/team/".into());
    s.run("file.open", &json!({"path": path, "account": b, "calendar": "Own"})).unwrap();
}

/// What a calendar file may not do to an event that's in the calendar (found reviewing #506):
/// one occurrence changed on its own, which other apps send alone, changes that one and leaves
/// the series; each occurrence keeps its own item, as Exchange has them; an older version, and an
/// answer to the meeting or a cancellation, change nothing.
#[test]
fn a_calendar_file_keeps_the_series_it_changes() {
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::StoredEvent;
    let mut s = sample_session("open-ics-series");
    let b = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let team = "https://d.example/cal/team/".to_string();
    let p = s.pim_mut(&b);
    p.caldav_home = Some("https://d.example/cal/".into());
    p.calendars = vec![mailcraft_model::pim::CalendarInfo { id: team.clone(), name: "Team".into(), ..Default::default() }];
    let start = mailcraft_model::dates::days_from_civil(2026, 11, 12) * 86_400 + 12 * 3600;
    let stored = |recurrence_id: Option<i64>, summary: &str, item: &str| StoredEvent {
        calendar: team.clone(),
        href: format!("{team}{item}.ics"),
        etag: item.into(),
        event: CalEvent {
            uid: "stand-up@x.example".into(),
            summary: summary.into(),
            start: recurrence_id.unwrap_or(start),
            end: recurrence_id.unwrap_or(start) + 3600,
            rrule: recurrence_id.is_none().then(|| "FREQ=DAILY;COUNT=5".into()),
            recurrence_id,
            sequence: 2,
            ..Default::default()
        },
        dirty: false,
    };
    let day = 86_400;
    let was = vec![stored(Some(start + day), "Moved", "one"), stored(None, "Stand-up", "series")];
    s.pim_mut(&b).events = was.clone();
    let scratch = TempFolder::new("ics-series");
    let file = |method: &str, parts: &[(&str, &str, u32)]| {
        let part = |(title, more, n): &(&str, &str, u32)| {
            format!("BEGIN:VEVENT\r\nUID:stand-up@x.example\r\nSUMMARY:{title}\r\nSEQUENCE:{n}\r\n{more}END:VEVENT\r\n")
        };
        let parts: String = parts.iter().map(part).collect();
        scratch.put("s.ics", format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{method}{parts}END:VCALENDAR\r\n").as_bytes()).display().to_string()
    };
    let whole = "DTSTART:20261112T120000Z\r\nDTEND:20261112T130000Z\r\nRRULE:FREQ=DAILY;COUNT=5\r\n";
    let second = "RECURRENCE-ID:20261113T120000Z\r\nDTSTART:20261113T150000Z\r\nDTEND:20261113T160000Z\r\n";
    let third = "RECURRENCE-ID:20261114T120000Z\r\nDTSTART:20261114T150000Z\r\nDTEND:20261114T160000Z\r\n";
    let now = |s: &Session| {
        let mut v: Vec<(Option<i64>, String, String)> =
            s.pim[&b].events.iter().map(|e| (e.event.recurrence_id.map(|r| (r - start) / day), e.event.summary.clone(), e.etag.clone())).collect();
        v.sort();
        v
    };
    let parts = |v: &[(Option<i64>, &str, &str)]| v.iter().map(|(r, t, e)| (*r, t.to_string(), e.to_string())).collect::<Vec<_>>();
    let before = now(&s);

    for method in ["METHOD:REPLY\r\n", "METHOD:CANCEL\r\n", "METHOD:COUNTER\r\n"] {
        let path = file(method, &[("Stand-up", whole, 9)]);
        assert!(s.run("file.open", &json!({"path": path, "account": b})).is_err(), "{method}");
    }
    let path = file("", &[("An old one", whole, 1)]);
    let r = s.run("file.open", &json!({"path": path, "account": b})).unwrap();
    assert_eq!((r["older"].as_u64(), r["added"].as_u64()), (Some(1), Some(0)), "{r}");
    assert_eq!(now(&s), before);
    assert!(s.pim[&b].events.iter().all(|e| !e.dirty));

    let path = file("METHOD:REQUEST\r\n", &[("Third", third, 3)]);
    s.run("file.open", &json!({"path": path, "account": b})).unwrap();
    assert_eq!(now(&s), parts(&[(None, "Stand-up", "series"), (Some(1), "Moved", "one"), (Some(2), "Third", "")]));

    s.pim_mut(&b).events = was;
    let path = file("", &[("New", whole, 3), ("New, second", second, 3), ("New, third", third, 3)]);
    s.run("file.open", &json!({"path": path, "account": b})).unwrap();
    assert_eq!(now(&s), parts(&[(None, "New", "series"), (Some(1), "New, second", "one"), (Some(2), "New, third", "")]));
}
