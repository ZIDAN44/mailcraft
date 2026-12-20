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
