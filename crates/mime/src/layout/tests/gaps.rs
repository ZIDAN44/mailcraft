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
