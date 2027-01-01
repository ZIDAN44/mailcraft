//! Big plain mail, made up: what the limits on a message's work are held against. A table out of
//! Excel, a long digest, a log, replies one in another, a long list, a long letter and a
//! newsletter: each as programs write it, and with the end tags of one kind left out.

/// What Excel writes of the style of all cells, and of those formatted.
const EXCEL: &str = r#"<style>
tr {mso-height-source:auto;}
col {mso-width-source:auto;}
br {mso-data-placement:same-cell;}
.style0 {mso-number-format:General; text-align:general; vertical-align:bottom; white-space:nowrap; mso-rotate:0; mso-background-source:auto; mso-pattern:auto; color:black; font-size:11.0pt; font-weight:400; font-style:normal; text-decoration:none; font-family:Calibri, sans-serif; mso-font-charset:0; border:none; mso-protection:locked visible; mso-style-name:Normal; mso-style-id:0;}
td {mso-style-parent:style0; padding-top:1px; padding-right:1px; padding-left:1px; mso-ignore:padding; color:black; font-size:11.0pt; font-weight:400; font-style:normal; text-decoration:none; font-family:Calibri, sans-serif; mso-font-charset:0; mso-number-format:General; text-align:general; vertical-align:bottom; border:none; mso-background-source:auto; mso-pattern:auto; mso-protection:locked visible; white-space:nowrap; mso-rotate:0;}
.xl65 {mso-style-parent:style0; color:red; font-weight:700; border:.5pt solid windowtext; background:yellow; mso-pattern:black none;}
.xl66 {mso-style-parent:style0; mso-number-format:"Short Date"; border:.5pt solid windowtext;}
</style>"#;
/// A newsletter's, with classes, elements in elements and a phone's.
const LETTER: &str = "<style>body{margin:0;background:#f4f4f4}table,td{border-collapse:collapse;mso-table-lspace:0pt}\
    .item{padding:12px;background:#ffffff;border-bottom:1px solid #dddddd}.item .title{color:#c00000;font-size:18px;font-weight:bold}\
    div.item > p{margin:0 0 8px;color:#555555;line-height:20px}.small{font-size:11px;color:#888888}a{color:#0066cc}\
    @media only screen and (max-width:480px){.item{padding:4px!important}.wide{display:none!important}}</style>";
const COLOURS: [&str; 5] = ["#c00000", "blue", "#008000", "#800080", "#ff6600"];

/// One message: what it is, and its HTML.
pub(crate) type Message = (String, String);

/// `html` without the end tags of `left_out`.
fn without_ends(html: &str, left_out: &str) -> String {
    if left_out.is_empty() { html.to_string() } else { html.replace(&format!("</{left_out}>"), "") }
}

fn lines(n: usize, of: impl Fn(usize) -> String) -> String {
    (0..n).map(of).collect()
}

fn excel(rows: usize) -> String {
    let cell = |r: usize, c: usize| format!("<td class=xl{} height=20 style='height:15.0pt;border-left:none'>r{r}c{c}</td>", 65 + c % 2);
    let row = |r: usize| format!("<tr height=20 style='height:15.0pt'>{}</tr>", lines(10, |c| cell(r, c)));
    format!("{EXCEL}<table border=0 cellpadding=0 cellspacing=0 width=640 style='border-collapse:collapse'>{}</table>", lines(rows, row))
}

fn digest(items: usize) -> String {
    let item = |i: usize| {
        format!(
            "<div class=item style=\"padding:8px\"><h3 class=title><a href=\"https://news.example/{i}\">Item {i}</a></h3>\
             <p style=\"color:#555555\"><span style=\"font-size:13px\">Some words of item {i}, a line or two of them.</span></p>\
             <p><font color=\"#888888\" size=2>By someone</font> <a href=\"https://news.example/{i}/more\">Read more</a></p></div>"
        )
    };
    format!("{LETTER}{}", lines(items, item))
}

/// A log or a chat: a line each, coloured by a `span` or a `font`.
fn log(n: usize) -> String {
    let line = |i: usize| {
        let colour = COLOURS[i % COLOURS.len()];
        format!(
            "<span style=\"color:{colour}\">12:{:02} line {i} of the log</span><br><font color={colour} size=2>and what came of it</font><br>",
            i % 60
        )
    };
    lines(n, line)
}

fn replies(deep: usize) -> String {
    let start = |i: usize| {
        format!(
            "<div dir=\"ltr\"><p>Reply {i}, a few words of it.</p><p class=MsoNormal><span style=\"color:#1f497d;font-family:Calibri\">And a line more</span></p></div><br>\
             <div class=\"gmail_quote\"><div class=\"gmail_attr\">On Mon, 1 Jan 2026 at 10:00, Ana &lt;ana@studio.example&gt; wrote:<br></div>\
             <blockquote style=\"margin:0 0 0 .8ex;border-left:1px solid #cccccc;padding-left:1ex\">"
        )
    };
    format!("{}<p>The first message.</p>{}", lines(deep, start), "</blockquote></div>".repeat(deep))
}

fn list(n: usize) -> String {
    let item = |i: usize| {
        let inner = if i.is_multiple_of(10) { "<ul><li>One more</li><li><b>And another</b></li></ul>" } else { "" };
        format!("<li style=\"color:{}\"><span style=\"font-size:14px\">Thing {i}</span> of the list{inner}</li>", COLOURS[i % COLOURS.len()])
    };
    format!("{LETTER}<ol>{}</ol>", lines(n, item))
}

/// A long letter as Word writes one.
fn letter(n: usize) -> String {
    let part = |i: usize| {
        format!(
            "<p class=MsoNormal style='margin-bottom:8pt'><b><span lang=EN-GB style='font-size:12.0pt;color:#1F497D'>Part {i}.</span></b>\
             <span lang=EN-GB style='font-family:\"Calibri\",sans-serif'> Words of this part of the letter, <i>some of them</i> slanted.<o:p></o:p></span></p>"
        )
    };
    format!(
        "<style>p.MsoNormal, li.MsoNormal{{margin:0cm;font-size:11.0pt;font-family:\"Calibri\",sans-serif}}</style><div class=WordSection1>{}</div>",
        lines(n, part)
    )
}

/// A newsletter's products, each a table in a table.
fn newsletter(n: usize) -> String {
    let product = |i: usize| {
        format!(
            "<table width=\"100%\" cellpadding=0 cellspacing=0 role=presentation><tr><td class=item><table width=\"100%\"><tr>\
             <td width=\"30%\"><img src=\"https://news.example/{i}.png\" width=120 height=80 alt=\"Thing {i}\"></td>\
             <td class=small><p class=title>Thing {i}</p><span style=\"color:#333333\">Its words</span></td></tr></table></td></tr></table>"
        )
    };
    format!("{LETTER}{}", lines(n, product))
}

/// Those in all, of `n` pieces, or replies `deep` one in another: each with something after it
/// that shows whether it was still read as HTML, and words it hides.
pub(crate) fn messages(n: usize, deep: usize) -> Vec<Message> {
    let mut made: Vec<Message> = Vec::new();
    let mut add = |kind: &str, n: usize, left_out: &[&str], html: String| {
        for ends in [""].iter().chain(left_out) {
            let hidden = "words nobody sees ".repeat(20);
            let end = "<table border=1><tr><td style=\"background:#ffff00\">Total</td><td>12</td></tr></table><p style=\"color:#c00000\"><b>The end</b></p>";
            let what = format!("{kind} {n}{}", if ends.is_empty() { String::new() } else { format!(", no </{ends}>") });
            made.push((
                what,
                format!("<html><head></head><body>{}{end}<div style=\"display:none\">{hidden}</div></body></html>", without_ends(&html, ends)),
            ));
        }
    };
    add("excel", n, &["td", "tr"], excel(n));
    add("digest", n, &["p", "div", "span", "font", "h3", "a"], digest(n));
    add("log", n, &["span", "font"], log(n));
    add("list", n, &["li", "span", "ul"], list(n));
    add("letter", n, &["p", "span", "i", "b"], letter(n));
    add("newsletter", n / 2, &["td", "p", "span", "tr"], newsletter(n / 2));
    add("replies", deep, &["p", "div", "span", "blockquote"], replies(deep));
    made
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::limits;

    /// Found in review: the limits took the colours of a table of 700 rows out of Excel, and of
    /// all that followed 900 items that each left a `<div>` open. All that's read of a big plain
    /// message is as it is without them.
    #[test]
    fn big_plain_mail_is_read_as_without_limits() {
        let all = messages(2_000, 200);
        let next = std::sync::atomic::AtomicUsize::new(0);
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get().min(8));
        std::thread::scope(|s| {
            for _ in 0..threads {
                s.spawn(|| {
                    while let Some((what, html)) = all.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        let raw = format!("Subject: x\r\nContent-Type: text/html; charset=utf-8\r\n\r\n{html}");
                        let read = || format!("{:?}{:?}", crate::parse(raw.as_bytes()), crate::parse_seen(raw.as_bytes()));
                        let (limited, reached) = limits::reached(read);
                        // (Where none was reached, it's read the same. Not shown: megabytes.)
                        assert!(!reached || limited == limits::without(read), "{what}, {} KB, reads otherwise than without limits", raw.len() / 1024);
                    }
                });
            }
        });
    }
}
