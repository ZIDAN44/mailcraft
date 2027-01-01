//! Chinese and Japanese, written with no spaces between words: where a line of it may end, and
//! where a justified one is filled. The window and the page share the rule.

/// A letter of writing that leaves no spaces between words, or its punctuation.
fn unspaced(c: char) -> bool {
    matches!(u32::from(c), 0x3000..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0xFF00..=0xFF60 | 0x20000..=0x3FFFF)
}

/// What's drawn with the letter before it: a kana's voicing mark, a variant's selector, an accent.
fn joins(c: char) -> bool {
    matches!(u32::from(c), 0x3099 | 0x309A | 0x200D | 0xFE00..=0xFE0F | 0xE0100..=0xE01EF | 0x0300..=0x036F | 0x20D0..=0x20FF)
}

/// Whether a justified line may have room between `before` and `after`, with no space there.
pub fn parted(before: char, after: char) -> bool {
    (unspaced(before) || unspaced(after)) && !before.is_whitespace() && !after.is_whitespace() && !joins(after) && before != '\u{200D}'
}

/// Whether a line may end between `before` and `after`: not before what closes (a full stop, a
/// bracket's end), nor after what opens.
fn ends(before: char, after: char) -> bool {
    parted(before, after)
        && !"、。，．・：；！？）］｝〕〉》」』】〗〟ー々ゝゞヽヾ,.:;!?)]}%…‥”’".contains(after)
        && !"（［｛〔〈《「『【〖〝([{“‘".contains(before)
}

/// `word` in the pieces a line may end after: itself, where it's written with spaces.
pub(crate) fn pieces(word: &str) -> impl Iterator<Item = &str> {
    let mut left = word;
    std::iter::from_fn(move || {
        if left.is_empty() {
            return None;
        }
        let next = left.char_indices().zip(left.chars().skip(1)).find(|((_, a), b)| ends(*a, *b)).map_or(left.len(), |((i, a), _)| i + a.len_utf8());
        let (piece, rest) = left.split_at_checked(next)?;
        left = rest;
        Some(piece)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_ends_between_letters_and_never_before_what_closes() {
        let p = |w| pieces(w).collect::<Vec<_>>();
        assert_eq!(p("well-known"), ["well-known"]);
        assert_eq!(p(""), [""; 0]);
        assert_eq!(p("春の「会」。次PDFを"), ["春", "の", "「会」。", "次", "PDF", "を"]);
        assert_eq!(p("か\u{3099}き"), ["か\u{3099}", "き"]);
        assert!(parted('会', '。') && !parted('か', '\u{3099}') && !parted('a', 'b') && !parted('会', ' '));
    }
}
