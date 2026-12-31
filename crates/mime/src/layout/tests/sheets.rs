//! Tables of many cells (issue #603).

use super::*;

fn table(rows: usize, columns: usize) -> String {
    format!("<table>{}</table>", format!("<tr>{}</tr>", "<td>c</td>".repeat(columns)).repeat(rows))
}

/// Excel's cells copied into a message, more than 1,500 of them, are a table: they were text with
/// lines drawn between, as a picture of one. Its rows are laid out as they come into view.
#[test]
fn a_sheet_of_many_cells_is_a_table() {
    for (rows, columns) in [(126, 12), (500, 12), (1_000, 20)] {
        let blocks = html_layout(&table(rows, columns));
        let [Block::Table(t)] = blocks.as_slice() else { panic!("{} blocks", blocks.len()) };
        assert_eq!((t.rows.len(), t.rows[0].len()), (rows, columns));
        assert!(is_sheet(&t.rows));
    }
    // Past what's kept in memory for one message, text as before.
    assert!(html_layout(&table(2_000, 12)).is_empty());
}

/// Excel's blank cells with no lines hold their columns: the figures after one stood under the
/// heading before their own, in a message and pasted into one. A blank column with no heading
/// goes, and a blank row.
#[test]
fn blank_cells_hold_their_columns() {
    let sheet = "<table><tr><td>Item</td><td>Paid</td><td>Due</td><td></td></tr><tr><td>Ink</td><td></td><td>12</td><td></td></tr>\
        <tr><td></td><td></td><td></td><td></td></tr><tr><td></td><td>&nbsp;</td><td>30</td><td></td></tr></table>";
    let blocks = html_layout(sheet);
    let [Block::Table(t)] = blocks.as_slice() else { panic!("{blocks:?}") };
    let text = |c: &Cell| text_blocks(&c.blocks).iter().flat_map(|(l, _)| l.iter().flatten()).map(|s| s.text.as_str()).collect::<String>();
    let rows: Vec<Vec<String>> = t.rows.iter().map(|r| r.iter().map(text).collect()).collect();
    assert_eq!(rows, [["Item", "Paid", "Due"], ["Ink", "", "12"], ["", "", "30"]]);
    let pasted = crate::pasted_tables(sheet).expect("a table");
    assert!(matches!(&pasted[..], [crate::Pasted::Table(t)] if t.text == "Item\tPaid\tDue\nInk\t\t12\n\t\t30"), "{pasted:?}");
}

/// Many cells that aren't a sheet's are laid out whole every frame: past 1,500 the message flows
/// as text, as before. Small tables, one row of thousands, and tables in a sheet's cells.
#[test]
fn many_cells_that_are_no_sheet_flow_as_text() {
    assert!(html_layout(&table(10, 10).repeat(20)).is_empty());
    assert!(html_layout(&table(2, 1_000)).is_empty());
    let nested = format!("<table>{}</table>", format!("<tr><td>{}</td><td>b</td></tr>", table(4, 4)).repeat(110));
    assert!(html_layout(&nested).is_empty());
    assert!(!html_layout(&table(10, 10).repeat(10)).is_empty());
}
