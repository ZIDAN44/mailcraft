//! A grid's rows line up: each column as wide in every row, with the room beside a box (#445).

use super::*;

/// The first box's column in each row of a grid of two by two, 600 wide, `first` its style.
fn first_column(first: &str) -> Vec<f32> {
    let html = format!(
        r#"<div style="display: grid; grid-template-columns: auto auto"><div style="{first}">A</div><div>B</div><div>C</div><div>D</div></div>"#
    );
    let blocks = html_layout(&html);
    let Some(Block::Table(t)) = blocks.first() else { panic!("{blocks:?}") };
    assert_eq!(t.rows.len(), 2, "{t:?}");
    let columns = column_widths(&t.rows);
    t.rows.iter().map(|r| cell_widths(r, &columns, &[], 600.0, 0.0).0[0]).collect()
}

/// A grid whose first box sets a width and room beside it: its column is that wide with the room
/// in every row, where the rows under it took the width alone and their second boxes started 20
/// pixels before the first row's. A share of the row (`width: 50%`) too.
#[test]
fn a_grids_rows_keep_one_column_with_the_room_beside_a_box() {
    assert_eq!(first_column("width: 100px; margin-right: 20px"), [120.0, 120.0]);
    assert_eq!(first_column("width: 50%; margin-right: 20px"), [320.0, 320.0]);
    assert_eq!(first_column("width: 100px"), [100.0, 100.0]);
}
