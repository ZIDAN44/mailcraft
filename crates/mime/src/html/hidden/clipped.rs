//! What a box too low for its text cuts off (issue #255): the lines past its height, its overflow
//! hidden (`height: 18px; overflow: hidden` over two lines). A guess, from how long the text is and
//! how large: nothing is laid out here, so what may be cut off can't be told, and is never taken
//! for hidden.

use super::look::Look;

/// How wide a letter is, and how much of its height is enough to read it by, of its size.
const LETTER: f32 = 0.5;
const ENOUGH: f32 = 0.7;
/// Past where anything is.
const FAR: f32 = 1e6;

/// The room in a box whose overflow is hidden, or around text that's in none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Room {
    /// In pixels, its padding with it; [`f32::INFINITY`]: it grows to what's in it.
    pub(super) high: f32,
    pub(super) wide: f32,
}

/// A box of so much room, and what's in it so far.
struct Within {
    /// The element it is, by its place among those open.
    at: usize,
    room: Room,
    /// How high it is at least.
    least: f32,
    /// How far down its lines reach that are over.
    used: f32,
    /// The line begun: how far across it reaches, and how high it is.
    across: f32,
    line: f32,
}

/// The boxes with little room around where the reading is.
#[derive(Default)]
pub(super) struct Boxes(Vec<Within>);

impl Boxes {
    /// An element starts, looking as `look` says: `holds`, at its place among those open, what
    /// comes next; `own_line`: on lines of its own.
    pub(super) fn starts(&mut self, holds: Option<usize>, look: &Look, own_line: bool) {
        let around = self.0.last_mut().map(|b| {
            if own_line {
                b.end_line();
                b.used += look.above;
            }
            (b.room.high - b.used, b.room.wide)
        });
        let Some(at) = holds else {
            if let Some(b) = self.0.last_mut() {
                b.line = b.line.max(look.high);
            }
            return;
        };
        let room = match (look.room, around) {
            // No more than what's left of the one it's in.
            (Some(room), around) => Room { high: room.high.min(around.map_or(f32::INFINITY, |a| a.0)), ..room },
            (None, Some((high, wide))) if look.high > 0.0 || look.inside > 0.0 => Room { high, wide },
            _ => return,
        };
        self.0.push(Within { at, room, least: look.high, used: look.inside, across: 0.0, line: 0.0 });
    }

    /// Those from `at` on are over.
    pub(super) fn ends(&mut self, at: usize) {
        while let Some(mut inner) = self.0.pop_if(|b| b.at >= at) {
            inner.end_line();
            if let Some(b) = self.0.last_mut() {
                b.used += inner.used.max(inner.least).min(inner.room.high).clamp(0.0, FAR);
            }
        }
    }

    /// A line of lines `high` ends, with nothing in it or not.
    pub(super) fn breaks(&mut self, high: f32) {
        if let Some(b) = self.0.last_mut() {
            b.line = b.line.max(high);
            b.end_line();
        }
    }

    /// A box of lines ends.
    pub(super) fn line_ends(&mut self) {
        if let Some(b) = self.0.last_mut() {
            b.end_line();
        }
    }

    /// `text` comes, looking as `look` says: whether some of it may be cut off.
    pub(super) fn cuts(&mut self, text: &str, look: &Look) -> bool {
        if self.0.is_empty() {
            return false;
        }
        if !look.keeps_lines {
            return self.cuts_line(text, look);
        }
        let mut cut = false;
        for (i, line) in text.split('\n').enumerate() {
            if i > 0 {
                self.breaks(look.line());
            }
            cut |= self.cuts_line(line, look);
        }
        cut
    }

    fn cuts_line(&mut self, text: &str, look: &Look) -> bool {
        let Some(b) = self.0.last_mut() else { return false };
        let (size, line) = (look.size().1, look.line());
        // (White space is one space at most.)
        let long = text.split_whitespace().map(|w| w.chars().count() + 1).sum::<usize>() as f32 * size * LETTER;
        if long == 0.0 {
            return false;
        }
        b.line = b.line.max(line);
        b.across += long;
        if look.on_one_line {
            return b.across * ENOUGH > b.room.wide || b.past(size, line);
        }
        let wide = b.room.wide.min(look.wide).max(1.0);
        if b.across > wide {
            let over = (b.across / wide).floor();
            b.used += over * b.line;
            b.across -= over * wide;
        }
        b.past(size, line)
    }
}

impl Within {
    fn end_line(&mut self) {
        self.used = (self.used + self.line).min(FAR);
        (self.across, self.line) = (0.0, 0.0);
    }

    /// Whether the last line is past what's shown: its letters are in its middle.
    fn past(&self, size: f32, line: f32) -> bool {
        self.used + ((line - size) / 2.0).max(0.0) + size * ENOUGH > self.room.high
    }
}
