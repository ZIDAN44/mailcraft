//! What an element says of its words, kept when it's read part by part, and what a browser shows of
//! elements left open. Found in review, and by 24,000 made-up messages compared with a browser.

use super::*;
use crate::Span;

/// Each line of a message's layout, its struck words in `~`, bold in `*`, and as big as a title `#`.
fn lines(html: &str) -> Vec<String> {
    let word = |s: &Span| {
        let text = s.text.replace('\u{336}', "");
        let (text, struck) = (text.trim().to_string(), s.strike);
        let text = if s.bold && !text.is_empty() { format!("*{text}*") } else { text };
        let text = if struck && !text.is_empty() { format!("~{text}~") } else { text };
        if s.heading > 0 && !text.is_empty() { format!("#{text}") } else { text }
    };
    let b = html_layout(&inline_css(html));
    assert!(!b.is_empty(), "no layout: {html}");
    let of = |l: &Vec<Span>| l.iter().map(word).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    text_blocks(&b).iter().flat_map(|(t, _)| t.iter().map(of)).filter(|l| !l.is_empty()).collect()
}

/// (Something that makes any message a layout.)
const DATE: &str = r#"<p align="right">date</p>"#;
const BOX: &str = r#"<div style="background:#eee">boxed</div>"#;

/// A reply's quoted lines looked like its own once one of them was lined up apart, or coloured.
#[test]
fn a_quotes_lines_keep_their_marks() {
    let gmail =
        r#"<blockquote type="cite"><div dir="ltr">Hello,<div style="text-align:right">2 May</div>Attached.</div></blockquote><div>Thanks.</div>"#;
    assert_eq!(lines(&format!("{DATE}{gmail}")), ["date", "> Hello,", "> 2 May", "> Attached.", "Thanks."]);
    assert_eq!(lines(&format!("{DATE}<blockquote>a {BOX} b</blockquote>")), ["date", "> a", "> boxed", "> b"]);
    // With a table in it: one of words one under another has them, one with columns its own look.
    let quote = |t: &str| format!("{DATE}<blockquote>a<table border=1><tr>{t}</tr></table>b</blockquote>");
    assert_eq!(lines(&quote("<td>c</td>")), ["date", "> a", "> c", "> b"]);
    assert_eq!(lines(&quote("<td>c</td><td>d</td>")), ["date", "> a", "c", "d", "> b"]);
}

/// A list's items lost their bullets and numbers with a coloured box, or a table, in one.
#[test]
fn a_lists_items_keep_their_marks() {
    assert_eq!(lines(&format!("{DATE}<ul><li>One</li><li>Two {BOX}</li></ul>")), ["date", "• One", "• Two", "boxed"]);
    let table = "<table border=1><tr><td>c</td></tr></table>";
    let list = format!("{DATE}<ol start=3><li>One</li><li>Two{table}more</li><li>Three</li></ol>");
    assert_eq!(lines(&list), ["date", "3. One", "4. Two", "c", "more", "5. Three"]);
    // What's in no item, and a table straight in the list (it was read for ever).
    let odd = format!("{DATE}<ol>w0{table}<li>One</li><ol><li>in</li></ol><p>w1</p><li>Two</li></ol>");
    assert_eq!(lines(&odd), ["date", "w0", "c", "1. One", "1. in", "w1", "2. Two"]);
}

/// A struck-out price read as the one to pay, with a coloured box beside it.
#[test]
fn words_keep_how_they_look_around_a_box() {
    for (open, close, like) in [("<s>", "</s>", "~w~"), ("<b>", "</b>", "*w*"), ("<del>", "</del>", "~w~")] {
        let seen = lines(&format!("{open}old {BOX} price{close}"));
        assert_eq!(seen, ["old", "boxed", "price"].map(|w| like.replace('w', w)), "{open}");
    }
    assert_eq!(lines(&format!("{DATE}<h2>Head {BOX}</h2><pre>a b\n  c {BOX}</pre>"))[1..3], ["#Head", "#boxed"]);
    // In an old page, a table's words start afresh, but for the lines through them.
    let table = "<table width=90><tr><td>w</td></tr></table>";
    assert_eq!(lines(&format!("<b><s>{table}</s></b>")), ["~w~"]);
    assert_eq!(lines(&format!("<!DOCTYPE html><b><s>{table}</s></b>")), ["~*w*~"]);
}

/// A box ends a paragraph: one in a hidden one is seen, as in a browser; what's hidden isn't.
#[test]
fn what_is_hidden_is_what_a_browser_hides() {
    assert_eq!(lines(&format!(r#"{DATE}<p style="display:none"><div>seen</div></p>"#)), ["date", "seen"]);
    // (MailCraft's own headings, around words of a set size, end none.)
    for hidden in [
        r#"<p style="display:none"><font size="4">no</font></p>"#,
        r#"<p style="display:none"><a href="https://a.example"><span style="font-size:30px">no</span></a></p>"#,
        r#"<span style="display:none"><div>no<p>no<span>no<br><b><p>no</p></b></span></p>no</div></span>"#,
    ] {
        assert_eq!(lines(&format!("{DATE}{hidden}<p>after</p>")), ["date", "after"], "{hidden}");
    }
    // What says how words look goes on after the paragraph it's in.
    assert_eq!(lines(&format!("{DATE}<p><b>one<p>two</b></p><p>three</p>")), ["date", "*one*", "*two*", "three"]);
}

/// Hostile: marks one in another around many parts, lists in lists with tables in them.
#[test]
fn marks_take_work_in_proportion() {
    let table = "<table border=1><tr><td>c</td></tr></table>";
    for html in [
        format!("{}{}{}", "<b><i><s>".repeat(80), format!("w{BOX}").repeat(2_000), "</s></i></b>".repeat(80)),
        format!("{}{table}{}", "<ul><li>x".repeat(120), "</li><li>y</li></ul>".repeat(120)),
        format!("<ol>{}</ol>", format!("<li>a{table}b</li><li>c</li>").repeat(3_000)),
        "<p><b><i><font color=red>x".repeat(6_000),
        format!("{DATE}{}", r#"<p style="display:none"><b>x<div>y"#.repeat(4_000)),
        format!("<div align=center>{}</div>", r#"<span style="display:inline-block;text-align:left"><i></i>"#.repeat(200).repeat(20)),
    ] {
        let _ = mailcraft_model::work::linear(html.len(), || html_layout(&html));
    }
}
