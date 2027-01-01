//! Where the cursor goes before each character of the laid-out text, and the selection drawn
//! from that while the text doesn't have the keyboard.

use egui::text::CharIndex;

use super::*;

/// The most characters of a selection drawn behind the text.
const MOST: usize = 20_000;

/// Where the cursor is drawn before characters asked for in order, as
/// [`Galley::pos_from_cursor`] has it, without looking for each one's row from the first row
/// (that made drawing a long selection rows × characters a frame).
pub(super) struct Carets<'a> {
    g: &'a Galley,
    /// The row of the last character asked for, and the character it starts at.
    row: usize,
    start: usize,
    /// How far right the rows reach (an empty right-to-left row's cursor goes there).
    right: Option<f32>,
}

impl<'a> Carets<'a> {
    pub(super) fn new(g: &'a Galley) -> Carets<'a> {
        Carets { g, row: 0, start: 0, right: None }
    }

    /// The cursor before character `i` (a rectangle no wider than a line, as tall as its row).
    /// Quickest asked for in order: an earlier character looks from the first row again.
    pub(super) fn at(&mut self, i: usize) -> Rect {
        if i < self.start {
            (self.row, self.start) = (0, 0);
        }
        // Its row: the first that ends at it or after it.
        while let Some(r) = self.g.rows.get(self.row) {
            if i <= self.start.saturating_add(r.char_count_excluding_newline().0) {
                let x = self.x(self.row, i.saturating_sub(self.start));
                return Rect::from_min_max(egui::pos2(x, r.min_y()), egui::pos2(x, r.max_y()));
            }
            self.start = self.start.saturating_add(r.char_count_including_newline().0);
            self.row += 1;
        }
        // Past the end: after the last row's last character.
        let last = self.g.rows.len().saturating_sub(1);
        match self.g.rows.get(last) {
            Some(r) => {
                let x = self.x(last, r.char_count_including_newline().0);
                Rect::from_min_max(egui::pos2(x, r.min_y()), egui::pos2(x, r.max_y()))
            }
            None => Rect::ZERO,
        }
    }

    /// The cursor's x in row `row` before its character `column`, sticking to the character
    /// before it (as a `CCursor::new` does).
    fn x(&mut self, row: usize, column: usize) -> f32 {
        let Some(r) = self.g.rows.get(row) else { return 0.0 };
        if r.glyphs.is_empty() && r.rtl_paragraph && self.g.job.halign == egui::Align::Min && self.g.job.halign_min_is_start {
            let rows = &self.g.rows;
            return *self.right.get_or_insert_with(|| rows.iter().map(|row| row.pos.x + row.size.x).fold(0.0, f32::max));
        }
        r.pos.x + r.x_offset_with_affinity(CharIndex(column), false)
    }
}

/// The rectangles a selection covers, one per row (galley coordinates). Of a long selection,
/// the first [`MOST`] characters are drawn.
pub(super) fn selection_rects(g: &Galley, sel: Range<usize>) -> Vec<Rect> {
    let mut out: Vec<Rect> = Vec::new();
    let mut carets = Carets::new(g);
    let mut a = carets.at(sel.start);
    for i in sel.start..sel.end.min(sel.start + MOST) {
        let b = carets.at(i + 1);
        // A line's end: the selection runs a little past the text, as text boxes show it.
        let right = if (b.min.y - a.min.y).abs() < 0.5 { b.min.x } else { a.min.x + 5.0 };
        let r = Rect::from_min_max(egui::pos2(a.min.x, a.min.y), egui::pos2(right.max(a.min.x), a.max.y));
        match out.last_mut() {
            Some(last) if (last.min.y - r.min.y).abs() < 0.5 => *last = last.union(r),
            _ => out.push(r),
        }
        a = b;
    }
    out
}

/// The text box as one of several of a message's, for the arrows that go from one to the next
/// (`reading/quote/across.rs`): as it was drawn last.
impl Editor {
    /// Where its text is, when it was drawn just now: one scrolled out of view isn't where it was
    /// drawn last (an arrow went to a row far off).
    pub(crate) fn shown(&self, ctx: &egui::Context) -> Option<Rect> {
        if self.drawn.saturating_add(1) < ctx.cumulative_pass_nr() {
            return None;
        }
        Some(self.laid.out()?.rect.translate(self.origin?.to_vec2()))
    }

    /// Where its cursor (its selection's end) is drawn: at a line that goes on, on its next row.
    #[cfg(test)]
    pub(crate) fn caret_rect(&self) -> Option<Rect> {
        let at = CCursor { index: self.sel.end.into(), prefer_next_row: true };
        Some(self.laid.out()?.pos_from_cursor(at).translate(self.origin?.to_vec2()))
    }

    /// Where the cursor before character `at` is drawn, when it's on the last row (going `down`)
    /// or the first (going up): an arrow leaves the box there.
    pub(crate) fn leaving(&self, at: usize, down: bool) -> Option<egui::Pos2> {
        let g = self.laid.out()?;
        let r = g.pos_from_cursor(CCursor::new(at));
        let edge = if down { g.rows.last()?.max_y() <= r.max.y + 1.0 } else { g.rows.first()?.min_y() >= r.min.y - 1.0 };
        edge.then_some(r.center() + self.origin?.to_vec2())
    }

    /// Whether the cursor before `a` and before `b` are on one row.
    pub(crate) fn same_row(&self, a: usize, b: usize) -> bool {
        self.laid.out().is_some_and(|g| (g.pos_from_cursor(CCursor::new(a)).min.y - g.pos_from_cursor(CCursor::new(b)).min.y).abs() < 1.0)
    }

    /// The character the cursor comes to at `x` across: on the first row coming `down` to it, on
    /// the last coming up.
    pub(crate) fn arriving(&self, x: f32, down: bool) -> usize {
        let (Some(g), Some(origin)) = (self.laid.out(), self.origin) else { return 0 };
        let row = if down { g.rows.first() } else { g.rows.last() };
        let y = row.map_or(0.0, |r| (r.min_y() + r.max_y()) / 2.0);
        g.cursor_from_pos(egui::vec2(x - origin.x, y)).index.0
    }

    /// Whether people are suggested for an @mention, which the arrows choose among.
    pub(crate) fn suggesting(&self) -> bool {
        mention::open(self)
    }
}

/// Whether a key that moves the cursor was pressed.
pub(super) fn moved_by_key(ui: &Ui) -> bool {
    use egui::Key::*;
    let moves = |k: &egui::Key| matches!(k, ArrowUp | ArrowDown | ArrowLeft | ArrowRight | Home | End | PageUp | PageDown);
    ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, .. } if moves(key))))
}

/// How far down (or up, below 0) `at` is out of `view`, with `room` left beside it, as egui does
/// beside what it scrolls to.
pub(super) fn out_of_view(view: egui::Rangef, at: Rect, room: f32) -> f32 {
    if at.top() < view.min && at.bottom() < view.max {
        -(view.min - at.top() + room).min(view.max - at.bottom() - room)
    } else if at.bottom() > view.max && at.top() > view.min {
        (at.bottom() - view.max + room).min(at.top() - view.min - room)
    } else {
        0.0
    }
}
