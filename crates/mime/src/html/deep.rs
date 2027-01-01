//! HTML nested deeper than any mail is (tables left open one in another by the thousand, say):
//! read as its words and links, flat, rather than through the text converter and the layout,
//! whose time grows with each table nested (a megabyte took over ten minutes). Mail as written,
//! newsletters with a dozen tables one in another included, is nowhere near the limits.

use mailcraft_model::work::scanned;

use crate::css::past;

#[cfg(test)]
mod big;
mod built;
mod lists;
pub(crate) use lists::COPIED;
mod open;
mod reading;
mod selectors;
pub(crate) use built::built;
pub(crate) use selectors::without_slow_sheets;

/// Tables open one in another past which HTML is read flat.
const MAX_TABLES: usize = 48;
/// Boxes (`div`, `blockquote`) open one in another past which HTML is read flat.
const MAX_BOXES: usize = 2048;
/// The time gone through those open takes, in nanoseconds ([`open::Work`]), past which HTML is
/// read flat: a second's.
const MAX_THROUGH: usize = 1_000_000_000;

/// The tags of `html` in order ([`reading::pieces`]), without its comments: the one pass
/// [`too_deep`] and [`flattened`] make.
pub(super) fn tags(html: &str, mut each: impl FnMut(&str, bool, std::ops::Range<usize>) -> bool) {
    reading::pieces(html, |tag, at| tag.is_none_or(|t| each(t.name, t.end, at)));
}

/// Whether `html` nests tables, or boxes, past what any mail does, or leaves more open than can
/// be gone through at each of its tags.
pub(crate) fn too_deep(html: &str) -> bool {
    nests_too_deep(html) || leaves_too_many_open(html)
}

/// The most the tags in some of a message's HTML can take, were each left open.
#[derive(Default)]
struct Most {
    tags: usize,
    struck: usize,
}

impl Most {
    fn add(&mut self, html: &str) {
        let strikes = |w: &[u8]| matches!(w, [b'<', b's' | b'S', c] if !c.is_ascii_alphanumeric()) || w.eq_ignore_ascii_case(b"<de");
        self.tags += html.bytes().filter(|c| *c == b'<').count();
        self.struck += html.as_bytes().windows(3).filter(|w| strikes(w)).count();
    }

    fn past(&self, long: usize) -> bool {
        let again = (self.tags.saturating_mul(self.tags) / 2).saturating_mul(open::AGAIN);
        again.saturating_add(self.struck.saturating_mul(long).saturating_mul(open::STRUCK)) > MAX_THROUGH
    }
}

/// Whether what's text in `html` from its first drawing on (`<svg>`), or isn't, holds tags enough
/// to take long were it the other: in a drawing a `<style>` holds tags, a `<title/>` is ended and
/// `<![CDATA[` is text, and what's in one only the parser knows.
fn hides_too_many(html: &str) -> bool {
    let mut hidden = Most::default();
    let mut drawing = None;
    // Where the text of the tag before starts; how far what follows an ended one was added; and
    // those whose end tag comes no more.
    let (mut text, mut added, mut no_more) = (None, 0, Vec::new());
    reading::pieces(html, |tag, at| {
        let Some(tag) = tag else { return true };
        if let Some(from) = text.take() {
            hidden.add(html.get(from..at.start).unwrap_or(""));
        }
        if tag.drawn && drawing.is_none() {
            drawing = Some(at.start);
        }
        text = (tag.text && drawing.is_some()).then_some(at.end);
        if tag.ended && added <= at.end && !no_more.iter().any(|n: &String| n == tag.name) {
            let rest = html.get(at.end..).unwrap_or("");
            let closes = |i: usize| rest.as_bytes().get(i + 2..).is_some_and(|name| reading::is_name(name, tag.name));
            let found = rest.match_indices("</").map(|(i, _)| i).find(|i| closes(*i));
            match scanned(rest.as_bytes(), found) {
                Some(long) => {
                    hidden.add(rest.get(..long).unwrap_or(""));
                    added = at.end + long;
                }
                None => no_more.push(tag.name.to_string()),
            }
        }
        true
    });
    if let Some(from) = text {
        hidden.add(html.get(from..).unwrap_or(""));
    }
    for data in drawing.and_then(|d| html.get(d..)).unwrap_or("").split("<![CDATA[").skip(1) {
        hidden.add(data.split("]]>").next().unwrap_or(""));
    }
    hidden.past(html.len())
}

fn leaves_too_many_open(html: &str) -> bool {
    // Too few for that, were each left open: looked at no further.
    let mut most = Most::default();
    most.add(html);
    if !most.past(html.len()) {
        return false;
    }
    if hides_too_many(html) {
        return true;
    }
    let mut work = open::Work::default();
    let mut before = 0;
    tags(html, |name, end, at| {
        // (What's in a sheet or a script isn't.)
        let words = html.get(before..at.start).filter(|_| !(end && matches!(name, "style" | "script"))).unwrap_or("");
        work.text(words.len());
        if !words.trim_start().is_empty() {
            work.line();
        }
        before = at.end;
        work.tag(name, end, html.get(at).unwrap_or(""));
        !past(work.done, MAX_THROUGH)
    });
    work.text(html.len().saturating_sub(before));
    past(work.done, MAX_THROUGH)
}

fn nests_too_deep(html: &str) -> bool {
    // Too few to nest that deep: looked at no further.
    let lower = html.as_bytes();
    let count = |needle: &[u8]| lower.windows(needle.len()).filter(|w| w.eq_ignore_ascii_case(needle)).count();
    if count(b"<table") <= MAX_TABLES && count(b"<div") + count(b"<blockquote") <= MAX_BOXES {
        return false;
    }
    let (mut tables, mut boxes, mut deep) = (0usize, 0usize, false);
    tags(html, |name, end, _| {
        let depth = match name {
            "table" => &mut tables,
            "div" | "blockquote" => &mut boxes,
            _ => return true,
        };
        *depth = if end { depth.saturating_sub(1) } else { depth.saturating_add(1) };
        deep = tables > MAX_TABLES || boxes > MAX_BOXES;
        !deep
    });
    deep
}

/// The letters of a line that are enough to write words in.
const ENOUGH: usize = 40;

/// The letters of a line its mark takes, of each line in an element `name`.
fn marks(name: &str) -> usize {
    match name {
        "blockquote" | "ul" | "dd" => 2,
        "ol" => 3,
        _ => 0,
    }
}

/// Whether the quotes and lists of `html`, one in another, leave enough of a line of `width`
/// letters to write words in, in the text converter, which has each start its lines with a mark.
/// (A few letters were still left of it, and words came out in pieces.)
pub(crate) fn leaves_room(html: &str, width: usize) -> bool {
    let most = width.saturating_sub(ENOUGH);
    // Too few for that, were each left open: looked at no further.
    let starts = |w: &[u8]| ["<bl", "<ul", "<ol", "<dd"].iter().any(|m| w.eq_ignore_ascii_case(m.as_bytes()));
    if html.as_bytes().windows(3).filter(|w| starts(w)).count().saturating_mul(3) <= most {
        return true;
    }
    let mut taken = 0usize;
    tags(html, |name, end, _| {
        taken = if end { taken.saturating_sub(marks(name)) } else { taken.saturating_add(marks(name)) };
        taken <= most
    });
    taken <= most
}

/// `html` with nothing nested: each block's tags a line break, links, pictures and what marks
/// words (bold, italic…) as they were but in another of its kind, everything else left out but
/// its text. None of that is a tag: a `<` left beside what follows a tag left out made one.
pub(crate) fn flattened(html: &str) -> String {
    const KEPT: &[&str] = &["a", "img", "br", "head", "style", "title"];
    const BLOCKS: &[&str] =
        &["p", "div", "table", "tr", "li", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "pre", "hr", "dl", "dt", "dd", "center"];
    // Those that mark words: one in another of its kind says nothing more.
    const MARKS: &[&str] = &["b", "strong", "i", "em", "u", "s", "strike", "code"];
    // (Struck out, a long text takes as long as one nested too deep.)
    let strikes = html.len().saturating_mul(open::STRUCK) <= MAX_THROUGH;
    let mut open = [0usize; MARKS.len()];
    let mut out = String::with_capacity(html.len() / 2);
    let mut at = 0;
    // In a style sheet, or a script.
    let (mut sheet, mut script) = (false, false);
    let text = |out: &mut String, text: &str, sheet: bool, script: bool| {
        let mut parts = text.split('<').filter(|_| !script);
        out.push_str(parts.next().unwrap_or_default());
        for part in parts {
            out.push_str(if sheet { "<" } else { "&lt;" });
            out.push_str(part);
        }
    };
    reading::pieces(html, |tag, range| {
        text(&mut out, html.get(at..range.start).unwrap_or_default(), sheet, script);
        at = range.end;
        let Some(reading::Tag { name, end, text, ended, .. }) = tag else { return true };
        (sheet, script) = (name == "style" && text, name == "script" && text);
        // One ended in a drawing isn't ended out of it: it would take all that follows as its text.
        if ended || (!strikes && matches!(name, "s" | "strike")) {
            return true;
        }
        if let Some(open) = MARKS.iter().position(|m| *m == name).and_then(|i| open.get_mut(i)) {
            let had = *open;
            *open = if end { had.saturating_sub(1) } else { had.saturating_add(1) };
            if (had == 0 && !end) || (had == 1 && end) {
                out.push_str(html.get(range.clone()).unwrap_or_default());
            }
        } else if KEPT.contains(&name) {
            out.push_str(html.get(range.clone()).unwrap_or_default());
        } else if BLOCKS.contains(&name) {
            out.push_str("<br>");
        } else if matches!(name, "td" | "th") {
            out.push(' ');
        }
        true
    });
    text(&mut out, html.get(at..).unwrap_or_default(), sheet, script);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found in review: words in two hundred quotes or lists, one in another, were in neither the
    /// message's text nor an AI agent's, and nothing said so: the text converter had no room left
    /// for them. Nor were those of a table that wide, and deeper the window had none either.
    #[test]
    fn words_nested_past_the_width_of_a_line_are_read() {
        let deep = |open: &str, close: &str, n: usize| format!("{}The words{}", open.repeat(n), close.repeat(n));
        for n in [100, 150, 194, 198, 200, 990, 1_000, 2_000] {
            for html in [
                deep("<blockquote>", "</blockquote>", n),
                deep("<blockquote><div>", "", n / 2),
                deep("<ul>", "</ul>", n),
                deep("<ol><li>", "</li></ol>", n),
                deep("<dl><dd>", "</dd></dl>", n),
                format!("<table><tr>{}<td>The words</td></tr></table>", "<td>a</td>".repeat(n + 10)),
            ] {
                let html = format!("<p>Dear <a href=\"https://x.example/a\">Ana</a></p><p style=display:none>Unseen</p>{html}");
                let raw = format!("Content-Type: text/html\r\n\r\n{html}");
                let (all, (_, seen)) = (crate::parse(raw.as_bytes()).unwrap(), crate::parse_seen(raw.as_bytes()).unwrap());
                let rich: String = all.rich.iter().flatten().map(|s| s.text.as_str()).collect();
                let start = crate::capped(&html, 160);
                for text in [&all.text, &rich, &seen.text, &crate::html::html_to_words(&html), &crate::search_text(raw.as_bytes())] {
                    assert!(text.contains("Dear") && text.contains("The words"), "{n} {start}: {text:?}");
                }
                assert!((seen.hidden_words, seen.text.contains("Unseen"), seen.not_shown) == (1, false, false), "{n} {start}");
            }
        }
    }

    /// A megabyte of tables left open one in another, each with a box and a link.
    fn tables_left_open() -> String {
        let unit = r#"<table><tr><td><div><a href="https://x.example/a">link</a>"#;
        unit.repeat(1_000_000 / unit.len())
    }

    /// A megabyte of `<` with no name after it, or of `<a` in a `style` left open, after enough
    /// tables to be looked through.
    fn stray_angle_brackets() -> impl Iterator<Item = String> {
        let tables = "<table></table>".repeat(MAX_TABLES + 1);
        ["<".repeat(1 << 20), "< ".repeat(1 << 19), format!("<style>{}", "<a ".repeat(1 << 18)), "<\"".repeat(1 << 19)]
            .into_iter()
            .map(move |junk| format!("{tables}{junk}"))
    }

    /// How long those take: `cargo test --release -p mailcraft-mime --lib how_long_deep_html_takes -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement: run in release"]
    fn how_long_deep_html_takes() {
        let raw = format!("Content-Type: text/html\r\n\r\n{}", tables_left_open());
        let started = std::time::Instant::now();
        let _ = crate::parse(raw.as_bytes());
        println!("MEASURE a megabyte of tables left open: {} ms", started.elapsed().as_millis());
        for html in stray_angle_brackets() {
            let started = std::time::Instant::now();
            let _ = (too_deep(&html), flattened(&html));
            println!("MEASURE a megabyte of {:?}: {} ms", &html[735..745], started.elapsed().as_millis());
        }
    }

    /// Found in review: tables left open one in another (a cell, a box, a link, again and
    /// again) took seconds to read at 64 KB, and over ten minutes at a megabyte, in the text
    /// converter and the layout. Read flat, they take no time, their words and links kept; mail
    /// that nests as mail does is read as before.
    #[test]
    fn tables_left_open_by_the_thousand_are_read_flat_and_quick() {
        let html = tables_left_open();
        assert!(too_deep(&html));
        // The work counted: the bytes looked through, held in proportion to the message.
        let raw = format!("Content-Type: text/html\r\n\r\n{html}");
        let p = mailcraft_model::work::linear(raw.len(), || crate::parse(raw.as_bytes())).unwrap();
        assert!(p.text.contains("link") && p.text.contains("https://x.example/a"), "{:?}", &p.text[..p.text.len().min(200)]);
        assert!(p.rich.iter().flatten().any(|s| s.link.as_deref() == Some("https://x.example/a")));
        // As mail nests: as before.
        let nested = format!("{}<p>Deep</p>{}", "<table><tr><td>".repeat(MAX_TABLES), "</td></tr></table>".repeat(MAX_TABLES));
        assert!(!too_deep(&nested));
        assert!(!too_deep(&"<div>".repeat(MAX_BOXES)));
        assert!(too_deep(&"<div>".repeat(MAX_BOXES + 1)));
        // Tags in a comment, a style sheet or a script, or a `>` in a value, nest nothing.
        let quiet = format!("<!--{}--><style>{}</style><a title=\"{}\">x</a>", "<table>".repeat(100), "<table>".repeat(100), "<table>".repeat(100));
        assert!(!too_deep(&quiet));
    }

    /// Found in review: tables one in another that the limits didn't count, and the text converter
    /// read: a small message of them took minutes. Each is written here as few times as is too
    /// many, and is read flat, its words kept.
    #[test]
    fn no_table_is_hidden_from_the_limits() {
        let table = "<table><tr><td>a<td>link";
        let n = MAX_TABLES + 2;
        let after = |start: &str| format!("{start}{}", table.repeat(n));
        let each = |html: &str| html.repeat(n);
        for html in [
            after("<!-->"),
            after("<!-- --!>"),
            after("<title-x>"),
            after("<textarea><!--</textarea>"),
            each(&format!("{table}</table-x>")),
            each(&format!("{table}<! </table>")),
            each(&format!("{table}<xmp></table></xmp>")),
            each(&format!("{table}<template></table></template>")),
            each("<table><tr><td>a<td>link<<tfoot></tfoot>table><tr><td>a<td>link</table>"),
            each("<<sup>table</sup>><tr><td>a<td>link"),
            each("<ta\u{E000}ble><tr><td>a<td>link"),
            format!("{}{}", "<table>".repeat(n), each("<<x>table><<x>tr><<x>td>a<<x>td>link")),
        ] {
            let raw = format!("Content-Type: text/html; charset=utf-8\r\n\r\n{html}");
            let read = crate::parse(raw.as_bytes()).unwrap();
            let rich: String = read.rich.iter().flatten().map(|s| s.text.as_str()).collect();
            assert!(rich.contains("link") && read.text.contains("link"), "{html}");
            assert!(!rich.contains('│'), "{html}: {rich}");
        }
        // As many, each after the other, are tables.
        let rich = crate::html::html_to_rich(&each("<table><tr><td>a<td>link</table>"));
        assert!(rich.iter().flatten().any(|s| s.text.contains('│')));
    }

    /// Nor what says how words look, where only the parser knows what's text and what's tags.
    #[test]
    fn no_look_is_hidden_from_the_limits() {
        let looks = "<s style=\"color:red\">x".repeat(3_000);
        for start in ["<!-->", "<svg><style>", "<svg><title>", "<math><style>", "<svg><![CDATA[>"] {
            assert!(too_deep(&format!("{start}{looks}")), "{start}");
        }
        // Ended where its end isn't read: it goes on.
        let goes_on = |within: &str| (0..6_000).map(|i| format!("<b id={i}>{}", within.replace("END", "</b>"))).collect::<String>();
        for within in
            ["<select>END</select>", "<svg><desc>END</desc></svg>", "<svg><foreignObject>END</foreignObject></svg>", "<math><mi>END</mi></math>"]
        {
            assert!(too_deep(&goes_on(within)), "{within}");
        }
        assert!(too_deep(&format!("<svg><p>{}", goes_on("<style/></stylex>END</style>"))));
        assert!(!too_deep(&goes_on("<select><option>a</select>END")) && !too_deep(&goes_on("<svg><desc>a</desc></svg>END")));
        for apart in ["object", "template", "marquee", "applet"] {
            assert!(too_deep(&format!("<s style=\"color:red\">x<{apart}></s></{apart}>").repeat(3_000)), "{apart}");
        }
        // A drawing, a sheet and a script as mail has them.
        let mail = "<svg><title>A</title><path/></svg><p>Words</p>".repeat(1_000);
        assert!(!too_deep(&format!("<style>a>b{{}}</style><script>if (a<b) x('<p>')</script><!--[if mso]><![CDATA[ x ]]><![endif]-->{mail}")));
        // Code in a text box or a sheet's pictures, however much of it, is no tag.
        for (open, close) in [("textarea", "textarea"), ("script", "script"), ("style", "style"), ("xmp", "xmp")] {
            assert!(!too_deep(&format!("<{open}>{}</{close}>{mail}", "<s>x<div>".repeat(2_000))), "{open}");
        }
    }

    /// Found in review: what's text in a page and ended in a drawing (`<title/>`) took all after it
    /// with it when the message was read flat; and one read flat was held against the limits again,
    /// and had no formatting.
    #[test]
    fn what_is_read_flat_is_all_there() {
        let all = |html: &str| {
            let read = crate::parse(format!("Content-Type: text/html\r\n\r\n{html}").as_bytes()).unwrap();
            let rich: String = read.rich.iter().flatten().map(|s| s.text.as_str()).collect();
            (read.text, rich)
        };
        let deep = "<table><tr><td>a".repeat(MAX_TABLES + 2);
        // (One that isn't deep too.)
        for ended in ["title", "style", "script", "textarea"] {
            let html = format!("<p>One</p><svg><{ended}/><path/></svg><table><tr><td>The<td>last words</table>");
            let read = crate::parse_seen(format!("Content-Type: text/html\r\n\r\n{html}").as_bytes()).unwrap();
            assert!(read.1.text.contains("last words") && all(&html).1.contains("last words"), "{ended}");
        }
        for ended in ["title", "style", "script", "textarea"] {
            for html in [format!("<svg><{ended}/></svg>{deep}<p>The last words"), format!("{deep}<svg><{ended} a=\"b\"/></svg><p>The last words")] {
                let (text, rich) = all(&html);
                assert!(text.contains("The last words") && rich.contains("The last words"), "{ended}: {text:?} {rich:?}");
            }
        }
        let long = "some words ".repeat(40_000);
        for html in
            [format!("<p><s>{long}<p>The last words"), format!("<style>{}</style>{deep}<p>The last words", "a{background:url('<svg>')}".repeat(600))]
        {
            let (text, rich) = all(&html);
            assert!(text.contains("The last words") && rich.contains("The last words"), "{}", crate::capped(&html, 40));
        }
    }

    /// Found in review: `<` with no name after it, and `<a` inside a `style` left open, were
    /// each read to the end of the message, a megabyte of them for minutes.
    /// Found in review: 900 sections of a digest, each a `<div>` left open, lost all their looks,
    /// though reading them takes no time; and so did 2,000 lines of a log.
    #[test]
    fn what_takes_no_time_left_open_keeps_its_looks() {
        for (one, n) in [
            ("<div style=\"padding:8px\"><h3><a href=\"x\">One</a></h3><p style=\"color:#555\">Its words</p>", 1_200),
            ("<span style=\"color:#008000\">12:00 a line<br>", 3_000),
            ("<p><font color=red size=2>Ana:</font> a line", 5_000),
        ] {
            let html = one.repeat(n);
            assert!(!too_deep(&html), "{one}");
            let raw = format!("Content-Type: text/html\r\n\r\n{html}<table><tr><td>a</td><td>b</td></tr></table>");
            let read = crate::parse(raw.as_bytes()).unwrap();
            let coloured = read.rich.iter().flatten().filter(|s| s.color.is_some()).count();
            assert!(coloured >= n, "{one}: {coloured}");
        }
        // Struck out, as a few words are, or a long list.
        for html in [format!("<p><s>{}", "some words ".repeat(5_000)), "<li><s>One</s> two".repeat(5_000), "<p><s>One".repeat(100)] {
            assert!(!too_deep(&html));
        }
        // What does take long is still read flat: found in review, `<s>` a thousand times in 32 KB
        // took a second, and in 100 KB half a minute, a mark on every letter for each.
        assert!(too_deep(&"<s style=\"color:red\">x".repeat(3_000)));
        assert!(too_deep(&format!("{}{}", "<del>".repeat(300), "some words ".repeat(5_000))));
        assert!(too_deep(&(0..2_000).map(|i| format!("<p><b class=c{i}>x")).collect::<String>()));
    }

    /// Found in review: replies one in another, each in a colour never ended, took as long as their
    /// number cubed: 430 KB of them two seconds, and 900 KB twenty-five.
    #[test]
    fn replies_in_colours_left_open_are_read_in_time() {
        let replies = |open: &str, n: usize, lines: usize| {
            let line = "<div>On Monday someone wrote a line, with some words in it to be read:</div>\n".repeat(lines);
            (0..n).map(|i| format!("{}{line}", open.replace("{}", &format!("{:02x}", i % 256)))).collect::<String>()
        };
        for open in
            ["<blockquote><font color=\"#0000{}\">", "<blockquote style=\"color:#0000{}\">", "<ul><li><span style=\"color:#0000{}\">", "<dl><dd><b>"]
        {
            assert!(too_deep(&replies(open, 450, 12)), "{open}");
            // As deep as mail goes, or with nothing said of how it looks, it keeps its place.
            assert!(!too_deep(&replies(open, 100, 12)), "{open}");
        }
        assert!(!too_deep(&replies("<blockquote>", 450, 12)));
        // A colour that's ended is none for the lines after it.
        assert!(!too_deep(&replies("<blockquote><font color=red>Ana:</font>", 450, 12)));
    }

    #[test]
    fn a_megabyte_of_stray_angle_brackets_is_read_once() {
        // The work counted: the bytes looked through, held in proportion to the message.
        for html in stray_angle_brackets() {
            mailcraft_model::work::linear(html.len(), || {
                assert!(!too_deep(&html));
                let _ = flattened(&html);
            });
        }
        // What the tags are is as before.
        let mut seen = Vec::new();
        tags("<p>a < b <i>c</i><style>x<y</style><script>if (a</b>) {}</script><b>", |name, end, _| {
            seen.push(format!("{}{name}", if end { "/" } else { "" }));
            true
        });
        assert_eq!(seen, ["p", "i", "/i", "style", "/style", "script", "/script", "b"]);
    }

    #[test]
    fn flat_html_keeps_words_links_and_lines() {
        let flat =
            flattened(r#"<table><tr><td>One<td><b>Two</b></tr><tr><td><a href="h">Three</a></table><!-- <p>no --><script>if (a<b) x()</script>"#);
        assert_eq!(flat, r#"<br><br> One <b>Two</b><br><br> <a href="h">Three</a><br>"#);
        // What's text stays text.
        assert_eq!(
            flattened("<<x>table><<!-- -->td>1 < 2<textarea><b></textarea><style>a<b</style>"),
            "&lt;table>&lt;td>1 &lt; 2&lt;b><style>a<b</style>"
        );
    }
}
