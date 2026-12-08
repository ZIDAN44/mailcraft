//! A link's colour as a browser gives it: its own, or that of links. The colour of the text
//! around it isn't a link's (a link in a paragraph set in black looked like the words beside
//! it). The text converter hands a colour down to links as to any text, so a link with none of
//! its own is marked before, and [`RULE`] gives it [`MARK`], read back as no colour
//! ([`super::lines`]). Any rule of the sender's goes before that one, as before a browser's.

use std::borrow::Cow;

/// The colour standing for "that of links": one mail has no use for (written by a sender, it's
/// read as that).
pub(crate) const MARK: [u8; 3] = [0x01, 0xFE, 0x03];
/// What a link with no colour of its own is marked with, and the rule for it.
const ATTRIBUTE: &str = "data-mailcraft-link";
pub(crate) const RULE: &str = "a[data-mailcraft-link]{color:#01fe03;}";
/// [`MARK`], as a style sets it.
pub(crate) const MARK_STYLE: &str = "color:#01fe03";

/// Whether a style sets a colour (`inherit` is one: the text's around, as it asks).
pub(crate) fn sets_color(style: &str) -> bool {
    crate::css::declarations(style).iter().any(|d| d.prop == "color")
}

/// `html` with each link that has no colour of its own marked.
pub(crate) fn mark_links(html: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = html.get(from..).and_then(|r| r.find('<')) {
        let start = from + i;
        let bytes = html.as_bytes();
        let link = bytes.get(start + 1).is_some_and(|b| b.eq_ignore_ascii_case(&b'a'))
            && bytes.get(start + 2).is_some_and(|b| b.is_ascii_whitespace() || *b == b'/');
        if !link {
            from = start + 1;
            continue;
        }
        let Some(end) = super::tag_end(bytes, start + 1) else { break };
        from = end + 1;
        let tag = html.get(start..end).unwrap_or("");
        // An anchor (`<a name=…>`, which Word puts around a whole reply) is text.
        if super::attribute(tag, "href").is_none() {
            continue;
        }
        if super::attribute(tag, "style").is_some_and(sets_color) {
            continue;
        }
        out.push_str(html.get(last..start + 2).unwrap_or(""));
        out.push(' ');
        out.push_str(ATTRIBUTE);
        last = start + 2;
    }
    if last == 0 {
        return Cow::Borrowed(html);
    }
    out.push_str(html.get(last..).unwrap_or(""));
    Cow::Owned(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Each link's words and colour, in the rich text and in the layout.
    fn links(html: &str) -> Vec<(String, Option<[u8; 3]>)> {
        let raw = format!("From: a@x.example\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
        let mut p = crate::parse(raw.as_bytes()).unwrap();
        let of = |s: &crate::Span| s.link.as_ref().map(|_| (s.text.trim().to_string(), s.color));
        let rich: Vec<_> = p.rich.iter().flatten().filter_map(of).collect();
        if !p.layout.is_empty() {
            let mut laid = Vec::new();
            crate::layout::each_span(&mut p.layout, &mut |s| laid.extend(of(s)));
            assert_eq!(laid, rich, "{html}");
        }
        rich
    }

    #[test]
    fn a_links_colour_is_its_own_or_that_of_links() {
        const RED: Option<[u8; 3]> = Some([255, 0, 0]);
        const BLACK: Option<[u8; 3]> = Some([0, 0, 0]);
        for (html, color) in [
            // Not the text's around it.
            ("<p style='color:#000'>See <a href='https://x.example'>it</a></p>", None),
            ("<font color='#000000'>See <a href='https://x.example'><b>it</b></a></font>", None),
            ("<table><tr><td style='color:#000'>See <a href=https://x.example>it</a></td><td>b</td></tr></table>", None),
            ("<style>p{color:#000}</style><p>See <a href='https://x.example'>it</a></p>", None),
            ("<p style='color:#000'><a style='font-family:\"Arial\"' href='https://x.example'>it</a></p>", None),
            // Its own, on it or in it, or by a style sheet.
            ("<p style='color:#000'><a style='color:#f00' href='https://x.example'>it</a></p>", RED),
            ("<p style='color:#000'><a href='https://x.example'><span style='color:#f00'>it</span></a></p>", RED),
            ("<p style='color:#000'><a href='https://x.example'><font color='#ff0000'>it</font></a></p>", RED),
            ("<style>a{color:#f00}</style><p style='color:#000'><a href='https://x.example'>it</a></p>", RED),
            // The text's, when it asks for it.
            ("<p style='color:#000'><a style='color:inherit' href='https://x.example'>it</a></p>", BLACK),
        ] {
            assert_eq!(links(html), [("it".to_string(), color)], "{html}");
        }
    }

    /// A style sheet's `!important` is for what its rule is for: the colour it gives a paragraph
    /// isn't that of a link in it, nor of words with a colour of their own.
    #[test]
    fn a_colour_a_sheet_insists_on_goes_no_further_than_its_rule() {
        const RED: Option<[u8; 3]> = Some([255, 0, 0]);
        for (css, inner, color) in [
            ("p{color:#000!important}", "<a href='https://x.example'>it</a>", None),
            (".t p { font-size:14px; COLOR : #000 ! important ; margin:0 }", "<a href='https://x.example'>it</a>", None),
            ("p,td{color:#000!important}", "<a style='color:#f00' href='https://x.example'>it</a>", RED),
            ("p,td{color:#000!important}", "<a href='https://x.example'><span style='color:#f00'>it</span></a>", RED),
            // By a selector the text converter alone reads.
            ("p{color:#000!important} a[class=k]{color:#f00}", "<a class=k href='https://x.example'>it</a>", RED),
            ("p{color:#000!important} a{color:#f00}", "<a href='https://x.example'>it</a>", RED),
            ("p{color:#000!important} a{color:#f00!important}", "<a style='color:#00f' href='https://x.example'>it</a>", RED),
        ] {
            let p = format!("<p>See {inner} now</p>");
            for body in [format!("<div class=t>{p}</div>"), format!("<table class=t><tr><td>{p}</td><td>b</td></tr></table>")] {
                let html = format!("<html><head><style>{css}</style></head><body>{body}</body></html>");
                assert_eq!(links(&html), [("it".to_string(), color)], "{html}");
            }
        }
        // The rule's own text has its colour, over the one written on it; a word in it, its own.
        let raw = b"From: a@x.example\r\nContent-Type: text/html\r\n\r\n<style>p{color:#f00!important}</style><p style='color:#00f'>red <b style='color:#0f0'>green</b></p>";
        let p = crate::parse(raw).unwrap();
        let colors: Vec<_> = p.rich.iter().flatten().map(|s| (s.text.trim(), s.color)).collect();
        assert_eq!(colors, [("red", RED), ("green", Some([0, 255, 0]))]);
    }

    /// A link around a box (a card): its words too.
    #[test]
    fn a_link_around_a_box_has_the_colour_of_links() {
        let card =
            "<div style='color:#000'><a href='https://x.example'><table><tr><td>one</td><td style='color:#f00'>two</td></tr></table></a></div>";
        let raw = format!("From: a@x.example\r\nContent-Type: text/html\r\n\r\n{card}");
        let mut p = crate::parse(raw.as_bytes()).unwrap();
        let mut laid = Vec::new();
        crate::layout::each_span(&mut p.layout, &mut |s| laid.push((s.text.trim().to_string(), s.color)));
        assert_eq!(laid, [("one".to_string(), None), ("two".to_string(), Some([255, 0, 0]))]);
    }

    /// Text around which Word puts an anchor keeps its colour, and junk goes through.
    #[test]
    fn only_links_are_marked() {
        for same in ["", "<", "<a", "<a ", "<a name=x>b</a>", "<abbr href=x>", "a < b", "<a href=\"x", "<a style=color:red href=x>y</a>"] {
            assert!(matches!(mark_links(same), Cow::Borrowed(_)), "{same}");
        }
        assert_eq!(mark_links("é<A HREF=x>é"), "é<A data-mailcraft-link HREF=x>é");
        let raw = b"From: a@x.example\r\nContent-Type: text/html\r\n\r\n<p style='color:#f00'><a name=_MailOriginal>Dear Zoe</a></p>";
        assert_eq!(crate::parse(raw).unwrap().rich[0][0].color, Some([255, 0, 0]));
    }
}
