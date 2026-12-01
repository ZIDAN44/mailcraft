//! Text shaped on paper with HarfRust, as the window shapes it (egui's text uses the same crate).
//! A PDF draws the glyphs given, each character's own glyph alone, and puts each where the one
//! before ends:
//! - letters that join (Arabic, Syriac) printed as separate letters, each in its form alone,
//!   rather than the forms they take inside a word, at its start and at its end;
//! - Indic scripts (Devanagari, Bengali, Tamil and the rest), Thai, Lao, Tibetan, Myanmar and
//!   Khmer printed a character at a time: no conjuncts, vowel signs after the consonant they go
//!   before, marks beside their letter rather than on it; and an accent typed after its letter
//!   (e + ◌́) beside it. PdfCraft found it in its Bengali (814533582).
//!
//! Such runs are shaped (right to left, or left to right), and each glyph is drawn at the place
//! and the advance the shaping gives it. Marks raised or lowered by the font keep its default
//! height (a PDF's text moves only sideways between glyphs).

use std::cell::OnceCell;
use std::fmt::Write as _;

use super::codes::Codes;
use super::{Face, Font, ignorable};

/// Whether `c` is a letter of a script whose letters join (or a mark on one).
fn joins(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{074F}' | '\u{0750}'..='\u{077F}' | '\u{0860}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
}

/// Whether `c` is of a script written left to right whose letters are drawn as a cluster: Indic,
/// Thai, Lao, Tibetan, Myanmar, Khmer, Tai Tham, Balinese and Javanese.
fn clusters(c: char) -> bool {
    matches!(
        c,
        '\u{0900}'..='\u{0DFF}'
            | '\u{0E00}'..='\u{0FFF}'
            | '\u{1000}'..='\u{109F}'
            | '\u{1780}'..='\u{17FF}'
            | '\u{1A20}'..='\u{1AAF}'
            | '\u{1B00}'..='\u{1B7F}'
            | '\u{1CD0}'..='\u{1CFF}'
            | '\u{A8E0}'..='\u{A8FF}'
            | '\u{A980}'..='\u{A9DF}'
            | '\u{AA60}'..='\u{AA7F}'
    )
}

/// Whether `c` is a combining mark drawn on the letter before it (an accent typed after its
/// letter, as macOS and some keyboards write é: e and U+0301).
fn mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{034E}' | '\u{0350}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// The joiners, which choose a letter's form in a run that's shaped (a half form in Devanagari,
/// a letter's joined form in Arabic); elsewhere nothing to draw.
fn joiner(c: char) -> bool {
    matches!(c, '\u{200C}' | '\u{200D}')
}

/// Whether `c` goes with `before`, the character before it, drawn in its font and shaped with
/// it: a mark on it, or a joiner choosing the form of a letter that's shaped.
pub(super) fn rides(before: Option<char>, c: char) -> bool {
    before.is_some() && (mark(c) || (joiner(c) && before.is_some_and(|b| joins(b) || clusters(b) || mark(b))))
}

/// How a piece of text is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Way {
    /// Each character its own glyph.
    Alone,
    /// Shaped right to left (given drawn from the left: written the other way round).
    RightToLeft,
    /// Shaped left to right.
    LeftToRight,
}

/// `s` (as it's drawn, from the left) in pieces by how they're drawn; what can't be drawn left
/// out. A mark after a letter drawn alone is shaped with it.
fn pieces(s: &str) -> Vec<(Way, String)> {
    let mut out: Vec<(Way, String)> = Vec::new();
    for c in s.chars() {
        let way = if joins(c) {
            Way::RightToLeft
        } else if clusters(c) {
            Way::LeftToRight
        } else if mark(c) || joiner(c) {
            match out.last_mut() {
                // On the letter before it, in that letter's piece.
                Some((way, piece)) if *way != Way::Alone => {
                    piece.push(c);
                    continue;
                }
                // A letter drawn alone: it and its mark shaped together.
                Some((_, piece)) if mark(c) => match piece.pop() {
                    Some(base) => {
                        if piece.is_empty() {
                            out.pop();
                        }
                        out.push((Way::LeftToRight, format!("{base}{c}")));
                        continue;
                    }
                    None => Way::Alone,
                },
                _ => Way::Alone,
            }
        } else {
            Way::Alone
        };
        if way == Way::Alone && ignorable(c) {
            continue;
        }
        match out.last_mut() {
            Some((last, piece)) if *last == way => piece.push(c),
            _ => out.push((way, c.to_string())),
        }
    }
    out
}

/// A glyph as it's drawn: its id, the text it stands for (for copying and searching the PDF's
/// text: a cluster's, on its first glyph, as it's written; nothing on the others), how far it
/// moves the pen and how far right of the pen it's drawn, in font units. A glyph drawn alone
/// moves the pen by its own width.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Glyph {
    pub(super) id: u16,
    pub(super) text: String,
    pub(super) advance: f32,
    pub(super) x_offset: f32,
}

/// A font as HarfRust shapes with it: its own copy of the file (HarfRust's font holds its
/// data, and keeps the lookups it has read with it, for every word after the first).
pub(super) struct Shaper {
    font: harfrust::Font,
}

impl Shaper {
    fn new(data: &[u8]) -> Option<Shaper> {
        let font = harfrust::Font::new(data.to_vec(), 0)?;
        Some(Shaper { font })
    }

    /// `logical` (letters in the order they're written) as glyphs drawn from the left; none when
    /// it can't be shaped (each letter is then drawn alone).
    fn shape(&self, logical: &str, direction: harfrust::Direction) -> Vec<Glyph> {
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(logical);
        buffer.set_direction(direction);
        buffer.guess_segment_properties();
        let font = harfrust::ShaperFont::new(&self.font);
        if harfrust::shape(&font, &mut buffer, harfrust::ShapeOptions::new()).is_err() || !buffer.allocation_successful() {
            return Vec::new();
        }
        // Where each cluster starts in `logical`: a cluster's text runs to the next one's start.
        let mut starts: Vec<usize> = buffer.glyph_infos().iter().filter_map(|g| usize::try_from(g.cluster).ok()).collect();
        starts.sort_unstable();
        starts.dedup();
        let mut said = vec![false; starts.len()];
        buffer
            .glyph_infos()
            .iter()
            .zip(buffer.glyph_positions())
            .filter_map(|(g, at)| {
                let id = u16::try_from(g.glyph_id).ok()?;
                let start = usize::try_from(g.cluster).ok()?;
                let k = starts.partition_point(|s| *s < start);
                let end = starts.get(k + 1).copied().unwrap_or(logical.len());
                // Said by the cluster's first glyph drawn.
                let first = said.get_mut(k).is_some_and(|s| !std::mem::replace(s, true));
                let text = if first { logical.get(start..end).unwrap_or_default().to_string() } else { String::new() };
                // Font units: far inside what an f32 holds exactly.
                Some(Glyph { id, text, advance: at.x_advance as f32, x_offset: at.x_offset as f32 })
            })
            .collect()
    }
}

/// A font's shaper, made the first time it's wanted (most text has nothing to shape).
pub(super) type Lazy = OnceCell<Option<Shaper>>;

impl Font<'_> {
    fn shaper(&self) -> Option<&Shaper> {
        self.shaper.get_or_init(|| Shaper::new(self.data)).as_ref()
    }

    /// A character drawn alone with this font.
    fn alone(&self, c: char) -> Glyph {
        let id = self.glyph(c);
        Glyph { id, text: c.to_string(), advance: self.advance(id), x_offset: 0.0 }
    }

    /// The glyphs drawing `logical` (written `way`, in the order it's written), from the left.
    fn drawn(&self, way: Way, logical: &str) -> Vec<Glyph> {
        let direction = match way {
            Way::Alone => None,
            Way::RightToLeft => Some(harfrust::Direction::RightToLeft),
            Way::LeftToRight => Some(harfrust::Direction::LeftToRight),
        };
        let shaped = direction.and_then(|d| self.shaper().map(|s| s.shape(logical, d))).unwrap_or_default();
        if !shaped.is_empty() {
            return shaped;
        }
        // Drawn from the left: right to left, the other way round.
        let alone = logical.chars().filter(|c| !ignorable(*c)).map(|c| self.alone(c));
        if way == Way::RightToLeft { alone.rev().collect() } else { alone.collect() }
    }

    /// The glyphs drawing `s` (in the order it's drawn from the left) with this font: what's
    /// shaped ([`pieces`]) as shaped, any other character alone.
    pub(super) fn glyphs(&self, s: &str) -> Vec<Glyph> {
        pieces(s)
            .into_iter()
            .flat_map(|(way, piece)| {
                // Drawn from the left: right to left, written the other way round.
                let logical = if way == Way::RightToLeft { piece.chars().rev().collect() } else { piece };
                self.drawn(way, &logical)
            })
            .collect()
    }

    /// How wide `logical`, written `way`, is, in thousandths of the size.
    fn drawn_width(&self, way: Way, logical: &str) -> f32 {
        self.drawn(way, logical).iter().map(|g| g.advance).sum::<f32>() * 1000.0 / self.units_per_em()
    }
}

impl Face<'_> {
    /// How wide `s`, as it's written (before it's put in the order it's drawn), is drawn, in
    /// thousandths of the size: each character's width, a piece that's shaped as wide as its
    /// glyphs (in the font that draws it). Shaped the other way round, a word's first and last
    /// letters swap forms, and its width with them.
    pub(super) fn drawn_width(&self, s: &str) -> f32 {
        let Face::Embedded { font, fallbacks, .. } = self else {
            return s.chars().map(|c| self.width(c)).sum();
        };
        let mut total = 0.0f32;
        for (way, piece) in pieces(s) {
            if way == Way::Alone {
                total += piece.chars().map(|c| self.width(c)).sum::<f32>();
                continue;
            }
            // In parts by the font that draws them (a joiner or a mark goes with what's before).
            let (mut part, mut by) = (String::new(), 0usize);
            for c in piece.chars() {
                let k = if joiner(c) || (mark(c) && !part.is_empty()) { by } else { self.drawn_by(c) };
                if k != by && !part.is_empty() {
                    total += part_width(font, fallbacks, by, way, &part);
                    part.clear();
                }
                by = k;
                part.push(c);
            }
            total += part_width(font, fallbacks, by, way, &part);
        }
        total
    }
}

/// The operators drawing `s` (in the order it's drawn from the left) with `font`, from where the
/// pen is: a `TJ` of its glyphs, each where the shaping puts it, by codes that say the text each
/// stands for (`codes`).
pub(super) fn show(font: &Font<'_>, codes: &mut Codes, s: &str) -> String {
    let mut out = String::new();
    tj(&mut out, font, codes, &font.glyphs(s));
    out.trim_end().to_string()
}

/// A `TJ` drawing `glyphs`: a glyph drawn right of the pen moved there (in thousandths of the
/// size; a number in a `TJ` moves the pen left), its code's width bringing the pen to where the
/// next glyph goes.
fn tj(out: &mut String, font: &Font<'_>, codes: &mut Codes, glyphs: &[Glyph]) {
    let per_unit = 1000.0 / font.units_per_em();
    out.push('[');
    let mut open = false;
    for g in glyphs {
        let before = -g.x_offset * per_unit;
        let width = (g.advance - g.x_offset) * per_unit;
        if before.abs() >= 0.01 {
            if open {
                out.push('>');
                open = false;
            }
            let _ = write!(out, " {before:.2} ");
        }
        if !open {
            out.push('<');
            open = true;
        }
        let _ = write!(out, "{:04X}", codes.code(g.id, &g.text, width));
    }
    if open {
        out.push('>');
    }
    out.push_str("] TJ ");
}

/// How wide `part` is, drawn `way` by font `by` (0 the face's own, `k` its `k`th fallback).
fn part_width(font: &Font<'_>, fallbacks: &[Font<'_>], by: usize, way: Way, part: &str) -> f32 {
    if part.is_empty() {
        return 0.0;
    }
    let f = if by == 0 { Some(font) } else { fallbacks.get(by - 1) };
    f.map_or(0.0, |f| f.drawn_width(way, part))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Arabic printed as separate letters: each its own glyph. Shaped, a word's letters take
    /// their joined forms, and it's measured as drawn.
    #[test]
    fn arabic_letters_join() {
        let Some(data) = crate::tests::system_font() else {
            if cfg!(any(windows, target_os = "macos")) {
                panic!("no system font to embed");
            }
            eprintln!("skipped: no system font to embed");
            return;
        };
        let Some(font) = Font::parse(&data) else { return };
        // سلام ("salam"), drawn from the left: its last letter first.
        let word = crate::bidi::visual("سلام", true);
        let own: Vec<u16> = word.chars().map(|c| font.glyph(c)).collect();
        if own.contains(&0) {
            eprintln!("skipped: the system font has no Arabic");
            return;
        }
        let shaped: Vec<u16> = font.glyphs(&word).iter().map(|g| g.id).collect();
        assert_ne!(shaped, own, "joined forms, not each letter alone");
        assert!(shaped.iter().all(|g| *g != 0));
        // Each glyph says the letter it's for (to copy and search the PDF's text).
        let mut letters: Vec<char> = font.glyphs(&word).iter().flat_map(|g| g.text.chars().collect::<Vec<_>>()).collect();
        letters.sort_unstable();
        let mut written: Vec<char> = "سلام".chars().collect();
        written.sort_unstable();
        assert_eq!(letters, written, "each letter said once");
        // Latin around it is as it was.
        let latin: Vec<u16> = font.glyphs("Ok").iter().map(|g| g.id).collect();
        assert_eq!(latin, [font.glyph('O'), font.glyph('k')]);
        // Measured, as it's written, as wide as it's drawn.
        let face = Face::parse(&data).unwrap();
        let drawn = font.glyphs(&word).iter().map(|g| g.advance).sum::<f32>() * 1000.0 / font.units_per_em();
        assert!((face.drawn_width("سلام") - drawn).abs() < 0.01);
        // Words placed side by side keep the room between them: a line of Arabic laid out and
        // drawn takes the width it was measured at.
        let faces = crate::Faces { main: [Face::parse(&data).unwrap(), Face::Helvetica { bold: true }], named: Vec::new() };
        let line = "مرحبا بالجميع، الاجتماع يوم الخميس";
        let mut rows = Vec::new();
        crate::rich::lay(&faces, &[vec![crate::Run { text: line.into(), ..Default::default() }]], 1000.0, |_, row, _| {
            rows.push(row);
            true
        });
        let row = rows.first().unwrap();
        let space = faces.get(0).drawn_width(" ") * 11.0 / 1000.0;
        for p in row {
            // Each word drawn from the left: written the other way round.
            let written: String = p.text.chars().rev().collect();
            assert!((p.width - faces.get(0).drawn_width(&written) * 11.0 / 1000.0).abs() < 0.01, "{p:?}");
        }
        for w in row.windows(2) {
            assert!((w[1].x - (w[0].x + w[0].width) - space).abs() < 0.01, "a space between {:?} and {:?}", w[0], w[1]);
        }
    }

    /// A font with Devanagari: Windows' Nirmala UI, macOS's and Linux's Noto when there.
    fn devanagari_font() -> Option<Vec<u8>> {
        let windows = std::env::var_os("WINDIR").map_or_else(|| std::path::PathBuf::from("C:\\Windows"), std::path::PathBuf::from).join("Fonts");
        let candidates = [
            windows.join("Nirmala.ttc"),
            "/usr/share/fonts/truetype/noto/NotoSansDevanagari-Regular.ttf".into(),
            "/usr/share/fonts/noto/NotoSansDevanagari-Regular.ttf".into(),
            "/System/Library/Fonts/Supplemental/Devanagari Sangam MN.ttc".into(),
        ];
        candidates.iter().find_map(|p| std::fs::read(p).ok())
    }

    /// Hindi printed a character at a time: क्षि ("kshi") is a conjunct of क and ष with the
    /// vowel sign ि drawn before it, though written after. Shaped, it's fewer glyphs than
    /// characters, the vowel sign's glyph first; and it's measured as drawn.
    #[test]
    fn hindi_is_drawn_in_clusters() {
        let Some(data) = devanagari_font() else {
            if cfg!(windows) {
                panic!("Windows has Nirmala UI");
            }
            eprintln!("skipped: no font with Devanagari");
            return;
        };
        let Some(font) = Font::parse(&data) else {
            eprintln!("skipped: the font with Devanagari can't be embedded");
            return;
        };
        let word = "क्षि";
        let alone: Vec<u16> = word.chars().map(|c| font.glyph(c)).collect();
        assert!(alone.iter().all(|g| *g != 0), "the font has Devanagari");
        let shaped = font.glyphs(word);
        let ids: Vec<u16> = shaped.iter().map(|g| g.id).collect();
        assert_ne!(ids, alone, "a conjunct, not each character alone");
        assert!(shaped.len() < word.chars().count(), "{shaped:?}");
        // The vowel sign first: its own glyph, or (as the Mac's Devanagari Sangam MN) a form of it
        // as wide as the conjunct; never a consonant, and not the vowel sign last.
        let (sign, consonants) = (font.glyph('ि'), [font.glyph('क'), font.glyph('ष')]);
        let (first, last) = (shaped.first().map(|g| g.id).unwrap_or(0), shaped.last().map(|g| g.id).unwrap_or(0));
        assert!(first == sign || !consonants.contains(&first), "the vowel sign before the conjunct: {shaped:?}");
        assert_ne!(last, sign, "the vowel sign isn't drawn after the conjunct: {shaped:?}");
        // The cluster's text said once, as it's written, for copying the PDF's text.
        let said: Vec<&str> = shaped.iter().map(|g| g.text.as_str()).collect();
        assert_eq!(said, ["क्षि", ""]);
        assert!(shaped.iter().all(|g| g.id != 0));
        // Measured as wide as it's drawn.
        let face = Face::parse(&data).unwrap();
        let drawn = shaped.iter().map(|g| g.advance).sum::<f32>() * 1000.0 / font.units_per_em();
        assert!((face.drawn_width(word) - drawn).abs() < 0.01);
        // The words around it are drawn as before, a character at a time.
        let ok: Vec<u16> = font.glyphs("Ok क्षि").iter().take(3).map(|g| g.id).collect();
        assert_eq!(ok, [font.glyph('O'), font.glyph('k'), font.glyph(' ')]);
    }

    /// An accent typed after its letter (e and U+0301, as macOS writes é) is shaped with it: drawn
    /// on the letter, where it was drawn beside it, taking room of its own.
    #[test]
    fn an_accent_after_its_letter_is_drawn_on_it() {
        let Some(data) = crate::tests::system_font() else {
            if cfg!(any(windows, target_os = "macos")) {
                panic!("no system font to embed");
            }
            eprintln!("skipped: no system font to embed");
            return;
        };
        let Some(font) = Font::parse(&data) else { return };
        if font.glyph('\u{301}') == 0 {
            eprintln!("skipped: the system font has no combining acute");
            return;
        }
        assert_eq!(
            pieces("cafe\u{301}s"),
            vec![(Way::Alone, "caf".to_string()), (Way::LeftToRight, "e\u{301}".to_string()), (Way::Alone, "s".into())]
        );
        let face = Face::parse(&data).unwrap();
        // As wide as the letter alone: the accent takes no room beside it.
        assert!((face.drawn_width("e\u{301}") - face.drawn_width("e")).abs() < 1.0, "{} and {}", face.drawn_width("e\u{301}"), face.drawn_width("e"));
        // Said as it's written, for copying: the letter and its accent together.
        let said: Vec<String> = font.glyphs("e\u{301}").into_iter().map(|g| g.text).collect();
        assert_eq!(said.concat(), "e\u{301}");
    }

    /// What isn't shaped is drawn as it was: a character at a time, joiners and other characters
    /// that draw nothing left out; a joiner in what's shaped stays in it.
    #[test]
    fn pieces_are_told_apart() {
        assert_eq!(pieces("Hello"), vec![(Way::Alone, "Hello".to_string())]);
        assert_eq!(pieces("a\u{200D}b\u{200B}c"), vec![(Way::Alone, "abc".to_string())]);
        assert_eq!(pieces("क\u{200D}ष"), vec![(Way::LeftToRight, "क\u{200D}ष".to_string())]);
        assert_eq!(
            pieces("x مرحبا y"),
            vec![(Way::Alone, "x ".to_string()), (Way::RightToLeft, "مرحبا".to_string()), (Way::Alone, " y".to_string())]
        );
        // A mark with nothing before it is drawn alone.
        assert_eq!(pieces("\u{301}a"), vec![(Way::Alone, "\u{301}a".to_string())]);
    }
}
