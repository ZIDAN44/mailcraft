//! The `<div>` a text is written in as HTML ([`super::to_html_in`]), with its typeface and size:
//! found again where several stand in one piece of code (a table's cells), and given a message's
//! own typeface and size there.

use std::ops::Range;

use super::*;

pub(crate) const WRITTEN_IN: &str = "<div style=\"font-family: ";

/// The start of the `<div>`: in typeface `font` and `size` points, else in MailCraft's own.
pub(super) fn open(font: Option<&str>, size: Option<u8>) -> String {
    let first = font.and_then(font_name).map(|f| format!("'{f}', ")).unwrap_or_default();
    let base = font_size(size).unwrap_or(DEFAULT_SIZE);
    format!("{WRITTEN_IN}{first}Aptos, Calibri, 'Segoe UI', Arial, sans-serif; font-size: {base}pt\">\n")
}

/// Characters `range` of a paragraph's as HTML, without its pictures. HTML shows spaces in a row as
/// one, and none at a paragraph's start: each space with another after it, and a first one, is a
/// no-break space ([`read_back`] has the space back), the last in a row one a line can break at. A
/// tab is in a `<span>` that keeps it, as Gmail writes one, and so is a no-break space typed where
/// one would stand for a space.
pub(super) fn words(line: &[char], range: Range<usize>) -> String {
    let mut out = String::new();
    let mut from = range.start;
    let mut i = range.start;
    let said = |r: Range<usize>| escaped(&line.get(r).unwrap_or_default().iter().filter(|c| **c != PICTURE).collect::<String>());
    while i < range.end {
        let c = line.get(i);
        let mut next = i + 1;
        let other = match c {
            Some(' ') if i == 0 || line.get(next) == Some(&' ') => "&nbsp;".to_string(),
            Some('\u{a0}') if i == 0 || line.get(next) == Some(&' ') => format!("<span style=\"{KEPT}\">\u{a0}</span>"),
            Some('\t') => {
                while next < range.end && line.get(next) == Some(&'\t') {
                    next += 1;
                }
                format!("<span style=\"{KEPT}\">{}</span>", "\t".repeat(next - i))
            }
            _ => {
                i = next;
                continue;
            }
        };
        out.push_str(&said(from..i));
        out.push_str(&other);
        (i, from) = (next, next);
    }
    out.push_str(&said(from..range.end));
    out
}

/// The style a tab is written in, and a no-break space told from those that stand for spaces.
pub(super) const KEPT: &str = "white-space:pre";

/// Whether `block` (one of [`blocks_written`]'s) is in MailCraft's own typeface and size. (Not by
/// the line's end: a draft its server gives back has mail's own, CR LF.)
pub(crate) fn in_our_font(block: &str) -> bool {
    block.starts_with(open(None, None).trim_end())
}

/// A table's `code` with the text of its cells in the message's typeface and size, where none is
/// set on it, as the message's own text is sent (the cells went out in MailCraft's own).
pub fn table_in_font(code: &str, font: Option<&str>, size: Option<u8>) -> String {
    code.replace(&open(None, None), &open(font, size))
}

/// The texts written one after another in `html` ([`to_html_in`]'s, each in a cell of a table),
/// each as what's in its own `<div>`.
pub(crate) fn blocks_written(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(at) = rest.find(WRITTEN_IN) {
        let block = rest.get(at..).unwrap_or_default();
        let (mut depth, mut i) = (0usize, 0usize);
        let end = loop {
            let left = block.get(i..).unwrap_or_default();
            match (left.find("<div"), left.find("</div>")) {
                (Some(o), c) if c.is_none_or(|c| o < c) => (depth, i) = (depth + 1, i + o + 4),
                (_, Some(c)) => {
                    (depth, i) = (depth.saturating_sub(1), i + c + 6);
                    if depth == 0 {
                        break i;
                    }
                }
                _ => break block.len(),
            }
        };
        out.push(block.get(..end).unwrap_or_default());
        rest = block.get(end..).unwrap_or_default();
    }
    out
}

impl Style {
    /// Its typeface as it's written on a word, in a message whose own is `own`.
    pub(super) fn font_written(&self, own: Option<&str>) -> Option<String> {
        let clean = self.font.as_ref()?.replace(|c: char| !(c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')), "");
        let clean = clean.trim();
        (!clean.is_empty() && Some(clean) != own).then(|| clean.to_string())
    }

    /// Its size as it's written on a word, in a message of size `base`.
    pub(super) fn size_written(&self, base: Option<u8>) -> Option<u8> {
        self.size.filter(|s| Some(*s) != base)
    }

    /// Its link, where it's one that's written.
    pub(super) fn link_written(&self) -> Option<&str> {
        self.link.as_deref().filter(|l| safe_link(l)).map(str::trim)
    }

    /// Whether `other` is written just as it is, in a message of this size and typeface: one that
    /// has the message's own size set on it and one that has none are.
    pub(super) fn written_as(&self, other: &Style, base: Option<u8>, own: Option<&str>) -> bool {
        let plain = |s: &Style| (s.bold, s.italic, s.underline, s.strike, s.mono, s.size_written(base), s.color, s.highlight);
        plain(self) == plain(other) && self.link_written() == other.link_written() && self.font_written(own) == other.font_written(own)
    }
}
