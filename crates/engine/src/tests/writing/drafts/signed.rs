//! The signature of a draft opened again: known for what it is by what the draft says of it, and
//! nothing else taken for it, whatever the writer typed and the original under a reply holds.

use mailcraft_mime::rich::Styles;

use super::as_written::{again, write};
use super::*;

/// A signature of plain text or formatted is known for one when its draft is opened again: it
/// follows From, and another put in takes its place (it was taken for the writer's own text).
#[test]
fn a_signature_opened_again_is_one() {
    let mut s = sample_session("all-of-it-known");
    for line in [true, false] {
        s.run("options.signatureLine", &json!({"on": line})).unwrap();
        for (name, text) in [("Short", "Riley"), ("Work", "Riley\nProducer"), ("Home", "R.")] {
            s.run("account.setSignature", &json!({"account": "sample", "name": name, "signature": text})).unwrap();
        }
        s.run("account.setSignature", &json!({"account": "sample", "name": "Code", "signature": "Riley Moreno", "code": "<p>Riley Moreno</p>"}))
            .unwrap();
        for name in ["Short", "Work", "Code"] {
            let subject = format!("{name} {line}");
            s.run("mail.new", &json!({})).unwrap();
            s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject, "body": "Riley\nHi"})).unwrap();
            s.compose.as_mut().unwrap().signature.clear();
            let sig = s.signature_of("sample", name).unwrap();
            s.put_signature(Some(&sig), None).unwrap();
            let was = s.compose.clone().unwrap();
            let c = again(&mut s, &subject);
            assert_eq!((&c.signature, &c.signature_name, c.signature_at()), (&was.signature, &was.signature_name, was.signature_at()), "{subject}");
            let home = s.signature_of("sample", "Home").unwrap();
            s.put_signature(Some(&home), None).unwrap();
            let c = s.compose.as_ref().unwrap();
            assert_eq!(c.body, format!("Riley\nHi\n\n{}R.", if line { "-- \n" } else { "" }), "{subject}");
            s.run("compose.discard", &json!({})).unwrap();
        }
    }
}

/// What the writer typed, and what's in the original, is never taken for the signature (found in
/// review: with a signature that is a name, switching From changed the sender's own words).
#[test]
fn no_other_words_are_taken_for_the_signature() {
    let mut s = sample_session("all-of-it-not-signed");
    for (name, text) in [("Riley", "Riley"), ("Address", "Riley Moreno\nStudio Producer\nLondon"), ("Shop", "The Shop")] {
        s.run("account.setSignature", &json!({"account": "sample", "name": name, "signature": text})).unwrap();
    }
    let shop = s.signature_of("sample", "Shop").unwrap();
    let rule = mailcraft_mime::markup::RULE;
    let originals = [
        format!("\n\n{rule}\nFrom: Riley <r@x.example>\nSent: Monday\nTo: me\nSubject: Hi\n\nSee you\n\n-- \nRiley"),
        format!("\n\n{rule}\nOn Monday, Riley wrote:\nSee you\nRiley"),
        "\n\n-----Original Message-----\nSee you\n-- \nRiley".to_string(),
        "\n\nOn Monday, Riley wrote:\n\nSee you\n-- \nRiley".to_string(),
        String::new(),
    ];
    let texts = ["Thanks,\nRiley", "Riley\nis coming too.", "Riley Moreno\nStudio Producer\nLondon\nis where to send it", "-- \nRiley is here"];
    let mut round = 0;
    for line in [true, false] {
        s.run("options.signatureLine", &json!({"on": line})).unwrap();
        for original in &originals {
            for text in texts {
                for signed in [true, false] {
                    round += 1;
                    let subject = format!("Not {round}");
                    let marked = if line { "-- \nRiley" } else { "Riley" };
                    let own = if signed { format!("{text}\n\n{marked}") } else { text.to_string() };
                    s.run("mail.new", &json!({})).unwrap();
                    s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject, "body": format!("{own}{original}")})).unwrap();
                    let c = s.compose.as_mut().unwrap();
                    // The line over an original, as a reply has it drawn.
                    let drawn = original.contains(rule);
                    if drawn {
                        let n = c.body.split('\n').position(|l| l == rule).unwrap();
                        let (body, mut st) = (c.body.replace(rule, ""), Styles::plain(""));
                        st.fit(&body);
                        st.paras[n].rule = true;
                        (c.body, c.styles) = (body, st);
                    }
                    c.plain = true;
                    c.signature = if signed { marked.into() } else { String::new() };
                    c.find_signature();
                    // (Only one that's the message's own, as it's found while it's written.)
                    if signed && c.signature_at() != Some(own.len() - marked.len()) {
                        c.signature.clear();
                    }
                    let known = !c.signature.is_empty();
                    assert!(known || !signed || !(drawn || original.is_empty()), "{subject}");
                    let was = (c.body.clone(), c.styles.paras.clone());
                    let c = again(&mut s, &subject);
                    assert_eq!((c.bodies().0, c.bodies().1), (format!("{own}{original}"), None), "{subject}");
                    assert_eq!((c.body.clone(), c.styles.paras.clone()), was, "{subject}");
                    if known {
                        assert_eq!((c.signature.as_str(), c.signature_name.as_str()), (marked, "Riley"), "{subject}");
                    }
                    let found = c.signature_at();
                    assert!(found.is_none_or(|at| signed && at == own.len() - marked.len()), "{subject}: {found:?} {own:?}{original:?}");
                    if found.is_some() {
                        s.put_signature(Some(&shop), None).unwrap();
                        let now = s.compose.as_ref().unwrap().bodies().0;
                        let new = if line { "-- \nThe Shop" } else { "The Shop" };
                        assert_eq!(now, format!("{text}\n\n{new}{original}"), "{subject}");
                    }
                    s.run("compose.discard", &json!({})).unwrap();
                }
            }
        }
    }
}

/// One that's gone from the settings, or changed there, since the draft was kept is still the
/// signature of that draft; one with HTML code in a message set to plain text has its code again.
#[test]
fn a_signature_changed_in_the_settings_since_is_still_the_drafts() {
    let mut s = sample_session("all-of-it-since");
    s.run("options.signatureLine", &json!({"on": false})).unwrap();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Work", "signature": "Riley\nProducer"})).unwrap();
    let sig = s.signature_of("sample", "Work").unwrap();
    write(&mut s, "Since", "Hi", &[]);
    s.compose.as_mut().unwrap().signature.clear();
    s.put_signature(Some(&sig), None).unwrap();
    let was = s.compose.clone().unwrap();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Work", "signature": "Riley\nDirector"})).unwrap();
    let c = again(&mut s, "Since");
    assert_eq!((c.signature, c.body), (was.signature, was.body));
    s.run("compose.discard", &json!({})).unwrap();

    let code = "<table><tr><td>Riley</td><td>Studio</td></tr></table>";
    s.run("account.setSignature", &json!({"account": "sample", "name": "Code", "signature": "", "code": code})).unwrap();
    let sig = s.signature_of("sample", "Code").unwrap();
    write(&mut s, "Plain code", "Hi", &[]);
    s.compose.as_mut().unwrap().signature.clear();
    s.put_signature(Some(&sig), None).unwrap();
    s.run("compose.format", &json!({"plain": true})).unwrap();
    let was = s.compose.clone().unwrap();
    let c = again(&mut s, "Plain code");
    assert_eq!((c.bodies_with(&c.signature_code), c.plain), (was.bodies_with(&was.signature_code), true));
    s.run("compose.format", &json!({"plain": false})).unwrap();
    let c = s.compose.clone().unwrap();
    assert!(c.bodies_with(&c.signature_code).1.is_some_and(|h| h.contains("<td>Studio</td>")));
}

/// A signature taken out is gone: its words in a sentence typed after are the writer's ("Ask Riley
/// today." went as "Ask The Shop today." once From was changed).
#[test]
fn a_signatures_words_in_a_sentence_are_the_writers() {
    let mut s = sample_session("all-of-it-sentence");
    s.run("options.signatureLine", &json!({"on": false})).unwrap();
    for (name, text) in [("Riley", "Riley"), ("Shop", "The Shop")] {
        s.run("account.setSignature", &json!({"account": "sample", "name": name, "signature": text})).unwrap();
    }
    s.run("account.setSignature", &json!({"account": "sample", "name": "Drawn", "signature": "", "code": "<p>Riley</p>"})).unwrap();
    let texts = ["Ask Riley today.", "Dear Riley", "Riley, hello", "Hi Ann,\n\nRiley is out today.", "Rileys"];
    for (name, text) in ["Riley", "Drawn"].into_iter().flat_map(|name| texts.map(|text| (name, text))) {
        write(&mut s, "Sentence", "Hi", &[]);
        let sig = s.signature_of("sample", name).unwrap();
        s.compose.as_mut().unwrap().signature.clear();
        s.put_signature(Some(&sig), None).unwrap();
        assert!(s.compose.as_ref().unwrap().signature_at().is_some());
        s.run("compose.update", &json!({"body": text})).unwrap();
        assert_eq!(s.compose.as_ref().unwrap().signature_at(), None, "{text}");
        assert_eq!(again(&mut s, "Sentence").signature, "", "{text}");
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A draft says what its text can't: that it's set to plain text, and which of two signatures
/// with the same words it has. What's sent says nothing of it.
#[test]
fn a_draft_says_how_it_was_written() {
    let mut s = sample_session("all-of-it-state");
    s.run("account.setSignature", &json!({"account": "sample", "name": "Words", "signature": "Riley Moreno"})).unwrap();
    s.run(
        "account.setSignature",
        &json!({"account": "sample", "name": "Card", "signature": "", "code": "<table><tr><td>Riley Moreno</td></tr></table>"}),
    )
    .unwrap();
    for (name, plain) in [("Words", false), ("Words", true), ("Card", false), ("Card", true)] {
        let subject = format!("{name} {plain}");
        write(&mut s, &subject, "Hi", &[]);
        let sig = s.signature_of("sample", name).unwrap();
        s.compose.as_mut().unwrap().signature.clear();
        s.put_signature(Some(&sig), None).unwrap();
        s.compose.as_mut().unwrap().plain = plain;
        let was = s.compose.clone().unwrap();
        let c = again(&mut s, &subject);
        assert_eq!((c.signature_name.as_str(), c.plain), (name, plain), "{subject}");
        assert_eq!((c.signature_code.trim().is_empty(), c.bodies_with(&c.signature_code)), (name == "Words", was.bodies_with(&was.signature_code)));
        for kept in [true, false] {
            let d = s.draft_of(&c, kept).unwrap();
            let (raw, _) = s.compose_bytes(&c, &d).unwrap();
            assert_eq!(String::from_utf8_lossy(&raw).contains(mailcraft_mime::STATE_HEADER), kept, "{subject}");
        }
        s.run("compose.discard", &json!({})).unwrap();
    }
    // Underscores typed over such a line are as they were typed, in a message not set to plain text.
    let body = format!("Hi\n{}\nFrom: the shop", mailcraft_mime::markup::RULE);
    write(&mut s, "Typed", &body, &[]);
    let c = again(&mut s, "Typed");
    assert_eq!((c.body.as_str(), c.plain), (body.as_str(), false));
}

/// A line that says nothing of use, whoever wrote it, is no signature's and stops nothing.
#[test]
fn a_damaged_note_on_a_draft_is_ignored() {
    let mut s = sample_session("all-of-it-damaged");
    write(&mut s, "Damaged", "x", &[]);
    again(&mut s, "Damaged");
    let key = draft_key(&mut s, "Damaged");
    let huge = usize::MAX;
    let marks = ["", "plain", "unset 1", "unset 0 0 0 text", "unset -1 2 ff", "other 1 1 zz code", "\u{e9} 1 1 1"];
    for mark in marks.map(String::from).into_iter().chain([format!("unset {huge} {huge} 0 text"), format!("unset 0 {huge} 0"), "9 ".repeat(4000)]) {
        let raw = format!("From: me@x.example\r\nX-MailCraft-Draft: {mark}\r\nMIME-Version: 1.0\r\n\r\nHello\r\nRiley\r\n");
        let c = s.compose_from_saved("sample", &key, raw.as_bytes()).unwrap();
        assert_eq!((c.body.as_str(), c.signature.as_str(), c.plain), ("Hello\nRiley", "", mark == "plain"), "{mark:.40}");
    }
}

/// What's put right before the drawn signature, right after it, or on both sides, has lines of its
/// own, the cursor after it still; the draft is the same once opened again.
#[test]
fn what_is_put_beside_the_drawn_signature_has_its_own_line() {
    let mut s = sample_session("all-of-it-beside");
    for (line, code) in [true, false].into_iter().flat_map(|l| [(l, "<p>Riley</p>"), (l, "<table><tr><td>Riley</td><td>Studio</td></tr></table>")]) {
        s.run("options.signatureLine", &json!({"on": line})).unwrap();
        s.run("account.setSignature", &json!({"account": "sample", "name": "Drawn", "signature": "", "code": code})).unwrap();
        write(&mut s, "Beside", "Hi", &[]);
        let sig = s.signature_of("sample", "Drawn").unwrap();
        s.compose.as_mut().unwrap().signature.clear();
        s.put_signature(Some(&sig), None).unwrap();
        let mut c = s.compose.clone().unwrap();
        let block = c.signature.clone();
        for before in [false, true] {
            let place = c.signature_place().unwrap();
            let at = if before { place.start } else { place.end };
            mailcraft_mime::rich::splice(&mut c.body, &mut c.styles, at..at, "xy", &Styles::plain("xy"));
            let cursor = c.part_tables(at + 2);
            assert_eq!(c.body.chars().skip(cursor - 2).take(2).collect::<String>(), "xy", "{code}");
        }
        assert_eq!(c.body, format!("Hi\n\nxy\n{block}\nxy"), "{code}");
        *s.compose.as_mut().unwrap() = c.clone();
        let back = again(&mut s, "Beside");
        assert_eq!((back.body, back.signature), (c.body.clone(), c.signature.clone()), "{code}");
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// The signature is the characters put in as it, wherever they go with the text, and no others that
/// read the same: typed once it's out, typed under it, or in the original under a reply.
#[test]
fn only_what_was_put_in_is_the_signature() {
    let mut s = sample_session("all-of-it-marked");
    s.run("options.signatureLine", &json!({"on": false})).unwrap();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Drawn", "signature": "", "code": "<p>Riley</p>"})).unwrap();
    s.run("account.setSignature", &json!({"account": "sample", "name": "Shop", "signature": "The Shop"})).unwrap();
    let (sig, shop) = (s.signature_of("sample", "Drawn").unwrap(), s.signature_of("sample", "Shop").unwrap());
    // Letter by letter, as the text box does.
    let type_in = |c: &mut crate::Compose, mut at: usize, text: &str| {
        for letter in text.chars() {
            let old = c.body.clone();
            let byte = old.char_indices().nth(at).map_or(old.len(), |(b, _)| b);
            c.body.insert(byte, letter);
            let styles = &mut c.styles;
            styles.edit_at(&old, &c.body, &Default::default(), Some(at + 1));
            at = c.part_tables(at + 1);
        }
    };
    let start = |s: &mut Session| {
        write(s, "Marked", "Hi", &[]);
        s.compose.as_mut().unwrap().signature.clear();
        s.put_signature(Some(&sig), None).unwrap();
        s.compose.clone().unwrap()
    };
    // Out, and its word typed in a sentence.
    let mut c = start(&mut s);
    let place = c.signature_place().unwrap();
    mailcraft_mime::rich::splice(&mut c.body, &mut c.styles, place.clone(), "", &Styles::plain(""));
    type_in(&mut c, place.start, "Riley is out today.");
    assert_eq!((c.body.as_str(), c.signature_at()), ("Hi\n\nRiley is out today.", None));
    // There, and the same typed under it: the card stays where it was.
    let mut c = start(&mut s);
    let end = c.signature_place().unwrap().end;
    type_in(&mut c, end, "Riley is coming too.");
    assert_eq!((c.body.as_str(), c.signature_place()), ("Hi\n\nRiley\nRiley is coming too.", Some(place.clone())));
    *s.compose.as_mut().unwrap() = c;
    s.put_signature(Some(&shop), None).unwrap();
    assert_eq!(s.compose.as_ref().unwrap().body, "Hi\n\nThe Shop\nRiley is coming too.");
    // A picture, a paste and a template beside it: each on a line of its own.
    let mut c = start(&mut s);
    *s.compose.as_mut().unwrap() = c.clone();
    s.run("compose.insertPicture", &json!({"name": "dot.png", "data": [1, 2, 3], "at": place.end})).unwrap();
    s.run("compose.pasteHtml", &json!({"html": "<b>new</b>", "at": place.start})).unwrap();
    let now = s.compose.clone().unwrap();
    assert_eq!(now.body, format!("Hi\n\nnew\nRiley\n{}", mailcraft_mime::rich::PICTURE));
    assert!(now.signature_place().is_some());
    // Cut and pasted elsewhere it's the signature there; copied, it's its words.
    let copied = c.copied(0..c.body.chars().count()).expect("it's among them");
    let text = c.body.clone();
    mailcraft_mime::rich::splice(&mut c.body, &mut c.styles, 0..text.chars().count(), "", &Styles::plain(""));
    assert_eq!(c.signature_at(), None);
    let end = c.paste_copied(0..0, &copied);
    assert_eq!((c.body.as_str(), c.signature_place()), (text.as_str(), Some(place.clone())));
    c.paste_copied(end..end, &copied.then("\nlast"));
    assert_eq!(c.signature_place(), Some(place.clone()), "{:?}", c.body);
    // In a reply whose line over the original is gone, the original's own isn't it.
    let mut c = start(&mut s);
    c.mode = Some(mailcraft_mime::ReplyMode::Reply);
    c.set_text("Hi\n\nRiley\n\nFrom: Ann <ann@x.example>\nSent: today\n\nhello\nRiley\nbye".into());
    assert_eq!(c.signature_place(), Some(place));
}

/// A message kept on this computer over a restart has the signature it had, and none once it was
/// taken out, whatever line reads like it; one an earlier MailCraft kept is looked through for it.
#[test]
fn a_message_kept_over_a_restart_has_its_signature() {
    let mut s = Session::open(Some(temp("signed-restart")), mailcraft_model::dates::Clock::new(NOW, 0));
    let mut c = crate::Compose { signature: "Riley".into(), signature_name: "Card".into(), ..Default::default() };
    c.set_text("Hi\n\nRiley\nRiley".into());
    c.styles.mark_signature(&c.body, 4..9);
    let mut out = c.clone();
    out.styles.forget_signature();
    let earlier = crate::Compose { marked: false, ..Session::as_kept(&out) };
    for (kept, at) in [(Session::as_kept(&c), Some(4)), (Session::as_kept(&out), None), (earlier, Some(10))] {
        s.store.as_ref().unwrap().save_doc("unsent.json", &vec![kept]).unwrap();
        s.composes.clear();
        s.restore_unsent();
        assert_eq!(s.composes.iter().map(|c| c.signature_at()).collect::<Vec<_>>(), [at]);
    }
}
