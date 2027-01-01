//! A formatted message's text on the page: its lines of runs (bold, italic, size, colour, a
//! highlight, underlined and struck-through text) wrapped to the page's width, each run in its
//! own font and size on a shared baseline.

use super::unspaced::{parted, pieces};
use super::{Faces, Placed, bidi, cut_word};

/// A run of text in one format.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Run {
    pub text: String,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// In points; none: the text's usual size.
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
    /// A highlight behind the text.
    pub background: Option<[u8; 3]>,
    /// It's on a background of the message's own (a cell's, a button's), so its colour is kept
    /// however light: white words on a blue button stay white.
    pub on_background: bool,
    /// Where a click on it goes.
    pub link: Option<String>,
    /// A picture in the text's place: which of the document's, and how wide and tall it's
    /// shown, in points.
    pub picture: Option<(usize, f32, f32)>,
    /// The typeface it's printed in, when it's one of [`crate::Fonts::typefaces`] (issue #323).
    pub font: Option<String>,
    /// Its line is justified: wrapped, each row but the last fills the width.
    pub justify: bool,
}

/// The size of text that sets none, and the room a line of it takes.
pub(super) const SIZE: f32 = 11.0;
pub(super) const LEAD: f32 = 14.5;
/// The tallest a picture is shown: more is scaled down, so it's whole on a page.
const TALLEST: f32 = 620.0;
/// The room a picture's line keeps over it.
const OVER_PICTURE: f32 = 4.0;

/// A colour too light to read on white paper (white text from a message with a dark background,
/// which isn't printed): such text is printed black.
fn too_light(c: [u8; 3]) -> bool {
    0.299 * f32::from(c[0]) + 0.587 * f32::from(c[1]) + 0.114 * f32::from(c[2]) > 200.0
}

/// The size a run is printed at: its own, kept to what a page can show.
fn size_of(run: &Run) -> f32 {
    run.size.map_or(SIZE, |s| s.clamp(6.0, 36.0))
}

fn piece(run: &Run, font: usize, text: String, x: f32, width: f32) -> Placed {
    let size = size_of(run);
    // A highlight keeps the colour written on it, as a background of the message's does;
    // without one, the paper is white.
    let color = run.color.filter(|c| run.background.is_some() || run.on_background || !too_light(*c));
    Placed {
        font,
        size,
        x,
        y: 0.0,
        text,
        width,
        slant: run.italic,
        color,
        background: run.background,
        underline: run.underline,
        strike: run.strike,
        link: run.link.clone(),
        picture: None,
    }
}

/// A run's size, and how wide `text` is in it.
fn measured(faces: &Faces<'_>, run: &Run, text: &str) -> f32 {
    faces.get(faces.index(run)).text_width(text, size_of(run))
}

/// What a line needs across: at least its longest word (a picture shrinks to fit), and how
/// wide it is on one line.
pub(super) fn fit(faces: &Faces<'_>, line: &[Run]) -> (f32, f32) {
    let (mut min, mut max) = (0.0f32, 0.0f32);
    for run in line {
        if let Some((_, w, _)) = run.picture {
            min = min.max(w.min(24.0));
            max += w;
            continue;
        }
        let text = run.text.replace(['\n', '\r'], " ").replace('\t', "    ");
        for word in text.split(' ').filter(|w| !w.is_empty()) {
            min = min.max(measured(faces, run, word));
        }
        max += measured(faces, run, &text);
    }
    (min, max)
}

/// `row` with each letter of what's written with no spaces a piece of its own, for a justified
/// row's room to go between them; and, of each piece, whether it was one with the piece before.
fn letter_by_letter(faces: &Faces<'_>, row: Vec<Placed>) -> Vec<(Placed, bool)> {
    let mut out = Vec::with_capacity(row.len());
    for p in row {
        let mut from = 0;
        let mut x = p.x;
        let cuts = p.text.char_indices().zip(p.text.chars().skip(1)).filter(|((_, a), b)| parted(*a, *b)).map(|((i, a), _)| i + a.len_utf8());
        for to in cuts.chain([p.text.len()]) {
            let text = p.text.get(from..to).unwrap_or_default().to_string();
            // All of it, or its last piece: to where it ended.
            let width = if to == p.text.len() { p.x + p.width - x } else { faces.get(p.font).text_width(&text, p.size) };
            out.push((Placed { text, x, width, ..p.clone() }, from > 0));
            x += width;
            from = to;
        }
    }
    out
}

/// The room a wrapped `row` of a justified line leaves of `width`, shared between its words, and
/// between the letters of what's written with no spaces.
fn spread(faces: &Faces<'_>, row: Vec<Placed>, width: f32) -> Vec<Placed> {
    let used = row.iter().map(|p| p.x + p.width).fold(0.0f32, f32::max);
    if used >= width {
        return row;
    }
    let mut row = letter_by_letter(faces, row);
    let meet = |a: &Placed, b: &Placed| a.text.chars().next_back().zip(b.text.chars().next()).is_some_and(|(a, b)| parted(a, b));
    // What runs on through the room (a link's underline, a highlight) goes on to the next piece;
    // a picture stays as wide as it is.
    let runs_on = |a: &Placed, (b, one): &(Placed, bool)| {
        a.picture.is_none()
            && (*one || b.text.starts_with(' ') || meet(a, b))
            && (a.underline, a.strike, a.background, &a.link) == (b.underline, b.strike, b.background, &b.link)
    };
    // Each piece after the first: whether there's room before it, and whether it runs on through it.
    let before: Vec<(bool, bool)> = row
        .iter()
        .zip(row.iter().skip(1))
        .map(|((a, _), b)| (b.1 || b.0.text.starts_with(' ') || b.0.x - (a.x + a.width) > 0.01 || meet(a, &b.0), runs_on(a, b)))
        .collect();
    let gaps = before.iter().filter(|(apart, _)| *apart).count();
    let each = (width - used) / gaps.max(1) as f32;
    let mut over = 0.0f32;
    for (i, (p, _)) in row.iter_mut().enumerate() {
        if i.checked_sub(1).and_then(|b| before.get(b)).is_some_and(|(apart, _)| *apart) {
            over += each;
        }
        p.x += over;
        if before.get(i).is_some_and(|(apart, on)| *apart && *on) {
            p.width += each;
        }
    }
    row.into_iter().map(|(p, _)| p).collect()
}

/// How a paragraph reads.
#[derive(Clone, Copy, Debug)]
pub(super) struct Reads {
    /// From the right (Hebrew, Arabic): it starts at the right.
    pub(super) rtl: bool,
    /// Justified: from its start, wherever its box puts other words.
    pub(super) justified: bool,
}

/// Lay `lines` out `width` wide: `put` is given each line of the page in turn, its pieces placed
/// from the left edge at 0 in the order they're read on paper, the room it takes down the page,
/// and how its paragraph reads; it says whether there was room.
pub(super) fn lay(faces: &Faces<'_>, lines: &[Vec<Run>], width: f32, mut put: impl FnMut(f32, Vec<Placed>, Reads) -> bool) -> bool {
    let measure = |run: &Run, text: &str| measured(faces, run, text);
    // A line is as tall as its biggest text, or its tallest picture.
    let lead_of = |row: &[Placed]| row.iter().map(|p| p.picture.map_or(p.size * LEAD / SIZE, |(_, h)| h + OVER_PICTURE)).fold(LEAD, f32::max);
    for line in lines {
        let rtl = bidi::rtl(&line.iter().map(|r| r.text.as_str()).collect::<String>());
        let justified = line.iter().any(|r| r.justify);
        // A line of the page, its pieces in the order they're read; `wrapped`: the paragraph goes
        // on under it.
        let mut put = |lead: f32, mut row: Vec<Placed>, wrapped: bool| {
            bidi::row(faces, &mut row, rtl);
            if justified && wrapped {
                row = spread(faces, row, width);
            }
            put(lead, row, Reads { rtl, justified })
        };
        let mut row: Vec<Placed> = Vec::new();
        let mut x = 0.0f32;
        // A space is owed before the next word (one ended the last word, or began this run).
        let mut space = false;
        for run in line {
            // A picture: one box, never wider than the line nor taller than a page, on the next
            // line when this one has no room left.
            if let Some((index, w, h)) = run.picture {
                let scale = (width / w.max(1.0)).min(TALLEST / h.max(1.0)).min(1.0);
                let (w, h) = (w.max(1.0) * scale, h.max(1.0) * scale);
                let gap = if space && x > 0.0 { measure(run, " ") } else { 0.0 };
                if x > 0.0 && x + gap + w > width {
                    let lead = lead_of(&row);
                    if !put(lead, std::mem::take(&mut row), true) {
                        return false;
                    }
                    x = 0.0;
                }
                let at = if x > 0.0 { x + gap } else { 0.0 };
                row.push(Placed { x: at, width: w, size: SIZE, picture: Some((index, h)), link: run.link.clone(), ..Default::default() });
                x = at + w;
                space = false;
                continue;
            }
            let font = faces.index(run);
            let text = run.text.replace(['\n', '\r'], " ").replace('\t', "    ");
            for (i, word) in text.split(' ').enumerate() {
                if i > 0 {
                    space = true;
                }
                if word.is_empty() {
                    continue;
                }
                for (k, word) in pieces(word).enumerate() {
                    let gap = if space && x > 0.0 { measure(run, " ") } else { 0.0 };
                    let w = measure(run, word);
                    if x > 0.0 && x + gap + w > width {
                        let lead = lead_of(&row);
                        if !put(lead, std::mem::take(&mut row), true) {
                            return false;
                        }
                        x = 0.0;
                    }
                    if w > width {
                        // A word wider than the page is cut by characters.
                        let face = faces.get(font);
                        let advance = |c: char| face.width(c);
                        let cut = cut_word(word, size_of(run), width, advance, |done, dw| {
                            put(lead_of(&row).max(size_of(run) * LEAD / SIZE), vec![piece(run, font, done, 0.0, dw)], true)
                        });
                        let Some((part, pw)) = cut else { return false };
                        row.push(piece(run, font, part, 0.0, pw));
                        x = pw;
                    } else if space && x > 0.0 && i == 0 {
                        // The space before a run's first word isn't the run's: a link's underline
                        // starts under its first letter.
                        row.push(piece(run, font, word.to_string(), x + gap, w));
                        x += gap + w;
                    } else if space && x > 0.0 {
                        row.push(piece(run, font, format!(" {word}"), x, gap + w));
                        x += gap + w;
                    } else if let Some(last) = row.last_mut().filter(|_| k > 0 && x > 0.0) {
                        // What's written with no spaces: on with the piece it goes on from.
                        last.text.push_str(word);
                        last.width += w;
                        x += w;
                    } else {
                        row.push(piece(run, font, word.to_string(), x, w));
                        x += w;
                    }
                    space = false;
                }
                space = false;
            }
        }
        let lead = lead_of(&row);
        if !put(lead, row, false) {
            return false;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(lines: &[Vec<Run>], width: f32) -> Vec<Vec<Placed>> {
        let faces = Faces::helvetica();
        let mut out = Vec::new();
        assert!(lay(&faces, lines, width, |_, row, _| {
            out.push(row);
            true
        }));
        out
    }

    fn run(text: &str) -> Run {
        Run { text: text.into(), ..Default::default() }
    }

    #[test]
    fn runs_keep_their_format_and_wrap_together() {
        let line = vec![
            run("Hello "),
            Run { bold: true, ..run("Riley") },
            run(", see the "),
            Run { underline: true, color: Some([11, 87, 208]), ..run("link to the report") },
            Run { italic: true, size: Some(16.5), ..run(" now") },
        ];
        let one = rows(std::slice::from_ref(&line), 1000.0);
        assert_eq!(one.len(), 1);
        let row = &one[0];
        let text: String = row.iter().map(|p| p.text.as_str()).collect();
        assert_eq!(text, "HelloRiley, see thelink to the report now", "a space between runs is room, not a letter");
        // Each piece starts where the one before ended, or a space further.
        assert!(row.windows(2).all(|w| w[1].x >= w[0].x + w[0].width - 0.01), "pieces don't overlap");
        let bold = row.iter().find(|p| p.text == "Riley").map(|p| p.font);
        assert_eq!(bold, Some(1));
        // The underline is under the link's words and the spaces between them, not before it.
        let link: Vec<_> = row.iter().filter(|p| p.underline).collect();
        assert_eq!(link.iter().map(|p| p.text.as_str()).collect::<Vec<_>>(), ["link", " to", " the", " report"]);
        assert!(link.iter().all(|p| p.color == Some([11, 87, 208])));
        assert!(row.iter().any(|p| p.slant && (p.size - 16.5).abs() < 0.01));
        // Narrow: more rows, none wider than the page, nothing lost.
        let narrow = rows(std::slice::from_ref(&line), 80.0);
        assert!(narrow.len() > 2);
        assert!(narrow.iter().flatten().all(|p| p.x + p.width <= 80.5), "within the width");
        let words: String = narrow.iter().flatten().map(|p| p.text.trim()).collect();
        assert_eq!(words, "HelloRiley,seethelinktothereportnow");
    }

    /// A word too wide for the page in a size bigger than is printed: each line it's cut into
    /// takes the room of the size it's printed at (they went down the page 395 points apart).
    #[test]
    fn a_word_cut_in_a_huge_size_takes_the_room_of_its_printed_size() {
        let faces = Faces::helvetica();
        let huge = Run { size: Some(300.0), ..run(&"x".repeat(400)) };
        let mut leads = Vec::new();
        assert!(lay(&faces, &[vec![huge]], 100.0, |lead, _, _| {
            leads.push(lead);
            true
        }));
        assert!(leads.len() > 5, "{leads:?}");
        assert!(leads.iter().all(|l| (*l - 36.0 * LEAD / SIZE).abs() < 0.01), "{leads:?}");
    }

    /// A justified line (#607): each row that wraps as wide as the page, the room shared between
    /// its words alone, and its last as it was; a link's underline goes on under the spaces.
    #[test]
    fn justified_rows_fill_the_width() {
        let text = |justify: bool| {
            let run = |t: &str| Run { justify, ..run(t) };
            vec![
                run("Several words in "),
                Run { bold: true, size: Some(14.0), ..run("a bigger bold") },
                run(" style and then "),
                Run { underline: true, link: Some("https://l.example/".into()), ..run("a link of several words of its own") },
                run(" need space to run over a few lines."),
            ]
        };
        for width in [90.0f32, 120.0, 200.0, 311.0] {
            let (plain, full) = (rows(&[text(false)], width), rows(&[text(true)], width));
            let said = |r: &[Vec<Placed>]| r.iter().map(|r| r.iter().map(|p| p.text.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
            assert_eq!(said(&plain), said(&full), "the same words on each row");
            let used = |r: &[Placed]| r.iter().map(|p| p.x + p.width).fold(0.0f32, f32::max);
            let (last, wrapped) = full.split_last().unwrap();
            assert!(wrapped.iter().filter(|r| r.len() > 1).all(|r| (used(r) - width).abs() < 0.1), "{width}");
            assert!((used(last) - used(plain.last().unwrap())).abs() < 0.01);
            for row in &full {
                assert!(row.windows(2).all(|w| w[1].x >= w[0].x + w[0].width - 0.01), "no words on each other");
                let links: Vec<_> = row.iter().filter(|p| p.underline).collect();
                assert!(links.windows(2).all(|w| (w[1].x - w[0].x - w[0].width).abs() < 0.01), "its underline goes on");
            }
        }
        // Hebrew: from the right edge to the left one, its last row at the right.
        let hebrew = Run {
            justify: true, ..run("שלום לכולם הפגישה השבועית תתקיים ביום חמישי בשעה עשר בחדר הישיבות")
        };
        let full = rows(&[vec![hebrew]], 150.0);
        assert!(
            full.len() > 1 && full.iter().take(full.len() - 1).all(|r| (r.iter().map(|p| p.x + p.width).fold(0.0f32, f32::max) - 150.0).abs() < 0.1)
        );
    }

    /// Found in review: Japanese, with no spaces, was one word, so a row ended wherever its
    /// format changed, and none was filled.
    #[test]
    fn japanese_is_filled_between_its_letters() {
        let text = |justify: bool| {
            let run = |t: &str| Run { justify, ..run(t) };
            vec![
                run("春の講習会は"),
                Run { underline: true, ..run("来週の") },
                Run { bold: true, underline: true, ..run("木曜日から") },
                run("始まります。手帳と地図を用意してお待ちしています。"),
            ]
        };
        let said = |r: &[Vec<Placed>]| r.iter().map(|r| r.iter().map(|p| p.text.as_str()).collect::<String>()).collect::<Vec<_>>();
        for width in [60.0f32, 101.0, 150.0] {
            let (plain, full) = (rows(&[text(false)], width), rows(&[text(true)], width));
            assert_eq!(said(&plain), said(&full));
            assert!(said(&full).iter().all(|r| !r.starts_with(['。', '、'])), "{:?}", said(&full));
            let end = |r: &[Placed]| r.last().map_or(0.0, |p| p.x + p.width);
            let (last, wrapped) = full.split_last().unwrap();
            assert!(
                !wrapped.is_empty() && wrapped.iter().all(|r| (end(r) - width).abs() < 0.1),
                "{width} {:?}",
                full.iter().map(|r| (end(r), r.len())).collect::<Vec<_>>()
            );
            assert!((end(last) - end(plain.last().unwrap())).abs() < 0.01);
            // Nearly full as they come: no row ends where the format changes.
            assert!(
                plain.iter().take(plain.len() - 1).all(|r| end(r) > width - 23.0),
                "{width} {:?}",
                plain.iter().map(|r| (end(r), r.iter().map(|p| p.text.as_str()).collect::<String>())).collect::<Vec<_>>()
            );
            assert!(
                full.iter()
                    .flat_map(|r| r.windows(2))
                    .filter(|w| w[0].underline && w[1].underline)
                    .all(|w| (w[1].x - w[0].x - w[0].width).abs() < 0.01)
            );
        }
    }

    /// Found in review: a picture with words after it was made as much wider as the room there.
    #[test]
    fn a_picture_in_a_filled_row_stays_as_wide_as_it_is() {
        let text = |justify: bool| {
            let picture = Run { justify, picture: Some((0, 40.0, 30.0)), ..Default::default() };
            vec![picture, Run { justify, ..run(" and several words after it that need space to run over a few lines.") }]
        };
        for width in [90.0f32, 120.0, 200.0] {
            let (plain, full) = (rows(&[text(false)], width), rows(&[text(true)], width));
            let (was, is) = (&plain[0], &full[0]);
            assert!(is[0].picture.is_some() && (is[0].width - 40.0).abs() < 0.01, "{width} {}", is[0].width);
            assert!(is[1].x > was[1].x + 0.1, "the room is after it");
            assert!((is.last().map_or(0.0, |p| p.x + p.width) - width).abs() < 0.1, "{width}");
        }
    }

    #[test]
    fn light_text_prints_black_unless_it_has_a_background() {
        let white = Run { color: Some([255, 255, 255]), ..run("invisible on paper") };
        let on_blue = Run { background: Some([31, 58, 95]), ..white.clone() };
        // In a box the message colours (a button's words): kept, the box being printed too.
        let on_button = Run { on_background: true, ..white.clone() };
        let r = rows(&[vec![white], vec![on_blue], vec![], vec![on_button]], 500.0);
        assert_eq!(r.len(), 4, "an empty line is a line");
        assert!(r[0].iter().all(|p| p.color.is_none()));
        assert!(r[1].iter().all(|p| p.color == Some([255, 255, 255]) && p.background.is_some()));
        assert!(r[3].iter().all(|p| p.color == Some([255, 255, 255]) && p.background.is_none()));
        // A word wider than the page is cut, not run off it.
        let long = rows(&[vec![run(&"x".repeat(400))]], 100.0);
        assert!(long.len() > 5 && long.iter().flatten().all(|p| p.width <= 100.5));
    }
}
