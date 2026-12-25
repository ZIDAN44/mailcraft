//! Cells spanning rows (`rowspan`, discussion #275, #544), placed as a browser places them
//! ([`grid::places`]). Every cell keeps its row and says how many it spans
//! ([`Cell::rows`]), so that the rows beside a spanning cell keep the table's columns: made a table
//! of their own, their numbers stood under none of its headings.

use mailcraft_model::grid;

use super::Cell;

/// Most rows one cell is taken to span.
const MOST_ROWS: usize = 1_000;

/// How many rows a cell's `rowspan` says it spans, of the `left` there are in its group of rows:
/// one for none, below zero or nonsense, and all of them for zero, as in HTML.
pub(super) fn rows_spanned(rowspan: Option<&str>, left: usize) -> u16 {
    let n = match rowspan.and_then(|s| s.trim().parse::<usize>().ok()) {
        Some(0) => left,
        Some(n) => n.min(left),
        None => 1,
    };
    u16::try_from(n.clamp(1, MOST_ROWS)).unwrap_or(1)
}

/// Rows with no cells go, but for those a cell above spans into, which hold its place: how many
/// of these there are (each is laid out, and a message can have a hundred thousand).
pub(super) fn without_empty(rows: &mut Vec<Vec<Cell>>) -> usize {
    let (mut r, mut until, mut held) = (0usize, 0usize, 0usize);
    rows.retain(|row| {
        let reach = row.iter().map(|c| usize::from(c.rows.max(1))).max().unwrap_or(0);
        until = until.max(r.saturating_add(reach));
        let keep = r < until;
        held += usize::from(keep && row.is_empty());
        r += 1;
        keep
    });
    held
}

/// Whether a cell of `rows` spans rows.
pub fn spans_rows(rows: &[Vec<Cell>]) -> bool {
    rows.iter().flatten().any(|c| c.rows > 1)
}

/// The column each cell of `rows` starts in, row by row.
pub fn places(rows: &[Vec<Cell>]) -> Vec<Vec<usize>> {
    grid::places(rows, |c| usize::from(c.span), |c| usize::from(c.rows))
}
