//! Sheets: tables of many cells, as Excel's copied into a message (issue #603). A message of
//! more cells than [`super::MAX_CELLS`] flows as text, as laying all of them out every frame
//! would be slow; a sheet's rows are laid out as they come into view, so its cells don't count.

use super::{Block, Table};

/// A table with more rows, or more cells, than this is a sheet.
const MANY_ROWS: usize = 100;
const MANY_CELLS: usize = 1_000;
/// A row of more cells than this is too wide to be laid out by its row.
const WIDEST: usize = 100;

/// Whether a table's rows are laid out as they come into view.
pub fn is_sheet(rows: &[Vec<super::Cell>]) -> bool {
    let cells = rows.iter().map(Vec::len).fold(0, usize::saturating_add);
    (rows.len() > MANY_ROWS || cells > MANY_CELLS) && rows.iter().all(|r| r.len() <= WIDEST)
}

/// The cells of `blocks` laid out every frame: all but a sheet's own (what's inside them counts,
/// and a sheet in another's cell).
pub(super) fn cells_at_once(blocks: &[Block]) -> usize {
    fn count(blocks: &[Block], in_sheet: bool) -> usize {
        blocks
            .iter()
            .map(|b| match b {
                Block::Text(_) => 0,
                Block::Table(t) => table(t, in_sheet),
            })
            .fold(0, usize::saturating_add)
    }
    fn table(t: &Table, in_sheet: bool) -> usize {
        let sheet = !in_sheet && is_sheet(&t.rows);
        // (Words lined up by themselves are in a cell that draws nothing: they're laid out as any.)
        let own = if sheet || super::blocks::lined::is_piece(t) { 0 } else { t.rows.iter().map(Vec::len).fold(0, usize::saturating_add) };
        let inside = t.rows.iter().flatten().map(|c| {
            let over = c.overlays.iter().map(|o| count(&o.blocks, in_sheet || sheet)).fold(0, usize::saturating_add);
            count(&c.blocks, in_sheet || sheet).saturating_add(over)
        });
        inside.fold(own, usize::saturating_add)
    }
    count(blocks, false)
}
