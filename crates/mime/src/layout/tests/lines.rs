//! The lines between a table's cells: where its borders collapse (`border-collapse: collapse`),
//! two cells side by side or one over the other share one line, as a browser draws it. Each
//! drew its own, and a line between them was twice as thick as the table's others.

use super::*;

/// The grid of a table's cells' lines: `[top, right, bottom, left]` widths, 0 for none.
fn grid(html: &str) -> Vec<Vec<[u8; 4]>> {
    let b = html_layout(html);
    let t = tables(&b).into_iter().find(|t| t.rows.iter().flatten().any(|c| c.borders.iter().any(Option::is_some)));
    let t = t.unwrap_or_else(|| panic!("a table with lines: {b:?}"));
    t.rows.iter().map(|r| r.iter().map(|c| c.borders.map(|l| l.map_or(0, |l| l.width))).collect()).collect()
}

const CELL: &str = "border:1px solid #444";

/// Every cell with a line all round, the borders collapsing (a table copied in a browser, or one
/// MailCraft writes): one line where two meet, the one above or to the left.
#[test]
fn cells_in_a_collapsed_table_share_their_lines() {
    let html = format!(
        r#"<table style="border-collapse:collapse"><tr><td style="{CELL}">A</td><td style="{CELL}">B</td></tr><tr><td style="{CELL}">C</td><td style="{CELL}">D</td></tr></table>"#
    );
    assert_eq!(grid(&html), vec![vec![[1, 1, 1, 1], [1, 1, 1, 0]], vec![[0, 1, 1, 1], [0, 1, 1, 0]]]);
}

/// Cells apart (`cellspacing`, or none said): each keeps its lines, as a browser draws them, even
/// with no room between (LibreOffice's tables: their lines are two wide in a browser too).
#[test]
fn cells_apart_keep_their_own_lines() {
    for table in [r#"<table cellspacing="0">"#, "<table>"] {
        let html = format!(r#"{table}<tr><td style="{CELL}">A</td><td style="{CELL}">B</td></tr></table>"#);
        assert_eq!(grid(&html), vec![vec![[1, 1, 1, 1], [1, 1, 1, 1]]], "{table}");
    }
}

/// Of two lines that meet, the wider is the one drawn; a cell's side with no line of its own
/// keeps its neighbour's.
#[test]
fn the_wider_of_two_lines_is_drawn() {
    let html = r#"<table style="border-collapse:collapse"><tr>
        <td style="border:1px solid #444">A</td><td style="border:3px solid #000">B</td><td style="border-right:1px solid #444">C</td>
    </tr></table>"#;
    assert_eq!(grid(html), vec![vec![[1, 0, 1, 1], [3, 3, 3, 3], [0, 1, 0, 0]]]);
}

/// A cell across two columns under two cells: its top is theirs when both have a line along their
/// bottom; when only one does, it keeps its own (a line can't be drawn in part).
#[test]
fn a_merged_cell_shares_its_top_with_the_cells_over_it() {
    let row = |cells: &str| format!("<tr>{cells}</tr>");
    let two = format!(r#"<td style="{CELL}">A</td><td style="{CELL}">B</td>"#);
    let merged = format!(r#"<td colspan="2" style="{CELL}">Total</td>"#);
    let html = format!(r#"<table style="border-collapse:collapse">{}{}</table>"#, row(&two), row(&merged));
    assert_eq!(grid(&html)[1], vec![[0, 1, 1, 1]]);
    let half = format!(r#"<td style="{CELL}">A</td><td>B</td>"#);
    let html = format!(r#"<table style="border-collapse:collapse">{}{}</table>"#, row(&half), row(&merged));
    assert_eq!(grid(&html)[1], vec![[1, 1, 1, 1]]);
}

/// A box with a line on one side and room past it (`border-right; margin-right: 20px`, a
/// signature's phone numbers beside its logo): the room stays outside the line, as a browser keeps
/// it, so what's beside it stands apart. Its logo stood against the line.
#[test]
fn a_boxs_side_margins_stay_outside_its_line() {
    let html = r#"<table cellpadding="0" cellspacing="0"><tr><td><div style="border-right: 2px solid gray; margin-right: 20px; padding-right: 20px">T +1 555 0100</div></td><td>Logo</td></tr></table>"#;
    let b = html_layout(html);
    let all = tables(&b);
    let boxed = all
        .iter()
        .find(|t| t.rows.iter().flatten().any(|c| c.borders.iter().any(Option::is_some)))
        .unwrap_or_else(|| panic!("the box with its line: {b:?}"));
    assert_eq!(boxed.rows[0][0].padding, Some([0, 20, 0, 0]), "its own room, inside the line");
    assert_eq!(beside(&b), Some([20, 0]), "the room beside it, outside the line");
    // Kept on the box itself, straight in the outer table's cell: no table around it, which
    // put a box two tables deep and its text past the depth the reading pane draws.
    let Some(Block::Table(outer)) = b.first() else { panic!("{b:?}") };
    assert!(matches!(outer.rows[0][0].blocks.first(), Some(Block::Table(t)) if t.beside == [20, 0]), "{b:?}");

    // `margin`'s lengths, those of a side over them; `auto` and a negative length keep none.
    for (style, want) in [
        ("margin: 0 12px", [12, 12]),
        ("margin: 0 12px 0 4px", [12, 4]),
        ("margin: 8px; margin-left: 0", [8, 0]),
        ("margin: 0 auto", [0, 0]),
        ("margin-right: -10px", [0, 0]),
        // A box of a set width too.
        ("width: 100px; margin-right: 20px", [20, 0]),
        ("width: 100px; margin: 0 auto", [0, 0]),
    ] {
        let html = format!(r#"<table><tr><td><div style="border: 1px solid #444; {style}">Note</div></td><td>Logo</td></tr></table>"#);
        assert_eq!(beside(&html_layout(&html)).unwrap_or_default(), want, "{style}");
    }
}

/// The room a box with lines keeps beside it, `[right, left]`.
fn beside(b: &[Block]) -> Option<[u16; 2]> {
    tables(b).into_iter().find(|t| t.rows.iter().flatten().any(|c| c.borders.iter().any(Option::is_some))).map(|t| t.beside)
}

/// Side by side with CSS (`display: flex`) and centred with a background, a box keeps the room
/// beside it too. In a line of boxes the room is its cell's, outside its line and colour: no column
/// or box of its own, so the box keeps the width it sets and the row's height, a copy no column
/// more, and a printed row no fewer boxes.
#[test]
fn boxes_side_by_side_or_centred_keep_their_side_margins() {
    let cells = |html: &str| -> Vec<(Option<Width>, [u16; 2])> {
        let b = html_layout(html);
        let Some(Block::Table(t)) = b.first() else { panic!("{b:?}") };
        t.rows[0].iter().map(|c| (c.width, c.beside)).collect()
    };
    let row = r#"<div style="display: flex"><div style="width: 100px; border: 1px solid #444; margin-right: 20px">Phone</div><div style="margin-left: 8px">Logo</div></div>"#;
    assert_eq!(cells(row), [(Some(Width::Px(100)), [20, 0]), (None, [0, 8])]);
    let b = html_layout(row);
    assert!(tables(&b).iter().all(|t| t.beside == [0, 0]), "no box inside a box: {b:?}");
    // A grid's lines keep their columns, each box its room.
    let grid = r#"<div style="display: grid; grid-template-columns: 1fr 1fr"><div style="margin-right: 20px">A</div><div>B</div><div>C</div><div>D</div></div>"#;
    assert_eq!(cells(grid), [(None, [20, 0]), (None, [0, 0])]);
    let centred = r#"<table><tr><td><div style="background: #eee; text-align: center; margin-left: 20px">Title</div></td><td>Side</td></tr></table>"#;
    let b = html_layout(centred);
    assert!(tables(&b).iter().any(|t| t.beside == [0, 20]), "{b:?}");
}

/// Buttons, alone or side by side, and a box with a picture behind it keep the room beside them
/// too: two buttons (`margin-right: 10px` on the first) stood against each other.
#[test]
fn buttons_and_pictured_boxes_keep_their_side_margins() {
    let button =
        |more: &str| format!(r#"<a href="https://example.com" style="display: inline-block; background: #07c; padding: 8px; {more}">Go</a>"#);
    let row = format!("<div>{}{}</div>", button("margin-right: 10px"), button(""));
    let b = html_layout(&row);
    let Some(Block::Table(t)) = b.first() else { panic!("{b:?}") };
    assert_eq!(t.rows[0].iter().map(|c| c.beside).collect::<Vec<_>>(), [[10, 0], [0, 0]], "{b:?}");

    let alone = format!("<table><tr><td>{}</td><td>Side</td></tr></table>", button("margin: 0 10px 0 4px"));
    let b = html_layout(&alone);
    assert!(tables(&b).iter().any(|t| t.beside == [10, 4]), "{b:?}");

    let pictured = r#"<table><tr><td><div style="background-image: url(https://example.com/a.png); margin-right: 20px">Sale</div></td><td>Side</td></tr></table>"#;
    let b = html_layout(pictured);
    assert!(tables(&b).iter().any(|t| t.beside == [20, 0]), "{b:?}");
}

/// A cell across two rows shares the line beside it with both cells there, and the one under it
/// with the cell below.
#[test]
fn a_cell_over_two_rows_shares_its_lines() {
    let html = format!(
        r#"<table style="border-collapse:collapse"><tr><td rowspan="2" style="{CELL}">A</td><td style="{CELL}">B</td></tr><tr><td style="{CELL}">C</td></tr><tr><td style="{CELL}">D</td><td style="{CELL}">E</td></tr></table>"#
    );
    assert_eq!(grid(&html), vec![vec![[1, 1, 1, 1], [1, 1, 1, 0]], vec![[0, 1, 1, 0]], vec![[0, 1, 1, 1], [0, 1, 1, 0]]]);
}
