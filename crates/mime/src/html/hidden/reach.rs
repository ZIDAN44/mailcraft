//! What's off the page may reach back onto it (issue #255): a line that begins 9999 pixels to the
//! left of it (`text-indent`, or `left` where lines are as long as there's room for) is on it from
//! its first thousand letters or so on, and so is a box as high as it's far above. A guess, and a
//! generous one: what may be seen is never taken for hidden.

use super::look::Look;

/// How wide a small letter, and any other, is at most in what's written, of its size.
const LETTER: f32 = 0.6;
const WIDE_LETTER: f32 = 1.0;

/// How far off the page an element is put.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Away {
    /// To the left, and up, in pixels; `None`: it isn't.
    pub(super) left: Option<f32>,
    pub(super) up: Option<f32>,
    /// It's so far up from where it would be, or from something further down the page.
    pub(super) from_there: bool,
    /// Its lines are as long as what's in them, where that's past the page.
    pub(super) grows: bool,
}

/// One, and how far what's in it so far has come.
struct Box {
    /// The element it is, by its place among those open.
    at: usize,
    away: Away,
    across: f32,
    down: f32,
    /// Whether a line of it was long enough to be on the page.
    wide_enough: bool,
}

/// Those around where the reading is.
#[derive(Default)]
pub(super) struct Reach {
    boxes: Vec<Box>,
    /// How far down the page that is, at most.
    page: f32,
}

impl Reach {
    /// An element starts, looking as `look` says: at its place among those open when it `holds`
    /// something; `own_line`: on lines of its own.
    pub(super) fn starts(&mut self, holds: Option<usize>, look: &Look, own_line: bool) {
        let high = look.high + look.above + look.inside;
        self.page += high;
        self.boxes.iter_mut().for_each(|b| b.down += high);
        if own_line {
            self.line_ends(look.line());
        }
        if let (Some(at), Some(away)) = (holds, look.away) {
            let down = if away.from_there { self.page } else { 0.0 };
            self.boxes.push(Box { at, away, across: 0.0, down, wide_enough: false });
        }
    }

    /// Those from `at` on are over.
    pub(super) fn ends(&mut self, at: usize) {
        while self.boxes.pop_if(|b| b.at >= at).is_some() {}
    }

    /// A line of lines `high` ends.
    pub(super) fn line_ends(&mut self, high: f32) {
        self.page += high;
        for b in &mut self.boxes {
            b.across = 0.0;
            b.down += high;
        }
    }

    /// `text` comes, looking as `look` says: whether some of it may be on the page.
    pub(super) fn reaches(&mut self, text: &str, look: &Look) -> bool {
        // (Every letter as wide as any: only counted.)
        self.page += text.len() as f32 * look.size().1 / look.wide.max(1.0) * look.line();
        if self.boxes.is_empty() {
            return false;
        }
        let long = long(text, look);
        let lines = if look.keeps_lines { text.matches('\n').count() as f32 } else { 0.0 };
        for b in &mut self.boxes {
            b.across += long;
            b.down += (long / look.wide.max(1.0) + lines) * look.line();
            let line = if b.away.grows || look.on_one_line { b.across } else { b.across.min(look.wide) };
            b.wide_enough |= b.away.left.is_some_and(|left| line >= left);
        }
        self.boxes.iter().all(|b| (b.away.left.is_none() || b.wide_enough) && b.away.up.is_none_or(|up| b.down + look.line() >= up))
    }
}

/// How wide `text` is at most, all on one line.
pub(super) fn long(text: &str, look: &Look) -> f32 {
    let wide = |c: char| if c.is_ascii_lowercase() || c.is_ascii_punctuation() { LETTER } else { WIDE_LETTER };
    text.split_whitespace().map(|w| LETTER + w.chars().map(wide).sum::<f32>()).sum::<f32>() * look.size().1
}
