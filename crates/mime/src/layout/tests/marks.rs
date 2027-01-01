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
    assert_eq!(lines(&format!("{DATE}<blockquote>a {BOX} b</blockquote>")), ["date", "> a", "boxed", "> b"]);
    // With a table in it: one of words one under another has them, one with columns its own look.
    let quote = |t: &str| format!("{DATE}<blockquote>a<table border=1><tr>{t}</tr></table>b</blockquote>");
    assert_eq!(lines(&quote("<td>c</td>")), ["date", "> a", "> c", "> b"]);
    assert_eq!(lines(&quote("<td>c</td><td>d</td>")), ["date", "> a", "c", "d", "> b"]);
    // A message forwarded whole in a quote keeps its header and its button, with no `>` in them.
    let button = r#"<a style="display:inline-block;background:#06c;color:#fff;padding:9px" href="https://l.example/">Go</a>"#;
    for centred in ["", ";text-align:center"] {
        let header = format!(r#"<div style="background:#036;color:#fff;padding:20px{centred}">Header</div>"#);
        let mail = format!(r#"<blockquote type="cite">{header}<p>Text</p><div style="a:b{centred}">{button}</div><p>End</p></blockquote>"#);
        assert_eq!(lines(&mail), ["Header", "> Text", "Go", "> End"], "{mail}");
    }
    let table = format!(r#"<blockquote type="cite"><table width="100%"><tr><td>Hello</td></tr><tr><td>{button}</td></tr></table></blockquote>"#);
    assert_eq!(lines(&table), ["Hello", "Go"]);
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
    // Its own numbers, and items in what only groups them or says how they look.
    let own = format!("{DATE}<ol reversed start=9><li>a{table}</li><li>b</li><li value=3>c</li></ol>");
    assert_eq!(lines(&own), ["date", "9. a", "c", "8. b", "3. c"]);
    for (open, close, one) in [("<b>", "</b>", "1. *One*"), ("<section>", "</section>", "1. One")] {
        let list = format!("{DATE}<ol>{open}<li>One</li>{close}<li>Two{table}</li></ol>");
        assert_eq!(lines(&list), ["date", one, "2. Two", "c"]);
    }
    // The number of an item that starts with a table is beside its first words, as in a browser.
    let first = format!("{DATE}<ol><li>{}<p>q</p></li><li>b</li></ol>", "<table border=1><tr><td>c</td><td>d<p>e</td></tr></table>");
    assert_eq!(lines(&first), ["date", "1. c", "d", "e", "q", "2. b"]);
    // A number is read as a browser reads one.
    let odd = format!("{DATE}<ol start='4x'><li>a{table}</li><li value='9.5'>b</li><li value=3 hidden>no</li><li>c</li></ol>");
    assert_eq!(lines(&odd), ["date", "4. a", "c", "9.  b", "10. c"]);
    // What holds too much to be written again around each item keeps its words.
    let long = format!("{DATE}<ol><b style='{}'>{}</b><li>{table}</li></ol>", "color:red;".repeat(1_000), "<li>item</li>".repeat(300));
    assert_eq!(lines(&long).iter().filter(|l| l.contains("item")).count(), 300);
    // A sentence in no item is one line.
    let loose = format!("{DATE}<ol><li>One{table}</li>Hello <i>dear</i> world.<li>Two</li></ol>");
    assert_eq!(lines(&loose), ["date", "1. One", "c", "Hello dear world.", "2. Two"]);
}

/// Any lists, tables and boxes one in another, some of it hidden, show what isn't, each word once
/// and in order. (A hidden table straight in a list was read for ever: the app would have closed.)
#[test]
fn no_list_with_a_table_loses_a_word() {
    for hidden in
        ["<table hidden><tr><td>b</table>", "<li hidden><table><tr><td>b</table></li>", "<div style='display:none'><table><tr><td>b</table></div>"]
    {
        let list = |tag: &str| lines(&format!("{DATE}<{tag}><li>a</li>{hidden}<li>c</li></{tag}>"));
        assert_eq!(list("ul"), ["date", "• a", "• c"], "{hidden}");
        assert_eq!(list("ol"), ["date", "1. a", "2. c"], "{hidden}");
    }
    struct Any(u64, usize, Vec<String>);
    impl Any {
        fn n(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            (self.0 >> 33) % n
        }
        fn parts(&mut self, depth: usize, hidden: bool) -> String {
            (0..=self.n(3)).map(|_| self.part(depth, hidden)).collect()
        }
        fn part(&mut self, depth: usize, hidden: bool) -> String {
            let kind = if depth == 0 { 9 } else { self.n(10) };
            let hides = kind < 8 && self.n(8) == 0;
            let (own, hidden) = (if hides { [" hidden", " style='display:none'"][usize::from(self.n(2) == 0)] } else { "" }, hidden || hides);
            match kind {
                0..=3 => {
                    let tag = ["ul", "ol", "ol reversed"][self.n(3) as usize];
                    let kids: String =
                        (0..=self.n(3)).map(|_| if self.n(3) > 0 { self.item(depth - 1, hidden) } else { self.part(depth - 1, hidden) }).collect();
                    format!("<{tag}{own}>{kids}</{}>", &tag[..2])
                }
                4 | 5 => format!("<table border=1{own}><tr><td>{}</td></tr></table>", self.parts(depth - 1, hidden)),
                6 => format!("<div{own}>{}</div>", self.parts(depth - 1, hidden)),
                7 => format!("<section style='background:#eee'><b{own}>{}</b></section>", self.part(0, hidden)),
                _ => {
                    self.1 += 1;
                    let word = format!("w{}", self.1);
                    if !hidden {
                        self.2.push(word.clone());
                    }
                    format!("{word} ")
                }
            }
        }
        fn item(&mut self, depth: usize, hidden: bool) -> String {
            let hides = self.n(8) == 0;
            let own = ["", " value=7", " hidden"][if hides { 2 } else { usize::from(self.n(5) == 0) }];
            format!("<li{own}>{}</li>", self.parts(depth, hidden || hides))
        }
    }
    let mut any = Any(5, 0, Vec::new());
    for _ in 0..3_000 {
        (any.1, any.2) = (0, Vec::new());
        let html = format!("{DATE}{}", any.parts(5, false));
        let all = mailcraft_model::work::linear(html.len() + 2_000, || lines(&html)).join(" ");
        let seen: Vec<&str> = all.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| w.starts_with('w')).collect();
        assert_eq!(seen, any.2, "{html}");
    }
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
        // Hidden in a hidden paragraph: what goes on after it is hidden still, and what ends it or
        // holds its own isn't shown with it.
        r#"<p style="display:none"><b style="display:none">x<div>no</div></b></p>"#,
        r#"<p style="display:none"><font style="display:none">x<div>no</div></font></p>"#,
        r#"<p style="display:none"><b hidden>x<div>no</div></b></p>"#,
        r#"<p style="display:none"><aside style="display:none">no</aside></p>"#,
        r#"<p style="display:none"><address style="display:none">no</address></p>"#,
        r#"<p style="display:none"><button>no</button></p>"#,
        r#"<p style="display:none"><object>no</object></p>"#,
    ] {
        assert_eq!(lines(&format!("{DATE}{hidden}<p>after</p>")), ["date", "after"], "{hidden}");
    }
    // What hides a paragraph from outside ends with its own end, though the paragraph was ended by
    // a box: left open, it hid the rest of the message.
    for hidden in [
        r#"<span style="display:none">no<p>no<div>no</div></span>"#,
        r#"<font hidden><p>no<table><tr><td>no</td></tr></table></font>"#,
        r#"<span style="display:none"><p>no<ul><li>no</li></ul></span>"#,
        // (One open around a box only as it's read here ends nothing in it.)
        r#"<p><dl><dd hidden>no<div>no</div></dd></dl></p>"#,
        r#"<p><dd hidden><p></p>no</dd></p>"#,
        r#"<p><section style="display:none"><p>no<p>no</section></p>"#,
        r#"<tr><center hidden>no<div>no</tr>no</div></center>"#,
        r#"<ul><li style="display:none">no<dt>no<li>no</ul>"#,
        r#"<ul><li style="display:none">no<ol>no</li><div>no</div></ol></li></ul>"#,
        // (A row, or a cell, outside a table is no tag to a browser.)
        r#"<center><tr><div style="display:none">no<tr>no<td>no</div></tr></center>"#,
        r#"<p><ol><li style="display:none">no<div>no<p>no</div></li></ol></p>"#,
    ] {
        assert_eq!(lines(&format!("{DATE}{hidden}<p>after</p>")), ["date", "after"], "{hidden}");
    }
    assert_eq!(lines(&format!("{DATE}<marquee hidden>seen</marquee><p>after</p>")), ["date", "seen", "after"]);
    assert_eq!(
        lines(&format!(r#"{DATE}<tr style="display:none"><td>one</td><tr><td hidden>two</td></tr><p>after</p>"#)),
        ["date", "onetwo", "after"]
    );
    // A button ends the one before it, hidden or not.
    assert_eq!(lines(&format!("{DATE}<button hidden>no<button>seen</button></button><p>after</p>")), ["date", "seen", "after"]);
    assert_eq!(lines(&format!(r#"{DATE}<p>a<span hidden>no<div>seen</div></span></p>"#)), ["date", "a", "seen"]);
    // (`hidden` is the browser's own style: the sender's takes its place.)
    assert_eq!(lines(&format!(r#"{DATE}<div hidden>no</div><div hidden style="display:block">seen</div>"#)), ["date", "seen"]);
    // What says how words look goes on after the paragraph it's in.
    assert_eq!(lines(&format!("{DATE}<p><b>one<p>two</b></p><p>three</p>")), ["date", "*one*", "*two*", "three"]);
}

/// A centred header keeps the room in it, and its line.
#[test]
fn a_centred_box_keeps_its_room() {
    for (open, close) in [("", ""), ("<blockquote>", "</blockquote>")] {
        let html = format!(r#"{open}<div style="background:#036;padding:20px;border:1px solid red;text-align:center">Spring</div><p>x</p>{close}"#);
        let all = html_layout(&html);
        let Some(Block::Table(t)) = all.first() else { panic!("{all:?}") };
        let cell = &t.rows[0][0];
        assert_eq!((cell.padding, cell.borders.iter().flatten().count()), (Some([20; 4]), 4), "{html}");
    }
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
        format!("{DATE}<ol><b style='{}'>{}</b><li>{table}</li></ol>", "color:red;".repeat(6_000), "<li>a</li>".repeat(6_000)),
        format!("{DATE}<p><span style='{}'>{}", "color:red;".repeat(6_000), "<div>x".repeat(6_000)),
        format!("<div align=center>{}</div>", r#"<span style="display:inline-block;text-align:left"><i></i>"#.repeat(200).repeat(20)),
        format!(
            "{}{}<div style='background:#eee'>z</div>{}",
            "<blockquote>".repeat(45),
            "<div>a<span>b</span></div>".repeat(3_000),
            "</blockquote>".repeat(45)
        ),
    ] {
        let _ = mailcraft_model::work::linear(html.len(), || html_layout(&html));
    }
}
