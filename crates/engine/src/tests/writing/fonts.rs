//! Engine tests: the font new messages are written in (issue #166), as Outlook's "New mail
//! messages" font: kept with the preferences, and sent as the message's own typeface.

use super::*;

/// Issue #323: a message written in a font prints in it (as it's read: Drafts, Sent), the
/// computer's font for it embedded in the PDF, as the app gives it (`print_typeface`). It
/// printed in the usual font. Without the computer's fonts, in the usual one.
#[test]
fn a_message_written_in_a_font_prints_in_it() {
    let Some(font) = super::files::system_font() else {
        if cfg!(any(windows, target_os = "macos")) {
            panic!("no system font to embed");
        }
        return;
    };
    let mut s = sample_session("print-font");
    s.run("options.composeFont", &json!({"font": "Testface"})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let (_, html, _) = s.compose.clone().unwrap().bodies();
    let raw = format!("From: riley@studio.example\r\nSubject: Plan\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{}", html.unwrap());
    s.run("compose.discard", &json!({})).unwrap();
    let k = key_of(&s, "Storyboard review on Thursday");
    s.run("list.open", &k).unwrap();
    s.reading.as_mut().unwrap().parsed = Some(std::sync::Arc::new(mailcraft_mime::parse(raw.as_bytes()).unwrap()));
    s.print_fonts = Some((font.clone(), None));
    let usual = String::from_utf8_lossy(&s.message_pdf().unwrap()).into_owned();
    assert!(usual.contains("MailCraftFont0") && !usual.contains("MailCraftFont2"), "no typefaces given: the usual font");
    let face: std::sync::Arc<[u8]> = std::sync::Arc::from(font);
    let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = std::sync::Arc::clone(&asked);
    s.print_typeface = Some(std::sync::Arc::new(move |name: &str, bold: bool| {
        seen.lock().unwrap().push((name.to_string(), bold));
        name.eq_ignore_ascii_case("Testface").then(|| std::sync::Arc::clone(&face))
    }));
    let printed = String::from_utf8_lossy(&s.message_pdf().unwrap()).into_owned();
    assert!(printed.contains("/BaseFont /MailCraftFont2"), "its typeface embedded");
    assert_eq!(*asked.lock().unwrap(), [("Testface".to_string(), false), ("Testface".to_string(), true)]);
}

#[test]
fn the_font_for_new_messages_is_kept_and_sent() {
    let mut s = sample_session("compose-font");
    assert_eq!(s.prefs.compose_font, None, "MailCraft's own unless chosen");
    assert_eq!(s.run("options.composeFont", &json!({"font": " Georgia "})).unwrap()["font"], "Georgia");
    // Not a name a style can carry: refused, the font kept.
    for bad in [json!({"font": ""}), json!({"font": "'\";<>"}), json!({"font": 7})] {
        assert!(s.run("options.composeFont", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.compose_font.as_deref(), Some("Georgia"));

    // A new message is written in it: sent as HTML in it, though nothing in it is formatted.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!(c.font.as_deref(), Some("Georgia"));
    let (text, html, _) = c.bodies();
    assert!(text.contains("Hello"));
    assert!(html.as_deref().is_some_and(|h| h.contains("font-family: 'Georgia', Aptos")), "{html:?}");
    // Plain text stays plain text.
    let mut plain = c.clone();
    plain.plain = true;
    assert_eq!(plain.bodies().1, None);
    s.run("compose.discard", &json!({})).unwrap();

    // A reply too.
    let key = s.list.first().map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let r = s.compose.clone().unwrap();
    assert_eq!(r.font.as_deref(), Some("Georgia"));
    assert!(r.bodies().1.is_some_and(|h| h.contains("'Georgia'")));
    s.run("compose.discard", &json!({})).unwrap();

    // Back to MailCraft's own: a new message with nothing formatted goes as text again.
    assert_eq!(s.run("options.composeFont", &json!({"font": null})).unwrap()["font"], json!(null));
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!(c.font, None);
    assert_eq!(c.bodies().1, None);

    // Kept with the preferences; read back from disk only as a name a style can carry.
    s.run("options.composeFont", &json!({"font": "Segoe UI"})).unwrap();
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["composeFont"], "Segoe UI");
    let mut read = saved.clone();
    read["composeFont"] = json!("x\"; color: red");
    let p: crate::Prefs = serde_json::from_value(read).unwrap();
    assert_eq!(p.compose_font.as_deref(), Some("x color red"));
    let mut none = saved;
    none["composeFont"] = json!("'\";");
    assert_eq!(serde_json::from_value::<crate::Prefs>(none).unwrap().compose_font, None);
}

/// The size new messages are written in (issue #267), with the font: kept with the
/// preferences, and sent as the message's own size.
#[test]
fn the_size_for_new_messages_is_kept_and_sent() {
    let mut s = sample_session("compose-size");
    assert_eq!(s.prefs.compose_size, None, "MailCraft's own unless chosen");
    assert_eq!(s.run("options.composeSize", &json!({"size": 14})).unwrap()["size"], 14);
    // Not one the size box offers: refused, the size kept.
    for bad in [json!({"size": 13}), json!({"size": 0}), json!({"size": 300}), json!({"size": -1}), json!({"size": "14"}), json!({"size": 14.5})] {
        assert!(s.run("options.composeSize", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.compose_size, Some(14));

    // A new message is written in it: sent as HTML in it, though nothing in it is formatted.
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!((c.size, c.base_size()), (Some(14), 14));
    let html = c.bodies().1.unwrap_or_default();
    assert!(html.contains("font-size: 14pt\">"), "{html}");
    let mut plain = c.clone();
    plain.plain = true;
    assert_eq!(plain.bodies().1, None, "plain text stays plain");
    s.run("compose.discard", &json!({})).unwrap();

    // A reply too.
    let key = s.list.first().map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("mail.reply", &json!({})).unwrap();
    let r = s.compose.clone().unwrap();
    assert_eq!(r.size, Some(14));
    assert!(r.bodies().1.is_some_and(|h| h.contains("font-size: 14pt")));
    s.run("compose.discard", &json!({})).unwrap();

    // MailCraft's own size, chosen, is no size of its own: a message with nothing formatted
    // goes as text again.
    assert_eq!(s.run("options.composeSize", &json!({"size": 11})).unwrap()["size"], json!(null));
    s.run("options.composeSize", &json!({"size": 18})).unwrap();
    assert_eq!(s.run("options.composeSize", &json!({"size": null})).unwrap()["size"], json!(null));
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    assert_eq!((c.size, c.bodies().1), (None, None));

    // Kept with the preferences; read back from disk only as a size the box offers.
    s.run("options.composeSize", &json!({"size": 9})).unwrap();
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["composeSize"], 9);
    for (on_disk, read) in [(json!(9), Some(9)), (json!(13), None), (json!(999), None), (json!("big"), None), (json!(-4), None)] {
        let mut p = saved.clone();
        p["composeSize"] = on_disk.clone();
        assert_eq!(serde_json::from_value::<crate::Prefs>(p).unwrap().compose_size, read, "{on_disk}");
    }
}

/// Compose messages in HTML (issue #305), as Outlook's "Compose messages in this format": a
/// message with nothing formatted goes as HTML too, so what the server adds to it (Exchange's
/// HTML signature) is added as HTML. It went as text, and the signature as plain text with it.
/// Off unless chosen; a message set to plain text stays plain text.
#[test]
fn new_messages_can_always_go_as_html() {
    let mut s = sample_session("compose-html");
    assert!(!s.prefs.compose_html, "off unless chosen");
    assert_eq!(s.run("options.composeHtml", &json!({"on": true})).unwrap()["on"], true);

    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    let c = s.compose.clone().unwrap();
    let (text, html, _) = c.bodies();
    assert!(text.contains("Hello"));
    assert!(html.as_deref().is_some_and(|h| h.contains("Hello")), "{html:?}");
    let mut plain = c.clone();
    plain.plain = true;
    assert_eq!(plain.bodies().1, None, "plain text stays plain text");
    s.run("compose.discard", &json!({})).unwrap();

    // A reply and a forward are written so too (with what they quote, they go as HTML anyway).
    let key = s.list.first().map(|m| m.key.clone()).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    for answer in ["mail.reply", "mail.forward"] {
        s.run(answer, &json!({})).unwrap();
        assert!(s.compose.as_ref().is_some_and(|c| c.html), "{answer}");
        s.run("compose.discard", &json!({})).unwrap();
    }

    // Off again: as text, as before.
    s.run("options.composeHtml", &json!({"on": false})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Plan", "body": "Hello"})).unwrap();
    assert_eq!(s.compose.clone().unwrap().bodies().1, None);
    // Kept with the preferences.
    s.run("options.composeHtml", &json!({"on": true})).unwrap();
    let saved = serde_json::to_value(&s.prefs).unwrap();
    assert_eq!(saved["composeHtml"], true);
}

/// Issue #323, again: a draft opened again from Drafts to carry on writing it came back in
/// MailCraft's own font, the font it was written in and a word's own font and size gone; sent
/// or saved again, it went in that. They stay.
#[test]
fn a_draft_opened_again_keeps_its_fonts() {
    let mut s = sample_session("draft-fonts");
    s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    s.run("options.composeSize", &json!({"size": 14})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Fonts kept", "body": "Hello Anna"})).unwrap();
    {
        let c = s.compose.as_mut().unwrap();
        c.styles = mailcraft_mime::rich::Styles::plain(&c.body);
        c.styles.restyle(&c.body, 6..10, |st| mailcraft_mime::rich::Style { font: Some("Courier New".into()), size: Some(18), ..st.clone() });
    }
    let (_, written, _) = s.compose.clone().unwrap().bodies();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.discard", &json!({})).unwrap();
    // Opened again where the font for new messages is another now.
    s.run("options.composeFont", &json!({"font": null})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Drafts"})).unwrap();
    let key = s.list.iter().find(|m| m.subject == "Fonts kept").map(|m| m.key.clone()).expect("in Drafts");
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let c = s.compose.clone().expect("being written again");
    assert_eq!(c.body, "Hello Anna");
    let at = |i: usize| c.styles.style(i);
    assert_eq!((at(0).font.as_deref(), at(0).size), (Some("Georgia"), Some(14)), "{written:?}");
    assert_eq!((at(7).font.as_deref(), at(7).size), (Some("Courier New"), Some(18)), "{written:?}");
    let (_, again, _) = c.bodies();
    let again = again.unwrap_or_default();
    assert!(again.contains("Georgia") && again.contains("font-family:'Courier New',sans-serif; font-size:18pt"), "{again}");
    s.run("compose.discard", &json!({})).unwrap();

    // With a table in it: the text after the table too (it's read apart from what's before).
    s.run("options.composeFont", &json!({"font": "Georgia"})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Prices kept", "body": "Prices below"})).unwrap();
    s.run("compose.pasteHtml", &json!({"html": "<table><tr><td>Paper</td><td>12.50</td></tr><tr><td>Ink</td><td>8.00</td></tr></table>"})).unwrap();
    let n = s.compose.as_ref().unwrap().body.chars().count();
    s.run("compose.pasteHtml", &json!({"html": "<p>Thanks</p>", "at": n})).unwrap();
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.discard", &json!({})).unwrap();
    s.run("options.composeFont", &json!({"font": null})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Drafts"})).unwrap();
    let key = s.list.iter().find(|m| m.subject == "Prices kept").map(|m| m.key.clone()).expect("in Drafts");
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    let c = s.compose.clone().expect("being written again");
    let last = c.body.chars().count() - 1;
    assert!(c.body.ends_with("Thanks"), "{:?}", c.body);
    assert_eq!(c.styles.style(0).font.as_deref(), Some("Georgia"), "before the table");
    assert_eq!(c.styles.style(last).font.as_deref(), Some("Georgia"), "after the table: {:?}", c.body);
}
