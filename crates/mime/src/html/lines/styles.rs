//! Elements' styles as the text converter needs them. It uses ten properties, and reads every
//! element's whole style for them, a character at a time: half the time a table out of Excel took
//! to open, whose twenty thousand cells have the same thirty declarations each. The others are left
//! out before, once for all the elements of one style.

use std::borrow::Cow;
use std::collections::HashMap;

use crate::html::{Refs, decode_refs, escaped};

/// What the converter uses of a style; its rules for the rest are none.
const USED: &[&str] =
    &["background", "background-color", "color", "content", "display", "height", "max-height", "overflow", "overflow-y", "white-space", "x-syntax"];
/// Styles shorter than this are as quick to read as to look at.
const SHORT: usize = 40;
/// Elements whose text isn't tags, that [`deep::tags`](crate::html::deep) goes into.
const TEXT: &[&str] = &["xmp", "plaintext", "iframe", "noembed", "noframes"];

/// Comments never closed in one style or sheet that the converter may look for the end of.
const NEVER_CLOSED: usize = 16;

/// `html` with the declarations the converter reads and uses nothing of left out of its styles,
/// and no more comments in them than it's quick at.
pub(in crate::html) fn styles_used(html: &str) -> Cow<'_, str> {
    if !(html.contains("style=\"") || html.contains("/*")) {
        return Cow::Borrowed(html);
    }
    let mut known: HashMap<(bool, &str), Option<String>> = HashMap::new();
    let (mut out, mut last) = (String::new(), 0);
    let mut write = |at: std::ops::Range<usize>, what: &str| {
        out.push_str(html.get(last..at.start).unwrap_or(""));
        out.push_str(what);
        last = at.end;
    };
    let mut whole = true;
    let mut sheet = None;
    crate::html::deep::tags(html, |name, end, at| {
        whole = !TEXT.contains(&name);
        let tag = html.get(at.clone()).unwrap_or("");
        if name == "style" {
            if let Some(from) = sheet.replace(at.end).filter(|_| end)
                && let Some(read) = html.get(from..at.start).and_then(comments_apart)
            {
                write(from..at.start, &read);
            }
        } else if whole && !end && tag.len() > SHORT && tag.ends_with('>') {
            for a in crate::html::attributes(tag).1 {
                let style = a.name == "style";
                if (style || matches!(a.name.as_str(), "color" | "bgcolor"))
                    && a.value.len() > SHORT
                    && let Some(written) = tag.get(a.value.clone())
                    && let Some(used) = known.entry((style, written)).or_insert_with(|| used(written, style))
                {
                    let quote = usize::from(a.quoted);
                    write(at.start + a.value.start - quote..at.start + a.value.end + quote, &format!("\"{used}\""));
                }
            }
        }
        whole
    });
    if last == 0 || !whole {
        return Cow::Borrowed(html);
    }
    out.push_str(html.get(last..).unwrap_or(""));
    Cow::Owned(out)
}

/// What's `written` in an attribute, a `style` or a colour, without what isn't used; `None` to
/// leave it as it is.
fn used(written: &str, style: bool) -> Option<String> {
    let text = decode_refs(written, Refs::Value);
    if let Some(apart) = comments_apart(&text) {
        return Some(escaped(&apart));
    }
    // (Space first, and the converter reads none of it.)
    if !style || text.contains('&') || text.starts_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let mut left_out = false;
    let kept: Vec<&str> = crate::css::pieces(&text)
        .filter(|d| {
            let passed = passed_over(d.trim_start());
            left_out |= passed;
            !passed
        })
        .collect();
    left_out.then(|| escaped(kept.join(";").trim_start()))
}

/// `css` with the comments in it that are never closed no longer such, when they're many: the
/// converter looks for the end of each to the end of it (400 KB of `a:/*;` took it nine seconds),
/// and reads their `/` and `*` one after the other then, a space between them or not.
fn comments_apart(css: &str) -> Option<String> {
    let closed = css.rfind("*/").map_or(0, |e| e + 2);
    let (before, after) = css.split_at_checked(closed)?;
    (after.matches("/*").nth(NEVER_CLOSED).is_some()).then(|| format!("{before}{}", after.replace("/*", "/ *")))
}

/// Whether the converter reads the declaration `d` to its end and uses nothing of it. It reads a
/// style up to the first declaration it can't make out, so one it may stop at stays.
fn passed_over(d: &str) -> bool {
    let Some((name, value)) = d.split_once(':') else { return false };
    let word = name.strip_prefix('-').unwrap_or(name);
    let named = word.starts_with(|c: char| c.is_ascii_alphabetic()) && word.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
    if !named || USED.iter().any(|u| u.eq_ignore_ascii_case(name)) || value.trim().is_empty() || value.ends_with(|c: char| c.is_whitespace()) {
        return false;
    }
    let mut quote = None;
    let mut open = 0usize;
    for c in value.chars() {
        match (quote, c) {
            (_, '\\' | '\n' | '\r' | '\u{c}') => return false,
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => open += 1,
            (None, ')') if open > 0 => open -= 1,
            (None, ' ' | ',' | '.' | '%' | '#' | '-' | '!') => {}
            (None, c) if c.is_ascii_alphanumeric() => {}
            _ => return false,
        }
    }
    quote.is_none() && open == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colour the converter gives a word with that style, and whether it shows it.
    fn read(html: &str) -> String {
        let lines = html2text::config::rich().use_doc_css().lines_from_read(html.as_bytes(), 400).unwrap();
        format!("{lines:?}")
    }

    #[test]
    fn what_the_converter_uses_nothing_of_is_left_out() {
        let long = "font-family:Calibri, sans-serif;mso-number-format:&quot;Short Date&quot;;color:red;vertical-align:bottom;display:inline";
        let html = format!("<p>a<b class=x style=\"{long}\">b</b><i style=\"{long}\">c</i></p>");
        assert_eq!(styles_used(&html), "<p>a<b class=x style=\"color:red;display:inline\">b</b><i style=\"color:red;display:inline\">c</i></p>");
        // Nothing to leave out, short, unquoted, or no tag: as it is.
        for same in [
            "<b style=\"color:red;display:inline;background-color:#ffffff\">x</b>".to_string(),
            "<b style=\"margin:0\">x</b>".to_string(),
            format!("<!-- <b style=\"{long}\"> -->"),
            format!("<style><b style=\"{long}\"></style>"),
            format!("<xmp><b style=\"{long}\"></xmp>"),
            format!("<b style=\"{long}"),
        ] {
            assert_eq!(styles_used(&same), same);
        }
    }

    /// Found in review: comments never closed, thousands of them in one style, a sheet or a
    /// colour, each looked through to its end.
    #[test]
    fn comments_never_closed_read_as_before_and_quick() {
        for one in ["/*;", "a:/*;", "a:/* b;", "a/*:b;"] {
            let many = format!("a:b/* c */;color:#010203;{}color:#040506", one.repeat(40));
            for html in [
                format!("<p>a <font color=\"red{many}\">b</font></p>"),
                format!("<p>a <b style=\"{many}\">b</b></p>"),
                format!("<p>a <b style='{many}'>b</b></p>"),
                format!("<style>b{{{many}}} b{{color:#070809}}</style><p>a <b>b</b></p>"),
            ] {
                let short = styles_used(&html);
                assert!(short != html && short.matches("/*").count() <= 1, "{short}");
                assert_eq!(read(&short), read(&html), "{html}");
            }
        }
    }

    /// The converter reads a style up to the first declaration it can't make out: whatever is in
    /// one, what comes after it is read, or not, as before.
    #[test]
    fn a_style_reads_the_same_without_what_isnt_used() {
        let names = ["margin", "mso-x", "-webkit-box", "--own", "1x", "a b", "", " font", "Color", "x_y", "-", "b\u{e9}"];
        let values = [
            "1px",
            "1.5pt solid #aabbcc",
            ".5em",
            "5.",
            "-1px -.5px",
            "+3",
            "1.2.3",
            "\"Short Date\"",
            "'it",
            "'a;b'",
            "url(x)",
            "url(a/b)",
            "f(g(1), 2)",
            "f(",
            ")",
            "[a]",
            "{b}",
            "\\;",
            "a!important",
            "a ! important",
            "!",
            "#",
            "#-",
            "--",
            "-->",
            "<!--",
            "a:b",
            "@x",
            "1e5",
            "99999999999999999999",
            "%",
            ",",
            "",
            " ",
            "x ",
            "/* c */ 1",
            "/*",
            "\u{e9}",
            "a\nb",
            "progid:x.y(z=1)",
            "calc(1px + 2px)",
            "0",
            "1x-y",
            "&amp;x",
        ];
        let after = "padding-left:0.0001pt;margin-top:12px;color:#010203";
        let mut left_out = 0;
        for name in names {
            for value in values {
                for style in [
                    format!("{name}:{value};{after}"),
                    format!("margin:0;{name}:{value};{after};"),
                    format!("color:#090909;{name}: {value} ;{after}"),
                ] {
                    let html = format!("<p>a <b style=\"{}\">b</b> c</p>", style.replace('"', "&quot;"));
                    let short = styles_used(&html);
                    left_out += usize::from(short != html);
                    assert_eq!(read(&short), read(&html), "{style:?}: {short}");
                }
            }
        }
        assert!(left_out > 400, "{left_out}");
    }
}
