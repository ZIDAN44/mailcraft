use super::super::{Align, DEFAULT_SIZE, List, Style, to_html, to_html_within};
use super::*;

fn bullets() -> (String, Styles) {
    let text = "a  b\n\nc".to_string();
    let mut st = Styles::plain(&text);
    st.paras[0].list = List::Bullet;
    (text, st)
}

/// A table of two cells, the second centred and both written in, a text in two pieces after it.
fn original() -> String {
    let (text, st) = bullets();
    let mut apart = Apart::default();
    let (one, two) = (apart.keep(&to_html(&text, &st), false), apart.keep(&to_html_within(&text, &st, Align::Center), false));
    let quoted = apart.keep(&to_html("Theirs", &Styles::plain("Theirs")), false);
    let mine = apart.keep(&cited::own_words(&to_html(&text, &st)), true);
    let table = format!("<table><tr><td>{one}</td><td align=\"center\">{two}</td></tr></table>");
    apart.back(&format!("{}{mine}", cited::quoted(&format!("{table}{quoted}")))).expect("all there")
}

#[test]
fn each_text_comes_back_in_its_place() {
    let back = read(&original()).expect("written in");
    let (text, st) = bullets();
    assert_eq!(back.texts.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [0, 1, 2]);
    for (_, (t, s)) in back.texts.iter().take(2) {
        assert_eq!(t, &text);
        assert!(s.paras.iter().zip(&st.paras).all(|(a, b)| (a.list, a.align, a.quote) == (b.list, Align::Left, false)), "{s:?}");
    }
    let (t, s) = &back.texts[2].1;
    assert_eq!(t, &format!("Theirs\n{text}"));
    assert_eq!(s.paras.iter().map(|p| (p.quote, p.list)).collect::<Vec<_>>()[..2], [(true, List::None), (false, List::Bullet)]);
    assert!(back.quoted && !format!("{:?}", back.blocks).contains(EDITED));
}

/// A server that wrote the layout anew (found in review: one mark run into another lost every
/// text): read as mail is, each text is there still, two that came to one in one.
#[test]
fn a_layout_written_anew_keeps_the_texts() {
    let html = original().replace("<table>", "<table class=x>");
    let back = read(&html).expect("written in");
    assert_eq!(back.texts.len(), 3);
    let (text, _) = bullets();
    let flat = html.replace("<table class=x><tr><td>", "<p>").replace("</td><td align=\"center\">", "").replace("</td></tr></table>", "");
    let back = read(&flat).expect("written in");
    assert_eq!(back.texts.len(), 1);
    assert_eq!(back.texts[0].1.0, format!("{text}\n{text}\nTheirs\n{text}"));
    assert_eq!(back.texts[0].1.1.paras[0].list, List::Bullet);
}

/// The characters MailCraft marks with, typed (icon fonts have pictures there): kept.
#[test]
fn a_character_used_as_a_mark_is_kept() {
    let typed = "\u{E006}1\u{E006} \u{E007}";
    let mut apart = Apart::default();
    let piece = apart.keep(&to_html(typed, &Styles::plain(typed)), false);
    let back = read(&apart.back(&crate::quote_html(&piece, &[], &[])).unwrap()).unwrap();
    assert_eq!(back.texts[0].1.0, typed);
    // One in the layout is no mark.
    let odd = format!("<table background=\"x\u{E006}7\u{E006}\"><tr><td>{}a</div></td></tr></table>", open(CLASS));
    assert!(read(&odd).is_some_and(|e| e.texts.len() == 1));
}

/// Nothing changed in it, a text gone or one put in twice: read as it was before.
#[test]
fn anything_else_is_read_as_it_came() {
    assert!(read("<p>Hi</p>").is_none());
    let html = original();
    assert!(read(&html.replace(CLOSE, "")).is_none());
    assert!(read(&html.replacen(&open(CLASS), &open(MORE_CLASS), 1)).is_none());
    assert!(Apart(vec!["x".into()]).back("no mark").is_none());
    assert!(Apart::default().back(&mark(0)).is_none());
    assert!(!cited::unmarked(&html).contains("mailcraft-"));
}

/// Mail is anyone's: any cut of it is read without a fault.
#[test]
fn any_piece_is_harmless() {
    let html = original();
    for cut in (0..=html.len()).step_by(7) {
        for piece in [html.get(..cut), html.get(cut..)].into_iter().flatten() {
            let _ = read(piece);
        }
    }
}

/// Found while writing it and in review: each text's end was looked for through all that follows,
/// and a text in many pieces was fitted again for each. Many are read in time that grows as they do.
#[test]
fn many_texts_are_read_at_once() {
    let many = |n: usize, class: &str| {
        let one = |class| format!("{}{}</div>\n", open(class), to_html("a", &Styles::plain("a")));
        format!("{}{}", one(CLASS), one(class).repeat(n))
    };
    let time = |html: &str| {
        let start = std::time::Instant::now();
        assert!(read(html).is_some());
        start.elapsed()
    };
    for class in [CLASS, MORE_CLASS] {
        let (few, lots) = (many(200, class), many(4_000, class));
        let ordinary = time(&few);
        let took = time(&lots);
        assert!(took < ordinary * 20 * 6 + std::time::Duration::from_millis(300), "{class}: {took:?}, {ordinary:?} for a 20th of it");
    }
}

proptest::proptest! {
    /// Whatever is written in an original, in a cell lined up any way or between its paragraphs,
    /// quoted or one's own, comes back as it was.
    #[test]
    fn whatever_is_written_in_comes_back(
        one in super::super::read_back::tests::message(),
        two in super::super::read_back::tests::message(),
        side in 0usize..3,
    ) {
        let (align, attr) = [(Align::Left, ""), (Align::Center, " align=\"center\""), (Align::Right, " align=\"right\"")][side];
        let mut apart = Apart::default();
        let cell = apart.keep(&to_html_within(&one.0, &one.1, align), false);
        // (Two cells, as a message laid out in columns has.)
        let mut out = cited::quoted(&format!("<table width=\"600\"><tr><td{attr}>{cell}</td><td></td></tr></table>"));
        for (i, (quoted, t, s)) in cited::runs(&two.0, &two.1).into_iter().enumerate() {
            let html = to_html(&t, &s);
            out.push_str(&if quoted { cited::quoted(&apart.keep(&html, i > 0)) } else { apart.keep(&cited::own_words(&html), i > 0) });
        }
        let html = apart.back(&crate::quote_html(&out, &[], &[])).expect("all there");
        let back = read(&html).expect("where it was");
        proptest::prop_assert_eq!(back.texts.len(), 2);
        for ((_, (t, s)), (text, styles)) in back.texts.iter().zip([&one, &two]) {
            proptest::prop_assert_eq!(t, text);
            // (A rule isn't lined up.)
            for (a, b) in s.paras.iter().zip(&styles.paras) {
                proptest::prop_assert_eq!((a.list, a.indent, a.rule), (b.list, b.indent, b.rule));
                proptest::prop_assert!(a.rule || a.align == b.align);
                proptest::prop_assert_eq!(a.quote, b.quote);
            }
            proptest::prop_assert_eq!(to_html(t, &looks(t, s)), to_html(text, &looks(text, styles)));
        }
    }
}

/// How `text` looks, its lines' quoting aside (compared on its own) and MailCraft's own size as
/// none, which it is.
fn looks(text: &str, s: &Styles) -> Styles {
    let mut s = s.clone();
    s.restyle(text, 0..text.chars().count(), |st| Style { size: st.size.filter(|z| *z != DEFAULT_SIZE), ..st.clone() });
    s.set_quoted(false);
    s.paras.iter_mut().filter(|p| p.rule).for_each(|p| p.align = Align::Left);
    s
}
