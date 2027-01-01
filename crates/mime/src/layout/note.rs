//! A sticky note's text from the HTML Exchange gives it as (issue #600): one line for each line
//! of the note, blank ones kept. Mail's text ([`crate::html_to_text`]) is written to be read as a
//! message, with a line between paragraphs and marks around bold words; a note's paragraphs are
//! its lines, one under another.

use super::{Kid, Node, parse};

/// Longest note text kept, in characters.
const MAX_CHARS: usize = 100_000;

/// The text of a note given as `html`.
pub fn note_text(html: &str) -> String {
    let html = crate::capped(html, crate::HTML_MAX);
    // Nested deeper than any note is: its words, read flat.
    if crate::html::too_deep(html) {
        return crate::html_to_text(html);
    }
    let mut out = Lines::default();
    out.kids(&parse::parse(html));
    // Zero-width spaces, which some apps keep blank lines and double spaces with, aren't text.
    let text = out.text.replace('\u{200B}', "").replace('\u{A0}', " ");
    let lines: Vec<&str> = text.lines().map(str::trim_end).collect();
    lines.join("\n").trim_end().chars().take(MAX_CHARS).collect()
}

/// Whether `html` is what a mail server made of a message in plain text, `text`: all of it in one
/// `<pre>` (grommunio), or said to be converted from text (Exchange); with the same words, so
/// nothing but its own way to show them is lost by reading `text` alone.
pub(crate) fn made_of_text(html: &str, text: &str) -> bool {
    if html.len() > crate::HTML_MAX || crate::html::too_deep(html) {
        return false;
    }
    let (mut words, mut apart) = (String::new(), false);
    shown(&parse::parse(html), false, &mut words, &mut apart);
    let said = html.get(..html.len().min(SAID_WITHIN)).unwrap_or(html).to_ascii_lowercase().contains("converted from text");
    let same = words.chars().filter(|c| !c.is_whitespace()).eq(text.chars().filter(|c| !c.is_whitespace()));
    same && (said || !apart)
}

/// How far into a page a server says it made it of text (in its `<head>`), in bytes.
const SAID_WITHIN: usize = 4096;

/// The words of `n`'s page, and whether any of it is set out otherwise than by a `<pre>` (`pre`:
/// it's in one), with its links.
fn shown(n: &Node, pre: bool, words: &mut String, apart: &mut bool) {
    for k in &n.kids {
        match k {
            Kid::Text(t) => {
                *apart |= !pre && !t.trim().is_empty();
                words.push_str(t);
            }
            Kid::El(e) if e.tag == "head" || e.tag == "style" => {}
            Kid::El(e) => {
                *apart |= !matches!(e.tag.as_str(), "html" | "body" | "pre" | "a" | "br");
                shown(e, pre || e.tag == "pre", words, apart);
            }
        }
    }
}

#[derive(Default)]
struct Lines {
    text: String,
    /// In a `<pre>`, whose spaces and line breaks are kept.
    pre: bool,
}

impl Lines {
    fn at_line_start(&self) -> bool {
        self.text.is_empty() || self.text.ends_with('\n')
    }

    fn kids(&mut self, n: &Node) {
        for k in &n.kids {
            match k {
                Kid::Text(t) => self.words(t),
                Kid::El(e) => self.element(e),
            }
        }
    }

    fn words(&mut self, t: &str) {
        if self.pre {
            self.text.extend(t.chars().filter(|c| *c != '\r'));
            return;
        }
        for c in t.chars() {
            // As HTML reads white space: a run of it is one space, none where a line starts.
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                if !self.at_line_start() && !self.text.ends_with(' ') {
                    self.text.push(' ');
                }
            } else {
                self.text.push(c);
            }
        }
    }

    fn element(&mut self, e: &Node) {
        if e.hidden() {
            return;
        }
        if e.tag == "br" {
            self.text.push('\n');
            return;
        }
        let line = matches!(e.tag.as_str(), "p" | "li" | "tr" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6");
        let block = line || matches!(e.tag.as_str(), "div" | "ul" | "ol" | "table" | "blockquote" | "pre");
        if !block {
            self.kids(e);
            return;
        }
        // A list item's own paragraph is on the item's line.
        if !self.at_line_start() && !self.text.ends_with(BULLET) {
            self.text.push('\n');
        }
        let before = self.text.len();
        if e.tag == "li" {
            self.text.push_str(BULLET);
        }
        let was = self.pre;
        self.pre |= e.tag == "pre";
        self.kids(e);
        self.pre = was;
        // A paragraph with nothing in it is a blank line; a box around others adds none.
        if !self.at_line_start() || (line && self.text.len() == before) {
            self.text.push('\n');
        }
    }
}

const BULLET: &str = "• ";

#[cfg(test)]
mod tests {
    use super::{made_of_text, note_text};

    /// As Microsoft's Sticky Notes writes a note: a paragraph a line, its empty ones blank lines.
    #[test]
    fn a_paragraph_is_a_line() {
        let page = |c: &str| {
            format!(
                "<html><head>\r\n<style>\r\n<!--\r\np\r\n\t{{margin:0}}\r\n-->\r\n</style></head><body id=\"NotesClientContent\"><div>{c}</div></body></html>"
            )
        };
        assert_eq!(
            note_text(&page("<p>Paint</p><p>two <span style=\"font-weight:bold\">tins</span></p><p></p><p>later</p>")),
            "Paint\ntwo tins\n\nlater"
        );
        assert_eq!(note_text(&page("<p>a</p><p>&#x200B;</p><p>b&nbsp;&nbsp;c</p>")), "a\n\nb  c");
        assert_eq!(
            note_text(&page("<p>List</p><ul><li style=\"list-style-type:disc\"><p>one</p></li><li><p>two</p></li></ul><p>end</p>")),
            "List\n• one\n• two\nend"
        );
    }

    /// As Exchange turns a plain text note into HTML, and as Apple's Notes writes one.
    #[test]
    fn lines_broken_with_br_and_div_are_kept() {
        let exchange = "<html><head><!-- converted from text --></head><body><font size=\"2\"><div class=\"PlainText\">Paint<br>\r\ntwo tins<br>\r\n<br>\r\n&nbsp; in &lt;blue&gt;</div></font></body></html>";
        assert_eq!(note_text(exchange), "Paint\ntwo tins\n\n  in <blue>");
        assert_eq!(note_text("<html><body>Title<div>one</div><div><br></div><div>line <b>two</b></div></body></html>"), "Title\none\n\nline two");
    }

    #[test]
    fn text_laid_out_by_hand_keeps_its_lines() {
        assert_eq!(note_text("<p>Sizes</p><pre>a   1\r\n  b 2</pre><p>end  here</p>"), "Sizes\na   1\n  b 2\nend here");
    }

    /// A server's own page of a plain text, told from a message someone formatted.
    #[test]
    fn a_page_made_of_text_is_known() {
        let text = "a  b <c>\r\n\r\nhttps://x.example";
        let pre = "<html><head><meta name=\"Generator\" content=\"gromox-texttohtml\">\r\n</head>\r\n<body>\r\n<pre>a  b &lt;c&gt;\r\n\r\n<a href=\"https://x.example\">https://x.example</a></pre>\r\n</body>\r\n</html>";
        assert!(made_of_text(pre, text));
        let exchange = "<html><head><!-- converted from text --><style>.x{}</style></head><body><font size=\"2\"><div class=\"PlainText\">a&nbsp; b &lt;c&gt;<br>\r\n<br>\r\nhttps://x.example</div></font></body></html>";
        assert!(made_of_text(exchange, text));
        for other in
            [pre.replace("a  b", "a <b>b</b>"), pre.replace("a  b", "a"), exchange.replace("converted", ""), format!("<p>x</p>{pre}"), String::new()]
        {
            assert!(!made_of_text(&other, text), "{other}");
        }
    }

    #[test]
    fn junk_is_read_without_harm() {
        assert!(!made_of_text(&"<pre>".repeat(50_000), "a"));
        assert_eq!(note_text(""), "");
        assert_eq!(note_text("<p"), "");
        assert_eq!(note_text("just words"), "just words");
        assert!(note_text(&"<div>".repeat(50_000)).is_empty());
        assert_eq!(note_text(&format!("<p>{}</p>", "é".repeat(200_000))).chars().count(), 100_000);
    }
}
