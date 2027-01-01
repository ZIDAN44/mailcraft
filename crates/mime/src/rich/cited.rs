//! Paragraphs quoted from the message answered (issue #572): a line at their left in HTML
//! (`<blockquote type="cite">`, which every mail program shows as someone else's words), `> `
//! before each in plain text, and found again in a message opened to carry on.

use super::{Styles, slice};

/// The class of the `<blockquote>` MailCraft writes, and of the `<div>` of one's own words
/// between the original's: how a draft opened again has them back.
pub const CITE_CLASS: &str = "mailcraft-cite";
pub const OWN_CLASS: &str = "mailcraft-own";

/// Put into the HTML at the start of a paragraph marked, to find it in the text it's read as.
pub const MARK: char = '\u{F8D1}';

pub(super) const CLOSE: &str = "</blockquote>\n";

/// How a quoted part opens.
pub(super) fn open() -> String {
    format!("<blockquote class=\"{CITE_CLASS}\" type=\"cite\" style=\"margin:0 0 0 0.8ex; border-left:2px solid #aab2bd; padding-left:1ex\">\n")
}

/// `html` quoted whole.
pub fn quoted(html: &str) -> String {
    format!("{}{html}{CLOSE}", open())
}

/// `html`, one's own words between the original's.
pub fn own_words(html: &str) -> String {
    format!("<div class=\"{OWN_CLASS}\">{html}</div>\n")
}

/// The HTML of a message being answered without the marks another MailCraft put in it: this
/// reply's own are looked for when it's opened again ([`unquoted`]), and the sender's would be
/// taken for them (their quotes lost, their words one's own).
pub fn unmarked(html: &str) -> String {
    // (Named otherwise, not taken off: what was left of one taken off could be another.)
    [CITE_CLASS, OWN_CLASS, super::edited::CLASS].iter().fold(html.to_string(), |h, class| h.replace(&format!("class=\"{class}"), "class=\"theirs"))
}

/// A styled text in runs of paragraphs: quoted or one's own, each as text with styles no longer
/// marked (who writes them out puts the line beside the quoted ones).
pub fn runs(text: &str, styles: &Styles) -> Vec<(bool, String, Styles)> {
    let mut st = styles.clone();
    st.fit(text);
    let mut out: Vec<(bool, String, Styles)> = Vec::new();
    let (mut at, mut first) = (0usize, 0usize);
    let lines: Vec<usize> = text.split('\n').map(|l| l.chars().count()).collect();
    for (n, len) in lines.iter().enumerate() {
        let end = at + len;
        let quoted = st.para(n).quote;
        if n + 1 == lines.len() || st.para(n + 1).quote != quoted {
            let (t, mut s) = slice(text, &st, first..end);
            s.set_quoted(false);
            out.push((quoted, t, s));
            first = end + 1;
        }
        at = end + 1;
    }
    out
}

impl Styles {
    /// Every paragraph quoted, or none.
    pub fn set_quoted(&mut self, on: bool) {
        self.paras.iter_mut().for_each(|p| p.quote = on);
    }

    /// Whether any paragraph is.
    pub fn has_quoted(&self) -> bool {
        self.paras.iter().any(|p| p.quote)
    }
}

/// `inside` (HTML MailCraft wrote) with a mark at each paragraph's start: read as text,
/// [`take_marks`] finds them.
fn marked(inside: &str, out: &mut String) {
    let mut left = inside;
    while let Some(at) = ["<div", "<li"].iter().filter_map(|t| left.find(t)).min() {
        let end = left.get(at..).and_then(|t| t.find('>')).map_or(left.len(), |e| at + e + 1);
        out.push_str(left.get(..end).unwrap_or_default());
        out.push(MARK);
        left = left.get(end..).unwrap_or_default();
    }
    out.push_str(left);
}

/// A saved message's own HTML with its quoted paragraphs marked for [`take_marks`], the quotes
/// themselves taken off (read as text, they'd be `> ` and an empty line around each).
pub fn mark_quoted(html: &str) -> String {
    let open = format!("<blockquote class=\"{CITE_CLASS}\"");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, part)) = rest.split_once(&open) {
        out.push_str(before);
        let part = part.split_once('>').map_or("", |(_, p)| p);
        let (inside, after) = part.split_once("</blockquote>").unwrap_or((part, ""));
        marked(inside, &mut out);
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The lines of `text` that have a mark, their marks taken out; `None` when none has.
pub fn take_marks(text: &str, styles: &Styles) -> Option<(String, Styles, Vec<bool>)> {
    if !text.contains(MARK) {
        return None;
    }
    let mut st = styles.clone();
    st.fit(text);
    let lines = text.split('\n').map(|l| l.contains(MARK)).collect();
    let keep: Vec<bool> = text.chars().map(|c| c != MARK).collect();
    let mut kept = keep.iter();
    st.chars.retain(|_| kept.next().copied().unwrap_or(true));
    let clean: String = text.chars().filter(|c| *c != MARK).collect();
    st.fit(&clean);
    Some((clean, st, lines))
}

/// A part of a saved message's own HTML as text and styles, its quoted paragraphs quoted.
pub fn written(html: &str) -> (String, Styles) {
    let (text, styles) = super::from_written(&crate::written_rich(&mark_quoted(html)));
    match take_marks(&text, &styles) {
        Some((text, mut styles, lines)) => {
            styles.paras.iter_mut().zip(lines).for_each(|(p, quoted)| p.quote = quoted);
            (text, styles)
        }
        None => (text, styles),
    }
}

/// Whether an original went out quoted ([`quoted`]).
pub fn is_quoted(html: &str) -> bool {
    html.contains(&format!("<blockquote class=\"{CITE_CLASS}\""))
}

/// `html` without the start of each of MailCraft's quotes.
fn opens_off(html: &str) -> String {
    let open = format!("<blockquote class=\"{CITE_CLASS}\"");
    let mut out = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, part)) = rest.split_once(&open) {
        out.push_str(before);
        rest = part.split_once('>').map_or("", |(_, r)| r);
        rest = line_end_off(rest);
    }
    out.push_str(rest);
    out
}

/// `html` without the line end a quote's start or end is written with: one more each time
/// otherwise.
fn line_end_off(html: &str) -> &str {
    let rest = html.strip_prefix('\r').unwrap_or(html);
    rest.strip_prefix('\n').unwrap_or(rest)
}

/// An original written out again (every quote in it is MailCraft's) without the line beside it.
pub(super) fn lines_off(html: &str) -> String {
    opens_off(html).replace("</blockquote>", "")
}

/// The original of a reply as it went out quoted: its HTML with the line beside it taken off and
/// one's own paragraphs in it marked ([`take_marks`]), and whether there are any. `None` when it
/// didn't go out quoted.
pub fn unquoted(html: &str) -> Option<(String, bool)> {
    let own = format!("<div class=\"{OWN_CLASS}\"");
    if !is_quoted(html) {
        return None;
    }
    let with_own = html.contains(&own);
    if !with_own {
        // Whole, as it came, its own quotes in it: the last end is this one's.
        let out = opens_off(html);
        let end = out.rfind("</blockquote>").unwrap_or(out.len());
        let after = out.get(end..).and_then(|r| r.split_once('>')).map_or("", |(_, r)| line_end_off(r));
        return Some((format!("{}{after}", out.get(..end).unwrap_or_default()), false));
    }
    // Written out again around one's own words: every quote in it is MailCraft's.
    let mut out = String::with_capacity(html.len());
    let mut rest = lines_off(html);
    while let Some((before, inside, after)) = crate::split_marked(&rest, OWN_CLASS) {
        out.push_str(&before);
        marked(&format!("{own}>{inside}"), &mut out);
        out.push_str("</div>");
        rest = after;
    }
    out.push_str(&rest);
    Some((out, true))
}

#[cfg(test)]
mod tests {
    use super::super::{from_written, to_html, to_text};
    use super::*;

    fn reply() -> (String, Styles) {
        let text = "Hello\nOn Monday, Zoe wrote:\nFirst\n\nMine\nSecond".to_string();
        let mut st = Styles::plain(&text);
        for n in [2, 3, 5] {
            st.paras[n].quote = true;
        }
        (text, st)
    }

    /// Issue #572: what's quoted reads as quoted anywhere, what's written between it doesn't.
    #[test]
    fn quoted_paragraphs_are_told_from_ones_own() {
        let (text, st) = reply();
        assert_eq!(to_text(&text, &st), "Hello\nOn Monday, Zoe wrote:\n> First\n> \nMine\n> Second");
        let html = to_html(&text, &st);
        let (a, rest) = html.split_once("<blockquote").expect("the first part");
        let (first, rest) = rest.split_once("</blockquote>").unwrap();
        let (mine, second) = rest.split_once("<blockquote").expect("and the second, apart");
        assert!(a.contains("wrote:") && first.contains("First") && !first.contains("Mine"));
        assert!(mine.contains("Mine") && second.contains("Second"), "{html}");
        assert_eq!(html.matches("<blockquote").count(), html.matches("</blockquote>").count());
        assert!(!st.is_plain());
    }

    /// A draft opened again has the same paragraphs quoted.
    #[test]
    fn quoted_paragraphs_come_back() {
        let (text, st) = reply();
        let (t, s) = from_written(&crate::written_rich(&mark_quoted(&to_html(&text, &st))));
        let (t, _, lines) = take_marks(&t, &s).expect("marked");
        assert_eq!(t.trim_end(), text);
        assert_eq!(lines.get(..6), Some(&[false, false, true, true, false, true][..]));
        assert!(take_marks("no marks", &Styles::plain("no marks")).is_none());
    }

    /// The original as it came, its own quote in it, comes back whole; written out again around
    /// one's own words, those are marked.
    #[test]
    fn the_originals_line_comes_off_and_ones_own_words_are_found() {
        let came = "<p>Hi</p><blockquote>older</blockquote><p>Bye</p>";
        assert_eq!(unquoted(came), None);
        let (html, own) = unquoted(&quoted(came)).expect("quoted");
        assert_eq!((html.trim(), own), (came, false));
        let part = |s: &str| to_html(s, &Styles::plain(s));
        let sent = format!("{}{}{}", quoted(&part("One")), own_words(&part("Mine\ntoo")), quoted(&part("Two")));
        let (html, own) = unquoted(&sent).expect("quoted");
        assert!(own && !html.contains("blockquote"), "{html}");
        let (t, s) = from_written(&crate::written_rich(&html));
        let (t, _, lines) = take_marks(&t, &s).expect("marked");
        let mine: Vec<&str> = t.split('\n').zip(&lines).filter(|(_, m)| **m).map(|(l, _)| l).filter(|l| !l.is_empty()).collect();
        assert_eq!(mine, ["Mine", "too"], "{t:?}");
    }

    /// Found in review: the original came from another MailCraft, its own marks in it. Not quoted
    /// here, it's left whole; quoted here, only this reply's line comes off.
    #[test]
    fn the_senders_own_marks_are_not_this_replys() {
        let came = format!("{}{}{}", quoted("<p>older</p>"), own_words("<p>Theirs</p>"), quoted("<p>older still</p>"));
        let kept = unmarked(&came);
        assert_eq!(unquoted(&kept), None);
        assert_eq!(kept.matches("<blockquote").count(), 2);
        let (html, own) = unquoted(&quoted(&kept)).expect("quoted");
        assert_eq!((html.trim(), own), (kept.trim(), false));
        // One inside another, or named twice, leaves none either.
        for odd in ["<div class=\"mailcraft-own\" class=\"mailcraft-edit\">", "<div <div class=\"mailcraft-own\"class=\"mailcraft-edit-more\">"] {
            assert!(!unmarked(odd).contains("class=\"mailcraft-"), "{}", unmarked(odd));
        }
    }

    /// Mail is anyone's: any cut of what MailCraft writes is read without a fault.
    #[test]
    fn any_piece_is_harmless() {
        let (text, st) = reply();
        let html = format!("{}{}", quoted("<p>é</p>"), own_words(&to_html(&text, &st)));
        for cut in 0..=html.len() {
            for piece in [html.get(..cut), html.get(cut..)].into_iter().flatten() {
                let _ = (unquoted(piece), mark_quoted(piece));
            }
        }
    }
}
