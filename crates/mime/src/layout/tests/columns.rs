//! A table's columns sized by its `<col>`s (#393): a table copied from Google Sheets into Gmail
//! comes as one, each column 100 wide in a `<colgroup>` and nowhere else. Read without them, its
//! columns shrank to their words.

use super::*;

/// The first table in `html`.
fn table(html: &str) -> Table {
    let blocks = html_layout(html);
    let Some(Block::Table(t)) = blocks.into_iter().next() else { panic!("a table") };
    t
}

/// Its first row's widths.
fn widths(t: &Table) -> Vec<Option<Width>> {
    t.rows.first().map(|r| r.iter().map(|c| c.width).collect()).unwrap_or_default()
}

#[test]
fn a_tables_cols_size_its_columns() {
    // As Gmail sends a table pasted from Google Sheets (its values made up).
    let sheets = r#"<div dir="ltr"><table cellspacing="0" cellpadding="0" dir="ltr" border="1" style="table-layout:fixed;font-size:10pt;font-family:Arial;width:0px;border-collapse:collapse;border:none"><colgroup><col width="100"><col width="100"><col width="100"><col width="100"></colgroup><tbody><tr style="height:21px"><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;border:1px solid rgb(0,0,0)">a</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;border:1px solid rgb(0,0,0)">b</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;border:1px solid rgb(0,0,0)">c</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;border:1px solid rgb(0,0,0)">d</td></tr><tr style="height:21px"><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;text-align:right">1</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;text-align:right">2</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;text-align:right">3</td><td style="overflow:hidden;padding:2px 3px;vertical-align:bottom;text-align:right">4</td></tr></tbody></table></div>"#;
    let t = table(sheets);
    assert_eq!(widths(&t), [Some(Width::Px(100)); 4]);
    // `width:0px` sets none: as wide as what it holds, its columns' 400 now.
    assert!(t.width.is_none() && t.fit);

    // In a `<col>`'s style, a `<colgroup>`'s own for the columns it spans, and `span`; a cell's own
    // width stays; a column no `<col>` sizes sets none.
    let t = table(
        r#"<table><col style="width:80px"><colgroup span="2" width="50"></colgroup><col span="2" width="30"><tr><td>a</td><td>b</td><td width="70">c</td><td>d</td><td>e</td><td>f</td></tr></table>"#,
    );
    let px = |n| Some(Width::Px(n));
    assert_eq!(widths(&t), [px(80), px(50), px(70), px(30), px(30), None]);
    // A cell spanning columns is left as it is; those after it take their own columns' widths.
    let t =
        table(r#"<table><colgroup><col width="40"><col width="60"><col width="50%"></colgroup><tr><td colspan="2">ab</td><td>c</td></tr></table>"#);
    assert_eq!(widths(&t), [None, Some(Width::Percent(50))]);
    // A hostile span is capped: read quickly, each column's width given.
    let t = table(r#"<table><col span="99999999" width="5"><tr><td>a</td><td>b</td></tr></table>"#);
    assert_eq!(widths(&t), [px(5), px(5)]);
}
