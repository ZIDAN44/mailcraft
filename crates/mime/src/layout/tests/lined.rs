//! How words line up and where boxes sit, by what's around them. Each expectation is what a browser
//! does (Edge 148), in a page with no doctype and in one with HTML's.

use super::*;
use std::collections::BTreeMap;

/// Where each word (`w1`) and each box (`b210`, 210 pixels wide) of a message stands: `l`, `c`, `r`.
fn stands(blocks: &[Block], around: Align, out: &mut BTreeMap<String, char>) {
    let letter = |a: Align| match a {
        Align::Left => 'l',
        Align::Center => 'c',
        Align::Right => 'r',
    };
    for b in blocks {
        match b {
            Block::Text(lines) => {
                let words = lines.iter().flatten().flat_map(|s| s.text.split_whitespace());
                out.extend(words.map(|w| (w.to_string(), letter(around))));
            }
            Block::Table(t) => {
                // (As it's drawn: one that says nothing goes where its cell's words do.)
                let at = if t.align == Align::Left { around } else { t.align };
                if let Some(Width::Px(w)) = t.width {
                    out.insert(format!("b{w}"), letter(at));
                }
                t.rows.iter().flatten().for_each(|c| stands(&c.blocks, c.align, out));
            }
        }
    }
}

fn read(html: &str) -> BTreeMap<String, char> {
    let mut out = BTreeMap::new();
    stands(&html_layout(&inline_css(html)), Align::Left, &mut out);
    out
}

/// The message, where things stand in a page with no doctype, and with one where that's another.
const SEEN: &[(&str, &str, &str)] = &[
    (
        r##"<center><div style="max-width:210px"><table width="100%" cellpadding="0" cellspacing="0"><tr><td><p>w1</p></td></tr></table></div></center>"##,
        "w1=l",
        "",
    ),
    (
        r##"<div align="center"><div style="width:210px;background:#eee;padding:10px"><table width="100%" cellpadding="0" cellspacing="0"><tr><td><p style="text-align:left">w1</p>w2</td></tr></table></div></div>"##,
        "w1=l w2=l b210=c",
        "",
    ),
    (
        r##"<center><div style="width:210px"><table width="100%" cellpadding="20"><tr><td><div style="background:#eee">w1</div></td></tr></table></div></center>"##,
        "w1=l b210=c",
        "",
    ),
    (
        r##"<table width="100%" cellpadding="0" cellspacing="0"><tr align="center"><td>w1<table width="210"><tr><td><div style="background:#eee">w2</div></td></tr></table></td></tr></table>"##,
        "w1=c w2=l b210=c",
        "",
    ),
    (
        r##"<table width="100%" cellpadding="0" cellspacing="0"><tbody align="center"><tr><td><p style="text-align:left">w1</p><p>w2</p></td></tr></tbody></table>"##,
        "w1=l w2=c",
        "",
    ),
    (r##"<table width="210" style="text-align:center"><tr><td><div style="text-align:left">w1</div>w2</td></tr></table>"##, "w1=l w2=c b210=l", ""),
    (r##"<table width="210"><tr><td align="center">w1<p align="left">w2</p><p>w3</p></td></tr></table>"##, "w1=c w2=l w3=c b210=l", ""),
    (r##"<table width="210" style="text-align:start"><tr><th>w1</th></tr></table>"##, "w1=c b210=l", ""),
    (r##"<table width="210" style="text-align:left"><tr><th>w1</th></tr></table>"##, "w1=l b210=l", ""),
    (r##"<table width="210"><tbody style="text-align:initial"><tr><th>w1</th></tr></tbody></table>"##, "w1=c b210=l", ""),
    (r##"<div style="text-align:right"><table width="210"><tr><th>w1</th><td>w2</td></tr></table></div>"##, "w1=c w2=l b210=l", "w1=r w2=r b210=l"),
    (
        r##"<center style="text-align:left"><div style="width:210px">w1</div></center><center align="right"><p>w2</p></center>"##,
        "w1=l w2=r b210=l",
        "",
    ),
    (r##"<div align="center"><p>w1</p><p align="right">w2</p><div style="background:#eee">w3</div></div>"##, "w1=c w2=r w3=c", ""),
    (
        r##"<div><div>w1</div><div style="text-align:center"><p>w2</p><p>w3</p></div><p align="right">w4</p></div><div style="background:#eee">w5</div>"##,
        "w1=l w2=c w3=c w4=r w5=l",
        "",
    ),
    (
        r##"<div align="center"><table width="210"><tr><td>w1</td></tr></table><div style="width:220px;background:#eee">w2</div></div>"##,
        "w1=l w2=c b210=c b220=c",
        "",
    ),
    (
        r##"<div style="text-align:center">w1<table width="210"><tr><td>w2</td></tr></table><div style="width:220px;background:#eee">w3</div></div>"##,
        "w1=c w2=l w3=c b210=l b220=l",
        "w1=c w2=c w3=c b210=l b220=l",
    ),
    (r##"<table width="100%"><tr><td align="right"><table width="210"><tr><td>w1</td></tr></table></td></tr></table>"##, "w1=l b210=r", ""),
    (
        r##"<center><table width="210" style="margin:0"><tr><td>w1</td></tr></table></center><table align="center" width="220"><tr><td>w2</td></tr></table>"##,
        "w1=l w2=l b210=c b220=c",
        "",
    ),
    (
        r##"<div style="width:210px;margin:0 0 0 auto;background:#eee">w1</div><div align="center" style="width:220px;background:#eee">w2</div>"##,
        "w1=l w2=c b210=r b220=l",
        "",
    ),
    (r##"<div style="text-align:center"><table width="210" style="text-align:inherit"><tr><td>w1</td></tr></table></div>"##, "w1=c b210=l", ""),
    (r##"<h2 align="center">w1<table width="210"><tr><td>w2</td></tr></table></h2>"##, "w1=c w2=l b210=l", "w1=c w2=c b210=l"),
    // A box in a line of words goes where the line does (found in review: at the left).
    (r##"<div style="text-align:center"><div style="text-align:left;display:inline-block;width:210px">w1</div></div>"##, "w1=l b210=c", ""),
    (
        r##"<table width="100%"><tr><td style="text-align:center"><div style="display:inline-block;max-width:210px;width:100%;text-align:left">w1</div></td></tr></table>"##,
        "w1=l b210=c",
        "",
    ),
    (
        r##"<table width="100%"><tr><td style="text-align:center"><table style="display:inline-table" width="210"><tr><td>w1</td></tr></table></td></tr></table>"##,
        "w1=l b210=c",
        "w1=c b210=c",
    ),
    (r##"<div style="text-align:right"><div style="display:inline-block;text-align:left"><p>w1</p><p>w2 and more</p></div></div>"##, "w1=l w2=l", ""),
    (r##"<div align="right">w1 <div style="display:inline-block;text-align:left">w2<br>w3</div> w4</div>"##, "w1=r w2=r w3=r w4=r", ""),
    (r##"<div align="center"><font size="5">w1 <div align="left">w2</div> w3</font></div>"##, "w1=c w2=l w3=c", ""),
];

/// Found in review: the body of a newsletter in `<center>` was centred (a table in it starts again
/// at the left), and so was a paragraph the sender put at the left in a centred group of rows.
#[test]
fn words_and_boxes_stand_where_a_browser_puts_them() {
    for (html, old, new) in SEEN {
        for (doctype, seen) in [("", *old), ("<!DOCTYPE html>", if new.is_empty() { *old } else { *new })] {
            let ours = read(&format!("{doctype}<html><body>{html}</body></html>"));
            for (what, at) in seen.split(' ').filter_map(|s| s.split_once('=')) {
                // (A box that adds nothing to what it's in isn't kept as one.)
                let here = ours.get(what).map(char::to_string);
                assert!(here.as_deref() == Some(at) || (here.is_none() && what.starts_with('b')), "{what} at {here:?}, not {at}: {doctype}{html}");
            }
        }
    }
}

/// Found in review: a link, a code or a number in a line, a box that lines up its own words, broke
/// the line in three, the box alone in the middle of the page.
#[test]
fn a_box_in_a_line_stays_in_it() {
    for inline in [
        r#"<a href="https://a.example/x" style="display:inline-block;text-align:center">w2</a>"#,
        r#"<span style="display:inline-block;width:80px;text-align:right">w2</span>"#,
    ] {
        for (before, after) in [("<div>", "</div>"), ("<table><tr><td>a</td><td>", "</td></tr></table>")] {
            let b = html_layout(&format!("<div align=right>date</div>{before}w1 {inline} w3{after}"));
            let lines: Vec<String> =
                text_blocks(&b).iter().flat_map(|(t, _)| t.iter()).map(|l| l.iter().map(|s| s.text.as_str()).collect()).collect();
            assert!(lines.iter().any(|l| l == "w1 w2 w3"), "{lines:?}: {before}{inline}");
        }
    }
}

/// A letter of many lines, each lined up by itself, was past the cells laid out, and flowed.
#[test]
fn lines_lined_up_apart_are_no_cells() {
    let pairs = "<p style=\"text-align:right\">a</p><p>b</p>".repeat(2_000);
    let b = html_layout(&format!("<table width=\"300\"><tr><td>x</td><td>y</td></tr></table>{pairs}"));
    assert_eq!(text_blocks(&b).iter().filter(|(_, at)| *at == Align::Right).count(), 2_000);
}

/// A page's doctype is known after its styles are written in, and old ones as no doctype.
#[test]
fn an_old_page_is_read_as_a_browser_reads_one() {
    let page = |doctype: &str| {
        let style = "<style>.a{font-size:14px}</style>";
        let html = format!(
            r#"{doctype}<html>{style}<body style="text-align:center"><table width="210"><tr><td class="a">w1</td></tr></table></body></html>"#
        );
        read(&html)["w1"]
    };
    let strict = [
        "<!doctype html>",
        "\r\n<!DOCTYPE HTML>",
        r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd">"#,
        r#"<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN" "http://www.w3.org/TR/html4/loose.dtd">"#,
    ];
    let old = [
        "",
        r#"<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 4.01 Transitional//EN">"#,
        r#"<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 3.2//EN">"#,
        r#"<!DOCTYPE HTML PUBLIC "-//W3C//DTD HTML 4.0 Transitional//EN">"#,
    ];
    assert!(strict.iter().all(|d| page(d) == 'c'));
    assert!(old.iter().all(|d| page(d) == 'l'));
}

/// A page with a doctype is read as one when its style sheet is written into it, or a size in it
/// marked: it was read as an old page's, its table's words at the left.
#[test]
fn a_page_keeps_its_doctype_with_its_styles() {
    let words = |doctype: &str, style: &str| {
        let html = format!(r#"{doctype}{style}<div style="text-align:center"><table width="600"><tr><td>w1</td></tr></table></div>"#);
        let m = crate::parse(format!("Subject: x\r\nContent-Type: text/html\r\n\r\n{html}").as_bytes()).unwrap();
        text_blocks(&m.layout).first().map(|(_, align)| *align)
    };
    for style in ["", "<style>td{font-family:Arial}</style>", "<style>p{font-size:20px}</style>"] {
        assert_eq!(words("<!DOCTYPE html>", style), Some(Align::Center), "{style}");
        assert_eq!(words("", style), Some(Align::Left), "{style}");
    }
}

/// A letter's date at the right stood at the left. Hebrew and Arabic stand at the right by
/// themselves, and flow as they did.
#[test]
fn words_at_the_right_of_a_letter_stay_there() {
    for date in [r#"<p align="right">w1</p>"#, r#"<p style="text-align: right">w1</p>"#, r#"<div style="text-align:end;margin-right:0">w1</div>"#] {
        let at = read(&format!("{date}<p>w2</p><p>w3</p>"));
        assert_eq!((at.get("w1"), at.get("w2"), at.get("w3")), (Some(&'r'), Some(&'l'), Some(&'l')), "{date}");
    }
    let hebrew = "\u{5e9}\u{5dc}\u{5d5}\u{5dd}";
    assert!(html_layout(&format!(r#"<div dir="rtl" style="text-align:right"><p>{hebrew}</p><p align="right">1. {hebrew}</p></div>"#)).is_empty());
}

/// A box in a plain `<div>` lost its colour's edges and its line, where one straight in the
/// message kept them.
#[test]
fn a_box_in_a_plain_wrapper_is_kept() {
    for (before, after) in [("<div>", "</div>"), ("<div><div>", "</div></div>"), ("<div><p>w1</p>", "</div>")] {
        let b = html_layout(&format!(r#"{before}<div style="background:#eef;border:1px solid #88a;padding:10px">w2</div>{after}"#));
        let boxes = tables(&b).iter().flat_map(|t| t.rows.iter().flatten()).filter(|c| c.borders.iter().all(Option::is_some)).count();
        assert_eq!(boxes, 1, "{before}: {b:?}");
    }
}

/// Hostile: parts lined up apart one in another, boxes that draw nothing or hold nothing, buttons
/// in wrappers, take work in proportion.
#[test]
fn lining_up_takes_work_in_proportion() {
    let (open, close) = ("<div>".repeat(240), "</div>".repeat(240));
    for html in [
        format!("{open}{}<p align=right>y</p>{close}<center>z</center>", "<p>x</p>".repeat(20_000)),
        format!("{open}{}{close}<center>z</center>", "<p>x</p><p align=right>y</p>".repeat(3_000)),
        format!("{}{}", "<center>".repeat(240), r#"<div style="border:1px solid #888"></div>"#.repeat(8_000)),
        format!("{open}{}{close}", r#"<div style="background:#fff"></div>"#.repeat(8_000)),
        format!("{open}{}{close}", "<div style='background:#eee'><div style='background:#ddd'>".repeat(4_000)),
    ] {
        let _ = mailcraft_model::work::linear(html.len(), || html_layout(&html));
    }
}
