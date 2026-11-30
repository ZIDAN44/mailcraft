//! Letters that join (Arabic, Syriac) on paper: each word shaped with HarfRust, as the window
//! shapes it (egui's text uses the same crate), so its letters take the forms they have inside a
//! word, at its start and at its end. A PDF draws the glyphs given, and each character's own
//! glyph is its form alone: Arabic printed as separate letters.

use std::cell::OnceCell;

use super::{Face, Font, ignorable};

/// Whether `c` is a letter of a script whose letters join (or a mark on one).
pub(super) fn joins(c: char) -> bool {
    matches!(c, '\u{0600}'..='\u{074F}' | '\u{0750}'..='\u{077F}' | '\u{0860}'..='\u{08FF}' | '\u{FB50}'..='\u{FDFF}' | '\u{FE70}'..='\u{FEFF}')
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

    /// `logical` (letters in the order they're written) as glyphs drawn from the left, each with
    /// the letter it starts; none when it can't be shaped (each letter is then drawn alone).
    fn shape(&self, logical: &str) -> Vec<(u16, char)> {
        let mut buffer = harfrust::Buffer::new();
        buffer.push_str(logical);
        buffer.set_direction(harfrust::Direction::RightToLeft);
        buffer.guess_segment_properties();
        let font = harfrust::ShaperFont::new(&self.font);
        if harfrust::shape(&font, &mut buffer, harfrust::ShapeOptions::new()).is_err() || !buffer.allocation_successful() {
            return Vec::new();
        }
        buffer
            .glyph_infos()
            .iter()
            .filter_map(|g| {
                let gid = u16::try_from(g.glyph_id).ok()?;
                let start = usize::try_from(g.cluster).ok()?;
                Some((gid, logical.get(start..).and_then(|s| s.chars().next()).unwrap_or('\u{FFFD}')))
            })
            .collect()
    }
}

/// A font's shaper, made the first time it's wanted (most text has no letters that join).
pub(super) type Lazy = OnceCell<Option<Shaper>>;

impl Font<'_> {
    fn shaper(&self) -> Option<&Shaper> {
        self.shaper.get_or_init(|| Shaper::new(self.data)).as_ref()
    }

    /// The glyphs drawing `s` (in the order it's drawn from the left) with this font, each with
    /// the character it stands for: a run of letters that join, shaped; any other, its own.
    pub(super) fn glyphs(&self, s: &str) -> Vec<(u16, char)> {
        let mut out = Vec::with_capacity(s.len());
        let mut run = String::new();
        let flush = |run: &mut String, out: &mut Vec<(u16, char)>| {
            if run.is_empty() {
                return;
            }
            // Drawn from the left, so written the other way round.
            let logical: String = run.chars().rev().collect();
            match self.shaper().map(|s| s.shape(&logical)).filter(|g| !g.is_empty()) {
                Some(shaped) => out.extend(shaped),
                None => out.extend(run.chars().map(|c| (self.glyph(c), c))),
            }
            run.clear();
        };
        for c in s.chars().filter(|c| !ignorable(*c)) {
            if joins(c) {
                run.push(c);
                continue;
            }
            flush(&mut run, &mut out);
            out.push((self.glyph(c), c));
        }
        flush(&mut run, &mut out);
        out
    }

    /// How wide `run` (letters that join, as they're written) is, in thousandths of the size.
    fn joined_width(&self, run: &str) -> f32 {
        let glyphs = match self.shaper().map(|s| s.shape(run)).filter(|g| !g.is_empty()) {
            Some(shaped) => shaped,
            None => run.chars().map(|c| (self.glyph(c), c)).collect(),
        };
        glyphs.iter().map(|(g, _)| self.advance(*g)).sum::<f32>() * 1000.0 / self.units_per_em()
    }
}

impl Face<'_> {
    /// How wide `s`, as it's written (before it's put in the order it's drawn), is drawn, in
    /// thousandths of the size: each character's width, a run of letters that join as wide as its
    /// shaped glyphs (in the font that draws them). Shaped the other way round, a word's first
    /// and last letters swap forms, and its width with them.
    pub(super) fn drawn_width(&self, s: &str) -> f32 {
        let Face::Embedded { font, fallbacks, .. } = self else {
            return s.chars().map(|c| self.width(c)).sum();
        };
        let (mut total, mut run, mut by) = (0.0f32, String::new(), 0usize);
        let flush = |run: &mut String, by: usize, total: &mut f32| {
            if !run.is_empty() {
                let f = if by == 0 { Some(&**font) } else { fallbacks.get(by - 1) };
                *total += f.map_or(0.0, |f| f.joined_width(run));
                run.clear();
            }
        };
        for c in s.chars().filter(|c| !ignorable(*c)) {
            if joins(c) {
                let k = self.drawn_by(c);
                if k != by {
                    flush(&mut run, by, &mut total);
                    by = k;
                }
                run.push(c);
            } else {
                flush(&mut run, by, &mut total);
                total += self.width(c);
            }
        }
        flush(&mut run, by, &mut total);
        total
    }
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
        let shaped: Vec<u16> = font.glyphs(&word).iter().map(|(g, _)| *g).collect();
        assert_ne!(shaped, own, "joined forms, not each letter alone");
        assert!(shaped.iter().all(|g| *g != 0));
        // Each glyph says the letter it's for (to copy and search the PDF's text).
        let letters: String = font.glyphs(&word).iter().map(|(_, c)| *c).collect();
        assert!(letters.chars().all(|c| "سلام".contains(c)), "{letters}");
        // Latin around it is as it was.
        let latin: Vec<u16> = font.glyphs("Ok").iter().map(|(g, _)| *g).collect();
        assert_eq!(latin, [font.glyph('O'), font.glyph('k')]);
        // Measured, as it's written, as wide as it's drawn.
        let face = Face::parse(&data).unwrap();
        let drawn = shaped.iter().map(|g| font.advance(*g)).sum::<f32>() * 1000.0 / font.units_per_em();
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
}
