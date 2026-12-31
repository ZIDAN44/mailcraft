//! The `<div>` a text is written in as HTML ([`super::to_html_in`]), with its typeface and size:
//! found again where several stand in one piece of code (a table's cells), and given a message's
//! own typeface and size there.

use super::*;

const WRITTEN_IN: &str = "<div style=\"font-family: ";

/// The start of the `<div>`: in typeface `font` and `size` points, else in MailCraft's own.
pub(super) fn open(font: Option<&str>, size: Option<u8>) -> String {
    let first = font.and_then(font_name).map(|f| format!("'{f}', ")).unwrap_or_default();
    let base = font_size(size).unwrap_or(DEFAULT_SIZE);
    format!("{WRITTEN_IN}{first}Aptos, Calibri, 'Segoe UI', Arial, sans-serif; font-size: {base}pt\">\n")
}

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
