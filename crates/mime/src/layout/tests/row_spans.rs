//! Cells spanning rows (`rowspan`, discussion #275): a signature's logo, and a line beside it,
//! next to its details, each line a row of its own. Read as one row each, every row but the
//! first fell under the logo, and the logo stood above the name.

use super::*;

/// The first table of `html`: its cells by row, each its words, the column it starts in, and the
/// rows it spans.
fn grid(html: &str) -> Vec<Vec<(String, usize, u16)>> {
    let b = html_layout(html);
    let Some(Block::Table(t)) = b.first() else { panic!("{b:?}") };
    let words = |c: &Cell| {
        let lines = text_blocks(&c.blocks).into_iter().flat_map(|(l, _)| l.iter().flatten());
        lines.map(|s| s.text.as_str()).collect::<String>().trim().to_string()
    };
    t.rows.iter().zip(places(&t.rows)).map(|(r, at)| r.iter().zip(at).map(|(c, at)| (words(c), at, c.rows)).collect()).collect()
}

fn cell(words: &str, at: usize, rows: u16) -> (String, usize, u16) {
    (words.to_string(), at, rows)
}

const SIGNATURE: &str = r#"<table cellpadding="0" cellspacing="0">
    <tr><td rowspan="3"><img src="cid:logo@x" width="80" height="80"></td>
        <td rowspan="3" style="border-left:2px solid #555555"></td>
        <td><b>Dean Moss</b></td></tr>
    <tr><td>Sales</td></tr>
    <tr><td>Phone 000</td></tr>
    <tr><td colspan="3">Printed on recycled pixels</td></tr></table>"#;

#[test]
fn a_cell_spanning_rows_stays_beside_them() {
    let b = html_layout(SIGNATURE);
    let Some(Block::Table(t)) = b.first() else { panic!("{b:?}") };
    let row = &t.rows[0];
    assert_eq!(row[0].width, Some(Width::Px(96)), "the logo's column, as wide as it");
    assert!(row[1].borders.iter().any(Option::is_some), "the line beside it: {:?}", row[1].borders);
    assert_eq!(
        places(&t.rows),
        [vec![0, 1, 2], vec![2], vec![2], vec![0]],
        "the details one under another in the column beside the logo, and what's under it all"
    );
    assert_eq!(t.rows.iter().flatten().map(|c| c.rows).collect::<Vec<_>>(), [3, 3, 1, 1, 1, 1]);
}

/// #544: a month beside its weeks, each number in its heading's column; spans that start in
/// different rows and overlap (a timetable); an empty cell keeps its place.
#[test]
fn cells_keep_the_columns_of_their_table() {
    let html = r#"<table><tr><td>Month</td><td>Week</td><td>101</td></tr>
        <tr><td rowspan="2">Dec</td><td>W51</td><td>827</td></tr><tr><td></td><td>214</td></tr>
        <tr><td>Jan</td><td>W01</td><td>648</td></tr></table>"#;
    assert_eq!(
        grid(html),
        [
            vec![cell("Month", 0, 1), cell("Week", 1, 1), cell("101", 2, 1)],
            vec![cell("Dec", 0, 2), cell("W51", 1, 1), cell("827", 2, 1)],
            vec![cell("", 1, 1), cell("214", 2, 1)],
            vec![cell("Jan", 0, 1), cell("W01", 1, 1), cell("648", 2, 1)],
        ]
    );
    let html = r#"<table><tr><td>9</td><td rowspan="2">A</td><td>B</td></tr><tr><td>10</td><td rowspan="2">C</td></tr>
        <tr><td>11</td><td>D</td></tr></table>"#;
    assert_eq!(
        grid(html),
        [vec![cell("9", 0, 1), cell("A", 1, 2), cell("B", 2, 1)], vec![cell("10", 0, 1), cell("C", 2, 2)], vec![cell("11", 0, 1), cell("D", 1, 1)],]
    );
}

/// A span past the table's last row goes as far as it does, as one of zero says; one of nonsense
/// is one row.
#[test]
fn odd_spans() {
    let html = |span: &str| format!(r#"<table><tr><td rowspan="{span}">Logo</td><td>Name</td></tr><tr><td>Title</td></tr></table>"#);
    for all in ["9", "0"] {
        assert_eq!(grid(&html(all)), [vec![cell("Logo", 0, 2), cell("Name", 1, 1)], vec![cell("Title", 1, 1)]], "{all}");
    }
    for odd in ["-3", "two"] {
        assert_eq!(grid(&html(odd)), [vec![cell("Logo", 0, 1), cell("Name", 1, 1)], vec![cell("Title", 0, 1)]], "{odd}");
    }
}

/// A heading's cell spans no further than the headings go (`<thead>`), nor one group of rows into
/// the next: the first row under it starts in the first column.
#[test]
fn a_span_ends_with_its_group_of_rows() {
    let html = r#"<table><thead><tr><th rowspan="2">Month</th><th>101</th></tr></thead>
        <tbody><tr><td rowspan="9">Dec</td><td>827</td></tr><tr><td>214</td></tr></tbody><tbody><tr><td>Jan</td><td>648</td></tr></tbody></table>"#;
    assert_eq!(
        grid(html),
        [
            vec![cell("Month", 0, 1), cell("101", 1, 1)],
            vec![cell("Dec", 0, 2), cell("827", 1, 1)],
            vec![cell("214", 1, 1)],
            vec![cell("Jan", 0, 1), cell("648", 1, 1)],
        ]
    );
}

/// Rows with no cells that no cell spans into are left out, however many: each was laid out, and
/// a small message of a hundred thousand held the window for seconds.
#[test]
fn empty_rows_hold_a_place_only_under_a_span() {
    let html = |span: usize, empty: usize| {
        format!(r#"<table><tr><td rowspan="{span}">a</td><td>b</td></tr>{}<tr><td>c</td></tr></table>"#, "<tr></tr>".repeat(empty))
    };
    assert_eq!(grid(&html(3, 50_000)), [vec![cell("a", 0, 3), cell("b", 1, 1)], vec![], vec![], vec![cell("c", 0, 1)]]);
    // Many under spans too: not laid out as a table at all, as one of too many cells isn't.
    let many = html(1_000, 999).repeat(30);
    assert!(html_layout(&many).is_empty());
}

/// Written out (the original under a reply, a table pasted) and read again, the same grid.
#[test]
fn spans_are_written_out() {
    let b = html_layout(SIGNATURE);
    let texts: Vec<String> = text_blocks(&b).into_iter().map(|(l, _)| l.iter().flatten().map(|s| s.text.as_str()).collect()).collect();
    let html = to_html(&b, &mut |n| texts.get(n).cloned().unwrap_or_default());
    assert!(html.contains("rowspan=\"3\""), "{html}");
    let again = html_layout(&html);
    let (Some(Block::Table(a)), Some(Block::Table(t))) = (again.first(), b.first()) else { panic!("{again:?}") };
    assert_eq!(places(&a.rows), places(&t.rows));
}
