//! Sending. `mailcraft-cli send` sends only from an account that can: with none, or with only an
//! Outlook data file, it fails and says why (it printed `{"sent": …, "local": true}` for a data
//! file, and nothing had gone). The font and size for new messages (issues #166 and #267), a
//! table pasted in (issue #268), and HTML for a message with nothing formatted when that's chosen
//! (issue #305), are in what a real server receives: sent through GreenMail on
//! this computer (never a real account), run by hand:
//!
//! ```text
//! docker run --rm -d --name mc-greenmail -p 127.0.0.1:3025:3025 -p 127.0.0.1:3143:3143 -p 127.0.0.1:3465:3465 \
//!   -e GREENMAIL_OPTS='-Dgreenmail.setup.test.all -Dgreenmail.hostname=0.0.0.0 -Dgreenmail.auth.disabled' \
//!   greenmail/standalone:2.1.3
//! MAILCRAFT_REAL_GREENMAIL="127.0.0.1:3143 127.0.0.1:3025 127.0.0.1:3465" \
//!   cargo test -p mailcraft-cli --test sending real_ -- --ignored --nocapture
//! ```
//!
//! A message written in a font (issue #323) is kept in it in Drafts and Sent, and read back in it:
//! on GreenMail as above, and its draft on Dovecot (`setup/dovecot.sh`, any user, `pw`):
//!
//! ```text
//! MAILCRAFT_REAL_DRAFTS=127.0.0.1:31143 cargo test -p mailcraft-cli --test sending real_a_draft -- --ignored --nocapture
//! ```

#[path = "support/servers.rs"]
mod servers;

use std::process::{Command, Output};
use std::time::{Duration, Instant};

use mailcraft_engine::model::{Event, FailureKind, FolderRole};
use serde_json::json;
use servers::{App, Imap};

fn cli(data: &std::path::Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_mailcraft-cli")).arg("--data").arg(data).args(args).env_remove("MAILCRAFT_DATA").output().unwrap()
}

#[test]
fn send_fails_with_no_account_that_can_send() {
    let data = std::env::temp_dir().join(format!("mailcraft-cli-send-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let send = ["send", "--to", "ann@example.org", "--subject", "Plans", "--body", "See you"];
    let out = cli(&data, &send);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no accounts yet"), "{}", String::from_utf8_lossy(&out.stderr));
    // A data file opened (its import runs in the app; the account is there at once).
    let out = cli(&data, &["run", "account.importPst", r#"{"path": "Archive.pst"}"#]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = cli(&data, &send);
    let (stdout, stderr) = (String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success(), "{stdout}");
    assert!(stderr.contains("data file") && !stdout.contains("sent"), "{stdout} / {stderr}");
    let _ = std::fs::remove_dir_all(&data);
}

/// A new message goes in the font and size chosen for new messages: the HTML that arrives says
/// so, with text set to a size of its own in that size.
#[test]
#[ignore = "needs GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_new_messages_arrive_in_the_size_chosen() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GREENMAIL") else {
        eprintln!("MAILCRAFT_REAL_GREENMAIL isn't set: skipped");
        return;
    };
    let [imap, smtp, ..] = v.split_whitespace().collect::<Vec<_>>()[..] else { panic!("MAILCRAFT_REAL_GREENMAIL: imap smtp") };
    let pid = std::process::id();
    let (me, to) = (format!("riley.{pid}@studio.example"), format!("kim.{pid}@studio.example"));
    let (mut app, id) = App::at(imap, smtp, &me, &me, "pw", "new-message-size");
    app.s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    app.s.run("options.composeSize", &json!({"size": 14})).unwrap();

    let subject = format!("Price list {pid}");
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Hello Kim,\nThe price list is below."})).unwrap();
    // "Hello" in a size of its own: 11 points, written as such in a 14-point message.
    let c = app.s.compose.as_mut().unwrap();
    let body = c.body.clone();
    c.styles.restyle(&body, 0..5, |st| mailcraft_engine::mime::rich::Style { size: Some(11), ..st.clone() });
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));

    let mut kim = Imap::connect(imap, &to, "pw");
    let end = Instant::now() + Duration::from_secs(30);
    while !kim.subjects("INBOX").contains(&subject) {
        assert!(Instant::now() < end, "not delivered");
        std::thread::sleep(Duration::from_millis(500));
    }
    let text = kim.newest_text("INBOX").replace("=\r\n", "").replace("=3D", "=");
    assert!(text.contains("font-family: 'Georgia', Aptos") && text.contains("font-size: 14pt"), "{text}");
    assert!(text.contains("<span style=\"font-size:11pt\">Hello</span>"), "{text}");
    eprintln!("arrived in Georgia, 14 points, \"Hello\" in 11");
}

/// Compose messages in HTML (issue #305): a message with nothing formatted arrives as HTML with
/// its text version, as Outlook sends it, so a signature the server adds is added as HTML.
#[test]
#[ignore = "needs GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_a_plain_message_arrives_as_html_when_chosen() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GREENMAIL") else {
        eprintln!("MAILCRAFT_REAL_GREENMAIL isn't set: skipped");
        return;
    };
    let [imap, smtp, ..] = v.split_whitespace().collect::<Vec<_>>()[..] else { panic!("MAILCRAFT_REAL_GREENMAIL: imap smtp") };
    let pid = std::process::id();
    let (me, to) = (format!("riley.{pid}@studio.example"), format!("lee.{pid}@studio.example"));
    let (mut app, id) = App::at(imap, smtp, &me, &me, "pw", "compose-html");
    app.s.run("options.composeHtml", &json!({"on": true})).unwrap();

    let subject = format!("Plain words {pid}");
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Hello Lee,\nNothing formatted here."})).unwrap();
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));

    let mut lee = Imap::connect(imap, &to, "pw");
    let end = Instant::now() + Duration::from_secs(30);
    while !lee.subjects("INBOX").contains(&subject) {
        assert!(Instant::now() < end, "not delivered");
        std::thread::sleep(Duration::from_millis(500));
    }
    let text = lee.newest_text("INBOX").replace("=\r\n", "").replace("=3D", "=");
    // The body (its header, multipart/alternative, isn't in it): the text, then the HTML.
    assert!(text.contains("Content-Type: text/plain") && text.contains("Content-Type: text/html"), "{text}");
    assert!(text.contains("Nothing formatted here."), "{text}");
    eprintln!("arrived as HTML with its text version");
}

/// Sent over implicit TLS (GreenMail's SMTPS, its certificate made by itself): refused and asked
/// about first, then sent once that certificate is trusted, as MailCraft's own SMTP client checks
/// the server's certificate in the handshake.
#[test]
#[ignore = "needs GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_sent_over_tls_once_its_certificate_is_trusted() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GREENMAIL") else {
        eprintln!("MAILCRAFT_REAL_GREENMAIL isn't set: skipped");
        return;
    };
    let [imap, _, smtps] = v.split_whitespace().collect::<Vec<_>>()[..] else { panic!("MAILCRAFT_REAL_GREENMAIL: imap smtp smtps") };
    let pid = std::process::id();
    let (me, to) = (format!("riley.{pid}@studio.example"), format!("mo.{pid}@studio.example"));
    let mut app = App::open("smtps", "pw");
    let (sh, sp) = smtps.rsplit_once(':').unwrap();
    let id = app.add_plain(
        imap,
        smtps,
        json!({"email": me, "password": "pw", "smtpHost": sh, "smtpPort": sp.parse::<u16>().unwrap(), "smtpSecurity": "tls"}),
    );
    let send = |app: &mut App, subject: &str| {
        app.s.run("mail.new", &json!({"account": id})).unwrap();
        app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Over TLS."})).unwrap();
        app.s.run("compose.send", &json!({})).unwrap();
    };
    send(&mut app, &format!("Asked about {pid}"));
    let mut shown = None;
    app.pump(60, "refused", |_, e| match e {
        Event::Queued { kind: FailureKind::UntrustedCertificate(c), .. } => {
            shown = Some(c.fingerprint.clone());
            true
        }
        Event::Sent { .. } => panic!("sent to a certificate nobody trusted"),
        _ => false,
    });
    let print = shown.expect("its certificate shown");
    app.s.run("account.trustCertificate", &json!({"account": id, "fingerprint": print})).unwrap();
    let subject = format!("Once trusted {pid}");
    send(&mut app, &subject);
    app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));
    let mut mo = Imap::connect(imap, &to, "pw");
    let end = Instant::now() + Duration::from_secs(30);
    while !mo.subjects("INBOX").contains(&subject) {
        assert!(Instant::now() < end, "not delivered");
        std::thread::sleep(Duration::from_millis(500));
    }
    eprintln!("refused, asked about, then sent over TLS once trusted");
}

/// A table pasted into a message (issue #268), cells copied in Excel, arrives as a table: its
/// rows and cells with their lines in the HTML, its text a row a line in the plain text.
#[test]
#[ignore = "needs GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_a_pasted_table_arrives_as_a_table() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GREENMAIL") else {
        eprintln!("MAILCRAFT_REAL_GREENMAIL isn't set: skipped");
        return;
    };
    let [imap, smtp, ..] = v.split_whitespace().collect::<Vec<_>>()[..] else { panic!("MAILCRAFT_REAL_GREENMAIL: imap smtp") };
    let pid = std::process::id();
    let (me, to) = (format!("riley.t{pid}@studio.example"), format!("kim.t{pid}@studio.example"));
    let (mut app, id) = App::at(imap, smtp, &me, &me, "pw", "pasted-table");
    let subject = format!("Prices {pid}");
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Prices below"})).unwrap();
    let excel = "<html><head><style>.xl65 {border:.5pt solid windowtext; text-align:right}</style></head><body><table>\
        <tr><td class=xl65 style='text-align:left'>Paper</td><td class=xl65>12.50</td></tr>\
        <tr><td class=xl65 style='text-align:left'>Ink</td><td class=xl65>8.00</td></tr></table></body></html>";
    assert_eq!(app.s.run("compose.pasteHtml", &json!({"html": excel})).unwrap()["tables"], 1);
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));

    let mut kim = Imap::connect(imap, &to, "pw");
    let end = Instant::now() + Duration::from_secs(30);
    while !kim.subjects("INBOX").contains(&subject) {
        assert!(Instant::now() < end, "not delivered");
        std::thread::sleep(Duration::from_millis(500));
    }
    let text = kim.newest_text("INBOX").replace("=\r\n", "").replace("=3D", "=").replace("=09", "\t");
    assert!(text.contains("Paper\t12.50\r\nInk\t8.00") || text.contains("Paper\t12.50\nInk\t8.00"), "the plain text: {text}");
    assert!(text.contains("<table") && text.contains("border-top:1px solid #000000") && text.contains(" align=\"right\""), "{text}");
    assert!(!text.contains("xl65") && !text.contains("<style"), "nothing of Excel's own: {text}");
    eprintln!("arrived as a table, its text in the plain text");
}

/// The fonts a message written in a font (issue #323) is read in: its text's, by its words.
fn read_fonts(app: &mut App, id: &str, folder: &str, subject: &str) -> Vec<(String, Option<String>)> {
    let end = Instant::now() + Duration::from_secs(90);
    while !app.s.folder_state(id, folder).messages.iter().any(|m| m.subject == subject) {
        assert!(Instant::now() < end, "{subject:?} didn't come to {folder}");
        app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: id.to_string(), folder: folder.to_string() });
        app.settle(2);
    }
    app.s.run("folder.open", &json!({"account": id, "folder": folder})).unwrap();
    let key = app.key(id, folder, subject);
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    // (Read at once when it's here already: a draft saved here is.)
    let read = |s: &mailcraft_engine::Session| s.reading.as_ref().is_some_and(|r| r.key == key && r.parsed.is_some());
    if !read(&app.s) {
        app.pump(60, "the message read", |s, _| read(s));
    }
    let parsed = app.s.reading.as_ref().and_then(|r| r.parsed.clone()).unwrap();
    parsed.rich.iter().flatten().filter(|s| !s.text.trim().is_empty()).map(|s| (s.text.trim().to_string(), s.font.clone())).collect()
}

/// A message written in Comic Sans MS (the font for new messages), one line of it in Courier
/// New: saved as a draft, the HTML kept on the server is in both, and the draft is read in them.
fn draft_in_a_font(app: &mut App, id: &str, mine: &mut Imap, to: &str, subject: &str) {
    app.pump(60, "the folders", |s, _| s.account(id).and_then(|a| a.folder(FolderRole::Drafts)).is_some());
    app.s.run("options.composeFont", &json!({"font": "Comic Sans MS"})).unwrap();
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": to, "subject": subject, "body": "Hello Kim,\nThis line is in Courier."})).unwrap();
    let c = app.s.compose.as_mut().unwrap();
    let body = c.body.clone();
    c.styles.restyle(&body, 11..body.chars().count(), |st| mailcraft_engine::mime::rich::Style { font: Some("Courier New".into()), ..st.clone() });
    app.s.run("compose.saveDraft", &json!({})).unwrap();
    let drafts = app.s.account(id).and_then(|a| a.folder(FolderRole::Drafts)).map(|f| f.path.clone()).unwrap();
    let end = Instant::now() + Duration::from_secs(60);
    while !mine.subjects(&drafts).contains(&subject.to_string()) {
        assert!(Instant::now() < end, "the draft didn't reach {drafts}");
        app.settle(1);
    }
    let kept = mine.newest_text(&drafts).replace("=\r\n", "").replace("=3D", "=");
    assert!(kept.contains("font-family: 'Comic Sans MS', Aptos") && kept.contains("font-family:'Courier New',sans-serif"), "{kept}");
    let read = read_fonts(app, id, &drafts, subject);
    let comic = Some("Comic Sans MS".to_string());
    assert_eq!(read, [("Hello Kim,".to_string(), comic), ("This line is in Courier.".to_string(), Some("Courier New".to_string()))]);
    eprintln!("the draft is kept and read in its fonts, in {drafts}");
}

/// Issue #323: a message written in a font is kept in it in Drafts and Sent and arrives in it,
/// and MailCraft reads it in it from Sent (it was shown and printed in MailCraft's own).
#[test]
#[ignore = "needs GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_a_message_in_a_font_is_kept_and_read_in_it() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GREENMAIL") else {
        eprintln!("MAILCRAFT_REAL_GREENMAIL isn't set: skipped");
        return;
    };
    let [imap, smtp, ..] = v.split_whitespace().collect::<Vec<_>>()[..] else { panic!("MAILCRAFT_REAL_GREENMAIL: imap smtp") };
    let pid = std::process::id();
    let (me, to) = (format!("riley.{pid}@studio.example"), format!("kim.{pid}@studio.example"));
    let mut mine = Imap::connect(imap, &me, "pw");
    mine.create("Drafts");
    mine.create("Sent");
    let (mut app, id) = App::at(imap, smtp, &me, &me, "pw", "font-kept");
    let subject = format!("In a font {pid}");
    draft_in_a_font(&mut app, &id, &mut mine, &to, &subject);

    // Sent from the draft: in Sent and at Kim's in both fonts, and read in them from Sent.
    app.s.run("compose.send", &json!({})).unwrap();
    app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));
    let sent = app.s.account(&id).and_then(|a| a.folder(FolderRole::Sent)).map(|f| f.path.clone()).expect("Sent");
    let mut kim = Imap::connect(imap, &to, "pw");
    let end = Instant::now() + Duration::from_secs(60);
    while !kim.subjects("INBOX").contains(&subject) || !mine.subjects(&sent).contains(&subject) {
        assert!(Instant::now() < end, "not delivered and kept");
        app.settle(1);
    }
    for (who, folder) in [(&mut mine, sent.as_str()), (&mut kim, "INBOX")] {
        let text = who.newest_text(folder).replace("=\r\n", "").replace("=3D", "=");
        assert!(text.contains("font-family: 'Comic Sans MS', Aptos") && text.contains("font-family:'Courier New',sans-serif"), "{folder}: {text}");
    }
    let read = read_fonts(&mut app, &id, &sent, &subject);
    assert_eq!(
        read,
        [("Hello Kim,".to_string(), Some("Comic Sans MS".to_string())), ("This line is in Courier.".to_string(), Some("Courier New".to_string()))]
    );
    eprintln!("kept in {sent}, arrived, and read from {sent} in its fonts");
}

/// Issue #323 on Dovecot: a draft written in a font is kept in it, and read in it.
#[test]
#[ignore = "needs Dovecot in MAILCRAFT_REAL_DRAFTS"]
fn real_a_draft_in_a_font_is_kept_and_read_in_it() {
    let Ok(imap) = std::env::var("MAILCRAFT_REAL_DRAFTS") else {
        eprintln!("MAILCRAFT_REAL_DRAFTS isn't set: skipped");
        return;
    };
    let pid = std::process::id();
    let me = format!("riley{pid}");
    let mut mine = Imap::connect(&imap, &me, "pw");
    mine.create("Drafts");
    // No mail is sent: the SMTP server named is never reached.
    let (mut app, id) = App::at(&imap, "127.0.0.1:9", &format!("{me}@studio.example"), &me, "pw", "font-draft");
    draft_in_a_font(&mut app, &id, &mut mine, "kim@studio.example", &format!("Draft in a font {pid}"));
}

/// A proxy in front of an IMAP server that cuts one connection as a sent message's copy goes over
/// it: `before` the server has it, or once it has, its answer lost.
fn cutting_proxy(target: &str, before: bool) -> u16 {
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};
    use std::sync::atomic::{AtomicBool, Ordering};
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    let (target, cut) = (target.to_string(), std::sync::Arc::new(AtomicBool::new(false)));
    std::thread::spawn(move || {
        for client in l.incoming().map_while(Result::ok) {
            let Ok(server) = TcpStream::connect(&target) else { continue };
            // This connection's answers are held back: the copy is on it.
            let mute = std::sync::Arc::new(AtomicBool::new(false));
            let (mut from, mut to) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            let (cut, muted) = (cut.clone(), mute.clone());
            std::thread::spawn(move || {
                let mut b = [0u8; 65536];
                let mut size = 0usize;
                while let Ok(n @ 1..) = from.read(&mut b) {
                    let sent = String::from_utf8_lossy(&b[..n]).into_owned();
                    if sent.contains("APPEND ") && !cut.swap(true, Ordering::SeqCst) {
                        size = sent.rsplit_once('{').and_then(|(_, s)| s.split(['}', '+']).next()?.parse().ok()).unwrap_or(0);
                    } else if size > 0 {
                        // The message itself.
                        mute.store(!before, Ordering::SeqCst);
                        size = size.saturating_sub(n);
                        if before || size == 0 {
                            if !before {
                                let _ = to.write_all(&b[..n]);
                                let _ = to.write_all(b"\r\n");
                                std::thread::sleep(Duration::from_secs(2));
                            }
                            let _ = (from.shutdown(Shutdown::Both), to.shutdown(Shutdown::Both));
                            return;
                        }
                    }
                    if to.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
                let _ = to.shutdown(Shutdown::Both);
            });
            let (mut from, mut to) = (server, client);
            std::thread::spawn(move || {
                let mut b = [0u8; 65536];
                while let Ok(n @ 1..) = from.read(&mut b) {
                    if !muted.load(Ordering::SeqCst) && to.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
                let _ = to.shutdown(Shutdown::Both);
            });
        }
    });
    port
}

/// Issue #617: a big message is sent, and the connection its copy for Sent Items goes over is
/// cut, before the server has it or as it answers. The copy is in Sent Items all the same, once.
#[test]
#[ignore = "needs Dovecot in MAILCRAFT_REAL_DRAFTS and GreenMail in MAILCRAFT_REAL_GREENMAIL"]
fn real_a_big_sent_copy_gets_to_sent_items() {
    let (Ok(imap), Ok(green)) = (std::env::var("MAILCRAFT_REAL_DRAFTS"), std::env::var("MAILCRAFT_REAL_GREENMAIL")) else {
        eprintln!("MAILCRAFT_REAL_DRAFTS and MAILCRAFT_REAL_GREENMAIL aren't set: skipped");
        return;
    };
    let smtp = green.split_whitespace().nth(1).expect("MAILCRAFT_REAL_GREENMAIL: imap smtp").to_string();
    for before in [true, false] {
        let me = format!("cut{before}{}", std::process::id());
        let mut mine = Imap::connect(&imap, &me, "pw");
        mine.create("Sent");
        let through = format!("127.0.0.1:{}", cutting_proxy(&imap, before));
        let (mut app, id) = App::at(&through, &smtp, &format!("{me}@studio.example"), &me, "pw", "sent-cut");
        app.settle(5);
        let subject = format!("Drawings {me}");
        app.s.run("mail.new", &json!({"account": id})).unwrap();
        app.s.run("compose.update", &json!({"to": "kim@studio.example", "subject": subject, "body": "All of them."})).unwrap();
        // Bytes that don't shrink: some 6 MB, 8 as sent.
        let data: Vec<u8> = (0u32..6_000_000).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        app.s.run("compose.attach", &json!({"name": "drawings.bin", "data": data})).unwrap();
        app.s.run("compose.send", &json!({})).unwrap();
        app.pump(60, "sent", |_, e| matches!(e, Event::Sent { .. }));
        let end = Instant::now() + Duration::from_secs(60);
        while !mine.subjects("Sent").contains(&subject) {
            assert!(Instant::now() < end, "cut before the server had it ({before}): no copy in Sent");
            app.settle(1);
        }
        app.settle(5);
        assert_eq!(mine.subjects("Sent").iter().filter(|s| **s == subject).count(), 1, "once ({before})");
        eprintln!("cut before the server had it: {before}: one copy in Sent");
    }
}
