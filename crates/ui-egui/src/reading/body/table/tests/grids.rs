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

/// #389 (sample 4): Word's table of eight columns, as wide as the page and no width on any cell,
/// its headings of two or three words: they wrap, and the row stays a row down to its widest
/// words, as in a browser. It went one cell to a line in any pane under 1,120 points. A page's
/// two columns of paragraphs still go one under the other.
#[test]
fn words_tables_of_values_wrap_their_headings() {
    let td = |text: &str| {
        format!(
            "<td valign=top style='border:solid windowtext 1.0pt;padding:0cm 5.4pt 0cm 5.4pt'><p class=MsoNormal align=center style='text-align:center'>{text}<o:p></o:p></p></td>"
        )
    };
    let row = |texts: [&str; 8]| format!("<tr>{}</tr>", texts.map(td).concat());
    let html = format!(
        "<table class=MsoNormalTable border=0 cellspacing=0 cellpadding=0 width=\"100%\" style='width:100.0%;border-collapse:collapse'>{}{}</table>",
        row([
            "No.",
            "Date and time created",
            "Request subject and text",
            "Requested by",
            "Working group",
            "Due date and time",
            "Service level",
            "Current status"
        ]),
        row(["1", "17.12.2026 10:15", "Access to the archive", "Ann Example", "Second line support", "18.12.2026 18:00", "Standard", "In progress"])
    );
    let blocks = html_layout(&html);
    let t = all_tables(&blocks).first().copied().expect("a table");
    let m = with_ui(|ui| measured(ui, &key(), t));
    let columns = column_widths(&t.rows);
    assert!(values_in_grid(t));
    for room in [930.0, 775.0, 640.0] {
        assert_eq!(sideways(t, m.whole, room, false), None, "it fits in {room}");
        for row in &t.rows {
            let (w, stack) = super::super::cell_widths(row, &columns, &m.columns, room, 0.0, values_in_grid(t));
            assert!(!stack, "{room}: {w:?}");
            assert!(w.iter().zip(&m.columns).all(|(w, f)| f.is_some_and(|f| *w + 0.5 >= f.min)), "{room}: {w:?} {:?}", m.columns);
        }
    }
    let words = "A paragraph of the letter that goes on for a good while about one thing and another.";
    let page = html_layout(&format!("<table width=\"100%\"><tr><td>{words}</td><td>{words}</td><td>{words}</td></tr></table>"));
    let t = all_tables(&page).first().copied().expect("a table");
    assert!(!values_in_grid(t), "a page's columns");
}

/// #544: a month beside its weeks: each column as wide in every row, wherever its cells start, and
/// all of it as wide as the table was measured to be.
#[test]
fn a_cell_spanning_rows_leaves_the_columns_as_they_are() {
    let html = r#"<table cellspacing="3" cellpadding="0"><tr><td>Month</td><td>Week</td><td>101</td><td>202</td></tr>
        <tr><td rowspan="2">December</td><td>W51</td><td>827</td><td>3203</td></tr><tr><td>W52</td><td>1116</td><td>1647</td></tr>
        <tr><td colspan="4">Every week of the winter so far and the ones to come</td></tr></table>"#;
    let blocks = html_layout(html);
    let t = all_tables(&blocks).first().copied().expect("a table");
    let m = with_ui(|ui| measured(ui, &key(), t));
    assert_eq!(m.columns.len(), 4);
    let room = m.whole.expect("measured").max - 6.0;
    let columns = column_widths(&t.rows);
    let rows = Rows {
        columns: &columns,
        content: &m.columns,
        width: room,
        page: [255; 3],
        room: Room { spacing: 3.0, padding: 0.0 },
        depth: 0,
        values: values_in_grid(t),
        stacked: false,
    };
    let places = mime::layout::places(&t.rows);
    let w = super::super::spans::column_sizes(&t.rows, &places, &rows).expect("side by side");
    assert!((w.iter().sum::<f32>() + 9.0 - room).abs() < 0.5, "{w:?} in {room}");
    assert!(w.iter().zip(&m.columns).all(|(w, f)| f.is_some_and(|f| *w + 0.5 >= f.max)), "{w:?} {:?}", m.columns);
    // Too narrow for its words: one under the other, unless it's scrolled sideways.
    assert!(super::super::spans::column_sizes(&t.rows, &places, &Rows { width: 60.0, ..rows }).is_none());
}

/// Two columns, a cell of the first over two rows: still a grid, scrolled sideways in a pane too
/// narrow for it, though the second row has one cell of its own. A row alone under it isn't one.
#[test]
fn two_columns_with_a_spanning_cell_are_a_grid() {
    let blocks = html_layout("<table><tr><td rowspan=2>December</td><td>827</td></tr><tr><td>214</td></tr></table>");
    let t = all_tables(&blocks).first().copied().expect("a table");
    assert!(values_in_grid(t));
    let m = with_ui(|ui| measured(ui, &key(), t));
    assert!(sideways(t, m.whole, 40.0, false).is_some());
    let blocks = html_layout("<table><tr><td rowspan=2>December</td><td>827</td></tr><tr><td>214</td></tr><tr><td>In all</td></tr></table>");
    assert!(!values_in_grid(all_tables(&blocks).first().copied().expect("a table")));
}

/// More columns than are laid out side by side: one under the other, none drawn on another.
#[test]
fn a_grid_of_too_many_columns_stacks() {
    let html = format!("<table><tr><td rowspan=2>a</td>{}</tr><tr><td>c</td></tr></table>", "<td>b</td>".repeat(70));
    let blocks = html_layout(&html);
    let t = all_tables(&blocks).first().copied().expect("a table");
    let m = with_ui(|ui| measured(ui, &key(), t));
    let columns = column_widths(&t.rows);
    let rows = Rows {
        columns: &columns,
        content: &m.columns,
        width: 5_000.0,
        page: [255; 3],
        room: Room { spacing: 0.0, padding: 0.0 },
        depth: 0,
        values: true,
        stacked: false,
    };
    assert!(super::super::spans::column_sizes(&t.rows, &mime::layout::places(&t.rows), &rows).is_none());
}
