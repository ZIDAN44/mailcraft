//! What lines up words from further out than their own box: a table's group of rows, and what
//! centres a box.

use super::*;

/// How each block of text lines up, with its words.
fn places(html: &str) -> Vec<(String, Align)> {
    let words = |lines: &crate::RichText| lines.iter().flatten().map(|s| s.text.as_str()).collect::<String>();
    text_blocks(&html_layout(&inline_css(html))).into_iter().map(|(l, a)| (words(l), a)).collect()
}

fn of(html: &str, word: &str) -> Align {
    places(html).into_iter().find(|(w, _)| w == word).unwrap_or_else(|| panic!("no {word}: {html}")).1
}

/// `<tbody align="center">`: the cells' words stood at their left.
#[test]
fn a_group_of_rows_lines_up_its_cells() {
    for tag in ["tbody", "thead", "tfoot"] {
        for says in [r#"align="center""#, r#"style="text-align:center""#] {
            let html = format!(
                r#"<table width="300"><{tag} {says}><tr><td>A</td><td align="right">B</td></tr><tr align="left"><td>C</td></tr></{tag}></table>"#
            );
            assert_eq!((of(&html, "A"), of(&html, "B"), of(&html, "C")), (Align::Center, Align::Right, Align::Left), "{html}");
        }
    }
    // Each group its own rows, and the table's style the rest.
    let html =
        r#"<table width="300" style="text-align:right"><thead align="center"><tr><td>A</td></tr></thead><tbody><tr><td>B</td></tr></tbody></table>"#;
    assert_eq!((of(html, "A"), of(html, "B")), (Align::Center, Align::Right));
    // A heading cell is in the middle unless one of them says.
    let html = r#"<table width="300"><thead><tr><th>A</th></tr></thead><tbody align="left"><tr><th>B</th></tr></tbody></table>"#;
    assert_eq!((of(html, "A"), of(html, "B")), (Align::Center, Align::Left));
    // By itself in a table as wide as the message, too.
    assert_eq!(of(r#"<table width="100%" cellpadding="0" cellspacing="0"><tr><th>A</th></tr></table>"#, "A"), Align::Center);
    // Justified words start at the left, a heading cell's as well; a cell that says to go by what's
    // around it goes by its group.
    let html = r#"<table width="300" align="right"><tbody style="text-align:justify"><tr><th>A</th></tr></tbody><tbody align="right"><tr><td align="center" style="text-align:inherit">B</td><th>C</th></tr></tbody></table>"#;
    assert_eq!((of(html, "A"), of(html, "B"), of(html, "C")), (Align::Left, Align::Right, Align::Right));
    // Where a table sits says nothing of its words.
    assert_eq!(of(r#"<table width="300" align="center"><tr><td>A</td></tr></table>"#, "A"), Align::Left);
}

/// A table that only wraps what it holds does more when its row or group centres it.
#[test]
fn a_wrapper_that_centres_is_kept() {
    for (row, group) in [(r#"align="center""#, ""), ("", r#"align="center""#)] {
        let html = format!(r#"<table width="100%" cellpadding="0" cellspacing="0"><tbody {group}><tr {row}><td>A</td></tr></tbody></table>"#);
        assert_eq!(of(&html, "A"), Align::Center, "{html}");
    }
}

/// `<div align="center"><div style="border: …">`: the line around the words was lost, and they
/// stood at the left.
#[test]
fn a_centred_box_keeps_its_line_and_its_place() {
    let line = Some(Line { width: 1, color: [0x88; 3] });
    for around in [r#"<div align="center">"#, r#"<div style="text-align:center">"#, "<center>", "<center><div>"] {
        for width in ["", "width:200px;"] {
            let html = format!(r#"{around}<div style="{width}border:1px solid #888">Words</div>"#);
            let b = html_layout(&html);
            let boxes: Vec<Cell> = tables(&b).iter().flat_map(|t| t.rows.iter().flatten()).filter(|c| c.borders == [line; 4]).cloned().collect();
            let [c] = boxes.as_slice() else { panic!("{html}: {b:?}") };
            assert_eq!((c.align, text(&c.blocks[0])), (Align::Center, "Words".to_string()), "{html}");
        }
    }
    // One that says otherwise has its words where it says.
    assert_eq!(of(r#"<center><div style="border:1px solid #888;text-align:left">Words</div></center>"#, "Words"), Align::Left);
}

/// Words the sender puts at the left, among what's centred, aren't moved.
#[test]
fn words_put_aside_are_not_centred() {
    let card = r#"<div style="background:#eee">Card</div>"#;
    let html = format!(r#"<center><div align="left"><p>Letter</p></div>{card}</center>"#);
    assert_eq!((of(&html, "Letter"), of(&html, "Card")), (Align::Left, Align::Center));
    let html = r#"<center><div style="width:300px;background:#eee"><p style="text-align:left">Letter</p></div></center>"#;
    assert_eq!(of(html, "Letter"), Align::Left);
}

/// Hostile: centred boxes one in another, around thousands of others, take work in proportion.
#[test]
fn centred_boxes_in_others_take_work_in_proportion() {
    let card = r#"<div style="background:#eee">Card</div>"#;
    for html in [
        format!("{}{}", "<center>".repeat(240), "<div>x</div>".repeat(20_000)),
        format!("{}{}", "<center>".repeat(240), card.repeat(5_000)),
        format!("{}x", r#"<center><div style="background:#eee">"#.repeat(5_000)),
    ] {
        let _ = mailcraft_model::work::linear(html.len(), || html_layout(&html));
    }
}
