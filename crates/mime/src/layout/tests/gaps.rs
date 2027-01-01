//! The empty line between text and the boxes around it, where a browser leaves room.

use super::*;

/// What's laid out, top to bottom: the lines of text (`""` an empty one) and `[…]` a box.
fn column(blocks: &[Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Text(lines) => out.extend(lines.iter().map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>())),
            Block::Table(t) => {
                let cells: Vec<String> = t.rows.iter().flatten().map(|c| column(&c.blocks).join("|")).collect();
                out.push(format!("[{}]", cells.join(",")));
            }
        }
    }
    out
}

fn read(html: &str) -> Vec<String> {
    column(&html_layout(&inline_css(html)))
}

const BOX: &str = r##"<table bgcolor="#eef6ff" cellpadding="12"><tr><td>Box</td></tr></table>"##;

/// A paragraph stood straight on the coloured table under it, and the one after stood on that.
#[test]
fn a_paragraph_and_a_box_are_parted() {
    let note = r#"<div style="background:#fff3cd;padding:12px">Box</div>"#;
    for (html, expected) in [
        (format!("<p>Text</p>{BOX}<p>More</p>"), vec!["Text", "", "[Box]", "", "More"]),
        (format!("<p>Text</p>{note}<p>More</p>"), vec!["Text", "", "[Box]", "", "More"]),
        (format!("<div><p>Text</p></div>\r\n{BOX}\r\n<div><div><p>More</p></div></div>"), vec!["Text", "", "[Box]", "", "More"]),
        (format!("<div><p>Text</p>{BOX}</div><p>More</p>"), vec!["Text", "", "[Box]", "", "More"]),
        (format!("<ul><li>One</li></ul>{BOX}<h2>Title</h2>"), vec!["• One", "", "[Box]", "", "Title"]),
        // Two boxes, by the margin of one.
        (format!("{BOX}<div style=\"background:#fff3cd;margin-top:20px\">Two</div>"), vec!["[Box]", "", "[Two]"]),
        // In a cell, and nothing at its ends.
        (format!("<table width=\"300\"><tr><td><p>Text</p>{BOX}<p>More</p></td></tr></table>"), vec!["[Text||[Box]||More]"]),
    ] {
        assert_eq!(read(&html), expected, "{html}");
    }
}

/// Only where the sender leaves room: Word's paragraphs have no margins.
#[test]
fn text_with_no_margin_stands_against_its_box() {
    for (before, after) in [
        ("<div>Text</div>", "<div>More</div>"),
        ("Text<br>", "More"),
        ("<p style=\"margin:0\">Text</p>", "<p style=\"margin:0\">More</p>"),
        ("<p style=\"margin:0cm 0cm 0.0001pt\">Text</p>", "<p style=\"margin-top:0in\">More</p>"),
        ("<p style=\"margin-bottom:-4px\">Text</p>", "<p style=\"margin:auto\">More</p>"),
        ("<style>p.a{margin:0}</style><p class=\"a\">Text</p>", "<p class=\"a\">More</p>"),
        // Sized as a title, which MailCraft then reads it as: its own margins, not a title's.
        ("<div style=\"font-size:24px\">Text</div>", "<div style=\"font-size:24px\">More</div>"),
    ] {
        assert_eq!(read(&format!("{before}{BOX}{after}")), ["Text", "[Box]", "More"], "{before}");
    }
    // Each end by its own.
    assert_eq!(read(&format!("<p style=\"margin:0 0 10px\">Text</p>{BOX}<p style=\"margin:0 0 10px\">More</p>")), ["Text", "", "[Box]", "More"]);
}

/// An empty line written beside a box was lost (`<p>&nbsp;</p>`, as Outlook writes one): it's
/// there, one however many, as between two paragraphs.
#[test]
fn an_empty_line_beside_a_box_is_kept() {
    for (before, after) in [
        ("<p class=\"MsoNormal\" style=\"margin:0\">Text</p><p class=\"MsoNormal\" style=\"margin:0\"><o:p>&nbsp;</o:p></p>", "<br>More"),
        ("<div>Text</div><div><br></div>", "<div><br></div><div>More</div>"),
        ("Text<br><br>", "&nbsp;<br>More"),
        ("<p>Text</p><p>&nbsp;</p><p>&nbsp;</p>", "<p>&nbsp;</p><p>More</p>"),
    ] {
        assert_eq!(read(&format!("{before}{BOX}{after}")), ["Text", "", "[Box]", "", "More"], "{before}");
    }
    assert_eq!(read(&format!("{BOX}<p>&nbsp;</p>{BOX}")), ["[Box]", "", "[Box]"]);
    assert_eq!(read(&format!("{BOX}<div></div>{BOX}")), ["[Box]", "[Box]"]);
}

/// Found in review: `margin` and its side's own count in the order they're written, an `!important`
/// one over the rest; `margin-bottom` always did over `margin`.
#[test]
fn the_last_margin_written_counts() {
    let p = |sheet: &str, own: &str| read(&format!("<style>{sheet}</style><p style=\"{own}\">Text</p>{BOX}"));
    for (sheet, own) in [
        ("p{margin-top:0;margin-bottom:1rem}", "margin:0"),
        ("", "margin-bottom:16px;margin:0 !important"),
        ("", "margin-bottom:16px;margin:0"),
        ("", "margin:0 !important;margin-bottom:16px"),
        ("p{margin:0 !important}", "margin-bottom:16px"),
    ] {
        assert_eq!(p(sheet, own), ["Text", "[Box]"], "{sheet} {own}");
    }
    for (sheet, own) in [
        ("p{margin-top:0;margin-bottom:0}", "margin:16px 0"),
        ("p{margin-top:0;margin-bottom:0}", "margin:0;margin-bottom:16px"),
        ("p{margin-bottom:16px !important}", "margin:0"),
        ("", "margin:0;margin-bottom:16px"),
    ] {
        assert_eq!(p(sheet, own), ["Text", "", "[Box]"], "{sheet} {own}");
    }
}

/// Found in review: what centres or narrows an empty line and a box had that line, and another.
#[test]
fn an_empty_line_in_a_wrapper_is_one() {
    let lines = |html: &str| text_blocks(&html_layout(html)).iter().flat_map(|(l, _)| l.iter()).filter(|l| l.is_empty()).count();
    for wrap in ["<center>", "<div style=\"max-width:600px\">", "<div align=\"right\">", "<div>"] {
        let close = if wrap == "<center>" { "</center>" } else { "</div>" };
        assert_eq!(lines(&format!("<div>Text</div>{wrap}<br>{BOX}<br>{close}<div>More</div>")), 2, "{wrap}");
    }
}

/// Found in review: what ends floats, a hairline of room and a picture that only tells the sender
/// it was opened each made an empty line between two boxes; a tall spacer is as tall as it says.
#[test]
fn what_takes_no_room_leaves_none() {
    for between in [
        "<div style=\"clear:both;height:0;line-height:0;font-size:0\">&nbsp;</div>",
        "<div style=\"font-size:1px;line-height:1px\">&nbsp;</div>",
        "<div style=\"clear:both\"></div>",
        "<img src=\"https://t.example/o.gif\" width=\"1\" height=\"1\" style=\"display:block\">",
    ] {
        assert!(!read(&format!("{BOX}{between}{BOX}")).contains(&String::new()), "{between}");
        assert_eq!(read(&format!("<p>Text</p>{between}{BOX}")).iter().filter(|l| l.is_empty()).count(), 1, "{between}");
    }
    let b = html_layout(&format!("<div>Text</div><div><div style=\"height:20px\"></div></div>{BOX}"));
    assert!(b.iter().any(|b| matches!(b, Block::Table(t) if t.rows[0][0].height == Some(20))), "{b:?}");
}

/// Margins go through what draws nothing at their edge: a coloured box with no room in it, an
/// `<aside>`, a table that only wraps (in an old page less what a cell drops there).
#[test]
fn a_margin_goes_through_what_is_around_it() {
    for doctype in ["", "<!DOCTYPE html>"] {
        let page = |html: &str| read(&format!("{doctype}<html><body>{html}</body></html>"));
        assert_eq!(page("<div>Text</div><div style=\"background:#eef\"><p>Box</p></div><div>More</div>"), ["Text", "", "[Box]", "", "More"]);
        for tag in ["aside", "main", "section", "div"] {
            assert_eq!(page(&format!("<div>Text</div><{tag} style=\"background:#eef;padding:10px\">Box</{tag}>")), ["Text", "[Box]"], "{tag}");
        }
        let wrapped =
            |inner: &str| page(&format!("<table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\"><tr><td>{inner}</td></tr></table>{BOX}"));
        let p = wrapped("<p>Text</p>");
        assert_eq!(p.contains(&String::new()), !doctype.is_empty(), "{p:?}");
        assert!(wrapped("<h2>Text</h2>").contains(&String::new()));
        assert!(wrapped("<p style=\"margin:0 0 16px\">Text</p>").contains(&String::new()));
    }
}

/// The original under a reply keeps them as it's written out, and read again has no more.
#[test]
fn a_gap_is_written_and_read_back_once() {
    let b = html_layout(&format!("<p>Text</p>{BOX}<p>More</p>"));
    let texts: Vec<String> = text_blocks(&b)
        .into_iter()
        .map(|(lines, align)| {
            let (text, styles) = cell_text(lines, align);
            crate::rich::to_html(&text, &styles)
        })
        .collect();
    let written = to_html(&b, &mut |n| texts[n].clone());
    assert_eq!(read(&written), ["Text", "", "[Box]", "", "More"], "{written}");
    assert_eq!(flatten(&b).0, "Text\n\nBox\n\nMore");
}

/// Hostile: thousands of empty elements beside a box, each box in another, aren't gone through
/// again for each.
#[test]
fn what_is_beside_a_box_is_looked_at_once() {
    let empty = "<i></i>".repeat(20_000);
    for html in [
        format!("<p>Text</p>{}{empty}{}{BOX}", "<div>".repeat(200), "</div>".repeat(200)),
        format!("{}{BOX}{empty}{}", "<div>".repeat(200), "</div>".repeat(200)),
        format!("{empty}{BOX}").repeat(20),
    ] {
        let _ = mailcraft_model::work::linear(html.len(), || html_layout(&html));
    }
}
