//! Engine tests: a message's paragraphs (bullets, numbers, indents, sides) and its spaces are the
//! same once it's saved in Drafts and opened again, and saved again.

use mailcraft_mime::rich::{Align, List, Para, Style, Styles};

use super::*;

/// `body` with its paragraphs laid out as `paras` say, in a message being written.
pub(super) fn write(s: &mut Session, subject: &str, body: &str, paras: &[(usize, Para)]) {
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject, "body": body})).unwrap();
    let c = s.compose.as_mut().unwrap();
    c.styles = Styles::plain(&c.body);
    for (line, p) in paras {
        c.styles.paras[*line] = *p;
    }
}

/// The message being written, saved in Drafts, put away and opened from there.
pub(super) fn again(s: &mut Session, subject: &str) -> crate::Compose {
    s.run("compose.saveDraft", &json!({})).unwrap();
    s.run("compose.discard", &json!({})).unwrap();
    let key = draft_key(s, subject);
    s.run("draft.edit", &json!({"key": key.to_id()})).unwrap();
    s.compose.clone().expect("being written again")
}

pub(super) fn html(c: &crate::Compose) -> String {
    c.bodies().1.unwrap_or_default()
}

/// `body` so laid out comes back as it was, goes as it would have gone, and a second time too.
fn comes_back(subject: &str, body: &str, paras: &[(usize, Para)]) {
    let mut s = sample_session(&format!("as-written-{}", subject.replace(' ', "-")));
    write(&mut s, subject, body, paras);
    let was = s.compose.clone().unwrap();
    for time in ["once", "twice"] {
        let c = again(&mut s, subject);
        assert_eq!(c.body, was.body, "{subject}, {time}");
        assert_eq!(c.styles.paras, was.styles.paras, "{subject}, {time}");
        assert_eq!(html(&c), html(&was), "{subject}, {time}");
    }
}

pub(super) fn list(list: List, indent: u8) -> Para {
    Para { list, indent, ..Default::default() }
}

#[test]
fn bullets_and_numbers_come_back() {
    let (dot, one) = (list(List::Bullet, 0), list(List::Number, 0));
    comes_back("Bullets", "To do:\none\ntwo\n\nThanks", &[(1, dot), (2, dot)]);
    comes_back("Numbers", "To do:\none\ntwo\nThanks", &[(1, one), (2, one)]);
    // One in another, one right after another, an empty one.
    let nested = [(0, dot), (1, list(List::Bullet, 1)), (2, dot), (3, one), (4, list(List::Number, 2)), (5, dot)];
    comes_back("Lists in lists", "a\nb\nc\nd\ne\n\nend", &nested);
}

#[test]
fn indents_come_back() {
    comes_back("Indents", "a\nb\nc\nd", &[(1, list(List::None, 1)), (2, list(List::None, 8))]);
}

#[test]
fn sides_come_back() {
    let side = |align| Para { align, ..Default::default() };
    comes_back("Sides", "a\nb\nc\nd", &[(1, side(Align::Center)), (2, side(Align::Right))]);
    let both = Para { list: List::Bullet, indent: 1, align: Align::Right, ..Default::default() };
    comes_back("Sides in a list", "a\nb\nc", &[(1, both), (2, Para { list: List::None, ..both })]);
}

#[test]
fn spaces_come_back() {
    // (Formatted, so it goes as HTML; the other goes as text alone, which kept them already.)
    let dot = [(0, list(List::Bullet, 0))];
    comes_back("Spaces", "one  two   three\n  in from the side\n\n\nthe end", &dot);
    comes_back("Spaces in text", "one  two   three\n  in from the side\nthe end", &[]);
}

/// So do underlined and struck-through words (which came back with a mark after each letter), a
/// link, and a word's own size.
#[test]
fn looks_come_back() {
    let mut s = sample_session("as-written-looks");
    write(&mut s, "Looks", "under struck link big", &[(0, list(List::Number, 0))]);
    let look = |c: &mut crate::Compose, range, f: fn(&mut Style)| {
        c.styles.restyle(&c.body, range, |s| {
            let mut s = s.clone();
            f(&mut s);
            s
        });
    };
    let c = s.compose.as_mut().unwrap();
    look(c, 0..5, |s| s.underline = true);
    look(c, 6..12, |s| s.strike = true);
    look(c, 13..17, |s| s.link = Some("https://studio.example/?a=1&b=2".into()));
    look(c, 18..21, |s| s.size = Some(20));
    let was = c.clone();
    for _ in 0..2 {
        let c = again(&mut s, "Looks");
        assert_eq!(c.body, was.body);
        assert!((0..21).all(|i| c.styles.style(i) == was.styles.style(i)), "{:?}", c.styles);
    }
}

/// Around a table and a signature written as HTML code, each part of the text comes back as it was
/// too, the empty lines in it with it, and what's sent is what was written.
#[test]
fn lists_beside_a_table_and_a_signature_come_back() {
    for line in [true, false] {
        let subject = if line { "Parts" } else { "Parts without a line" };
        let mut s = sample_session(&format!("as-written-parts-{line}"));
        s.run(
            "account.setSignature",
            &json!({"account": "sample", "signature": "", "code": "<table><tr><td>Riley</td><td>Producer</td></tr></table>"}),
        )
        .unwrap();
        s.run("options.signatureLine", &json!({"on": line})).unwrap();
        s.run("mail.new", &json!({})).unwrap();
        s.run("compose.update", &json!({"to": "ann@x.example", "subject": subject})).unwrap();
        let c = s.compose.as_mut().unwrap();
        let signature = c.signature.clone();
        assert_eq!(signature.starts_with("-- \n"), line, "{signature:?}");
        c.body = format!("\nTo  do:\none\ntwo\nso  far\n\n{signature}\n\nafter  it\nlast");
        c.styles = Styles::plain(&c.body);
        c.find_signature();
        let first_after = c.body.split('\n').position(|l| l == "after  it").unwrap();
        for (at, p) in [(2, list(List::Bullet, 0)), (3, list(List::Bullet, 1)), (first_after, list(List::Number, 0))] {
            c.styles.paras[at] = p;
        }
        // The table on a line of its own between the lists and the signature.
        let at = c.body.find("two").unwrap() + 3;
        assert_eq!(c.insert_table(at..at, 2, 2), Some(0));
        let was = c.clone();
        let sent = |c: &crate::Compose| c.bodies_with(&c.signature_code).1.unwrap_or_default();
        for time in ["once", "twice"] {
            let c = again(&mut s, subject);
            assert_eq!(c.body, was.body, "{subject}, {time}");
            assert_eq!(c.styles.paras, was.styles.paras, "{subject}, {time}");
            assert_eq!((c.tables.len(), c.table_places()), (1, was.table_places()), "{subject}, {time}");
            assert!(c.signature_at().is_some() && c.signature_at() == was.signature_at(), "{subject}, {time}");
            assert_eq!(sent(&c), sent(&was), "{subject}, {time}");
        }
    }
}

/// What goes out from a draft opened again has its list, not text that looks like one.
#[test]
fn a_draft_sent_has_its_list() {
    let mut s = sample_session("as-written-sent");
    write(&mut s, "List sent", "To do:\none\ntwo", &[(1, list(List::Bullet, 0)), (2, list(List::Bullet, 0))]);
    again(&mut s, "List sent");
    s.run("compose.send", &json!({})).unwrap();
    s.run("folder.open", &json!({"account": "sample", "folder": "Sent"})).unwrap();
    let sent = s.list.iter().find(|m| m.subject == "List sent").map(|m| m.key.clone()).expect("sent");
    let raw = s.store.as_ref().unwrap().read_body(&sent).unwrap();
    let html = mailcraft_mime::html_body(&raw).expect("as HTML");
    assert!(html.contains("<li>one</li>") && html.contains("<li>two</li>"), "{html}");
}

/// Found in review: all of a reply made a list, the line over the original in it, came back as
/// text, and the line was gone.
#[test]
fn a_rule_in_a_list_comes_back() {
    let one = list(List::Number, 0);
    comes_back("A rule in a list", "a\n\nFrom: Zoe\nb", &[(0, one), (1, Para { rule: true, ..one }), (2, one), (3, one)]);
}

/// Found in review: a table whose last row reads `--`, right above a signature that went in
/// without its own `-- `, was taken for that line, and the table was gone.
#[test]
fn a_table_above_a_signature_is_not_its_line() {
    let mut s = sample_session("as-written-dashes");
    s.run("account.setSignature", &json!({"account": "sample", "signature": "", "code": "<table><tr><td>Riley</td><td>Producer</td></tr></table>"}))
        .unwrap();
    s.run("options.signatureLine", &json!({"on": false})).unwrap();
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "ann@x.example", "subject": "Dashes"})).unwrap();
    let c = s.compose.as_mut().unwrap();
    c.body = format!("one\n{}", c.signature);
    c.styles = Styles::plain(&c.body);
    assert_eq!(c.insert_table(3..3, 1, 2), Some(0));
    c.in_table_cell(0, 0, |c| c.set_text("--".into())).unwrap();
    let was = c.clone();
    let c = again(&mut s, "Dashes");
    assert_eq!((c.body.as_str(), c.table_places()), (was.body.as_str(), was.table_places()));
}
