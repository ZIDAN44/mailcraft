//! A sheet's rows in a message's text (issue #603), laid out as they come into view: each is a
//! part of its own for the selection's marks, after the part the sheet is in, so that a mark in a
//! row stays there whichever rows are laid out around it.

use super::*;

/// The rows of a sheet being drawn.
#[derive(Clone, Copy)]
pub(crate) struct SheetRows {
    /// The first row's part, and how many there are.
    base: u32,
    n: usize,
}

impl SheetRows {
    /// A sheet of `n` rows starts; `None` in another's cell (drawn with that row, whole).
    pub(crate) fn start(st: &mut UiState, n: usize) -> Option<SheetRows> {
        let Some((_, d)) = &mut st.text_selection.cur else { return Some(SheetRows { base: 0, n }) };
        if std::mem::replace(&mut d.in_sheet, true) {
            return None;
        }
        Some(SheetRows { base: d.part.saturating_add(1), n })
    }

    fn part(self, i: usize) -> u32 {
        self.base.saturating_add(u32::try_from(i.min(self.n)).unwrap_or(u32::MAX))
    }

    /// The rows the selection's ends are in, and those it spans when they're to be laid out
    /// (copied).
    pub(crate) fn held(self, st: &mut UiState, ui: &Ui) -> (Vec<usize>, Range<usize>) {
        let Some((_, d)) = &mut st.text_selection.cur else { return (Vec::new(), 0..0) };
        let gathers = d.gathers(ui);
        let row = |m: Mark| m.part.checked_sub(self.base).and_then(|r| usize::try_from(r).ok());
        let ends = [d.anchor, d.head].into_iter().flatten().filter_map(row).filter(|r| *r < self.n).collect();
        let span = d.selection().filter(|_| gathers).map_or(0..0, |(lo, hi)| {
            let from = row(lo).unwrap_or(0).min(self.n);
            // An end before the sheet takes none of it.
            from..row(hi).map_or(0, |r| r.saturating_add(1).min(self.n))
        });
        (ends, span)
    }

    /// The runs that follow are row `i`'s.
    pub(crate) fn row(self, st: &mut UiState, i: usize) {
        self.go(st, i);
    }

    /// The sheet ends: what follows it comes after its rows.
    pub(crate) fn end(self, st: &mut UiState) {
        self.go(st, self.n);
        if let Some((_, d)) = &mut st.text_selection.cur {
            d.in_sheet = false;
        }
    }

    fn go(self, st: &mut UiState, i: usize) {
        if let Some((_, d)) = &mut st.text_selection.cur {
            (d.part, d.n) = (self.part(i), 0);
        }
    }
}
