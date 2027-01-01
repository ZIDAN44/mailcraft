//! The characters MailCraft marks a message's HTML with while it becomes text: where a heading,
//! a picture, raised or lowered text, a size, a typeface or a signature's picture is. All in one
//! place, so that no two are the same character: private-use ones, which mail doesn't use. A
//! pass that marks takes its marks out of the HTML it's given first ([`without`]), so that a
//! message (or text pasted) can't write one.

use std::borrow::Cow;

/// Where a heading starts ([`super::mark_headings`]).
pub(crate) const HEADING: char = '\u{E000}';
/// The description given to a picture that has none ([`super::mark_pictures`]).
pub(crate) const PICTURE: char = '\u{E001}';
/// Where raised and lowered text start, and where they end ([`super::mark_scripts`]).
pub(crate) const SUP: char = '\u{E002}';
pub(crate) const SUB: char = '\u{E003}';
pub(crate) const SCRIPT_END: char = '\u{E004}';
/// Where a signature's picture stands while its HTML becomes text ([`super::signature_html`]).
pub(crate) const SIGNATURE: char = '\u{E005}';
/// Around the number of a text written in the original of a reply, where it stands while that's
/// laid out ([`crate::rich::edited`]).
pub(crate) const EDITED: char = '\u{E006}';
/// Where an element with a size or typeface starts (the next character, from [`FONT_INDEX`],
/// says which) and ends ([`super::fonts`]).
pub(crate) const FONT_START: char = '\u{E020}';
pub(crate) const FONT_END: char = '\u{E021}';
pub(crate) const FONT_INDEX: u32 = 0xE100;
/// Where text of a size starts (the first plus its size in pixels, at most 255) and ends, in a
/// plane of private characters of its own ([`super::size_mark`]).
pub(crate) const SIZES: u32 = 0xF_0000;
pub(crate) const SIZE_END: char = '\u{F_0100}';
/// Where justified text starts and ends ([`super::lines::justified`], #607), beside the sizes.
pub(crate) const JUSTIFY: char = '\u{F_0101}';
pub(crate) const JUSTIFY_END: char = '\u{F_0102}';
/// Where text in a typeface starts (the first plus the typeface's place among those the message
/// names, at most [`TYPEFACES_MAX`]) and ends, in a plane of private characters of its own
/// ([`super::typeface_mark`], issue #323).
pub(crate) const TYPEFACES: u32 = 0x10_0000;
pub(crate) const TYPEFACES_MAX: usize = 64;
pub(crate) const TYPEFACE_END: char = '\u{10_FFFD}';

/// Whether `c` is a mark of a size, a typeface or justified text, or one's end: what only MailCraft writes, as it
/// reads a message ([`crate::layout::sized_html`]).
pub(crate) fn is_size(c: char) -> bool {
    (SIZES..=u32::from(JUSTIFY_END)).contains(&u32::from(c)) || u32::from(c) >= TYPEFACES
}

/// The place of the typeface a mark stands for, among those the message names.
pub(crate) fn typeface_index(c: char) -> Option<usize> {
    u32::from(c).checked_sub(TYPEFACES).filter(|_| c != TYPEFACE_END).and_then(|i| usize::try_from(i).ok())
}

/// `s` without the marks `is` says are marks; `s` itself when it has none.
pub(crate) fn without(s: &str, is: impl Fn(char) -> bool) -> Cow<'_, str> {
    if s.contains(&is) { Cow::Owned(s.chars().filter(|c| !is(*c)).collect()) } else { Cow::Borrowed(s) }
}

/// `html` without the characters in `marks`, a space of no width in each one's place, for what's
/// on either side of it to stay apart.
pub(crate) fn blanked(html: &str, marks: &[char]) -> String {
    html.replace(marks, "\u{200B}")
}

/// `html` without the character references (`&#xF0101;`) that would be read as a size's mark or
/// another that only MailCraft writes ([`is_size`]): a space of no width in each one's place, for
/// what's on either side of it not to make another.
pub(crate) fn without_written(html: &str) -> Cow<'_, str> {
    let mut out = String::new();
    let mut kept = 0;
    for (at, _) in html.match_indices("&#") {
        let Some(number) = html.get(at + 2..) else { continue };
        let (digits, radix) = match number.strip_prefix(['x', 'X']) {
            Some(hex) => (hex, 16),
            None => (number, 10),
        };
        let len = digits.bytes().take_while(|b| char::from(*b).is_digit(radix)).count();
        let of = digits.get(..len).and_then(|d| u32::from_str_radix(d, radix).ok()).and_then(char::from_u32);
        if !of.is_some_and(is_size) {
            continue;
        }
        let end = html.len() - digits.len() + len;
        let end = end + usize::from(digits.get(len..).is_some_and(|rest| rest.starts_with(';')));
        out.push_str(html.get(kept..at).unwrap_or_default());
        out.push('\u{200B}');
        kept = end;
    }
    if kept == 0 { Cow::Borrowed(html) } else { Cow::Owned(out + html.get(kept..).unwrap_or_default()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_written_as_a_reference_is_left_out() {
        for (html, left) in [
            ("a&#xF0101;b", "a\u{200B}b"),
            ("&#983297;&#XF000C b&#x10FFFD;", "\u{200B}\u{200B} b\u{200B}"),
            ("&#&#xF0101;xF0101;", "&#\u{200B}xF0101;"),
            ("&#233;&#xE9;&#;&#x;&#xF0101F0101F0101;&#", "&#233;&#xE9;&#;&#x;&#xF0101F0101F0101;&#"),
            ("&#x1F600;é&#00983297;", "&#x1F600;é\u{200B}"),
        ] {
            assert_eq!(without_written(html), left, "{html}");
        }
    }

    /// A pass that leaves its marks out keeps what was on either side of one apart.
    #[test]
    fn what_was_beside_a_mark_stays_apart() {
        let passes = [crate::html::mark_headings, crate::html::mark_pictures, crate::html::scripts::mark_scripts];
        for mark in [HEADING, PICTURE, SUP, SUB, SCRIPT_END] {
            let html = format!("<ta{mark}ble>&{mark}#65;</ta{mark}ble>");
            for pass in passes {
                let out = pass(&html);
                assert!(!out.contains("table") && !out.contains("&#65;"), "{mark:?}: {out:?}");
            }
            let whole = passes.iter().fold(html, |h, pass| pass(&h));
            assert_eq!(whole, "<ta\u{200B}ble>&\u{200B}#65;</ta\u{200B}ble>", "{mark:?}");
        }
    }

    /// A picture described by a mark alone, an icon font's letter say, keeps its place.
    #[test]
    fn a_picture_described_by_a_mark_has_a_place() {
        for alt in ["\u{E000}", "\u{E001}", "\u{200B}", " ", ""] {
            let lines = crate::html::html_to_rich(&format!("<p>One <img src=\"cid:a\" alt=\"{alt}\"> two</p>"));
            assert!(lines.iter().flatten().any(|s| s.image.is_some()), "{alt:?}: {lines:?}");
        }
    }

    /// No two marks are one character (a signature's picture and the start of raised text were
    /// both U+E002), nor in another's range.
    #[test]
    fn every_mark_is_its_own() {
        let one = [HEADING, PICTURE, SUP, SUB, SCRIPT_END, SIGNATURE, EDITED, FONT_START, FONT_END];
        for (i, a) in one.iter().enumerate() {
            assert!(one.iter().skip(i + 1).all(|b| a != b), "{a:?}");
            assert!(!is_size(*a));
            let index = u32::from(*a).wrapping_sub(FONT_INDEX);
            assert!(index > u32::try_from(super::super::fonts::MAX_MARKS).unwrap_or(0), "{a:?} is a typeface's index");
        }
        assert!(is_size(SIZE_END) && is_size(char::from_u32(SIZES).unwrap()));
        assert!(is_size(JUSTIFY) && is_size(JUSTIFY_END) && SIZE_END < JUSTIFY && JUSTIFY < JUSTIFY_END);
        assert!(is_size(TYPEFACE_END) && is_size(char::from_u32(TYPEFACES + 7).unwrap()));
        assert_eq!(typeface_index(char::from_u32(TYPEFACES + 7).unwrap()), Some(7));
        assert_eq!((typeface_index(TYPEFACE_END), typeface_index('G'), typeface_index(SIZE_END)), (None, None, None));
        assert_eq!(without("a\u{E000}b\u{F000A}c\u{10_0047}d\u{10_FFFD}", is_size), "a\u{E000}bcd");
        assert!(matches!(without("abc", is_size), Cow::Borrowed(_)));
    }
}
