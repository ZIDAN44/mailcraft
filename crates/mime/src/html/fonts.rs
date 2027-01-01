//! Font sizes and typefaces of pasted HTML (a signature copied from Outlook or Word): the HTML
//! converter keeps bold, colours and links but not sizes or fonts, so where each element with
//! a `font-size` or `font-family` (or `<font size face>`) starts and ends is marked in its text
//! first, and the marks become the characters' sizes and fonts afterwards.

use crate::rich::{DEFAULT_SIZE, Style, Styles};

// Where a marked element starts (the next character, from `INDEX_BASE`, says which) and where
// the innermost ends ([`super::marks`]).
use super::marks::{FONT_END as END, FONT_INDEX as INDEX_BASE, FONT_START as START};
/// Most marked elements (the rest keep the size around them).
pub(super) const MAX_MARKS: usize = 3000;

/// What a marked element sets: its size in points and its typeface.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Font {
    pub size: Option<u8>,
    pub family: Option<String>,
}

use crate::html::{tag_attr as attr, void};

/// A typeface's name from a CSS `font-family` list: the first, unquoted, or `None` for a
/// generic one or MailCraft's own (Aptos).
pub(crate) fn family(v: &str) -> Option<String> {
    let first = v.split(',').next()?.trim().trim_matches(['"', '\'']).trim();
    let clean: String = first.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(64).collect();
    let generic = matches!(
        clean.to_ascii_lowercase().as_str(),
        "" | "serif" | "sans-serif" | "monospace" | "cursive" | "fantasy" | "system-ui" | "inherit" | "aptos"
    );
    (!generic).then_some(clean)
}

/// Points from pixels, as a whole size (7.5 is taken as 8).
pub(crate) fn points(px: f32) -> Option<u8> {
    let pt = (px * 0.75).round();
    (pt.is_finite() && pt >= 1.0).then(|| u8::try_from(pt.min(96.0) as u32).unwrap_or(DEFAULT_SIZE))
}

/// What a start tag sets, if it sets a size or typeface.
fn font_of(tag: &str, name: &str) -> Option<Font> {
    let mut f = Font::default();
    if let Some(style) = attr(tag, "style") {
        for decl in crate::css::pieces(style) {
            let Some((k, v)) = decl.split_once(':') else { continue };
            let v = v.trim().trim_end_matches("!important").trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "font-size" => f.size = crate::layout::font_px(v).and_then(points),
                "font-family" => f.family = family(v),
                "font" => {
                    // The shorthand: `[style] [weight] size[/line] family`.
                    for word in v.split_whitespace() {
                        if let Some(px) = crate::layout::font_px(word.split('/').next().unwrap_or("")) {
                            f.size = points(px);
                            let rest = v.split_once(word).map(|(_, r)| r).unwrap_or("");
                            f.family = family(rest.trim_start_matches(|c: char| c != ' ' && c != ',').trim());
                            break;
                        }
                    }
                }
                _ => {}
            }
        }
    }
    if name == "font" {
        if let Some(size) = attr(tag, "size") {
            f.size = crate::layout::font_attr_px(size).and_then(points).or(f.size);
        }
        if let Some(face) = attr(tag, "face") {
            f.family = family(face).or(f.family);
        }
    }
    (f != Font::default()).then_some(f)
}

/// Mark where each element with a size or typeface starts and ends; the fonts, by mark. Any mark
/// already in it is taken out first: pasted text that had one was read as a size or typeface.
pub(crate) fn mark(html: &str) -> (String, Vec<Font>) {
    let html = super::marks::without(html, |c| c == START || c == END);
    let html = html.as_ref();
    let lower = html.to_ascii_lowercase();
    let mut out = String::with_capacity(html.len() + 64);
    let mut fonts: Vec<Font> = Vec::new();
    // Open elements: (name, marked).
    let mut open: Vec<(String, bool)> = Vec::new();
    let mut raw: Option<String> = None;
    let mut i = 0;
    while let Some(off) = lower.get(i..).and_then(|r| r.find('<')) {
        let at = i + off;
        out.push_str(html.get(i..at).unwrap_or(""));
        let Some(close) = crate::html::tag_end(lower.as_bytes(), at + 1) else {
            out.push_str(html.get(at..).unwrap_or(""));
            return (out, fonts);
        };
        let tag = html.get(at..=close).unwrap_or("");
        let inner = lower.get(at + 1..close).unwrap_or("");
        let end_tag = inner.starts_with('/');
        let name: String = inner.trim_start_matches('/').chars().take_while(|c| c.is_ascii_alphanumeric() || *c == ':').collect();
        if let Some(r) = &raw {
            // Inside <style> or <script>: only its end matters.
            if end_tag && name == *r {
                raw = None;
            }
            out.push_str(tag);
            i = close + 1;
            continue;
        }
        if name.is_empty() || inner.starts_with('!') || inner.starts_with('?') {
            out.push_str(tag);
        } else if end_tag {
            if let Some(pos) = open.iter().rposition(|(n, _)| *n == name) {
                for (_, marked) in open.drain(pos..).rev() {
                    if marked {
                        out.push(END);
                    }
                }
            }
            out.push_str(tag);
        } else {
            out.push_str(tag);
            if matches!(name.as_str(), "style" | "script" | "title" | "head" | "xml") {
                raw = Some(name);
            } else if !void(&name) && !inner.trim_end().ends_with('/') {
                let font = font_of(tag, &name).filter(|_| fonts.len() < MAX_MARKS);
                let marked = font.is_some();
                if let Some(f) = font
                    && let Some(index) = char::from_u32(INDEX_BASE + u32::try_from(fonts.len()).unwrap_or(0))
                {
                    out.push(START);
                    out.push(index);
                    fonts.push(f);
                }
                if open.len() < 500 {
                    open.push((name, marked));
                }
            }
        }
        i = close + 1;
    }
    out.push_str(html.get(i..).unwrap_or(""));
    (out, fonts)
}

/// The marks in a converted text as its characters' sizes and typefaces: the text and styles
/// without them (a line left holding only marks goes too).
pub(crate) fn apply(text: &str, styles: &Styles, fonts: &[Font]) -> (String, Styles) {
    let mut stack: Vec<usize> = Vec::new();
    let mut lines: Vec<(Vec<(char, Style)>, bool)> = vec![(Vec::new(), false)];
    let mut chars = text.chars().enumerate().peekable();
    while let Some((i, c)) = chars.next() {
        match c {
            START => {
                if let Some((_, idx)) = chars.next() {
                    stack.push((idx as u32).saturating_sub(INDEX_BASE) as usize);
                }
                if let Some(l) = lines.last_mut() {
                    l.1 = true;
                }
            }
            END => {
                stack.pop();
                if let Some(l) = lines.last_mut() {
                    l.1 = true;
                }
            }
            '\n' => lines.push((Vec::new(), false)),
            c => {
                let mut st = styles.style(i);
                if let Some(size) = stack.iter().rev().find_map(|k| fonts.get(*k).and_then(|f| f.size)) {
                    st.size = (size != DEFAULT_SIZE).then_some(size);
                }
                if let Some(family) = stack.iter().rev().find_map(|k| fonts.get(*k).and_then(|f| f.family.clone())) {
                    st.font = Some(family);
                }
                if let Some(l) = lines.last_mut() {
                    l.0.push((c, st));
                }
            }
        }
    }
    lines.retain(|(l, marked)| !(l.is_empty() && *marked));
    let blank = |l: &(Vec<(char, Style)>, bool)| l.0.iter().all(|(c, _)| c.is_whitespace());
    while lines.last().is_some_and(blank) {
        lines.pop();
    }
    let first = lines.iter().position(|l| !blank(l)).unwrap_or(lines.len());
    lines.drain(..first);
    let mut out = String::new();
    let mut st = Styles::plain("");
    st.chars.clear();
    st.paras.clear();
    for (n, (line, _)) in lines.iter().enumerate() {
        if n > 0 {
            out.push('\n');
            st.chars.push(0);
        }
        st.paras.push(Default::default());
        for (c, s) in line {
            let id = st.intern(s.clone());
            st.chars.push(id);
            out.push(*c);
        }
    }
    st.fit(&out);
    (out, st)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_follow_the_elements() {
        let (m, f) = mark(
            "<p style='font-size:7.5pt;font-family:\"Tahoma\",sans-serif'>a<br>b</p><span>c</span><font size=5 face=Arial>d</font><style>p{font-size:9pt}</style>",
        );
        assert_eq!(f, vec![Font { size: Some(8), family: Some("Tahoma".into()) }, Font { size: Some(18), family: Some("Arial".into()) }]);
        assert_eq!(m.matches(START).count(), 2);
        assert_eq!(m.matches(END).count(), 2);
        assert!(m.find(END) < m.find("<span"), "closed with its element");
        assert_eq!(family("Aptos, sans-serif"), None);
        assert_eq!(family("'Bahnschrift Light'"), Some("Bahnschrift Light".into()));
        for junk in ["<", "<p style=", "<p style='font-size:", "</p></p><p>", "<font size=x>", "<p style='font:bold 12pt/1.2 Georgia'>x"] {
            let _ = mark(junk);
        }
        assert_eq!(mark("<p style='font:bold 12pt/1.2 Georgia, serif'>x").1, vec![Font { size: Some(12), family: Some("Georgia".into()) }]);
    }

    /// A tag's attributes are read as the other passes read them ([`crate::html::attributes`]): a
    /// name in another's quoted value isn't one (the size in a `title` was taken for the
    /// element's, and a typeface in an `alt` for a `<font>`'s).
    #[test]
    fn a_name_in_a_quoted_value_is_no_attribute() {
        let (_, f) = mark("<span title=\" style=font-size:30px\" style=\"font-size:9pt\">x</span>");
        assert_eq!(f, vec![Font { size: Some(9), family: None }]);
        let (_, f) = mark("<font title='a face=Impact' face=Arial>x</font>");
        assert_eq!(f, vec![Font { size: None, family: Some("Arial".into()) }]);
        // Case and spacing as before.
        let (_, f) = mark("<FONT SIZE = 5 FACE='Tahoma'>x</FONT>");
        assert_eq!(f, vec![Font { size: Some(18), family: Some("Tahoma".into()) }]);
    }

    /// Issue #323: a message written in a font (the one chosen for new messages, and one picked
    /// for some of its words) is read in it, as it went (in Sent, in Drafts, at whoever it went
    /// to): the reader showed and printed it in MailCraft's own. Words in no font of their own,
    /// a generic one or MailCraft's own (Aptos), have none; a box's font is its text's, in a
    /// table's cells too, and one set inside it is the text's there.
    #[test]
    fn a_message_is_read_in_the_typefaces_it_was_written_in() {
        use crate::rich::{Style, Styles};
        let text = "Hello there\nIn Courier";
        let mut styles = Styles::plain(text);
        let courier = Style { font: Some("Courier New".into()), ..Style::default() };
        styles.restyle(text, 12..22, |_| courier.clone());
        let fonts_of = |p: &crate::Parsed| -> Vec<(String, Option<String>)> {
            p.rich.iter().flatten().filter(|s| !s.text.trim().is_empty()).map(|s| (s.text.trim().to_string(), s.font.clone())).collect()
        };
        let sent = crate::rich::to_html_in(text, &styles, Some("Comic Sans MS"), Some(14));
        let p = crate::tests::util::message(&sent);
        assert_eq!(
            fonts_of(&p),
            [("Hello there".to_string(), Some("Comic Sans MS".to_string())), ("In Courier".to_string(), Some("Courier New".to_string()))],
            "{sent}"
        );
        assert!(p.rich.iter().flatten().all(|s| s.size == Some(19)), "and its size, as before");
        // MailCraft's own font: none of its own.
        let p = crate::tests::util::message(&crate::rich::to_html_in("Hello", &Styles::plain("Hello"), None, None));
        assert_eq!(fonts_of(&p), [("Hello".to_string(), None)]);
        // As others write it: quoted names, `<font face>`, a generic family inside one.
        let p = crate::tests::util::message(
            "<div style=\"font-family: &quot;Georgia&quot;, serif\">a <span style='font-family:sans-serif'>b</span> <font face=\"Verdana\">c</font></div><p>d</p>",
        );
        assert_eq!(
            fonts_of(&p),
            [
                ("a".to_string(), Some("Georgia".to_string())),
                ("b".to_string(), None),
                ("c".to_string(), Some("Verdana".to_string())),
                ("d".to_string(), None)
            ]
        );
        // In a table's cells: its own, or the one around it.
        let p = crate::tests::util::message(
            "<div style=\"font-family:Georgia\"><table role=presentation><tr><td>left</td><td style=\"font-family:Tahoma\">right</td></tr></table></div>",
        );
        let cells: Vec<(String, Option<String>)> = crate::tests::util::tables(&p.layout)
            .iter()
            .flat_map(|t| t.rows.iter().flatten())
            .flat_map(|c| c.blocks.iter())
            .filter_map(|b| if let crate::layout::Block::Text(lines) = b { Some(lines) } else { None })
            .flatten()
            .flatten()
            .map(|s| (s.text.trim().to_string(), s.font.clone()))
            .collect();
        assert_eq!(cells, [("left".to_string(), Some("Georgia".to_string())), ("right".to_string(), Some("Tahoma".to_string()))], "{:?}", p.layout);
        // A sender's own marks are no typeface.
        let p = crate::tests::util::message("<p style=\"font-size:12px\">a\u{10_0047}b\u{10_FFFD}c</p>");
        assert_eq!(fonts_of(&p), [("abc".to_string(), None)]);
    }

    /// A long paragraph of many pieces in a typeface (Word's, a span to a run) stays one line:
    /// each piece's mark is one character, not the typeface's name, which made the paragraph
    /// longer than a line is read as, and cut it in two. A message naming more typefaces than
    /// are kept has the rest in the reader's own.
    #[test]
    fn many_pieces_in_typefaces_stay_one_paragraph() {
        let runs: String =
            (0..90).map(|i| format!("<span style=\"font-family:'Bahnschrift SemiLight Condensed'\">word{i:02} and more </span>")).collect();
        let p = crate::tests::util::message(&format!("<p style=\"font-size:11pt\">{runs}</p>"));
        assert_eq!(p.rich.len(), 1, "one line: {:?}", p.rich.iter().map(|l| l.len()).collect::<Vec<_>>());
        assert!(p.rich.iter().flatten().filter(|s| !s.text.trim().is_empty()).all(|s| s.font.as_deref() == Some("Bahnschrift SemiLight Condensed")));
        let many: String = (0..super::super::marks::TYPEFACES_MAX + 3).map(|i| format!("<span style=\"font-family:Face{i}\">w{i} </span>")).collect();
        let p = crate::tests::util::message(&format!("<div style=\"font-size:11pt\">{many}</div>"));
        let fonts: Vec<Option<String>> = p.rich.iter().flatten().filter(|s| !s.text.trim().is_empty()).map(|s| s.font.clone()).collect();
        assert_eq!(fonts.first().cloned().flatten().as_deref(), Some("Face0"));
        assert_eq!(fonts.last().cloned().flatten(), None, "past those kept");
    }

    /// The marks MailCraft writes, written by the sender or in pasted text, are no marks: a
    /// typeface's start and its index took the size of the first element marked; a size's mark
    /// set its size; each was taken out of the text it was in.
    #[test]
    fn marks_written_in_the_html_are_no_marks() {
        let (text, styles) = crate::pasted_html("<span style='font-size:20pt'>a</span>\u{E020}\u{E100}b\u{E021}c");
        assert_eq!(text, "a\u{E100}bc");
        assert_eq!(styles.style(0).size, Some(20));
        assert!((1..4).all(|i| styles.style(i).size.is_none()), "{styles:?}");
        let r = crate::html_to_rich("<p>a\u{F0018}b\u{F0100}c</p>");
        assert_eq!(r.iter().flatten().map(|s| (s.text.as_str(), s.size)).collect::<Vec<_>>(), [("abc", None)]);
        let p = crate::tests::util::message("<p style=\"font-size:10px\">a\u{F0018}b</p>");
        assert!(p.rich.iter().flatten().all(|s| s.size == Some(10) && !s.text.contains('\u{F0018}')), "{:?}", p.rich);
        // In a message that sets no styles too, which is read as it came.
        let p = crate::tests::util::message("<p>a\u{F0018}b\u{F00FF}c\u{F0100}d</p>");
        assert_eq!(p.rich.iter().flatten().map(|s| (s.text.as_str(), s.size)).collect::<Vec<_>>(), [("abcd", None)]);
    }
}
