//! Raised and lowered text (`<sup>`, `<sub>`): marked for the rich text, which sets it above and
//! below its line, and written plainly in plain text.

use super::*;

// Where raised and lowered text start and end, and where text of a size starts (the first plus
// its size in pixels) and ends ([`super::marks`]).
use super::marks::{SCRIPT_END, SIZES as SIZE_MARKS, SUB as SUB_MARK, SUP as SUP_MARK, TYPEFACES, TYPEFACES_MAX, typeface_index};
pub(crate) use super::marks::{SIZE_END, TYPEFACE_END};
/// The sizes marked, in pixels.
const SMALLEST: u16 = 9;
const LARGEST: u16 = 96;

/// The mark that starts text of `px` pixels, held to what can be read and drawn.
pub(crate) fn size_mark(px: u16) -> char {
    char::from_u32(SIZE_MARKS + u32::from(px.clamp(SMALLEST, LARGEST))).unwrap_or(SIZE_END)
}

/// The mark that starts text in typeface `name` (its letters, digits, spaces, `-` and `_`, at
/// most [`crate::rich::FONT_NAME_MAX`]): its place among `faces`, the typefaces the message names
/// as they come; none past [`TYPEFACES_MAX`] of them. [`TYPEFACE_END`] ends it (issue #323: a
/// message's font was shown in MailCraft's own). A place, not the name: a name written before
/// each piece of text made a long paragraph longer than a line is read as, cut in two.
pub(crate) fn typeface_mark(name: &str, faces: &mut Vec<String>) -> Option<char> {
    let name = crate::rich::font_name(name)?;
    let i = match faces.iter().position(|f| *f == name) {
        Some(i) => i,
        None if faces.len() < TYPEFACES_MAX => {
            faces.push(name);
            faces.len() - 1
        }
        None => return None,
    };
    char::from_u32(TYPEFACES.checked_add(u32::try_from(i).ok()?)?)
}

/// The size a character marks, held to what [`size_mark`] writes.
fn marked_size(c: char) -> Option<u16> {
    u32::from(c).checked_sub(SIZE_MARKS).filter(|n| *n < 256).and_then(|n| u16::try_from(n).ok()).map(|px| px.clamp(SMALLEST, LARGEST))
}

/// `html` with `<sup>` and `<sub>` made spans, a mark at each end of what's in them, and any mark
/// already in it removed: the text converter writes `^{$}`, and digits alone in characters of
/// their own (issue #47: a price's `$` and cents), which were shown as they came.
pub(crate) fn mark_scripts(html: &str) -> String {
    let html = super::marks::blanked(html, &[SUP_MARK, SUB_MARK, SCRIPT_END]);
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<sup") && !lower.contains("<sub") {
        return html;
    }
    let mut out = String::with_capacity(html.len() + 64);
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| work::scanned(r, r.find('<'))) {
        let start = from + i;
        let Some((closing, mark)) = script_tag(lower.get(start..).unwrap_or("")) else {
            from = start + 1;
            continue;
        };
        let Some(end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        out.push_str(html.get(last..start).unwrap_or(""));
        if closing {
            out.push(SCRIPT_END);
            out.push_str("</span>");
        } else {
            out.push_str("<span");
            out.push_str(html.get(start + 4..=end).unwrap_or(">"));
            out.push(mark);
        }
        last = end + 1;
        from = end + 1;
    }
    out.push_str(html.get(last..).unwrap_or(""));
    out
}

/// Whether `lower` starts with a `<sup>` or `<sub>` tag: a closing one, and the mark for what's in it.
fn script_tag(lower: &str) -> Option<(bool, char)> {
    let (closing, rest) = match lower.strip_prefix("</") {
        Some(r) => (true, r),
        None => (false, lower.strip_prefix('<')?),
    };
    let mark = match rest.get(..3)? {
        "sup" => SUP_MARK,
        "sub" => SUB_MARK,
        _ => return None,
    };
    rest.as_bytes().get(3).is_some_and(|b| *b == b'>' || *b == b'/' || b.is_ascii_whitespace()).then_some((closing, mark))
}

/// The spans of a line split where what's raised or lowered, of a size or in a typeface, starts
/// and ends ([`mark_scripts`], [`size_mark`], [`typeface_marks`]), without the marks. What's
/// raised and left open ends with its line; a size and a typeface go on to the next (`size`, 0
/// for none, and `face`: a long paragraph is several lines). A typeface's mark is its place among
/// `faces`.
pub(super) fn scripts_split(spans: Vec<Span>, size: &mut u16, face: &mut Option<String>, faces: &[String]) -> Vec<Span> {
    let marks =
        |c: char| matches!(c, SUP_MARK | SUB_MARK | SCRIPT_END | SIZE_END | TYPEFACE_END) || marked_size(c).is_some() || typeface_index(c).is_some();
    if *size == 0 && face.is_none() && !spans.iter().any(|s| s.text.contains(marks)) {
        return spans;
    }
    let mut out: Vec<Span> = Vec::with_capacity(spans.len() + 4);
    let mut rise = Rise::Normal;
    for sp in spans {
        let mut part = String::new();
        let stamped = |text: String, rise: Rise, size: u16, face: &Option<String>| Span {
            text,
            rise,
            size: (size > 0).then_some(size),
            font: face.clone(),
            ..sp.clone()
        };
        for c in sp.text.chars() {
            if let Some(i) = typeface_index(c) {
                if !part.is_empty() {
                    push_joined(&mut out, stamped(std::mem::take(&mut part), rise, *size, face));
                }
                *face = faces.get(i).cloned();
                continue;
            }
            let (next_rise, next_size) = match c {
                SUP_MARK => (Rise::Sup, *size),
                SUB_MARK => (Rise::Sub, *size),
                SCRIPT_END => (Rise::Normal, *size),
                SIZE_END => (rise, 0),
                TYPEFACE_END => {
                    if !part.is_empty() {
                        push_joined(&mut out, stamped(std::mem::take(&mut part), rise, *size, face));
                    }
                    *face = None;
                    continue;
                }
                c => match marked_size(c) {
                    Some(px) => (rise, px),
                    None => {
                        part.push(c);
                        continue;
                    }
                },
            };
            if !part.is_empty() {
                push_joined(&mut out, stamped(std::mem::take(&mut part), rise, *size, face));
            }
            rise = next_rise;
            *size = next_size;
        }
        if !part.is_empty() || sp.image.is_some() {
            push_joined(&mut out, stamped(part, rise, *size, face));
        }
    }
    out
}

/// `sp` after the spans of `out`, joined to the last where it's formatted alike (a picture
/// never): what's cut where each element's size or typeface is marked comes together again.
/// Word writes a run in a `<span>` of its size each, side by side with no space between (#389:
/// an identifier in a table's cell went a piece to a line, each span wrapped on its own).
fn push_joined(out: &mut Vec<Span>, sp: Span) {
    match out.last_mut() {
        Some(last) if last.image.is_none() && sp.image.is_none() && last.same_format(&sp) => last.text.push_str(&sp.text),
        _ => out.push(sp),
    }
}

/// `html` for plain text: a `<sup>` written as what's in it, unless that's digits, which the text
/// converter writes as raised digits (issue #47: `^{$}15⁹⁸` in a price). A `<sub>` it writes as
/// what's in it already.
pub(crate) fn plain_scripts(html: &str) -> std::borrow::Cow<'_, str> {
    use std::borrow::Cow;
    let lower = html.to_ascii_lowercase();
    if !lower.contains("<sup") {
        return Cow::Borrowed(html);
    }
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    let mut from = 0;
    while let Some(i) = lower.get(from..).and_then(|r| work::scanned(r, r.find("<sup"))) {
        let start = from + i;
        let Some((false, _)) = script_tag(lower.get(start..).unwrap_or("")) else {
            from = start + 4;
            continue;
        };
        let Some(open_end) = crate::html::tag_end(lower.as_bytes(), start + 1) else { break };
        let Some(close) = lower.get(open_end..).and_then(|r| work::scanned(r, r.find("</sup"))).map(|e| open_end + e) else { break };
        let Some(close_end) = lower.get(close..).and_then(|r| work::scanned(r, r.find('>'))).map(|e| close + e) else { break };
        let inner = html.get(open_end + 1..close).unwrap_or("").trim();
        if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_digit()) {
            out.push_str(html.get(last..=close_end).unwrap_or(""));
        } else {
            out.push_str(html.get(last..start).unwrap_or(""));
            out.push_str(html.get(open_end + 1..close).unwrap_or(""));
        }
        last = close_end + 1;
        from = close_end + 1;
    }
    out.push_str(html.get(last..).unwrap_or(""));
    Cow::Owned(out)
}

#[cfg(test)]
mod tests;
