//! Right-to-left text on paper (Hebrew, Arabic): a line's characters in the order they're drawn
//! from the left, as the Unicode Bidirectional Algorithm (UAX #9) orders them, and which side a
//! line starts from. A PDF draws a string's glyphs from the left, so Hebrew in the order it's
//! written printed backwards.

use unicode_bidi::{BidiClass, Level, ParagraphBidiInfo, bidi_class};

use super::{Faces, Placed};

/// Whether a paragraph reads from the right: its first letter of a direction is a right-to-left
/// one (none: from the left).
pub fn rtl(text: &str) -> bool {
    matches!(unicode_bidi::get_base_direction(text), unicode_bidi::Direction::Rtl)
}

/// Whether anything in `text` is written from the right (else it's printed as it is).
fn has_rtl(text: &str) -> bool {
    text.chars().any(|c| matches!(bidi_class(c), BidiClass::R | BidiClass::AL | BidiClass::AN))
}

/// A bracket's or a sign's mirror, for right-to-left text: `(` is drawn as `)` there.
fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        '‹' => '›',
        '›' => '‹',
        c => c,
    }
}

/// `line` (one line, no line breaks) in the order its characters are drawn from the left, in a
/// paragraph that reads from the right (`rtl`) or from the left.
pub fn visual(line: &str, rtl: bool) -> String {
    if !rtl && !has_rtl(line) {
        return line.to_string();
    }
    // One paragraph: a separator in it (none should be) read as a space.
    let line: String = line.chars().map(|c| if bidi_class(c) == BidiClass::B { ' ' } else { c }).collect();
    let info = ParagraphBidiInfo::new(&line, Some(if rtl { Level::rtl() } else { Level::ltr() }));
    let (levels, runs) = info.visual_runs(0..line.len());
    let mut out = String::with_capacity(line.len());
    for run in runs {
        let Some(text) = line.get(run.clone()) else { continue };
        if levels.get(run.start).is_some_and(|l| l.is_rtl()) {
            out.extend(text.chars().rev().map(mirrored));
        } else {
            out.push_str(text);
        }
    }
    out
}

/// A line of formatted pieces placed from the left as they're written ([`super::rich::lay`]),
/// put in the order they're read on paper when the line has right-to-left words or reads from
/// the right (`rtl`): the pieces, each with its letters drawn from the left, from 0 across as
/// much room as they took, the spaces between them kept.
pub(super) fn row(faces: &Faces<'_>, row: &mut Vec<Placed>, rtl: bool) {
    if !rtl && !row.iter().any(|p| has_rtl(&p.text)) {
        return;
    }
    // Each piece's word without the space it may start with, how wide that is, and the room
    // before it.
    let cores: Vec<(String, f32)> = row
        .iter()
        .map(|p| match p.picture {
            Some(_) => (String::new(), p.width),
            None => {
                let core = p.text.trim_start_matches(' ').to_string();
                let w = faces.get(p.font).text_width(&core, p.size).min(p.width);
                (core, w)
            }
        })
        .collect();
    let mut gaps = Vec::with_capacity(row.len());
    let mut end = 0.0f32;
    for (p, (_, w)) in row.iter().zip(&cores) {
        let start = p.x + p.width - w;
        gaps.push((start - end).max(0.0));
        end = p.x + p.width;
    }
    // Each piece's level, from the line as one paragraph: a picture or a space alone takes the
    // line's.
    let mut text = String::new();
    let mut at = Vec::with_capacity(row.len());
    for (core, _) in &cores {
        if !text.is_empty() {
            text.push(' ');
        }
        let start = text.len();
        text.extend(core.chars().map(|c| if bidi_class(c) == BidiClass::B { ' ' } else { c }));
        at.push((!core.is_empty()).then_some((start, text.len())));
    }
    let base = if rtl { Level::rtl() } else { Level::ltr() };
    let info = ParagraphBidiInfo::new(&text, Some(base));
    let levels = info.reordered_levels(0..text.len());
    let level: Vec<u8> = at.iter().map(|a| a.and_then(|(i, _)| levels.get(i)).map_or(base.number(), |l| l.number())).collect();
    // A piece whose letters aren't all of one level (`12)`, `Ann.` in Hebrew) is ordered inside
    // as the line is.
    let mixed: Vec<bool> = at
        .iter()
        .map(|a| {
            let Some((from, to)) = *a else { return false };
            let mut of = levels.get(from..to).unwrap_or_default().iter().map(Level::number);
            let first = of.next();
            of.any(|l| Some(l) != first)
        })
        .collect();
    // Rule L2: from the highest level down to the lowest odd one, every run of pieces at that
    // level or higher reversed.
    let mut order: Vec<usize> = (0..row.len()).collect();
    let high = level.iter().copied().max().unwrap_or(0);
    let low_odd = level.iter().copied().filter(|l| l % 2 == 1).min().unwrap_or(high.saturating_add(1));
    let mut l = high;
    while l >= low_odd && l > 0 {
        let mut i = 0;
        while i < order.len() {
            if level.get(order[i]).is_some_and(|x| *x >= l) {
                let from = i;
                while i < order.len() && level.get(order[i]).is_some_and(|x| *x >= l) {
                    i += 1;
                }
                if let Some(run) = order.get_mut(from..i) {
                    run.reverse();
                }
            } else {
                i += 1;
            }
        }
        l -= 1;
    }
    let mut old: Vec<Option<Placed>> = std::mem::take(row).into_iter().map(Some).collect();
    let mut x = 0.0f32;
    let mut before: Option<usize> = None;
    for i in order {
        let Some(mut p) = old.get_mut(i).and_then(Option::take) else { continue };
        let (core, w) = cores.get(i).cloned().unwrap_or_default();
        // The space between two pieces next to each other as written is the later one's; at the
        // edge of a run turned round, the room before the later of the two.
        let gap = match before {
            None => 0.0,
            Some(b) => gaps.get(b.max(i)).copied().unwrap_or(0.0),
        };
        p.x = x + gap;
        p.width = w;
        if p.picture.is_none() {
            let odd = if mixed.get(i).copied().unwrap_or(false) { rtl } else { level.get(i).is_some_and(|l| l % 2 == 1) };
            p.text = visual(&core, odd);
        }
        x = p.x + w;
        before = Some(i);
        row.push(p);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hebrew_is_drawn_from_the_right_and_latin_kept() {
        assert_eq!(visual("שלום עולם", true), "םלוע םולש");
        assert_eq!(visual("Hello world", false), "Hello world");
        // A Latin word in a Hebrew line keeps its letters' order; the line's words go from the right.
        assert_eq!(visual("שלום Ann", true), "Ann םולש");
        // A number reads from the left inside right-to-left text.
        assert_eq!(visual("חדר 12", true), "12 רדח");
        // Brackets face the way they're read.
        assert_eq!(visual("(שלום)", true), "(םולש)");
        assert!(rtl("שלום Ann") && !rtl("Ann שלום") && !rtl("12"));
    }

    #[test]
    fn a_line_of_pieces_from_the_right_keeps_its_spaces() {
        let faces = Faces::helvetica();
        let w = |s: &str| faces.get(0).text_width(s, 11.0);
        let piece = |text: &str, x: f32, width: f32| Placed { text: text.into(), x, width, size: 11.0, ..Default::default() };
        // "abc def" as rich::lay places it: the second word with its space.
        let (a, b) = (w("אבג"), w(" דהו"));
        let mut line = vec![piece("אבג", 0.0, a), piece(" דהו", a, b)];
        row(&faces, &mut line, true);
        let text: Vec<&str> = line.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, ["והד", "גבא"], "the second word first from the left, each drawn from the right");
        assert!(line[0].x.abs() < 0.01);
        let space = w(" ");
        assert!((line[1].x - (line[0].x + line[0].width) - space).abs() < 0.01, "{line:?}");
        assert!((line[1].x + line[1].width - (a + b)).abs() < 0.01, "as wide as before");
        // A word of two directions (a number and a bracket) is ordered inside as the line is: the
        // bracket closing `(בחדר 12)` at the number's left, facing it (it came at its right,
        // turned the wrong way).
        let (a, b, c) = (w("(בחדר"), w(" 12)"), w(" עם"));
        let mut line = vec![piece("(בחדר", 0.0, a), piece(" 12)", a, b), piece(" עם", a + b, c)];
        row(&faces, &mut line, true);
        let text: Vec<&str> = line.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, ["םע", "(12", "רדחב)"]);
        // A line from the left with nothing from the right is left as it is.
        let mut latin = vec![piece("Hello", 0.0, w("Hello")), piece(" world", w("Hello"), w(" world"))];
        let before = latin.clone();
        row(&faces, &mut latin, false);
        assert_eq!(latin, before);
    }
}
