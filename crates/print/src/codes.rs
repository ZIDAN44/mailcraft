//! The codes a page's text names an embedded font's glyphs by: one for each glyph, the text it
//! stands for and how far it moves the pen, mapped to the glyph (`CIDToGIDMap`), to the text
//! (`ToUnicode`) and to the width (`W`), so the PDF's text is copied and searched as it's
//! written, and a shaped glyph moves the pen as the shaping says without a jump after it (which a
//! reader of the text takes for a space). A glyph's own id was its code, mapped to one
//! character: a conjunct (क्ष, one glyph for three characters) or a vowel sign drawn before its
//! consonant can't be told that way, and Hindi copied from a printed message came back as other
//! letters. PdfCraft maps its shaped glyphs so (814533582).

use std::collections::HashMap;

/// The most codes a font has (they're two bytes; 0 is none).
const MOST: usize = 0xFFFE;

/// The codes given so far, from 1.
#[derive(Debug, Default)]
pub(super) struct Codes {
    /// Each code's glyph, text and width (in thousandths of the size, to a hundredth): the `n`th
    /// is code `n + 1`.
    list: Vec<(u16, String, i32)>,
    by: HashMap<(u16, String, i32), u16>,
}

impl Codes {
    /// The code drawing glyph `gid` standing for `text` ("" for a glyph that's part of the one
    /// before it: the text is said once), moving the pen `width` thousandths of the size.
    pub(super) fn code(&mut self, gid: u16, text: &str, width: f32) -> u16 {
        // A hundredth of a thousandth of the size: far finer than a printer's dot.
        let key = (gid, text.to_string(), (width * 100.0).round() as i32);
        if let Some(code) = self.by.get(&key) {
            return *code;
        }
        // Past the most a font has: the glyph under a code it has already (its text may be
        // another's), else none.
        if self.list.len() >= MOST {
            return self.list.iter().position(|(g, ..)| *g == gid).and_then(|i| u16::try_from(i + 1).ok()).unwrap_or(0);
        }
        self.list.push(key.clone());
        let code = u16::try_from(self.list.len()).unwrap_or(0);
        self.by.insert(key, code);
        code
    }

    pub(super) fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Each code with its glyph, its text and its width (thousandths of the size).
    pub(super) fn iter(&self) -> impl Iterator<Item = (u16, u16, &str, f32)> {
        self.list
            .iter()
            .enumerate()
            .filter_map(|(i, (gid, text, width))| Some((u16::try_from(i + 1).ok()?, *gid, text.as_str(), *width as f32 / 100.0)))
    }

    /// The `CIDToGIDMap`: each code's glyph, two bytes each, from code 0 (none).
    pub(super) fn glyph_map(&self) -> Vec<u8> {
        let mut out = vec![0u8, 0];
        for (gid, ..) in &self.list {
            out.extend_from_slice(&gid.to_be_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One code for each glyph, text and width: the same glyph for another text, or moving the
    /// pen another way, has a code of its own.
    #[test]
    fn a_glyph_has_a_code_for_each_text_and_width() {
        let mut codes = Codes::default();
        let a = codes.code(36, "A", 600.0);
        assert_eq!(codes.code(36, "A", 600.001), a);
        let conjunct = codes.code(407, "क्ष", 900.0);
        let other = codes.code(407, "क्ष्", 900.0);
        let kerned = codes.code(36, "A", 580.0);
        assert!(a != conjunct && conjunct != other && a != kerned && a != 0);
        let all: Vec<_> = codes.iter().collect();
        assert_eq!(all, [(1, 36, "A", 600.0), (2, 407, "क्ष", 900.0), (3, 407, "क्ष्", 900.0), (4, 36, "A", 580.0)]);
        assert_eq!(codes.glyph_map(), [0, 0, 0, 36, 1, 151, 1, 151, 0, 36]);
    }
}
