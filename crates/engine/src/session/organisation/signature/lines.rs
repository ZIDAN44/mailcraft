//! An HTML signature's lines: one whose details are all missing goes, as a text one's does (issue
//! #245: a shared mailbox with no title or phone had empty lines in their place). A line is what's
//! between two breaks, or a paragraph's, a table row's or a list item's own, tags with it.

/// A piece of the template: a tag (its name, lower-case; `/` first for an end), or text.
struct Piece {
    text: String,
    tag: Option<String>,
    asked: bool,
    given: bool,
    gone: bool,
}

/// Tags that end one line and begin another.
const BLOCKS: [&str; 20] =
    ["br", "p", "div", "tr", "li", "table", "tbody", "thead", "tfoot", "ul", "ol", "h1", "h2", "h3", "h4", "h5", "h6", "blockquote", "hr", "body"];
/// Tags with no end of their own that show something: gone with their line (a phone's picture).
const SHOWN: [&str; 1] = ["img"];

/// `template` filled by `put` (a piece of it to its filled text, whether a detail was asked for,
/// and whether one was given), without the lines that asked for details and got none.
pub(super) fn fill_html(template: &str, put: impl Fn(&str) -> (String, bool, bool)) -> String {
    let mut pieces: Vec<Piece> = split(template)
        .into_iter()
        .map(|(s, tag)| {
            let (text, asked, given) = put(s);
            Piece { text, tag, asked, given, gone: false }
        })
        .collect();
    let is_break = |p: &Piece| p.tag.as_deref().is_some_and(|t| BLOCKS.contains(&t.trim_start_matches('/')));
    let mut from = 0;
    while from <= pieces.len() {
        let to = pieces.iter().skip(from).position(is_break).map_or(pieces.len(), |n| from.saturating_add(n));
        let line = pieces.get(from..to).unwrap_or_default();
        if line.iter().any(|p| p.asked) && !line.iter().any(|p| p.given) {
            drop_line(&mut pieces, from, to);
        }
        from = to.saturating_add(1);
    }
    pieces.into_iter().filter(|p| !p.gone).map(|p| p.text).collect()
}

/// The line `from..to` out: its words and pictures, and the break or the block that was its own.
fn drop_line(pieces: &mut [Piece], from: usize, to: usize) {
    let name = |p: Option<&Piece>| p.and_then(|p| p.tag.clone()).unwrap_or_default();
    let before = from.checked_sub(1);
    let (opened, closed) = (name(before.and_then(|b| pieces.get(b))), name(pieces.get(to)));
    // A block with nothing else in it, whole.
    let block = !opened.is_empty() && !opened.starts_with('/') && closed.strip_prefix('/') == Some(opened.as_str());
    let line = pieces.get_mut(from..to).unwrap_or_default();
    let whole = block && balanced(line);
    // Of a line that goes on in other cells of its table's row, what's in the cells that asked:
    // a logo or words in the one beside them stay.
    let (mut first, mut last) = (true, true);
    if whole {
        line.iter_mut().for_each(|p| p.gone = true);
    } else {
        let cells = line.split_mut(|p| p.tag.as_deref().is_some_and(|t| ["td", "th"].contains(&t.trim_start_matches('/')))).enumerate();
        for (n, cell) in cells {
            let asked = cell.iter().any(|p| p.asked);
            // Tags stay: one may close what another line opened.
            cell.iter_mut().filter(|_| asked).for_each(|p| p.gone = p.tag.as_deref().is_none_or(|t| SHOWN.contains(&t)));
            if n == 0 {
                first = asked;
            }
            last = asked;
        }
    }
    let mut take = |at: usize| {
        if let Some(p) = pieces.get_mut(at) {
            p.gone = true;
        }
    };
    if whole {
        before.into_iter().chain([to]).for_each(take);
    } else if closed == "br" && last {
        take(to);
    } else if opened == "br"
        && first
        && let Some(b) = before
    {
        take(b);
    }
}

/// Whether every tag in `line` that opens closes there.
fn balanced(line: &[Piece]) -> bool {
    let mut open: Vec<&str> = Vec::new();
    for t in line.iter().filter_map(|p| p.tag.as_deref()) {
        match t.strip_prefix('/') {
            Some(end) if open.pop() != Some(end) => return false,
            Some(_) => {}
            None if SHOWN.contains(&t) || ["wbr", "col", "!"].contains(&t) => {}
            None => open.push(t),
        }
    }
    open.is_empty()
}

/// The template's tags and the text between them, in order. A comment is a tag named `!`; a `<`
/// that begins no tag is text, and so is everything from a tag that never ends (each `<` after it
/// would be looked at to the end again).
fn split(s: &str) -> Vec<(&str, Option<String>)> {
    let mut out = Vec::new();
    let (mut text, mut at) = (0, 0);
    while let Some(open) = s.get(at..).and_then(|r| r.find('<')).map(|n| at.saturating_add(n)) {
        let rest = s.get(open..).unwrap_or_default();
        let Some((len, name)) = tag(rest) else {
            if rest.get(1..).is_some_and(|r| r.starts_with(|c: char| c.is_ascii_alphabetic() || c == '!' || c == '/')) {
                break;
            }
            at = open.saturating_add(1);
            continue;
        };
        if text < open {
            out.push((s.get(text..open).unwrap_or_default(), None));
        }
        let end = open.saturating_add(len);
        out.push((s.get(open..end).unwrap_or_default(), Some(name)));
        (text, at) = (end, end);
    }
    if text < s.len() {
        out.push((s.get(text..).unwrap_or_default(), None));
    }
    out
}

/// The tag `s` begins with: its length and its name.
fn tag(s: &str) -> Option<(usize, String)> {
    if let Some(comment) = s.strip_prefix("<!--") {
        return Some((comment.find("-->")?.saturating_add(7), "!".into()));
    }
    let inner = s.strip_prefix('<')?;
    if inner.starts_with('!') {
        return Some((s.find('>')?.saturating_add(1), "!".into()));
    }
    let (slash, word) = inner.strip_prefix('/').map_or(("", inner), |w| ("/", w));
    if !word.starts_with(|c: char| c.is_ascii_alphabetic()) {
        return None;
    }
    let name: String = word.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let mut quote = None;
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (None, '>') => return Some((i.saturating_add(1), format!("{slash}{}", name.to_ascii_lowercase()))),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if q == c => quote = None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::super::fill;

    fn filled(template: &str) -> String {
        let values = [("name", "Zoe"), ("email", "zoe@x.example")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        fill(template, &values, true)
    }

    #[test]
    fn a_line_whose_details_are_all_missing_goes() {
        for (template, left) in [
            // A paragraph, a line between breaks, the last line, the first.
            ("<p>{name}</p><p>{title}</p><p>Bye</p>", "<p>Zoe</p><p>Bye</p>"),
            ("<p>{name}<br>Phone {phone}<br/>Contoso</p>", "<p>Zoe<br>Contoso</p>"),
            ("<p>{name}<br>{title}, {department}</p>", "<p>Zoe</p>"),
            ("<p>{title}<BR>{name}</p>", "<p>Zoe</p>"),
            // One of two given stays, and so does a line that asks for nothing.
            ("<div>{name}, {title}</div><div>&nbsp;</div>", "<div>Zoe, </div><div>&nbsp;</div>"),
            // Marks inside it go with it; a mark round several lines stays whole.
            ("<div><b>{title}</b> <img src=\"cid:a>b\"></div>{name}", "Zoe"),
            ("<b>{name}<br>{title}</b> only", "<b>Zoe</b>"),
            ("<b>{name}<br>{title}</b><br>end", "<b>Zoe<br></b>end"),
            // A row of a table is a line, whatever its cells.
            ("<table><tr><td>Phone</td><td>{phone}</td></tr><tr><td>{name}</td></tr></table>", "<table><tr><td>Zoe</td></tr></table>"),
            // A cell beside it keeps what it has, and its own breaks.
            (
                "<table><tr><td><img src=\"cid:logo\">Contoso</td><td>{title}<br>{name}</td></tr></table>",
                "<table><tr><td><img src=\"cid:logo\">Contoso</td><td>Zoe</td></tr></table>",
            ),
            ("<tr><td>{title}</td><td>Fixed<br>{name}</td></tr>", "<tr><td></td><td>Fixed<br>Zoe</td></tr>"),
            ("<tr><td>{name}<br>Fixed</td><td>{title}</td></tr>", "<tr><td>Zoe<br>Fixed</td><td></td></tr>"),
            // A detail in a link's address counts.
            (
                "<p><a href=\"mailto:{email}\">Write</a></p><p><a href=\"tel:{phone}\">Call</a></p>",
                "<p><a href=\"mailto:zoe@x.example\">Write</a></p>",
            ),
            // Not tags, and a comment.
            ("1 < 2 {name} <3<!-- <p>{title} --><p>{nonsense}</p>", "1 < 2 Zoe <3<!-- <p> --><p>{nonsense}</p>"),
        ] {
            assert_eq!(filled(template), left, "{template}");
        }
    }

    /// Whatever a profile holds is only text: cut anywhere, it's filled without a panic.
    #[test]
    fn a_broken_template_is_harmless() {
        let whole = "<table><tr><td>é {phone}</td></tr><!-- {title} --></p><p x='>{title}'>{name}<br></b>";
        for (n, _) in whole.char_indices() {
            let _ = (filled(&whole[..n]), filled(&whole[n..]));
        }
        assert_eq!(filled(&"<".repeat(5000)), "<".repeat(5000));
        // Tags that never end, as long as a profile may be: read once, not each to the end.
        for bit in ["<a", "<a '", "<!--", "</b"] {
            let long = bit.repeat((64 << 10) / bit.len());
            let started = std::time::Instant::now();
            assert_eq!(filled(&long), long);
            assert!(started.elapsed().as_secs() < 2, "{bit}: {:?}", started.elapsed());
        }
    }
}
