//! What a table's cells and caption cut off, and boxes in one with no width: as browsers show it.
//! A cell grows to its words, but not past a `max-width`, nor in a table whose columns are as wide
//! as they say. A cell can have the width of others in its column, so none is told for sure.

use super::browsers::{Told, Told::*, WORDS, agent, warned};

/// How each of `cases`, a table or a box with `{}` for the words, tells an agent of them, and
/// whether the reader is told.
fn told(cases: &[(&str, Told, bool)]) {
    let mut wrong = String::new();
    for doctype in ["", "<!DOCTYPE html>"] {
        for (case, agents, reader) in cases {
            let html = format!("{doctype}<p>Dear Ana</p>{}<p>Bye</p>", case.replace("{}", WORDS));
            let got = (agent(&html), warned(&html));
            if got != (*agents, *reader) {
                wrong += &format!("{case}\n  {got:?}, not {:?}\n", (agents, reader));
            }
        }
    }
    assert!(wrong.is_empty(), "{wrong}");
}

/// Found in review: a cell was taken to grow to its words whatever it said, so that those of one
/// with a `max-width` of nothing went to an agent as seen, and the reader wasn't told.
#[test]
fn a_cell_kept_narrow_hides_its_words() {
    let cell = |style: &str| format!("<table width=600><tr><td style='{style}'>{{}}</td><td>x</td></tr></table>");
    let cases = [
        ("width:0;max-width:0;overflow:hidden", Unsure, true),
        ("width:0;max-width:0;max-height:0;overflow:hidden", Unsure, true),
        ("width:1px;max-width:1px;overflow:hidden;white-space:nowrap", Unsure, true),
        ("width:300px;max-width:0;overflow:hidden", Unsure, true),
        ("width:1%;max-width:0;overflow:hidden", Unsure, true),
        // As wide as the others leave it.
        ("max-width:0;overflow:hidden", Unsure, false),
        // It can be scrolled to.
        ("width:0;max-width:0;overflow:auto", Unsure, false),
        // It grows, or is as wide as the table lets it be, or cuts nothing off.
        ("width:1px;overflow:hidden", Seen, false),
        ("width:1px", Seen, false),
        ("width:0;overflow:hidden;white-space:nowrap", Seen, false),
        ("width:100%;max-width:0;overflow:hidden;text-overflow:ellipsis", Seen, false),
        ("width:0;max-width:0;min-width:200px;overflow:hidden", Seen, false),
        ("width:0;max-width:0", Seen, false),
        ("width:200px;max-width:200px;overflow:hidden", Seen, false),
        ("height:1px;overflow:hidden", Seen, false),
        ("max-height:0;overflow:hidden", Seen, false),
        // As high as the cells beside it.
        ("height:0;line-height:0;overflow:hidden", Unsure, true),
    ];
    let cases: Vec<(String, Told, bool)> = cases.into_iter().map(|(style, agents, reader)| (cell(style), agents, reader)).collect();
    told(&cases.iter().map(|(case, agents, reader)| (case.as_str(), *agents, *reader)).collect::<Vec<_>>());
    // Said by a rule, and out of any table's flow.
    told(&[
        ("<style>.n{width:0;max-width:0;overflow:hidden}</style><table width=600><tr><td class=n>{}</td><td>x</td></tr></table>", Unsure, true),
        ("<table width=600><tr><td style='width:1px;overflow:hidden;float:left'>{}</td><td>x</td></tr></table>", Unsure, true),
        ("<div style='display:table-cell;width:0;max-width:0;overflow:hidden'>{}</div>", Unsure, true),
        ("<div style='display:table-cell;width:0;overflow:hidden'>{}</div>", Seen, false),
    ]);
}

#[test]
fn a_cell_of_a_fixed_table_is_as_wide_as_it_says() {
    told(&[
        ("<table width=600 style='table-layout:fixed'><tr><td style='width:0;overflow:hidden'>{}</td><td>x</td></tr></table>", Unsure, true),
        ("<table width=600 style='table-layout:fixed'><tr><td width=1 style='overflow:hidden'>{}</td><td>x</td></tr></table>", Unsure, true),
        ("<table style='table-layout:fixed;width:100%'><tr><td style='width:1px;overflow:hidden'>{}</td><td>x</td></tr></table>", Unsure, true),
        ("<table style='table-layout:fixed;width:0;overflow:hidden'><tr><td>{}</td></tr></table>", Unsure, true),
        ("<table width=600 style='table-layout:fixed'><tr><td style='overflow:hidden'>{}</td><td>x</td></tr></table>", Seen, false),
        ("<table width=600 style='table-layout:fixed'><tr><td style='width:50%;overflow:hidden'>{}</td><td>x</td></tr></table>", Seen, false),
        ("<table width=600 style='table-layout:fixed'><tr><td style='width:0'>{}</td><td>x</td></tr></table>", Seen, false),
        // One that doesn't say how wide it is lays its columns out as any other.
        ("<table style='table-layout:fixed'><tr><td style='width:0;overflow:hidden'>{}</td><td>x</td></tr></table>", Seen, false),
        // A table in its cell has columns of its own.
        (
            "<table width=600 style='table-layout:fixed'><tr><td><table><tr><td style='width:0;overflow:hidden'>{}</td></tr></table></td></tr></table>",
            Seen,
            false,
        ),
    ]);
}

/// A caption is laid out as a cell in the window: it's a box all the same, and doesn't grow.
#[test]
fn a_caption_hides_what_it_cuts_off() {
    told(&[
        ("<table width=600><caption style='width:0;overflow:hidden'>{}</caption><tr><td>x</td></tr></table>", Unsure, true),
        ("<table width=600><caption style='height:0;overflow:hidden'>{}</caption><tr><td>x</td></tr></table>", Unsure, true),
        ("<table width=600><caption style='max-height:0;overflow:hidden'>{}</caption><tr><td>x</td></tr></table>", Unsure, true),
        ("<table width=600><caption style='overflow:hidden'>{}</caption><tr><td>x</td></tr></table>", Seen, false),
        ("<table width=600><caption style='width:0'>{}</caption><tr><td>x</td></tr></table>", Seen, false),
    ]);
}

/// A box that doesn't say how wide it is, is as wide as what it's in.
#[test]
fn a_box_in_one_with_no_width_has_none() {
    told(&[
        ("<div style='width:0'><div style='overflow:hidden'>{}</div></div>", Hidden, true),
        ("<div style='width:0'><div><div style='width:100%;overflow:hidden'>{}</div></div></div>", Hidden, true),
        ("<table width=600><tr><td style='width:0;max-width:0'><div style='overflow:hidden'>{}</div></td><td>x</td></tr></table>", Unsure, true),
        ("<div style='width:0'><div style='width:300px;overflow:hidden'>{}</div></div>", Seen, false),
        ("<div style='width:0'><div style='min-width:300px;overflow:hidden'>{}</div></div>", Seen, false),
        ("<div style='width:0'><div style='float:left;overflow:hidden'>{}</div></div>", Seen, false),
        ("<div style='width:0'><table><tr><td style='overflow:hidden'>{}</td></tr></table></div>", Seen, false),
        // A box ends the paragraph, and isn't in it.
        ("<p style='width:0'><div style='overflow:hidden'>{}</div>", Unsure, false),
    ]);
}
