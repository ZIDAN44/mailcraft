//! A style cut into its declarations: at each `;`, but for those in quotes, in brackets or in an
//! address (`content: ';'`, `url(data:image/png;base64,…)`). Every pass over a style cuts it here.

/// `style` cut at the `;`s between its declarations. One that opens quotes or a bracket it never
/// closes is cut at every `;` after them, as mail is written (`font-family: 'Arial; color: red`).
pub(crate) fn pieces(style: &str) -> impl Iterator<Item = &str> {
    let mut rest = Some(style);
    // Something is open to the end: nothing after it is looked into.
    let mut left_open = false;
    std::iter::from_fn(move || {
        let of = rest?;
        let end = match left_open {
            true => None,
            false => end(of).unwrap_or_else(|| {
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

/// Where the first declaration of `style` ends, when another follows; `None` if something in it is
/// never closed.
fn end(style: &str) -> Option<Option<usize>> {
    match walk(style, true) {
        (at, open) if open.is_empty() => Some(at),
        _ => None,
    }
}

/// `value` with what it leaves open closed, so that what's written after it is no part of it.
pub(super) fn closed(value: &str) -> std::borrow::Cow<'_, str> {
    if !value.contains(['\'', '(', '[', '\\']) {
        return value.into();
    }
    match walk(value, false).1 {
        open if open.is_empty() => value.into(),
        open => format!("{value}{}", open.iter().rev().collect::<String>()).into(),
    }
}

/// Goes through `style`, to its first `;` outside quotes and brackets if it's to stop there: where
/// that is, and what would close what's open at the end, outermost first.
fn walk(style: &str, stops: bool) -> (Option<usize>, Vec<char>) {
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
            (_, '/') if style.get(at..at + 2) == Some("/*") => {
                // (One never closed is left as it is.)
                if let Some(end) = style.get(at + 2..).and_then(|r| r.find("*/")).map(|e| at + 2 + e + 1) {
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

#[cfg(test)]
mod tests {
    use super::*;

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
