//! A divider: an `<hr>`, or a box that draws one line and holds nothing.

use super::*;

/// A divider: a line along the top of a box that holds nothing.
pub(super) fn rule(line: Line, width: Option<Width>) -> Block {
    let mut borders = [None; 4];
    borders[0] = Some(line);
    let cell = Cell { span: 1, padding: Some([0; 4]), height: Some(u16::from(line.width)), borders, ..Default::default() };
    Block::Table(Table { rows: vec![vec![cell]], width, align: Align::Center, ..Default::default() })
}

/// The line of a block that's a divider.
pub(super) fn rule_of(b: &Block) -> Option<Line> {
    let Block::Table(t) = b else { return None };
    let [row] = t.rows.as_slice() else { return None };
    let [c] = row.as_slice() else { return None };
    if !c.blocks.is_empty() || c.background.is_some() {
        return None;
    }
    c.borders.first().copied().flatten().filter(|l| c.height == Some(u16::from(l.width)))
}
