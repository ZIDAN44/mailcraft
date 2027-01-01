//! The drawn signature in the text box: what's done beside it, and its words in a cell.

use super::editing::*;
use super::*;

const CODES: [&str; 2] = ["<p>Riley</p>", "<table><tr><td>Riley</td><td>Studio</td></tr></table>"];

/// [`written`], signed with HTML code `code` and no `-- ` line, at the end.
fn signed(name: &str, code: &str) -> (MailApp, egui::Context) {
    let (mut a, ctx) = written(name, &[&["Paper", "12.50"]]);
    a.session.prefs.signature_line = false;
    a.run("account.setSignature", json!({"account": "sample", "name": "Card", "signature": "", "code": code}));
    let sig = a.session.signature_of("sample", "Card").unwrap();
    a.session.put_signature(Some(&sig), None).unwrap();
    frame(&ctx, &mut a, vec![]);
    assert!(compose(&a).signature_place().is_some());
    (a, ctx)
}

/// The cursor at character `at` of the message's text.
fn cursor(ctx: &egui::Context, a: &mut MailApp, at: usize) {
    a.ui.editor.as_mut().unwrap().refocus = Some(at..at);
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
}

/// Found in review: a table's cell with the signature's words in it isn't the signature, and what's
/// typed after them stays on their line.
#[test]
fn a_cell_with_the_signatures_words_is_written_in() {
    for code in CODES {
        let (mut a, ctx) = signed("signed-cell", code);
        ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 0)));
        typed(&ctx, &mut a, vec![]);
        press(&ctx, &mut a, Key::A, Modifiers::COMMAND);
        for letter in "Riley is here".chars() {
            typed(&ctx, &mut a, vec![Event::Text(letter.into())]);
        }
        assert_eq!(texts(&a, 0)[0], "Riley is here", "{code}");
        assert!(compose(&a).signature_place().is_some(), "{code}");
    }
}

/// Delete at the signature's end leaves the line under it as it was, its bullet too; letters
/// composed there (Chinese, Japanese) go on a line of their own, and Undo takes them out.
#[test]
fn the_line_under_the_signature_keeps_its_look() {
    for code in CODES {
        let (mut a, ctx) = signed("signed-under", code);
        let end = compose(&a).signature_place().unwrap().end;
        let c = a.session.compose.as_mut().unwrap();
        let under = mailcraft_engine::mime::rich::Styles::plain("\nend");
        mailcraft_engine::mime::rich::splice(&mut c.body, &mut c.styles, end..end, "\nend", &under);
        let last = c.styles.paras.len() - 1;
        c.styles.paras[last].list = mailcraft_engine::mime::rich::List::Bullet;
        let was = (c.body.clone(), c.styles.paras.clone());
        cursor(&ctx, &mut a, end);
        press(&ctx, &mut a, Key::Delete, Modifiers::NONE);
        let now = compose(&a);
        assert_eq!((now.body.clone(), now.styles.paras.clone()), was, "{code}");
        assert!(now.signature_place().is_some(), "{code}");

        cursor(&ctx, &mut a, end);
        for ime in [
            egui::ImeEvent::Preedit { text: "h".into(), active_range_chars: None },
            egui::ImeEvent::Preedit { text: "会".into(), active_range_chars: None },
            egui::ImeEvent::Commit("会".into()),
        ] {
            typed(&ctx, &mut a, vec![Event::Ime(ime)]);
        }
        typed(&ctx, &mut a, vec![Event::Text("y".into())]);
        let now = compose(&a);
        assert_eq!(now.signature_place().map(|r| r.end), Some(end), "{code}: {:?}", now.body);
        assert!(now.body.ends_with("\n会y\nend"), "{code}: {:?}", now.body);
    }
}

/// Cut and pasted elsewhere, the signature is the signature there (the clipboard has its words
/// alone); undone, it's back.
#[test]
fn the_signature_cut_is_pasted_back() {
    for code in CODES {
        let (mut a, ctx) = signed("signed-cut", code);
        let (was, whole) = (compose(&a).body.clone(), compose(&a).signature_place().unwrap());
        a.ui.editor.as_mut().unwrap().refocus = Some(whole.clone());
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        // (A drawn one goes with the line break before it.)
        let sel = a.ui.editor.as_ref().unwrap().sel.clone();
        let words: String = was.chars().skip(sel.start).take(sel.len()).collect();
        typed(&ctx, &mut a, vec![Event::Cut]);
        assert!(compose(&a).signature_place().is_none(), "{code}: {:?}", compose(&a).body);
        typed(&ctx, &mut a, vec![Event::Paste(words)]);
        assert_eq!((compose(&a).body.as_str(), compose(&a).signature_place()), (was.as_str(), Some(whole)), "{code}");
    }
}

/// A letter of it taken out and typed again, it's the signature again, and what's sent has its code.
#[test]
fn a_letter_of_the_signature_typed_again_leaves_it_one() {
    for code in ["", CODES[0]] {
        let (mut a, ctx) = signed("signed-again", CODES[0]);
        let words = json!({"account": "sample", "name": "Card", "signature": if code.is_empty() { "Riley" } else { "" }, "code": code});
        a.run("account.setSignature", words);
        let sig = a.session.signature_of("sample", "Card").unwrap();
        a.session.put_signature(Some(&sig), None).unwrap();
        frame(&ctx, &mut a, vec![]);
        let was = (compose(&a).body.clone(), compose(&a).signature_at().unwrap());
        let (start, end) = (was.0.chars().count() - 5, was.0.chars().count());
        for (at, away, letter) in [(end, Key::Backspace, "y"), (start, Key::Delete, "R"), (start + 3, Key::Backspace, "l")] {
            cursor(&ctx, &mut a, at);
            press(&ctx, &mut a, away, Modifiers::NONE);
            assert_eq!(compose(&a).signature_at(), None, "{code} {letter}: {:?}", compose(&a).body);
            typed(&ctx, &mut a, vec![Event::Text(letter.into())]);
            assert_eq!((&compose(&a).body, compose(&a).signature_at()), (&was.0, Some(was.1)), "{code} {letter}");
        }
        let c = compose(&a);
        let html = c.bodies_with(&c.signature_code).1.unwrap_or_default();
        assert_eq!(html.contains(mailcraft_engine::mime::SIGNATURE_CLASS), !code.is_empty(), "{html}");
        // Written on, it's the writer's.
        cursor(&ctx, &mut a, end);
        for letter in " is out".chars() {
            typed(&ctx, &mut a, vec![Event::Text(letter.into())]);
        }
        assert!(compose(&a).body.ends_with("\nRiley is out"), "{code}: {:?}", compose(&a).body);
        assert_eq!(compose(&a).signature_at(), None, "{code}");
    }
}

/// Words pasted over the signature are the writer's, those that read as it does too.
#[test]
fn words_pasted_over_the_signature_are_the_writers() {
    for words in ["Riley is out", "Ask Riley", "Riley\nStudio is open"] {
        let (mut a, ctx) = signed("signed-over", CODES[0]);
        let whole = compose(&a).signature_place().unwrap();
        a.ui.editor.as_mut().unwrap().refocus = Some(whole);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        typed(&ctx, &mut a, vec![Event::Paste(words.into())]);
        assert!(compose(&a).body.ends_with(&format!("\n\n{words}")), "{:?}", compose(&a).body);
        assert_eq!(compose(&a).signature_at(), None, "{words}");
        press(&ctx, &mut a, Key::Z, Modifiers::COMMAND);
        assert!(compose(&a).signature_place().is_some(), "{words}: Undo brings it back");
    }
}

/// Typed after all is selected and the cursor moved on, in one frame, nothing was replaced: the
/// signature is there. One with a letter typed again keeps its line when something's put in by it.
#[test]
fn the_signature_stays_one_beside_what_is_put_in() {
    let (mut a, ctx) = signed("signed-beside", CODES[0]);
    let was = compose(&a).body.clone();
    press(&ctx, &mut a, Key::A, Modifiers::COMMAND);
    cursor(&ctx, &mut a, 0);
    a.ui.editor.as_mut().unwrap().refocus = Some(0..was.chars().count());
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    typed(&ctx, &mut a, vec![key(Key::ArrowRight, Modifiers::NONE), Event::Text("x".into())]);
    assert_eq!(compose(&a).body, format!("{was}\nx"));
    assert!(compose(&a).signature_place().is_some());

    let (mut a, ctx) = signed("signed-beside-again", CODES[0]);
    let end = compose(&a).signature_place().unwrap().end;
    cursor(&ctx, &mut a, end);
    press(&ctx, &mut a, Key::Backspace, Modifiers::NONE);
    typed(&ctx, &mut a, vec![Event::Text("y".into())]);
    a.run("compose.insertPicture", json!({"name": "dot.png", "data": [1, 2, 3], "at": end}));
    a.run("compose.pasteHtml", json!({"html": "<b>new</b>", "at": end}));
    assert_eq!(compose(&a).signature_place().map(|r| r.end), Some(end), "{:?}", compose(&a).body);
    assert!(compose(&a).body.contains("\nRiley\nnew"), "{:?}", compose(&a).body);
}
