//! Boxes side by side with CSS: a row as wide as what it holds where a browser draws it so, and
//! one that fills its room where the message asks for it. Each expectation is what Chrome draws.

use super::*;

/// The row of boxes `html` is laid out as: the first table of two cells or more.
fn row(html: &str) -> Table {
    let b = html_layout(html);
    tables(&b).into_iter().find(|t| t.rows.iter().any(|r| r.len() > 1)).cloned().unwrap_or_else(|| panic!("a row of boxes: {b:#?}"))
}

/// Whether the row is as wide as what it holds, and where it sits.
fn drawn(html: &str) -> (bool, Align) {
    let t = row(html);
    (t.fit, t.align)
}

fn button(words: &str, more: &str) -> String {
    format!(r#"<a href="https://x.example/" style="display:inline-block;background:#07c;padding:8px 16px;{more}">{words}</a>"#)
}

fn boxed(words: &str, more: &str) -> String {
    format!(r#"<div style="background:#dde8ff;{more}">{words}</div>"#)
}

/// Two buttons side by side, and a flex row's boxes of no set width, are as wide as their words,
/// starting at the left, or where the row puts them. They were stretched across the message.
#[test]
fn a_row_of_boxes_is_as_wide_as_what_it_holds() {
    let buttons = format!("{}{}", button("Accept", "margin-right:24px"), button("Decline", ""));
    assert_eq!(drawn(&format!("<div>{buttons}</div>")), (true, Align::Left));
    assert_eq!(drawn(&format!(r#"<table width="600"><tr><td>{buttons}</td></tr></table>"#)), (true, Align::Left), "straight in a cell");
    for centred in [format!(r#"<div style="text-align:center">{buttons}</div>"#), format!("<center>{buttons}</center>")] {
        assert_eq!(drawn(&centred), (true, Align::Center), "{centred}");
    }

    let two = format!("{}{}", boxed("Ordered", ""), boxed("Sent", ""));
    for (style, at) in [
        ("display:flex", Align::Left),
        ("display:flex;text-align:center", Align::Left),
        ("display:flex;justify-content:center", Align::Center),
        ("display:flex;justify-content:flex-end", Align::Right),
        // A box that shrinks to what it holds, its colour with it.
        ("display:inline-flex;background:#eee", Align::Left),
    ] {
        assert_eq!(drawn(&format!(r#"<div style="{style}">{two}</div>"#)), (true, at), "{style}");
    }
    // A flex row starts at the left of centred words too, in a box of its own there; one that
    // shrinks is in their line.
    let flex = |display: &str| format!(r#"<div style="display:{display}">{two}</div>"#);
    for around in [r#"<div style="text-align:center"><p>Words</p>{}</div>"#, r#"<table width="600"><tr><td align="center">{}</td></tr></table>"#] {
        let b = html_layout(&around.replace("{}", &flex("flex")));
        let alone = |c: &&Cell| matches!(c.blocks.as_slice(), [Block::Table(t)] if t.fit && t.align == Align::Left);
        assert_eq!(tables(&b).iter().flat_map(|t| t.rows.iter().flatten()).find(alone).map(|c| c.align), Some(Align::Left), "{around}: {b:#?}");
        assert_eq!(drawn(&around.replace("{}", &flex("inline-flex"))), (true, Align::Center), "{around}");
    }
    let floats = format!("<div>{}{}</div>", boxed("Ordered", "float:left"), boxed("Sent", "float:left"));
    assert_eq!(drawn(&floats), (true, Align::Left));
    let sized = format!("<div>{}{}</div>", boxed("One", "display:inline-block;width:150px"), boxed("Two", "display:inline-block;width:150px"));
    assert_eq!(drawn(&sized), (true, Align::Left));
    // `flex: none` and `0 1 auto` ask for no share.
    let none = format!(r#"<div style="display:flex">{}{}</div>"#, boxed("Ordered", "flex:none"), boxed("Sent", "flex:0 1 auto"));
    assert_eq!(drawn(&none), (true, Align::Left));
}

/// A row that asks for its room keeps it: boxes of a share of it, spread over it or pushed to its
/// end, a grid, a row with a width or a colour of its own.
#[test]
fn a_row_that_asks_for_its_room_fills_it() {
    let of = |row: &str, first: &str, second: &str| format!(r#"<div style="{row}">{}{}</div>"#, boxed("Ordered", first), boxed("Sent", second));
    for html in [
        of("display:flex", "flex:1", ""),
        of("display:flex", "", "flex-grow:2"),
        of("display:flex", "flex:0 0 200px", ""),
        of("display:flex", "flex-basis:50%", ""),
        of("display:flex", "width:30%", ""),
        of("display:flex", "min-width:50%", ""),
        of("display:flex", "", "margin-left:auto"),
        of("display:flex", "margin:0 auto", ""),
        of("display:flex;justify-content:space-between", "", ""),
        of("display:flex;width:600px", "", ""),
        of("display:flex;width:100%", "", ""),
        of("display:flex;width:calc(100% - 20px)", "", ""),
        of("display:flex;background:#ffe9c9", "", ""),
        of("display:grid;grid-template-columns:1fr 1fr", "", ""),
        of("", "display:inline-block;width:50%", "display:inline-block;width:50%"),
        of("", "display:inline-block;width:calc(50% - 4px)", "display:inline-block"),
        of("", "float:left", "float:right"),
    ] {
        assert!(!row(&html).fit, "{html}");
    }
}

/// What parts boxes as wide as their words: a flex row's `gap`, and the space between two boxes in
/// a line; else the words of one would run into the next's. Boxes of a set width stay as they are
/// (a newsletter's columns that come to its width exactly, the space between them of no size).
#[test]
fn boxes_as_wide_as_their_words_stay_apart() {
    let beside = |html: &str| -> Vec<[u16; 2]> { row(html).rows[0].iter().map(|c| c.beside).collect() };
    let three = |more: &str| format!(r#"<div style="{more}">{}{}{}</div>"#, boxed("A", ""), boxed("B", "margin-right:5px"), boxed("C", ""));
    assert_eq!(beside(&three("display:flex;gap:12px")), [[12, 0], [17, 0], [0, 0]]);
    assert_eq!(beside(&three("display:flex;gap:4px 10px")), [[10, 0], [15, 0], [0, 0]]);
    assert_eq!(beside(&three("display:flex;column-gap:8px")), [[8, 0], [13, 0], [0, 0]]);
    assert_eq!(beside(&three("display:flex;gap:999999px")), [[MAX_ROOM, 0], [MAX_ROOM, 0], [0, 0]], "held to the most room kept");

    let (a, b) = (button("Accept", ""), button("Decline", ""));
    assert_eq!(beside(&format!("<div>{a}{b}</div>")), [[0, 0], [0, 0]]);
    assert_eq!(beside(&format!("<div>{a}\n{b}</div>")), [[4, 0], [0, 0]]);
    assert_eq!(beside(&format!(r#"<div style="font-size:32px">{a} {b}</div>"#)), [[8, 0], [0, 0]]);
    assert_eq!(beside(&format!(r#"<div style="font-size:0">{a} {b}</div>"#)), [[0, 0], [0, 0]]);
    let column = |w: &str| format!(r#"<div style="display:inline-block;width:300px">{w}</div>"#);
    assert_eq!(beside(&format!("<div>{} {}</div>", column("One"), column("Two"))), [[0, 0], [0, 0]]);
}
