use super::*;

/// A made-up message laid out in nested tables, as business mail writes a signature: an icon
/// column beside the numbers, a coloured warning, a logo cell; with a style sheet, a script, a
/// handler and a tracking picture to leave out.
const MILL: &[u8] = b"From: Morgan Lee <morgan@mill.example>\r\nTo: riley@studio.example\r\nSubject: Invoice\r\nMIME-Version: 1.0\r\n\
Content-Type: multipart/related; boundary=\"R\"\r\n\r\n--R\r\nContent-Type: text/html; charset=utf-8\r\n\r\n\
<html><head><style>.warn{color:#ff0000}</style><script>alert(1)</script></head><body>\
<p>We will share the updated invoice soon.</p>\
<table width=\"640\"><tr><td width=\"40\"><img src=\"cid:phone@mill.example\" width=\"16\" alt=\"phone\"></td>\
<td width=\"420\"><table><tr><td>+00 1234 5678</td></tr><tr><td><b class=\"warn\" onclick=\"steal()\">A warning in red</b></td></tr></table></td>\
<td width=\"180\" align=\"right\">Mill</td></tr></table>\
<img src=\"https://tracker.example/open.gif\" width=\"1\" height=\"1\"></body></html>\r\n\
--R\r\nContent-Type: image/png\r\nContent-ID: <phone@mill.example>\r\nContent-Disposition: inline; filename=\"phone.png\"\r\n\r\nPNGDATA\r\n--R--\r\n";

pub(super) fn open_mill(s: &mut Session) -> mailcraft_model::MessageKey {
    let key = mailcraft_model::MessageKey { uid: 9400, ..next_key(s, "sample", "INBOX") };
    let summary = mailcraft_mime::summary_from_full(MILL, key, mailcraft_model::Flags::default(), 0, NOW - 3600);
    let key = file_in(s, summary, Some(MILL));
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    key
}

/// The owner's report: a reply turned a message laid out in tables into lines of text, its
/// columns gone. Mail written in HTML is quoted as it came: shown from the message, sent as its
/// own HTML (without what runs), its picture with it, its text in the plain twin.
#[test]
fn a_reply_keeps_the_original_as_it_came() {
    let mut s = sample_session("quote-as-it-came");
    let key = open_mill(&mut s);
    for cmd in ["mail.reply", "mail.replyAll", "mail.forward"] {
        s.run(cmd, &json!({})).unwrap();
        let c = s.compose.clone().unwrap();
        let q = c.quote.clone().unwrap_or_else(|| panic!("{cmd}: kept as it came"));
        assert_eq!(q.key, key);
        assert!(!q.parsed.layout.is_empty() && q.cells() >= 4, "{cmd}: shown with its columns, each block of text its own");
        // The text holds who sent it to whom and when; the original is after it, not in it.
        assert!(c.body.contains("Subject: Invoice") && !c.body.contains("A warning in red"), "{cmd}: {}", c.body);
        let (text, html, pictures) = c.bodies();
        let html = html.unwrap_or_default();
        assert!(html.contains("<table width=\"640\"") && html.contains("A warning in red"), "{cmd}: {html}");
        assert!(html.contains("color:#ff0000") || html.contains("color: #ff0000"), "its style sheet written into its tags: {html}");
        for gone in ["<script", "alert(1)", "onclick", "steal()", "<style", "tracker.example", "<head"] {
            assert!(!html.contains(gone), "{cmd}: {gone} in {html}");
        }
        assert!(html.contains("src=\"cid:phone@mill.example\""), "{cmd}: {html}");
        assert_eq!(pictures.iter().map(|p| p.cid.as_str()).collect::<Vec<_>>(), ["phone@mill.example"], "{cmd}");
        assert!(text.contains("Subject: Invoice") && text.contains("A warning in red"), "{cmd}: {text}");
        // As plain text: the text alone.
        s.run("compose.format", &json!({"plain": true})).unwrap();
        let (text, html, _) = s.compose.as_ref().unwrap().bodies();
        assert!(html.is_none() && text.contains("+00 1234 5678"), "{cmd}: {text}");
        s.run("compose.discard", &json!({})).unwrap();
    }
    // Forwarded as an attachment, nothing is quoted.
    s.run("mail.forwardAsAttachment", &json!({})).unwrap();
    assert!(s.compose.as_ref().unwrap().quote.is_none());
    s.run("compose.discard", &json!({})).unwrap();
    // A plain text message has nothing to keep: quoted in the text, as before.
    let k = key_of(&s, "Sound mix, version 3");
    s.run("list.open", &k).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_ref().unwrap();
    assert!(c.quote.is_none() && c.body.contains("Version 3 of the mix"), "{}", c.body);
}

/// Gap 6 closed: the original is changed where it stands, a block of its text at a time (its
/// columns stay), as Outlook lets it be. Changed, it goes out as its layout written again around
/// the new text, its pictures with it (one put into it too); unchanged blocks as they were.
#[test]
fn the_original_is_changed_where_it_stands() {
    let mut s = sample_session("quote-changed");
    open_mill(&mut s);
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_mut().unwrap();
    let q = c.quote.clone().unwrap();
    let n = (0..q.cells()).find(|n| q.cell(*n).is_some_and(|(t, _)| t.contains("A warning"))).expect("the warning's block");
    // Typed into, as the editor does (the block stands in for the text).
    let typed = c.in_quote_cell(n, |c| {
        c.body = c.body.replace("A warning in red", "A warning in red, paid on Friday");
        c.styles.fit(&c.body);
        c.body.clone()
    });
    assert!(typed.is_some_and(|t| t.contains("paid on Friday")));
    assert!(c.body.contains("Subject: Invoice") && !c.body.contains("Friday"), "the text is the message's again: {}", c.body);
    let q = c.quote.clone().unwrap();
    assert_eq!(q.edits.len(), 1, "only the block changed");
    // Unchanged when it's set back as it was.
    let (t, st) = q.cell(n).unwrap();
    c.set_quote_cell(n, t, st);
    assert_eq!(c.quote.as_ref().unwrap().edits.len(), 1);
    let (text, html, pictures) = c.bodies();
    let html = html.unwrap_or_default();
    assert!(html.contains("<table") && html.contains("width=\"640\"") && html.contains("paid on Friday"), "{html}");
    assert!(html.contains("+00 1234 5678") && html.contains("src=\"cid:phone@mill.example\""), "{html}");
    assert!(html.contains("class=\"mailcraft-quote\""), "{html}");
    assert!(!html.contains("<script") && !html.contains("tracker.example"), "{html}");
    assert_eq!(pictures.len(), 1);
    assert!(text.contains("paid on Friday"), "{text}");
    // A picture put into the block where its cursor is.
    let r = s.run("compose.insertPicture", &json!({"name": "stamp.png", "data": crate::sample::sample_png(), "at": 0, "quoteCell": n})).unwrap();
    let cid = r["cid"].as_str().unwrap().to_string();
    let c = s.compose.as_ref().unwrap();
    assert!(!c.body.contains(mailcraft_mime::rich::PICTURE), "not into the text: {}", c.body);
    let (_, html, pictures) = c.bodies();
    assert!(html.unwrap_or_default().contains(&format!("cid:{cid}")));
    assert!(pictures.iter().any(|p| p.cid == cid));
    assert!(s.run("compose.insertPicture", &json!({"name": "x.png", "data": crate::sample::sample_png(), "quoteCell": 999})).is_err());
}

/// A reply taken back out of the Outbox to change has its formatting, its pictures in place and
/// its original as it was (its columns, the changes made in it), not plain text and files.
#[test]
fn a_reply_from_the_outbox_keeps_its_original() {
    let store = temp("quote-outbox");
    crate::sample::seed_if_empty(&store, NOW).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    open_mill(&mut s);
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_mut().unwrap();
    let n = {
        let q = c.quote.clone().unwrap();
        (0..q.cells()).find(|n| q.cell(*n).is_some_and(|(t, _)| t.contains("A warning"))).unwrap()
    };
    c.in_quote_cell(n, |c| {
        c.body = c.body.replace("A warning in red", "Paid");
        c.styles.fit(&c.body);
    });
    let draft = s.compose.clone().unwrap();
    let (text, html, inline) = draft.bodies();
    let d = mailcraft_mime::Draft {
        to: vec![mailcraft_model::EmailAddress::new("", "morgan@mill.example")],
        subject: draft.subject.clone(),
        body: text,
        html,
        inline,
        ..Default::default()
    };
    let raw = mailcraft_mime::build(&d, &mailcraft_model::EmailAddress::new("Riley", "riley@studio.example"), NOW, "out@x").unwrap();
    let id = "sample";
    let item = mailcraft_store::OutboxItem {
        id: 77,
        recipients: vec!["morgan@mill.example".into()],
        queued: NOW,
        error: Some("offline".into()),
        ..Default::default()
    };
    store.outbox_add(id, &item, &raw).unwrap();
    s.apply(Event::Queued { account: id.into(), id: 77, error: "offline".into(), kind: Default::default() });
    s.run("compose.discard", &json!({})).unwrap();
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list.iter().find(|m| m.subject == draft.subject).map(|m| m.key.clone()).expect("in the Outbox");
    s.run("outbox.edit", &json!({"key": key.to_id()})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.attachments.is_empty(), "its picture is in its original, not a file: {:?}", c.attachments.iter().map(|a| &a.name).collect::<Vec<_>>());
    let q = c.quote.clone().expect("its original as it was");
    assert!(!q.parsed.layout.is_empty(), "with its columns");
    assert!((0..q.cells()).any(|n| q.cell(n).is_some_and(|(t, _)| t.contains("Paid"))), "with what was changed in it");
    assert!(!c.body.contains("Paid") && c.body.contains("Subject: Invoice"), "{}", c.body);
    let (_, html, pictures) = c.bodies();
    assert!(html.unwrap_or_default().contains("cid:phone@mill.example") && pictures.len() == 1);
}

/// A reply to a message laid out in a table of 300 cells, its quote drawn as the editor draws
/// it each frame (each cell's text read to edit, then kept back), timed. Run under the heavy
/// lock: `cargo test --release -p mailcraft-engine --lib measure_quote_frame -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_quote_frame() {
    let mut s = sample_session("measure-quote");
    let cells: String =
        (0..300).map(|i| format!("<tr><td>Item {i}</td><td><b>Some words about item {i}, kept to see a frame's cost.</b></td></tr>")).collect();
    let raw = format!(
        "From: Morgan Lee <morgan@mill.example>\r\nTo: riley@studio.example\r\nSubject: Prices\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<html><body><table>{cells}</table></body></html>\r\n"
    );
    let key = mailcraft_model::MessageKey { uid: 9401, ..next_key(&s, "sample", "INBOX") };
    let key = file_whole(&mut s, key, raw.as_bytes());
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let mut c = s.compose.clone().unwrap();
    let n = c.quote.as_ref().unwrap().cells();
    assert!(n >= 600, "{n} cells");
    let t = std::time::Instant::now();
    for _ in 0..20 {
        let texts = c.quote.as_ref().unwrap().cell_texts();
        c.set_quote_cells(texts.into_iter().enumerate().map(|(i, (t, st))| (i, t, st)).collect());
    }
    println!("MEASURE a frame of a quote of {n} cells: {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
    assert!(c.quote.as_ref().unwrap().edits.is_empty(), "nothing changed");
}

/// What the editor does each frame with a quote laid out in tables: every block read, every
/// block given back, one of them typed into. Only that one is kept as changed, and it goes out.
#[test]
fn a_frame_keeps_the_cell_typed_into() {
    let mut s = sample_session("quote-frame-typed");
    open_mill(&mut s);
    s.run("mail.reply", &json!({})).unwrap();
    let mut c = s.compose.clone().unwrap();
    let mut drawn: Vec<(usize, String, mailcraft_mime::rich::Styles)> =
        c.quote.as_ref().unwrap().cell_texts().into_iter().enumerate().map(|(n, (t, st))| (n, t, st)).collect();
    let typed = drawn.iter().position(|(_, t, _)| t.contains("+00 1234 5678")).unwrap();
    if let Some((_, t, _)) = drawn.get_mut(typed) {
        t.push_str(" (mobile)");
    }
    c.set_quote_cells(drawn);
    let q = c.quote.as_ref().unwrap();
    assert_eq!(q.edits.keys().copied().collect::<Vec<_>>(), [typed]);
    assert!(q.cell_texts()[typed].0.ends_with(" (mobile)") && q.html().contains("+00 1234 5678 (mobile)"));
}

/// A message with 30 files of about 200 KB forwarded, and one showing 30 pictures of that size
/// replied to, timed. Run under the heavy lock:
/// `cargo test --release -p mailcraft-engine --lib measure_files_taken_along -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_files_taken_along() {
    let mut s = sample_session("measure-files");
    // 200,001 bytes of 7, in base64.
    let data = "BwcH".repeat(66_667);
    let part = |i: usize, inline: bool| {
        let how = if inline { format!("inline\r\nContent-ID: <p{i}@x.example>") } else { "attachment".to_string() };
        format!(
            "--B\r\nContent-Type: image/png; name=\"p{i}.png\"\r\nContent-Disposition: {how}; filename=\"p{i}.png\"\r\nContent-Transfer-Encoding: base64\r\n\r\n{data}\r\n"
        )
    };
    let mut uid = 9500;
    let mut open = |s: &mut Session, html: &str, inline: bool| {
        let parts: String = (0..30).map(|i| part(i, inline)).collect();
        let raw = format!(
            "From: Morgan Lee <morgan@mill.example>\r\nTo: riley@studio.example\r\nSubject: Photos\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}\r\n{parts}--B--\r\n"
        );
        uid += 1;
        let key = mailcraft_model::MessageKey { uid, ..next_key(s, "sample", "INBOX") };
        let key = file_whole(s, key, raw.as_bytes());
        s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    };
    open(&mut s, "<p>The files.</p>", false);
    let t = std::time::Instant::now();
    s.run("mail.forward", &json!({})).unwrap();
    println!("MEASURE forward 30 files: {} ms", t.elapsed().as_millis());
    assert_eq!(s.compose.as_ref().unwrap().attachments.len(), 30);
    s.run("compose.discard", &json!({})).unwrap();
    let pictures: String = (0..30).map(|i| format!("<img src=\"cid:p{i}@x.example\">")).collect();
    open(&mut s, &format!("<p>The pictures.</p>{pictures}"), true);
    let t = std::time::Instant::now();
    s.run("mail.reply", &json!({})).unwrap();
    println!("MEASURE reply quoting 30 pictures: {} ms", t.elapsed().as_millis());
}

/// Forwarded, each file goes with its own name and bytes; replied to, each picture the message
/// shows goes in the quote with its own (all of them read from one parse of the message).
#[test]
fn files_and_pictures_come_along_each_as_it_was() {
    let mut s = sample_session("files-come-along");
    let part = |i: u8, inline: bool| {
        let how = if inline { format!("inline\r\nContent-ID: <p{i}@x.example>") } else { "attachment".to_string() };
        format!("--B\r\nContent-Type: image/png; name=\"p{i}.png\"\r\nContent-Disposition: {how}; filename=\"p{i}.png\"\r\n\r\nfile {i}\r\n")
    };
    let pictures: String = (0..3).map(|i| format!("<img src=\"cid:p{i}@x.example\">")).collect();
    let parts: String = (0..3).map(|i| part(i, true)).chain((3..5).map(|i| part(i, false))).collect();
    let raw = format!(
        "From: Morgan Lee <morgan@mill.example>\r\nTo: riley@studio.example\r\nSubject: Photos\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; boundary=\"B\"\r\n\r\n--B\r\nContent-Type: text/html; charset=utf-8\r\n\r\n<p>Look.</p>{pictures}\r\n{parts}--B--\r\n"
    );
    let key = mailcraft_model::MessageKey { uid: 9600, ..next_key(&s, "sample", "INBOX") };
    let key = file_whole(&mut s, key, raw.as_bytes());
    s.run("folder.open", &json!({"account": "sample", "folder": "INBOX"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.forward", &json!({})).unwrap();
    let files: Vec<(String, String)> =
        s.compose.as_ref().unwrap().attachments.iter().map(|a| (a.name.clone(), String::from_utf8_lossy(&a.data).trim().to_string())).collect();
    assert_eq!(
        files,
        [("p3.png".to_string(), "file 3".to_string()), ("p4.png".to_string(), "file 4".to_string())],
        "the pictures the quote shows aren't files"
    );
    s.run("compose.discard", &json!({})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_ref().unwrap();
    let mut shown: Vec<(String, String)> = c.inline.iter().map(|p| (p.cid.clone(), String::from_utf8_lossy(&p.data).trim().to_string())).collect();
    shown.sort();
    assert_eq!(shown, (0..3).map(|i| (format!("p{i}@x.example"), format!("file {i}"))).collect::<Vec<_>>());
}

/// Issues #575 and #572: a reply has one line over the original when that's chosen, and the
/// original quoted, one's own words between its paragraphs outside the quote; a forward stays as
/// it was. A draft opened again has all of it.
#[test]
fn a_reply_quotes_the_original_when_thats_chosen() {
    let store = temp("quote-cited");
    crate::sample::seed_if_empty(&store, NOW).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    s.run("options.replyOneLine", &json!({"on": true})).unwrap();
    s.run("options.replyQuoted", &json!({"on": true})).unwrap();
    // Plain text: in the text itself.
    let k = key_of(&s, "Sound mix, version 3");
    s.run("list.open", &k).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.quote.is_none() && !c.body.contains("Subject:") && !c.body.contains("Sent:"), "{}", c.body);
    let line = c.body.lines().find(|l| l.starts_with("On ") && l.ends_with(" wrote:")).expect("the one line");
    assert!(line.contains("2026"), "{line}");
    let (text, html, _) = c.bodies();
    assert!(text.contains("\n> ") && !text.contains(&format!("> {line}")), "{text}");
    assert!(html.unwrap_or_default().contains("type=\"cite\""), "the line beside it is formatting");
    s.run("compose.discard", &json!({})).unwrap();
    s.run("mail.forward", &json!({})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.body.contains("Subject:") && !c.bodies().0.contains("\n> "), "{}", c.body);
    s.run("compose.discard", &json!({})).unwrap();

    // HTML: as it came, in a quote.
    open_mill(&mut s);
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_mut().unwrap();
    let q = c.quote.clone().unwrap();
    assert!(q.quoted && q.html().starts_with("<blockquote") && q.html().contains(&q.html));
    assert!(q.text().lines().all(|l| l.starts_with('>')), "{}", q.text());
    // One's own line between its paragraphs, in a block outside its tables.
    let outer = q.outer();
    let n = (0..q.cells()).find(|n| outer[*n] && q.cell(*n).unwrap().0.starts_with("We will")).expect("text of its own");
    let (t, mut st) = q.cell(n).unwrap();
    assert!(st.paras.iter().all(|p| p.quote));
    let now = t.replacen("We will ", "We will\nMine alone\n", 1);
    st.edit_at(&t, &now, &Default::default(), None);
    st.paras[1].quote = false;
    c.set_quote_cell(n, now, st);
    let (text, html, _) = c.bodies();
    let html = html.unwrap();
    assert!(text.contains("\nMine alone\n"), "{text}");
    let at = html.find("Mine alone").unwrap();
    let before = html.get(..at).unwrap();
    assert_eq!(before.matches("<blockquote").count(), before.matches("</blockquote>").count(), "outside the quote: {html}");
    assert_eq!(html.matches("<blockquote").count(), html.matches("</blockquote>").count());

    // Saved and opened again.
    let c = s.compose.clone().unwrap();
    let d = mailcraft_mime::Draft { subject: "Taken back".into(), body: text, html: Some(html), ..Default::default() };
    let raw = mailcraft_mime::build(&d, &mailcraft_model::EmailAddress::new("Riley", "riley@studio.example"), NOW, "out@x").unwrap();
    let item = mailcraft_store::OutboxItem { id: 77, queued: NOW, error: Some("offline".into()), ..Default::default() };
    store.outbox_add(&c.account, &item, &raw).unwrap();
    s.apply(Event::Queued { account: c.account.clone(), id: 77, error: "offline".into(), kind: Default::default() });
    s.run("compose.discard", &json!({})).unwrap();
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list.iter().find(|m| m.subject == "Taken back").map(|m| m.key.to_id()).expect("in the Outbox");
    s.run("outbox.edit", &json!({"key": key})).unwrap();
    let back = s.compose.clone().unwrap();
    let q = back.quote.clone().expect("its original");
    assert!(q.quoted);
    let own: Vec<String> = q
        .cell_texts()
        .iter()
        .flat_map(|(t, st)| t.split('\n').enumerate().filter(|(i, _)| !st.para(*i).quote).map(|(_, l)| l.to_string()).collect::<Vec<_>>())
        .filter(|l| l.contains("Mine"))
        .collect();
    assert_eq!(own, ["Mine alone"]);
    let rule = back.styles.paras.iter().position(|p| p.rule).expect("the line over it");
    assert!(back.body.split('\n').nth(rule + 1).unwrap().ends_with("wrote:"), "{}", back.body);
    let (_, again, _) = back.bodies();
    let again = again.unwrap();
    assert!(!again.contains(mailcraft_mime::rich::cited::MARK));
    assert_eq!(again.matches("Mine alone").count(), 1);
}

/// `d` in the Outbox, taken back to change.
fn taken_back(name: &str, d: &mailcraft_mime::Draft) -> crate::Compose {
    let store = temp(name);
    crate::sample::seed_if_empty(&store, NOW).unwrap();
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let raw = mailcraft_mime::build(d, &mailcraft_model::EmailAddress::new("Riley", "riley@studio.example"), NOW, "out@x").unwrap();
    let item = mailcraft_store::OutboxItem { id: 77, queued: NOW, error: Some("offline".into()), ..Default::default() };
    store.outbox_add("sample", &item, &raw).unwrap();
    s.apply(Event::Queued { account: "sample".into(), id: 77, error: "offline".into(), kind: Default::default() });
    s.run("folder.outbox", &json!({})).unwrap();
    let key = s.list.iter().find(|m| m.subject == d.subject).map(|m| m.key.to_id()).expect("in the Outbox");
    s.run("outbox.edit", &json!({"key": key})).unwrap();
    s.compose.clone().unwrap()
}

/// Found in review: the line over the original was put over the first line that reads "… wrote:",
/// the writer's own too, and into a draft of plain text, which then went out as HTML.
#[test]
fn a_line_of_ones_own_saying_who_wrote_gets_no_rule() {
    let html = "<div>Hello</div><div><br></div><div>Yesterday Ana wrote:</div><div>yes</div><div><br></div>\
                <hr style=\"border:none; border-top:1px solid #e1e1e1; margin:0.5em 0\"><div>On Monday, Zoe wrote:</div><div>No</div>";
    let d = mailcraft_mime::Draft { subject: "Ruled".into(), body: "Hello".into(), html: Some(html.into()), ..Default::default() };
    let c = taken_back("rule-own", &d);
    let ruled: Vec<&str> = c.body.split('\n').enumerate().skip(1).filter(|(i, _)| c.styles.para(i - 1).rule).map(|(_, l)| l).collect();
    assert_eq!(ruled, ["On Monday, Zoe wrote:"], "{:?}", c.body);
    let plain = mailcraft_mime::Draft { subject: "Plain".into(), body: "Yes\n\nOn Monday, Zoe wrote:\n> No".into(), ..Default::default() };
    let c = taken_back("rule-plain", &plain);
    assert!(!c.styles.paras.iter().any(|p| p.rule), "{:?}", c.body);
    assert!(c.bodies().1.is_none(), "still plain text");
}

/// Found in review: mail from another MailCraft has the marks its reply was given; they aren't
/// this reply's.
#[test]
fn the_original_keeps_no_marks_of_another_mailcraft() {
    use mailcraft_mime::rich::cited;
    let came = format!("{}{}", cited::quoted("<p>Older</p>"), cited::own_words("<p>Theirs</p>"));
    let raw = format!("From: z@x.example\r\nMIME-Version: 1.0\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{came}");
    let p = mailcraft_mime::parse(raw.as_bytes()).unwrap();
    let q = crate::Quote::of(Default::default(), p.clone(), &p, &[], &came).expect("a quote");
    assert_eq!(cited::unquoted(&q.html), None, "{}", q.html);
    assert!(q.html.contains("<blockquote") && q.html.contains("Older") && q.html.contains("Theirs"));
}
