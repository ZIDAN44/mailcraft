//! A message's words outside its `<body>` (#389): a help desk's notice puts its own lines (the
//! request's link, author, due date, subject) before the description it was sent, which is a
//! whole HTML document of its own, `<html>`, `<head>` and `<body>`. A browser and Outlook show
//! everything, in the order it comes.

use super::*;

/// The lines of a laid-out message, in order, its cells' a line each, without the empty ones.
fn words(blocks: &[Block]) -> String {
    let lines = text_blocks(blocks).into_iter().flat_map(|(r, _)| r.iter());
    lines.map(|l| l.iter().map(|s| s.text.as_str()).collect::<String>()).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join("|")
}

const NOTICE: &str = "<p>Request details:</p><p><a href=\"https://desk.example/r/1\">Request 1</a></p><p>Description:</p>";
const DESCRIPTION: &str =
    "<p>Hello,</p><table border=\"1\" cellspacing=\"0\"><tr><th>Item</th><th>Amount</th></tr><tr><td>A-1</td><td>100</td></tr></table><p>Thanks</p>";

/// The notice's lines before the description's `<html>`, between its `<head>` and `<body>`, or
/// after its `</html>`: shown where they come. The layout started at the description's `<body>`
/// (it was the body found), and they were left out.
#[test]
fn words_outside_the_body_are_shown() {
    for html in [
        format!("{NOTICE}<html><head><style>p {{ margin: 0 }}</style></head><body>{DESCRIPTION}</body></html>"),
        format!("<html><head><title>Request</title></head>{NOTICE}<body>{DESCRIPTION}</body></html>"),
    ] {
        let shown = words(&html_layout(&html));
        assert!(shown.starts_with("Request details:|Request 1|Description:|Hello,|"), "{shown}\n{html}");
        assert!(shown.ends_with("|Thanks"), "{shown}");
    }
    let after = words(&html_layout(&format!("<html><body>{DESCRIPTION}</body></html><p>Sent by the help desk</p>")));
    assert!(after.starts_with("Hello,|") && after.ends_with("|Thanks|Sent by the help desk"), "{after}");
    // The body's own way of being laid out stays: one of a set width is a column that wide.
    let column = html_layout(&format!("<p>Before</p><html><body style=\"width:600px\">{DESCRIPTION}</body></html>"));
    assert!(words(&column).starts_with("Before|Hello,|"), "{column:?}");
    assert!(tables(&column).iter().any(|t| t.width == Some(Width::Px(600))), "{column:?}");
    // What the head holds stays out of it.
    let head = words(&html_layout(&format!(
        "{NOTICE}<html><head><title>Ticket title</title><style>p {{ color: red }}</style></head><body>{DESCRIPTION}</body></html>"
    )));
    assert!(!head.contains("Ticket title") && !head.contains("color"), "{head}");
}

/// A `<head>` left open: what isn't a head's (a paragraph, words) ends it, as a browser reads
/// it, and shows. The notice's lines were read as the head's, and hidden with it.
#[test]
fn a_head_left_open_ends_where_the_words_start() {
    for html in [
        format!("<html><head><meta charset=\"utf-8\"><style>p {{ margin: 0 }}</style>{NOTICE}<body>{DESCRIPTION}</body></html>"),
        format!("<html><head><title>Request</title>Request details:<br>Description:<body>{DESCRIPTION}</body></html>"),
    ] {
        let shown = words(&html_layout(&html));
        assert!(shown.starts_with("Request details:|"), "{shown}\n{html}");
        assert!(shown.contains("|Description:|Hello,|") && shown.ends_with("|Thanks"), "{shown}");
        assert!(!shown.contains("margin") && !shown.contains("|Request|"), "the head's own stay out: {shown}");
    }
    // What a head holds stays in it: Office's settings, a `<noscript>`'s styles, its links.
    let html = format!(
        "<html><head><meta name=x><link rel=stylesheet href=a.css><base href=\"https://x.example/\"><xml><o:OfficeDocumentSettings><o:PixelsPerInch>96</o:PixelsPerInch></o:OfficeDocumentSettings></xml><noscript><style>p {{ color: red }}</style></noscript><script>var a = 1;</script><body>{DESCRIPTION}</body></html>"
    );
    let shown = words(&html_layout(&html));
    assert!(shown.starts_with("Hello,|") && !shown.contains("96"), "{shown}");
}
