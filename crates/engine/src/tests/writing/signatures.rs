//! Engine tests: several signatures per account, one for new messages and one (or none) for
//! replies and forwards, picked from the message's Signature menu, and following From to
//! another account (issue #11).

use super::*;
use mailcraft_mime as mime;

/// A signature with a picture in it, as the signature editor saves one.
fn with_picture(name: &str, text: &str, png: &[u8]) -> Value {
    let pic = mime::InlinePicture { cid: "logo@x".into(), name: "logo.png".into(), mime: "image/png".into(), data: png.to_vec() };
    let html = mime::embed_pictures(&format!("<p><b>{text}</b> <img src=\"cid:logo@x\" width=\"64\"></p>"), &[pic]);
    json!({"account": "sample", "name": name, "signature": text, "html": html})
}

fn body(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.body.clone()).unwrap_or_default()
}

fn second_account(s: &mut Session) -> String {
    s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw", "name": "Front desk"})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The sample's one signature from older settings is "Signature", for both; a "Short" one for
/// replies goes into replies and forwards, "(none)" puts none in, and the list says so.
#[test]
fn new_messages_and_replies_have_signatures_of_their_own() {
    let mut s = sample_session("signatures-defaults");
    let a = &s.account("sample").unwrap().config;
    assert_eq!(a.signatures.len(), 1, "moved from the one signature it had");
    assert_eq!((a.signature_new.as_deref(), a.signature_reply.as_deref()), (Some("Signature"), Some("Signature")));
    s.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "Riley"})).unwrap();
    assert!(s.run("account.signatureDefaults", &json!({"account": "sample", "reply": "nope"})).is_err(), "no such one");
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": "short"})).unwrap();
    let list = s.run("account.signatures", &json!({"account": "sample"})).unwrap();
    assert_eq!(list["reply"], "Short", "by its own name: {list}");
    assert_eq!(list["signatures"].as_array().map(Vec::len), Some(2));

    s.run("mail.new", &json!({})).unwrap();
    assert!(body(&s).ends_with("-- \nRiley Moreno · Studio Lantern"), "{:?}", body(&s));
    assert_eq!(s.compose.as_ref().unwrap().signature_name, "Signature");
    assert!(!s.compose_written());
    s.run("compose.discard", &json!({})).unwrap();
    let k = key_of(&s, "Your proof for the festival poster is ready");
    s.run("list.open", &k).unwrap();
    for cmd in ["mail.reply", "mail.forward", "mail.forwardAsAttachment"] {
        s.run(cmd, &json!({})).unwrap();
        let b = body(&s);
        assert!(b.starts_with("\n\n-- \nRiley") && !b.contains("Studio Lantern\n\n"), "{cmd}: {b:?}");
        assert_eq!(s.compose.as_ref().unwrap().signature_name, "Short", "{cmd}");
        s.run("compose.discard", &json!({})).unwrap();
    }
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": null})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    assert!(!body(&s).contains("-- \n"), "none in replies: {:?}", body(&s));
    // Insert signature still puts one in: the first, there being none for replies.
    s.run("compose.insertSignature", &json!({"at": 0})).unwrap();
    assert!(body(&s).starts_with("-- \nRiley Moreno"), "{:?}", body(&s));
    s.run("compose.discard", &json!({})).unwrap();

    // Renamed, the defaults follow it; removed, none goes in.
    s.run("account.setSignature", &json!({"account": "sample", "was": "Signature", "name": "Full", "signature": "Riley Moreno"})).unwrap();
    assert_eq!(s.account("sample").unwrap().config.signature_new.as_deref(), Some("Full"));
    s.run("account.removeSignature", &json!({"account": "sample", "name": "Full"})).unwrap();
    assert!(s.run("account.removeSignature", &json!({"account": "sample", "name": "Full"})).is_err());
    s.run("mail.new", &json!({})).unwrap();
    assert_eq!(body(&s), "");
}

/// Picked from the Signature menu, one replaces the other, its pictures and HTML code with it:
/// a picture under the same `cid:` is the new signature's, not the old one's.
#[test]
fn the_signature_menu_switches_signatures_while_writing() {
    let mut s = sample_session("signatures-menu");
    let png = crate::sample::sample_png();
    let mut other = png.clone();
    other.extend_from_slice(b"another picture");
    s.run("account.setSignature", &with_picture("Logo", "Riley", &png)).unwrap();
    s.run("account.setSignature", &with_picture("Other logo", "R.", &other)).unwrap();
    s.run(
        "account.setSignature",
        &json!({"account": "sample", "name": "Card", "signature": "", "code": "<table><tr><td><b>RILEY</b></td></tr></table>"}),
    )
    .unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"body": format!("Hello{}", body(&s))})).unwrap();
    // `compose.update` with a body forgets the look: put in again, it's back.
    s.run("compose.insertSignature", &json!({"name": "Logo"})).unwrap();
    let pics = |s: &Session| s.compose.as_ref().unwrap().inline.iter().map(|p| (p.cid.clone(), p.data.clone())).collect::<Vec<_>>();
    assert_eq!(pics(&s).len(), 1);
    assert_eq!(pics(&s)[0].1, png);
    s.run("compose.insertSignature", &json!({"name": "other logo"})).unwrap();
    assert!(body(&s).starts_with("Hello"), "{:?}", body(&s));
    assert_eq!(body(&s).matches("-- \n").count(), 1, "one replaced the other: {:?}", body(&s));
    assert_eq!(pics(&s).len(), 1);
    assert_eq!(pics(&s)[0].1, other, "the new one's picture, not the old one's");
    let c = s.compose.clone().unwrap();
    let (_, html, pictures) = c.bodies_with(&c.signature_code);
    assert!(html.unwrap().contains(&pictures[0].cid));
    assert_eq!(pictures[0].data, other);

    s.run("compose.insertSignature", &json!({"name": "Card"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.inline.is_empty(), "the old picture goes: {:?}", pics(&s));
    assert_eq!(c.signature_name, "Card");
    let html = c.bodies_with(&c.signature_code).1.unwrap_or_default();
    assert!(html.contains("<table") && html.contains("RILEY"), "the card as written: {html}");
    s.run("compose.insertSignature", &json!({"name": "Signature"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.signature_code.is_empty() && c.bodies_with(&c.signature_code).1.is_none(), "plain text again");
    assert!(c.body.ends_with("-- \nRiley Moreno · Studio Lantern"));
    assert!(s.run("compose.insertSignature", &json!({"name": "Missing"})).is_err());
}

/// Issue #11: From changed to another account, its signature takes the old one's place; one
/// with none takes it out (and the blank line above it); one changed in the message stays.
#[test]
fn the_signature_follows_from() {
    let mut s = sample_session("signatures-from");
    let png = crate::sample::sample_png();
    s.run("account.setSignature", &with_picture("Signature", "Riley", &png)).unwrap();
    let desk = second_account(&mut s);
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk", "signature": "Front desk\nStudio Lantern"})).unwrap();
    s.run("mail.new", &json!({"account": "sample"})).unwrap();
    let c = s.compose.as_mut().unwrap();
    mailcraft_mime::rich::splice(&mut c.body, &mut c.styles, 0..0, "Hi Ann,", &mailcraft_mime::rich::Styles::plain("Hi Ann,"));
    assert_eq!(s.compose.as_ref().unwrap().inline.len(), 1);
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert_eq!(body(&s), "Hi Ann,\n\n-- \nFront desk\nStudio Lantern");
    assert!(s.compose.as_ref().unwrap().inline.is_empty(), "the old one's picture goes");
    s.run("compose.update", &json!({"account": "sample"})).unwrap();
    assert!(body(&s).starts_with("Hi Ann,\n\n-- \nRiley"), "{:?}", body(&s));
    assert_eq!(s.compose.as_ref().unwrap().inline.len(), 1, "and its picture comes");
    // An account with none: out, with the blank line; back, in again where it was.
    s.run("account.removeSignature", &json!({"account": desk, "name": "Desk"})).unwrap();
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert_eq!(body(&s), "Hi Ann,");
    s.run("compose.update", &json!({"account": "sample"})).unwrap();
    assert!(body(&s).starts_with("Hi Ann,\n\n-- \nRiley"), "{:?}", body(&s));
    // Changed in the message: left as it is.
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk", "signature": "Front desk"})).unwrap();
    let edited = body(&s).replace("Riley", "Riley (on leave)");
    s.compose.as_mut().unwrap().body = edited.clone();
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert_eq!(body(&s), edited);
}

/// In a reply, the new account's signature for replies goes above the quote, never into it,
/// even when the quote holds the same signature (an answer to one's own message).
#[test]
fn a_reply_takes_the_new_accounts_reply_signature_above_the_quote() {
    let mut s = sample_session("signatures-from-reply");
    let desk = second_account(&mut s);
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk", "signature": "Front desk"})).unwrap();
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk short", "signature": "FD"})).unwrap();
    s.run("account.signatureDefaults", &json!({"account": desk, "reply": "Desk short"})).unwrap();
    // A message of one's own, with the signature in it, answered.
    s.run("mail.new", &json!({"account": "sample"})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Own", "body": format!("Note{}", body(&s))})).unwrap();
    s.run("compose.send", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    s.run("list.open", &key_of(&s, "Own")).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let quote_sig = |b: &str| b.matches("Riley Moreno · Studio Lantern").count();
    assert_eq!(quote_sig(&body(&s)), 2, "its own, and the quote's: {:?}", body(&s));
    s.run("compose.update", &json!({"account": desk})).unwrap();
    let b = body(&s);
    assert!(b.starts_with("\n\n-- \nFD\n\n"), "{b:?}");
    assert_eq!(quote_sig(&b), 1, "the quote keeps its signature: {b:?}");
    rule_over_quote(&s);
    // To an account with no signature for replies and back: in again above the quote.
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": null})).unwrap();
    s.run("compose.update", &json!({"account": "sample"})).unwrap();
    assert!(body(&s).starts_with("\n\n\nFrom:"), "none, the quote where it was: {:?}", body(&s));
    assert!(!body(&s).contains("-- \nFD"));
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert!(body(&s).starts_with("\n\n-- \nFD\n\n"), "{:?}", body(&s));
    rule_over_quote(&s);
    // Its own taken out by hand, then From changed: the quote's, the same text, isn't touched.
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": "Signature"})).unwrap();
    s.run("compose.update", &json!({"account": "sample"})).unwrap();
    assert_eq!(quote_sig(&body(&s)), 2, "{:?}", body(&s));
    rule_over_quote(&s);
    let c = s.compose.as_mut().unwrap();
    let own = c.signature_at().unwrap();
    let old = c.body.clone();
    c.body.replace_range(own..own + c.signature.len(), "");
    c.styles.edit(&old, &c.body, &mime::rich::Style::default());
    let before = c.body.clone();
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert_eq!(body(&s), before, "left as the writer left it");
    assert_eq!(quote_sig(&body(&s)), 1);
}

/// The quote's line stays over it, wherever signatures went in and out above it.
fn rule_over_quote(s: &Session) {
    let c = s.compose.as_ref().unwrap();
    let rules: Vec<usize> = c.styles.paras.iter().enumerate().filter(|(_, p)| p.rule).map(|(i, _)| i).collect();
    let [rule] = rules.as_slice() else { panic!("one rule: {rules:?}") };
    assert_eq!(c.body.split('\n').nth(*rule), Some(""), "{:?}", c.body);
    let from = |l: &str| mailcraft_model::messages::quoted::is(l, mailcraft_model::messages::quoted::Field::From);
    assert!(c.body.split('\n').nth(rule + 1).is_some_and(from), "{:?}", c.body);
}

/// The words a German window gives the engine (the UI fills them from its catalog): the
/// header over a quoted original in German, its date's day as German names it.
pub(super) fn german_window(s: &mut Session) {
    s.mail_words.quote = mime::QuoteWords {
        from: "Von:".into(),
        sent: "Gesendet:".into(),
        to: "An:".into(),
        cc: "Cc:".into(),
        subject: "Betreff:".into(),
        date: |d| {
            ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .into_iter()
                .zip(["Mo", "Di", "Mi", "Do", "Fr", "Sa", "So"])
                .fold(d.to_string(), |d, (en, de)| d.replace(en, de))
        },
        wrote: "Am {date} schrieb {name}:".into(),
        ..Default::default()
    };
}

/// A reply in a German window quotes its original under a German header, as Outlook does in
/// German; the signature still goes above it, and moves above it when From changes.
#[test]
fn a_reply_in_german_quotes_in_german_under_its_signature() {
    let mut s = sample_session("signatures-german");
    german_window(&mut s);
    let desk = second_account(&mut s);
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk", "signature": "FD"})).unwrap();
    s.run("list.open", &key_of(&s, "Your proof for the festival poster is ready")).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let b = body(&s);
    assert!(b.starts_with("\n\n-- \nRiley Moreno · Studio Lantern\n\n\nVon: Print Shop <orders@printshop.example>\nGesendet: "), "{b:?}");
    let sent = b.lines().find_map(|l| l.strip_prefix("Gesendet: ")).unwrap_or_default();
    assert!(["Mo ", "Di ", "Mi ", "Do ", "Fr ", "Sa ", "So "].iter().any(|d| sent.starts_with(d)), "the day as German names it: {sent}");
    assert!(b.contains("\nBetreff: Your proof for the festival poster is ready\n") && !b.contains("From:") && !b.contains("Sent:"), "{b:?}");
    rule_over_quote(&s);
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert!(body(&s).starts_with("\n\n-- \nFD\n\n\nVon: "), "the other account's, above the quote: {:?}", body(&s));
    rule_over_quote(&s);
    // Sent, the German labels are bold as English ones are.
    let (_, html, _) = s.compose.as_ref().unwrap().bodies();
    let html = html.unwrap_or_default();
    assert!(html.contains("<b>Von:</b>") && html.contains("<b>Gesendet:</b>") && html.contains("<b>Betreff:</b>"), "{html}");
}

/// A reply whose blank lines above the quote were taken out: the signature goes in above it,
/// and the quote keeps its line.
#[test]
fn a_signature_goes_above_a_quote_that_starts_the_text() {
    let mut s = sample_session("signatures-quote-first");
    let desk = second_account(&mut s);
    s.run("account.setSignature", &json!({"account": desk, "name": "Desk", "signature": "FD"})).unwrap();
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": null})).unwrap();
    s.run("list.open", &key_of(&s, "Your proof for the festival poster is ready")).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let c = s.compose.as_mut().unwrap();
    assert!(c.body.starts_with("\n\n"), "{:?}", c.body);
    c.body.replace_range(..2, "");
    c.styles.chars.drain(..2);
    c.styles.paras.drain(..2);
    assert_eq!(c.styles.paras.first().map(|p| p.rule), Some(true), "the quote starts it");
    s.run("compose.update", &json!({"account": desk})).unwrap();
    assert!(body(&s).starts_with("-- \nFD\n\n\nFrom:"), "{:?}", body(&s));
    rule_over_quote(&s);
}

/// What can't be: names on two lines, too long, taken already; junk for the defaults; an
/// empty signature removes the one named.
#[test]
fn signature_names_and_defaults_refuse_junk() {
    let mut s = sample_session("signatures-junk");
    for bad in [json!(""), json!("a\nb"), json!("x".repeat(65)), json!(" \t ")] {
        assert!(s.run("account.setSignature", &json!({"account": "sample", "name": bad, "signature": "x"})).is_err(), "{bad}");
    }
    s.run("account.setSignature", &json!({"account": "sample", "name": "Two", "signature": "2"})).unwrap();
    assert!(s.run("account.setSignature", &json!({"account": "sample", "was": "Two", "name": "signature", "signature": "2"})).is_err(), "taken");
    for bad in [json!(3), json!(["x"]), json!({"a": 1})] {
        assert!(s.run("account.signatureDefaults", &json!({"account": "sample", "new": bad})).is_err());
    }
    assert!(s.run("account.signatures", &json!({"account": "nobody"})).is_err());
    s.run("account.setSignature", &json!({"account": "sample", "name": "Two", "signature": "  ", "html": "<p> </p>"})).unwrap();
    assert!(s.account("sample").unwrap().config.signature_named("Two").is_none(), "emptied: removed");
    // A huge signature is cut, not refused.
    s.run("account.setSignature", &json!({"account": "sample", "name": "Big", "signature": "é".repeat(50_000)})).unwrap();
    assert_eq!(s.signature_of("sample", "big").unwrap().text.chars().count(), 10_000);
    // No message being written: Insert signature can't.
    assert!(s.run("compose.insertSignature", &json!({"name": "Big"})).is_err());
}

/// The signature put in is the last one above the quote: a copy of its text written above it
/// (a `mailto:` link's words, or a message pasted in) is the writer's, never swapped or styled.
#[test]
fn a_copy_of_the_signature_in_the_text_is_left_alone() {
    let mut s = sample_session("signatures-copy");
    s.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "R."})).unwrap();
    let link = "mailto:lee@greenhouse.example?body=As%20signed%3A%0A--%20%0ARiley%20Moreno%20%C2%B7%20Studio%20Lantern%0Athanks";
    s.run("mail.mailto", &json!({ "url": link })).unwrap();
    let b = body(&s);
    assert_eq!(b.matches("Riley Moreno · Studio Lantern").count(), 2, "{b:?}");
    s.run("compose.insertSignature", &json!({"name": "Short"})).unwrap();
    assert_eq!(body(&s), "As signed:\n-- \nRiley Moreno · Studio Lantern\nthanks\n\n-- \nR.", "the one put in replaced, the writer's copy kept");
}

/// Insert signature with no place given, in a reply with none: above the quote, where a
/// signature goes, not under the original at the very end.
#[test]
fn insert_signature_goes_above_the_quote_of_a_reply() {
    let mut s = sample_session("signatures-insert-reply");
    s.run("account.signatureDefaults", &json!({"account": "sample", "reply": null})).unwrap();
    s.run("list.open", &key_of(&s, "Your proof for the festival poster is ready")).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    s.run("compose.insertSignature", &json!({})).unwrap();
    let b = body(&s);
    assert!(b.starts_with("\n\n-- \nRiley Moreno · Studio Lantern\n\n"), "{b:?}");
    assert!(!b.trim_end().ends_with("Studio Lantern"), "not under the quote: {b:?}");
    rule_over_quote(&s);
}

/// A picture of the message's own whose `cid:` only starts like a signature's (another
/// sender's `signature.png@…`) is the message's, not the signature's: taken out of the text while
/// a signature goes in and put back, it's still sent with the message.
#[test]
fn a_picture_named_like_a_signatures_stays_with_the_message() {
    let mut s = sample_session("signature-like-cid");
    let png = crate::sample::sample_png();
    s.run("account.setSignature", &with_picture("Logo", "Riley", &png)).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    let theirs = "signature.png@01DA2B3C.4D5E6F70";
    let picture = mime::InlinePicture { cid: theirs.into(), name: "signature.png".into(), mime: "image/png".into(), data: png.clone() };
    // In the message's pictures, out of its text (cut, to be pasted back).
    s.compose.as_mut().unwrap().inline.push(picture);
    s.run("compose.insertSignature", &json!({"name": "Logo"})).unwrap();
    let c = s.compose.as_mut().unwrap();
    crate::cmd::insert_picture_at(c, 0, theirs, None);
    let (_, html, pictures) = c.bodies();
    assert!(html.is_some_and(|h| h.contains(&format!("cid:{theirs}"))));
    assert!(pictures.iter().any(|p| p.cid == theirs && p.data == png), "{:?}", pictures.iter().map(|p| &p.cid).collect::<Vec<_>>());
    // The signature's own picture is there once, under the message's tag.
    let tag = c.signature_tag.clone();
    assert_eq!(pictures.iter().filter(|p| mime::signature_cid_tag(&p.cid) == Some(tag.as_str())).count(), 1);
}

/// Issue #1: a signature goes into the message being written from the message itself.
#[test]
fn a_signature_goes_in_from_the_message() {
    let mut s = sample_session("insert-signature");
    s.run("account.setSignature", &json!({"account": "sample", "signature": ""})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.compose.as_mut().unwrap().body = "Hello there".into();
    assert!(s.run("compose.insertSignature", &json!({})).is_err(), "no signature yet");
    s.run("account.setSignature", &json!({"account": "sample", "signature": "Riley\nStudio"})).unwrap();
    let r = s.run("compose.insertSignature", &json!({"at": 5})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Hello\n-- \nRiley\nStudio\n there");
    assert_eq!(r["end"], 23);
    // One already there is replaced, wherever the cursor is.
    s.run("account.setSignature", &json!({"account": "sample", "signature": "R."})).unwrap();
    s.run("compose.insertSignature", &json!({"at": 9999})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Hello\n-- \nR.\n there");
    // A reply made with the old signature: that one is replaced.
    let c = s.compose.as_mut().unwrap();
    c.signature = "-- \nOld".into();
    c.set_text("Hi\n\n-- \nOld\n\n> quoted".into());
    s.run("compose.insertSignature", &json!({})).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Hi\n\n-- \nR.\n\n> quoted");
}

/// Issue #1: a signature pasted from Outlook keeps its look: kept as HTML, and put into new
/// messages, replies and Insert signature with it; its text is the plain-text twin.
#[test]
fn a_formatted_signature_keeps_its_look() {
    let mut s = sample_session("formatted-signature");
    let html = "<p class=MsoNormal><b><span style='color:#BFBFBF'>Company bv</span></b></p>\
                <p class=MsoNormal>An street 1<br><a href=\"http://www.company.com/\">www.company.com</a></p>\
                <p class=MsoNormal><i>Confidential.</i></p>";
    s.run("account.setSignature", &json!({"account": "sample", "signature": "ignored", "html": html})).unwrap();
    let config = s.default_signature("sample", false).unwrap();
    assert_eq!(config.text, "Company bv\nAn street 1\nwww.company.com\nConfidential.");
    assert!(!config.html.is_empty());
    let check = |s: &Session| {
        let c = s.compose.as_ref().unwrap();
        let at = c.body.find("Company bv").map(|b| c.body[..b].chars().count()).unwrap();
        let st = c.styles.style(at);
        assert!(st.bold && st.color == Some([0xBF, 0xBF, 0xBF]), "{st:?}");
        let link = c.body.find("www.company").map(|b| c.body[..b].chars().count()).unwrap();
        assert_eq!(c.styles.style(link).link.as_deref(), Some("http://www.company.com/"));
        assert!(!c.styles.style(0).bold, "the text before it stays as it was");
        assert_eq!(c.styles.chars.len(), c.body.chars().count());
        let html = mailcraft_mime::rich::to_html(&c.body, &c.styles);
        assert!(html.contains("http://www.company.com/"), "{html}");
    };
    s.run("mail.new", &json!({})).unwrap();
    assert!(s.compose.as_ref().unwrap().body.ends_with("-- \nCompany bv\nAn street 1\nwww.company.com\nConfidential."));
    check(&s);
    assert!(!s.compose_written(), "a message with only its signature has nothing written");
    // Insert signature replaces it, keeping the look.
    s.run("compose.insertSignature", &json!({})).unwrap();
    check(&s);
    s.run("compose.discard", &json!({})).unwrap();
    assert!(s.compose.is_none());
    let k = s.list.first().map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": k.to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    check(&s);
    // Saved plain again, the look goes.
    s.run("account.setSignature", &json!({"account": "sample", "signature": "R."})).unwrap();
    assert!(s.default_signature("sample", false).unwrap().html.is_empty());
    assert!(s.run("account.setSignature", &json!({"account": "sample", "signature": "x", "html": "<p><b>\u{0}"})).is_ok(), "junk HTML");
}

/// Without the `-- ` line (#354), as Outlook puts a signature in: new messages, replies and a
/// signature chosen from the menu have none, and the signature is still found, switched and
/// sent as its HTML code. A draft saved without it comes back without it.
#[test]
fn signatures_go_in_without_their_line_when_asked() {
    let mut s = sample_session("signature-no-line");
    assert!(s.prefs.signature_line, "the line, as it starts");
    s.run("options.signatureLine", &json!({"on": false})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    assert!(body(&s).ends_with("\n\nRiley Moreno · Studio Lantern") && !body(&s).contains("--"), "{:?}", body(&s));
    s.run("account.setSignature", &json!({"account": "sample", "name": "Short", "signature": "Riley"})).unwrap();
    s.run("compose.insertSignature", &json!({"name": "Short"})).unwrap();
    assert!(body(&s).ends_with("\n\nRiley") && !body(&s).contains("Lantern"), "switched: {:?}", body(&s));
    s.run("compose.discard", &json!({})).unwrap();
    let k = key_of(&s, "Your proof for the festival poster is ready");
    s.run("list.open", &k).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    assert!(body(&s).starts_with("\n\nRiley Moreno · Studio Lantern\n\n") && !body(&s).contains("-- \n"), "{:?}", body(&s));
    s.run("compose.discard", &json!({})).unwrap();

    // Its HTML code stands for the whole of its text, and is what's sent.
    let code = "<table><tr><td><b>Riley Moreno</b></td><td>Producer</td></tr></table>";
    s.run("account.setSignature", &json!({"account": "sample", "name": "Signature", "signature": "", "code": code})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    let c = s.compose.clone().unwrap();
    let card = c.signature_card().expect("the code's place");
    assert_eq!(c.body.chars().skip(card.start).take(card.len()).collect::<String>(), c.signature, "the whole signature: {:?}", c.body);
    let html = c.bodies_with(&c.signature_code).1.unwrap_or_default();
    assert!(html.contains("<table") && !html.contains("-- "), "{html}");
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "No line", "body": format!("Hello Ann,{}", c.body)})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.discard", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Drafts"})).unwrap();
    let key = key_of(&s, "No line");
    s.run("list.open", &key).unwrap();
    s.run("draft.edit", &key).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.body.starts_with("Hello Ann,") && !c.body.contains("--") && c.signature_at().is_some(), "{:?}", c.body);
    // With the line, a draft keeps it too, as it was written.
    s.run("compose.discard", &json!({})).unwrap();
    s.run("options.signatureLine", &json!({"on": true})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    assert!(s.compose.as_ref().unwrap().body.contains("-- \n"), "back on");
}
