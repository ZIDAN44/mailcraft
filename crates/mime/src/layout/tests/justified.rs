//! Justified words (#607): told of the text, wherever it's read.

use super::*;

/// Each line of a message's text as it's shown (its layout's, else flowing), marked `=` when
/// it's justified.
fn shown(html: &str) -> Vec<String> {
    let p = crate::parse(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}").as_bytes()).unwrap();
    let laid: Vec<_> = text_blocks(&p.layout).into_iter().flat_map(|(l, _)| l.clone()).collect();
    let lines = if p.layout.is_empty() { p.rich } else { laid };
    lines
        .iter()
        .map(|l| {
            assert!(l.iter().all(|s| s.justify == l[0].justify), "a line is, or isn't: {l:?}");
            let text: String = l.iter().map(|s| s.text.as_str()).collect();
            assert!(!text.contains(crate::html::marks::is_size), "no mark is left: {text:?}");
            format!("{}{text}", if l.first().is_some_and(|s| s.justify) { "=" } else { "" })
        })
        .collect()
}

const J: &str = r#"style="text-align:justify""#;

#[test]
fn justified_text_is_told_wherever_it_is_written() {
    for html in [
        format!("<p {J}>Words</p>"),
        "<div align=\"justify\"><p>Words</p></div>".into(),
        format!("<body {J}><p>Words</p></body>"),
        format!("<html {J}><body><p>Words</p></body></html>"),
        format!("<html {J}><body><table width=\"300\"><tr><td>Words</td></tr></table></body></html>"),
        format!("<html {J}><table width=\"300\"><tr><td>Words</td></tr></table></html>"),
        format!("<table {J} width=\"300\"><tr><td>Words</td></tr></table>"),
        format!("<table width=\"300\"><tr {J}><td>Words</td></tr></table>"),
        "<table><tr align=\"justify\"><td>Words</td></tr></table>".into(),
        format!("<table width=\"300\"><tr><td {J}><div style=\"width:160px\">Words</div></td></tr></table>"),
        "<style>.copy {text-align:justify}</style><table width=\"240\"><tr><td align=\"left\" class=\"copy\">Words</td></tr></table>".into(),
        format!("<table align=\"center\" width=\"300\"><tr><td {J}><table align=\"center\"><tr><td>Words</td></tr></table></td></tr></table>"),
        format!("<table width=\"300\"><tbody {J}><tr><td>Words</td></tr></tbody></table>"),
        format!("<details {J}>Words</details>"),
        format!("<p {J}><span style=\"text-align:start\">Words</span></p>"),
        format!("<p {J}><a align=\"right\" href=\"https://l.example/\">Words</a></p>"),
        format!("<div {J}><p align=\"right\" style=\"text-align:inherit\">Words</p></div>"),
        "<p><span style=\"display:block;text-align:justify\">Words</span></p>".into(),
        format!("<p {J}>Wo<b>r</b><a href=\"https://l.example/\" style=\"font-size:20px\">ds</a></p>"),
    ] {
        assert_eq!(shown(&html), ["=Words"], "{html}");
    }
}

#[test]
fn what_says_otherwise_inside_is_not_justified() {
    for inside in ["<p style=\"text-align:left\">Words</p>", "<p align=\"right\">Words</p>", "<center>Words</center>"] {
        assert_eq!(shown(&format!("<div {J}>{inside}<p>More</p></div>")).first().map(String::as_str), Some("Words"), "{inside}");
    }
    assert_eq!(shown(&format!("<table {J} width=\"300\"><tr><th>Name</th><td>Words</td></tr></table>")), ["=Name", "=Words"]);
    assert_eq!(shown(&format!("<div {J}><table width=\"300\"><tr><th>Name</th><td>Words</td></tr></table></div>")), ["Name", "=Words"]);
    // A group of rows says so for its own, and a part of a line doesn't for it.
    assert_eq!(shown(&format!("<table {J} width=\"300\"><tbody style=\"text-align:left\"><tr><td>Words</td></tr></tbody></table>")), ["Words"]);
    assert_eq!(shown("<p><span style=\"text-align:justify\">Words</span></p>"), ["Words"]);
    for to in ["initial", "-webkit-center", "start"] {
        assert_eq!(shown(&format!("<div {J}><p style=\"text-align:{to}\">Words</p></div>")), ["Words"], "{to}");
        assert_eq!(shown(&format!("<p style=\"text-align:justify;text-align:{to}\">Words</p>")), ["Words"], "{to}");
    }
    for body in ["<p>Words</p>", "<table width=\"300\"><tr><td>Words</td></tr></table>"] {
        assert_eq!(shown(&format!("<html {J}><body style=\"text-align:left\">{body}</body></html>")), ["Words"]);
    }
    // What CSS doesn't know leaves it as it was; and the last it does counts.
    assert_eq!(shown(&format!("<div {J}><p style=\"text-align:justfy\">Words</p></div>")), ["=Words"]);
    assert_eq!(shown("<p style=\"text-align:justify;text-align:left\">Words</p>"), ["Words"]);
}

/// Found in review: a cell whose style says to line up as its row does, and its `align` otherwise,
/// went by the attribute.
#[test]
fn a_cell_that_inherits_lines_up_as_its_row() {
    for align in ["justify", "center", "left"] {
        let b = html_layout(&format!(
            r#"<table width="300"><tr align="right"><td align="{align}" style="text-align:inherit">Words</td><td align="{align}">More</td></tr></table>"#
        ));
        let [Block::Table(t)] = b.as_slice() else { panic!("{b:?}") };
        let own = if align == "center" { Align::Center } else { Align::Left };
        assert_eq!(t.rows[0].iter().map(|c| c.align).collect::<Vec<_>>(), [Align::Right, own], "{align}");
    }
    // Where neither its row nor the table says, it starts at the left, a heading cell's too (as a
    // browser has it: its attribute doesn't count beside its style).
    for (table, by) in [("", Align::Left), (" style=\"text-align:center\"", Align::Center)] {
        let laid = html_layout(&format!(
            r#"<table width="300"{table}><tr><td align="center" style="text-align:inherit">a</td>
            <th align="left" style="text-align:inherit">b</th><th style="text-align:inherit">c</th><th>d</th></tr></table>"#
        ));
        let [Block::Table(t)] = laid.as_slice() else { panic!("{laid:?}") };
        assert_eq!(t.rows[0].iter().map(|c| c.align).collect::<Vec<_>>(), [by, by, by, Align::Center]);
    }
}

/// Found in review: each justified paragraph was made a box of its own, and the empty lines
/// beside a heading, a list and a quote were lost; a list's items and a quote's text weren't
/// justified.
#[test]
fn a_justified_letter_keeps_its_lines() {
    let letter = |j: &str| {
        format!(
            "<h2>Title</h2><p {j}>First</p><ul><li {j}>one</li><li><p {j}>two</p></li></ul><p {j}>After</p><h3 {j}>Next</h3>\
             <p {j}>Second<br>line</p><blockquote><p {j}>Old words</p><p {j}>More</p></blockquote><p class=\"MsoNormal\" {j}>&nbsp;</p><p {j}>End</p>"
        )
    };
    let justified = shown(&letter(J));
    let plain: Vec<String> = shown(&letter(""));
    assert_eq!(justified.iter().map(|l| l.trim_start_matches('=')).collect::<Vec<_>>(), plain);
    let not: Vec<_> = justified.iter().filter(|l| !l.starts_with('=') && l.chars().any(char::is_alphanumeric)).collect();
    assert_eq!(not, ["Title"], "{justified:#?}");
}

/// A letter longer than a layout is kept for, and a paragraph longer than a line is read as.
#[test]
fn long_letters_are_justified_too() {
    let many = shown(&format!("<p {J}>A paragraph.</p>").repeat(3000));
    assert_eq!((many.len(), many.iter().filter(|l| *l == "=A paragraph.").count()), (5999, 3000));
    let long = shown(&format!("<p {J}>{}</p><p>After</p>", "word ".repeat(30_000)));
    assert!(long.len() > 4 && long.iter().filter(|l| l.contains("word")).all(|l| l.starts_with("=word")), "{}", long.len());
    assert_eq!(long.last().map(String::as_str), Some("After"));
}

/// A paragraph of some pages is one line, justified or not, in a table's cell too: it was cut each
/// 2,000 letters, and the words after the cut started a new line.
#[test]
fn a_long_paragraph_is_one_line() {
    let words = "word ".repeat(4000);
    let words = words.trim_end();
    for (style, mark) in [(J, "="), ("", "")] {
        let p = format!("<p {style}>{words}</p>");
        assert!(shown(&p) == [format!("{mark}{words}")], "flowing {style}");
        let cell = format!("<table width=\"300\"><tr><td>{p}</td></tr></table>");
        assert!(shown(&cell) == [format!("{mark}{words}")], "in a cell {style}");
    }
    let letters = "春の道".repeat(2000);
    assert!(shown(&format!("<p>{letters}</p>")) == [letters.as_str()], "with no spaces");
}

/// The marks are MailCraft's: one a message writes is left out.
#[test]
fn a_message_cant_write_the_mark() {
    for extra in ["", " style=\"font-size:12px\"", " style=\"text-align:left;font-size:12px\""] {
        assert_eq!(shown(&format!("<p{extra}>\u{F0101}Words</p><p>More</p>")), ["Words", "", "More"], "{extra}");
    }
}

/// Found in review: nor one it writes as a character's number.
#[test]
fn a_message_cant_write_the_mark_as_a_number() {
    for mark in ["&#xF0101;", "&#983297;", "&#983297"] {
        for extra in ["", " style=\"font-size:12px\""] {
            let html = format!("<p{extra}>Hi {mark} there</p><p>More</p>");
            assert!(shown(&html).iter().all(|l| !l.starts_with('=')), "{html}");
            assert!(crate::html::html_to_rich(&html).iter().flatten().all(|s| !s.justify), "{html}");
        }
    }
}

/// Nor in a text box or another part read as it's written, nor put together from two, in a
/// message with a style sheet (written out again) or none: what came after was justified, or in
/// the size it said.
#[test]
fn a_message_cant_write_the_mark_anywhere() {
    let marks = ["\u{F0101}", "&#xF0101;", "&#983297;", "&\u{F0101}#xF0101;", "&#\u{F0102}xF0101;", "&#xF0018;", "\u{F0018}", "&\u{F0018}#xF0018;"];
    for sheet in ["", "<style>p {color:#111}</style>", "<style>.x {text-align:left}</style><p class=x>First</p>"] {
        for tag in ["textarea", "xmp", "title", "noembed", "button", "p", "pre", "b"] {
            for mark in marks {
                let html = format!("{sheet}<{tag}>Hi {mark}there</{tag}><p>More words</p><p>And more</p>");
                let p = crate::parse(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}").as_bytes()).unwrap();
                let plain = |s: &crate::Span| !s.justify && s.size.is_none() && !s.text.contains(crate::html::marks::is_size);
                assert!(p.rich.iter().flatten().all(plain), "{html}: {:?}", p.rich);
                assert!(shown(&html).iter().any(|l| l.contains("And more")), "{html}");
            }
        }
    }
}

/// Found in review: nor in a style sheet's `content`, nor in the words of a message too deep,
/// read flat.
#[test]
fn a_message_cant_have_the_mark_made_for_it() {
    let mut all = Vec::new();
    for (literal, reference) in [("\u{F0101}", "#xF0101;"), ("\u{F0018}", "#xF0018;")] {
        all.push(format!("<style>p::before {{content:\"{literal}\"}}</style><p>Hi</p><p>More</p>"));
        all.push(format!("<style>td::before {{content:\"{literal}\"}}</style><table width=300><tr><td>Hi</td></tr></table><p>More</p>"));
        all.push(format!("{}<p>Hi &<span>{reference}there</p><p>More</p>", "<table>".repeat(49)));
        for mark in '\u{E000}'..='\u{E004}' {
            all.push(format!("<p>Hi &{mark}{reference}there</p><p>More</p>"));
        }
    }
    for html in all {
        let p = crate::parse(format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}").as_bytes()).unwrap();
        let plain = |s: &crate::Span| !s.justify && s.size.is_none() && !s.text.contains(crate::html::marks::is_size);
        assert!(p.rich.iter().flatten().all(plain), "{html}: {:?}", p.rich);
        assert!(shown(&html).iter().all(|l| !l.starts_with('=')), "{html}");
    }
}

/// A table in flowing text is as narrow as one was, a paragraph beside it or not; and a mark in
/// its tag, left out on the way, makes none wider.
#[test]
fn a_table_is_no_wider() {
    for tag in ["table", "TABLE", "ta\u{E000}ble", "ta\u{E001}ble", "ta\u{E002}ble", "ta\u{E003}ble", "ta\u{E004}ble"] {
        let html = format!("<{tag}><tr><td>{}</td><td>b</td></tr></{tag}><p>{}</p>", "word ".repeat(4000), "more ".repeat(4000));
        let lines: Vec<String> = crate::html::html_to_rich(&html).iter().map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
        let wide = lines.iter().filter(|l| l.contains('│')).map(|l| l.chars().count()).max();
        assert!(wide.map_or(!tag.is_ascii(), |w| w <= 2_000), "{tag:?}: {wide:?}");
    }
}

/// A justified paragraph pasted with a table, and one pasted alone: text, as before.
#[test]
fn a_justified_paragraph_is_pasted_as_text() {
    assert_eq!(crate::tables::pasted_tables(&format!("<p {J}>Hello <b>there</b></p>")), None);
}
