//! A sheet's rows (issue #603): those near the view laid out, the others' room kept by their
//! heights, as a long text's parts are ([`crate::reading::long_text`]). Every row was laid out
//! every frame, so a message of more than 1,500 cells was shown as text drawn in lines instead.

use mime::layout::Cell;

use super::*;
use crate::reading::long_text;

/// Rows not measured yet that are laid out in a frame besides those in view.
const MEASURED_PER_FRAME: usize = 24;
/// A row's height until it's measured: a line of text's.
const ROW: f32 = 20.0;

/// The rows of a sheet laid out this frame: those near the view, those the selection's ends are
/// in or the keyboard, and for a copy, those selected.
pub(super) struct InView {
    pub(super) marks: text_selection::SheetRows,
    ends: Vec<usize>,
    span: std::ops::Range<usize>,
    near: egui::Rect,
}

impl InView {
    /// Whether a cell of row `r` drawn at `place` is.
    pub(super) fn lays_out(&self, r: usize, place: egui::Rect) -> bool {
        self.near.y_range().intersects(place.y_range()) || self.ends.iter().any(|e| e.abs_diff(r) <= 1) || self.span.contains(&r)
    }
}

impl Rows<'_> {
    /// How wide its columns are, by what they hold and the room there is; and how tall a text box
    /// is at least (egui's own in the app's first frame, before the theme's).
    pub(super) fn columns_stamp(&self, ui: &Ui) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        self.width.to_bits().hash(&mut h);
        ui.spacing().interact_size.y.to_bits().hash(&mut h);
        for fit in self.content {
            fit.map(|f| (f.min.to_bits(), f.max.to_bits())).hash(&mut h);
        }
        h.finish()
    }
}

impl Body<'_> {
    /// `table`'s rows as they come into view. `false`: not a sheet, nothing drawn.
    pub(super) fn sheet(&mut self, st: &mut UiState, ui: &mut Ui, table: &[Vec<Cell>], rows: Rows) -> bool {
        if ui.is_sizing_pass() {
            return false;
        }
        let Some(InView { marks, ends, span, .. }) = self.sheet_rows(st, ui, table) else { return false };
        let own = self.own_table();
        let id = self.own_sheet(rows.depth).unwrap_or_else(|| ui.next_auto_id().with(("sheet", self.key.to_id())));
        let mut v = long_text::take(st, id);
        let cells = table.iter().map(Vec::len).sum();
        if let Some(heights) = ui.ctx().data_mut(|d| d.remove_temp::<Vec<f32>>(id)) {
            v.heights_are(heights);
        }
        if own {
            // Written in, its rows and columns change: the rows out of view kept the height they
            // had.
            v.changed(cells, table.len());
            v.columns(rows.columns_stamp(ui));
            v.steady = true;
        } else {
            v.fit(cells, table.len());
        }
        let guess = |i: usize, _: f32| table.get(i).into_iter().flatten().filter_map(|c| c.height).map(f32::from).fold(ROW, f32::max);
        long_text::parts(ui, &mut v, (ends, span), MEASURED_PER_FRAME, guess, |ui, i, lay| {
            let Some(row) = table.get(i) else { return };
            if lay {
                marks.row(st, i);
                self.row(st, ui, row, rows);
            } else {
                self.passed_over(row);
            }
        });
        marks.end(st);
        if own && (v.unmeasured() || v.grew != long_text::Grew::default()) {
            self.settling(v.grew);
        }
        long_text::put_back(st, id, v, ui.input(|i| i.time));
        true
    }

    /// What the heights of a table of the message's own are kept under: the same once it's too
    /// wide for the message, and scrolled sideways.
    fn own_sheet(&self, depth: usize) -> Option<egui::Id> {
        (depth == 0 && self.own_table()).then(|| egui::Id::unique("own-sheet").with(self.key.to_id()))
    }

    /// `table`'s rows one after another, all of them. The heights of one of the message's own are
    /// kept, for when it's a sheet: guessed then, it was thrown about with its 101st row.
    pub(super) fn every_row(&mut self, st: &mut UiState, ui: &mut Ui, table: &[Vec<Cell>], rows: Rows) {
        let gap = ui.spacing().item_spacing.y;
        let mut heights = Vec::with_capacity(table.len());
        for row in table {
            let top = ui.cursor().top();
            self.row(st, ui, row, rows);
            heights.push((ui.cursor().top() - top - gap).max(0.0));
        }
        // (Not with the long texts' own: many small tables put out those of the mail being read.)
        if let Some(id) = self.own_sheet(rows.depth).filter(|_| !ui.is_sizing_pass()) {
            ui.ctx().data_mut(|d| d.insert_temp(id, heights));
        }
    }

    pub(super) fn settling(&mut self, grew: long_text::Grew) {
        if let Some(cells) = self.cells.as_deref_mut() {
            cells.settling(grew);
        }
    }

    /// Which rows of `table` are laid out, when it's a sheet (and not in another's cell).
    pub(super) fn sheet_rows(&self, st: &mut UiState, ui: &Ui, table: &[Vec<Cell>]) -> Option<InView> {
        if !mime::layout::is_sheet(table) {
            return None;
        }
        let marks = text_selection::SheetRows::start(st, table.len())?;
        let (mut ends, span) = marks.held(st, ui);
        ends.extend(self.row_written_in(table));
        let clip = ui.clip_rect();
        Some(InView { marks, ends, span, near: clip.expand2(vec2(0.0, clip.height())) })
    }

    /// The row with the text box being written in (a reply's original): laid out wherever the
    /// view is, or the box would lose the keyboard.
    fn row_written_in(&self, table: &[Vec<Cell>]) -> Option<usize> {
        let block = self.cells.as_deref()?.written_in()?;
        table.iter().position(|row| mime::layout::text_blocks_of(row).iter().any(|lines| std::ptr::from_ref::<mime::RichText>(lines).addr() == block))
    }

    /// Cells not laid out: their pictures count as shown in place.
    pub(super) fn passed_over(&mut self, row: &[Cell]) {
        for c in row {
            self.shown.extend(c.background_image.clone());
            long_text::pictures_of_blocks(&c.blocks, self.shown, 0);
            for o in &c.overlays {
                long_text::pictures_of_blocks(&o.blocks, self.shown, 0);
            }
        }
    }
}
