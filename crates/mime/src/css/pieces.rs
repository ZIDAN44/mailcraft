//! A style cut into its declarations: at each `;`, but for those in quotes, in brackets or in an
//! address (`content: ';'`, `url(data:image/png;base64,…)`). Every pass over a style cuts it here.

/// `style` cut at the `;`s between its declarations. One that opens quotes or a bracket it never
/// closes is cut at every `;` after them, as mail is written (`font-family: 'Arial; color: red`).
pub(crate) fn pieces(style: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(style);
    // Something is open to the end: nothing after it is looked into.
    // (Or nothing in it opens anything, as in most: at each `;`.)
    let mut left_open = !style.contains(OPENS);
    let last = last_comment_end(style);
    std::iter::from_fn(move || {
        let of = rest?;
        let end = match left_open {
            true => None,
            false => end(of, last.and_then(|l| l.checked_sub(style.len() - of.len()))).unwrap_or_else(|| {
                left_open = true;
                None
            }),
        };
        let end = if left_open { of.find(';') } else { end };
        let (piece, after) = end.map_or((of, None), |at| (of.get(..at).unwrap_or(""), of.get(at + 1..)));
        rest = after;
        Some(piece)
    })
}

/// What a `;` may be in, or be written by.
const OPENS: &[char] = &['\\', '\'', '"', '/', '(', '[', '{'];

/// Where the first declaration of `style` ends, when another follows; `None` if something in it is
/// never closed. `last`: where its last comment ends.
fn end(style: &str, last: Option<usize>) -> Option<Option<usize>> {
    match walk(style, true, last) {
        (at, open) if open.is_empty() => Some(at),
        _ => None,
    }
}

/// Where the last comment in `style` would end, looked for once for all of it: from each `/*` to
/// the end, for one that's never closed, 200 KB of `/*;` took two seconds.
fn last_comment_end(style: &str) -> Option<usize> {
    mailcraft_model::work::scanned(style, style.rfind("*/"))
}

/// `value` with what it leaves open closed, so that what's written after it is no part of it.
pub(super) fn closed(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.contains(['\'', '(', '[', '\\']) {
        return value.into();
    }
    match walk(value, false, last_comment_end(value)).1 {
        open if open.is_empty() => value.into(),
        open => format!("{value}{}", open.iter().rev().collect::<String>()).into(),
    }
}

/// Goes through `style`, to its first `;` outside quotes and brackets if it's to stop there: where
/// that is, and what would close what's open at the end, outermost first. `last`: where its last
/// comment ends ([`last_comment_end`]).
fn walk(style: &str, stops: bool, last: Option<usize>) -> (Option<usize>, Vec<char>) {
    let mut open: Vec<char> = Vec::new();
    let mut chars = style.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        // What closes the innermost.
        match (open.last().copied(), c) {
            (_, '\\') => {
                if chars.next().is_none() {
                    // (A letter after it: nothing to close is closed by it.)
                    open.push(' ');
                }
            }
            (Some(close), c) if c == close => {
                open.pop();
            }
            (Some('\'' | '"'), _) => {}
            (_, '\'' | '"') => open.push(c),
            // (One never closed is left as it is.)
            (_, '/') if last.is_some_and(|l| l >= at + 2) && style.get(at..at + 2) == Some("/*") => {
                let rest = style.get(at + 2..).unwrap_or("");
                if let Some(end) = mailcraft_model::work::scanned(rest, rest.find("*/")).map(|e| at + 2 + e + 1) {
                    while chars.next_if(|(i, _)| *i <= end).is_some() {}
                }
            }
            (_, '(') => {
                open.push(')');
                let named = at.checked_sub(3).and_then(|from| style.get(from..at)).is_some_and(|n| n.eq_ignore_ascii_case("url"));
                let address = style.get(at + 1..).unwrap_or("").trim_start();
                if named && !address.starts_with(['\'', '"']) {
                    // An address without quotes: to its bracket, whatever is in it.
                    while chars.next_if(|(_, c)| *c != ')').is_some() {}
                }
            }
            (_, '[') => open.push(']'),
            (_, '{') => open.push('}'),
            (None, ';') if stops => return (Some(at), open),
            _ => {}
        }
    }
    (None, open)
}

/// Where the address of the next `url(…)` in `css` from `from` on is, without the quotes and
/// spaces around it: up to its own quote where it has one (a `)` in it is part of it), else to the
/// `)`. `None` when there's none, or it's never ended.
pub(crate) fn url_in(css: &str, from: usize) -> Option<std::ops::Range<usize>> {
    const URL: &[u8] = b"url(";
    let rest = css.get(from..)?;
    let at = mailcraft_model::work::scanned(rest, rest.as_bytes().windows(URL.len()).position(|w| w.eq_ignore_ascii_case(URL)))?;
    let inner = rest.get(at + URL.len()..)?;
    let spaces = inner.len() - inner.trim_start().len();
    let inner = inner.get(spaces..)?;
    let quote = inner.chars().next().filter(|c| matches!(c, '"' | '\''));
    let start = usize::from(quote.is_some());
    let address = inner.get(start..)?;
    let long = mailcraft_model::work::scanned(address, address.find(quote.unwrap_or(')')))?;
    let start = from + at + URL.len() + spaces + start;
    Some(start..start + address.get(..long)?.trim_end().len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found in review: 200 KB of comments never closed took two seconds, the end of each looked
    /// for to the end of the style.
    #[test]
    fn comments_never_closed_are_looked_through_once() {
        for (one, cut) in [("/*;", 20_001), ("a:/*;", 20_001), ("/* */;", 20_001), ("a:b/*c;*/;", 20_001)] {
            let style = one.repeat(20_000);
            assert_eq!(mailcraft_model::work::linear(style.len(), || pieces(&style).count()), cut, "{one}");
            let html = format!("<b style=\"{style}\">x</b>");
            let raw = format!("Content-Type: text/html\r\n\r\n{html}");
            assert_eq!(mailcraft_model::work::linear(raw.len(), || crate::parse(raw.as_bytes())).unwrap().text.trim(), "**x**");
        }
        // One closed after others that are, or aren't.
        assert_eq!(pieces("a:/*;*/b;c:/*;d").collect::<Vec<_>>(), ["a:/*;*/b", "c:/*", "d"]);
    }

    #[test]
    fn a_style_is_cut_between_its_declarations() {
        for (style, cut) in [
            ("a:b;c:d", vec!["a:b", "c:d"]),
            ("a:b;", vec!["a:b", ""]),
            ("content:';';c:d", vec!["content:';'", "c:d"]),
            ("content:\"a\\\";b\";c:d", vec!["content:\"a\\\";b\"", "c:d"]),
            ("b:url(data:image/png;base64,AA);c:d", vec!["b:url(data:image/png;base64,AA)", "c:d"]),
            ("b:url( https://x/it's;1 );c:d", vec!["b:url( https://x/it's;1 )", "c:d"]),
            ("b:url(https://x/*/a.png);w:1px", vec!["b:url(https://x/*/a.png)", "w:1px"]),
            ("b:(;);d:[;];--x:{;};c:d", vec!["b:(;)", "d:[;]", "--x:{;}", "c:d"]),
            ("a:b/*;'*/;c:d", vec!["a:b/*;'*/", "c:d"]),
            ("a:);c:d", vec!["a:)", "c:d"]),
            // Never closed: as mail has them.
            ("font-family:'Arial;c:d;e:f", vec!["font-family:'Arial", "c:d", "e:f"]),
            ("a:b;b:url(x;c:d", vec!["a:b", "b:url(x", "c:d"]),
            ("a:b/*;c:d", vec!["a:b/*", "c:d"]),
        ] {
            assert_eq!(pieces(style).collect::<Vec<_>>(), cut, "{style}");
        }
        assert_eq!([closed("'Arial"), closed("url(x"), closed("f([a"), closed("'a'")], ["'Arial'", "url(x)", "f([a])", "'a'"]);
    }
}
