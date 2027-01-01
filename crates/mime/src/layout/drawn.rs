//! Words a message shows that the text converter has no place for: a table's `<caption>`, and
//! those in a drawing (`<svg>`'s `<text>`). They were in neither the window nor its text, nor in
//! what an AI agent reads (issue #255). Put where they're read, once the message's rules are in
//! its elements' styles: a caption as a row over its table's columns, a drawing's words after it.

use super::*;

/// Whether `lower`, a message's HTML in lower case, has any.
pub(super) fn has_undrawn(lower: &str) -> bool {
    lower.contains("<caption") || (lower.contains("<svg") && (lower.contains("<text") || lower.contains("<foreignobject")))
}

/// Puts them where they're read, in `n`; whether there were any.
pub(super) fn drawn(n: &mut Node, depth: usize) -> bool {
    if depth > MAX_OPEN + 2 {
        return false;
    }
    let mut any = false;
    if n.tag == "table" {
        any |= caption(n);
    }
    for k in &mut n.kids {
        if let Kid::El(e) = k {
            if e.tag == "svg" {
                any |= words(e);
            } else {
                any |= drawn(e, depth + 1);
            }
        }
    }
    any
}

/// The first caption of `table` as its first row, or its last (`caption-side: bottom`).
fn caption(table: &mut Node) -> bool {
    let Some(at) = table.kids.iter().position(|k| matches!(k, Kid::El(e) if e.tag == "caption")) else { return false };
    let Kid::El(mut c) = table.kids.remove(at) else { return false };
    let below = c.style("caption-side").is_some_and(|s| s == "bottom") || c.attr("align").is_some_and(|a| a.eq_ignore_ascii_case("bottom"));
    let across = columns(table, 0).max(1);
    c.tag = "td".into();
    c.attrs.retain(|(k, _)| !matches!(k.as_str(), "colspan" | "rowspan" | "nowrap") && (k != "align" || !below));
    if c.attr("align").is_none() && c.style("text-align").is_none() {
        c.attrs.push(("align".into(), "center".into()));
    }
    if across > 1 {
        c.attrs.push(("colspan".into(), across.to_string()));
    }
    // (It's outside the table's own borders.)
    if c.styles_as_written("border").is_empty() {
        let own = c.attr("style").unwrap_or("").trim_end_matches([';', ' ']).to_string();
        let style = if own.is_empty() { "border: 0".to_string() } else { format!("border: 0; {own}") };
        c.attrs.retain(|(k, _)| k != "style");
        c.attrs.push(("style".into(), style));
    }
    // (What it cuts off is told by its own size: it doesn't grow to it, as a cell does.)
    if c.attr("style").is_some_and(|s| s.to_ascii_lowercase().contains("overflow")) {
        c.attrs.push(("caption".into(), String::new()));
    }
    c.styles = Default::default();
    let row = Kid::El(Node { tag: "tr".into(), kids: vec![Kid::El(c)], ..Default::default() });
    let at = if below { table.kids.len() } else { at };
    table.kids.insert(at.min(table.kids.len()), row);
    true
}

/// The most cells across in a row of `table`, its own.
fn columns(table: &Node, depth: usize) -> usize {
    if depth > 2 {
        return 0;
    }
    let of = |row: &Node| -> usize {
        let each = row.kids.iter().filter_map(|k| if let Kid::El(e) = k { Some(e) } else { None });
        let span = |c: &Node| c.attr("colspan").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(1).clamp(1, 100);
        each.filter(|e| matches!(e.tag.as_str(), "td" | "th")).map(span).sum()
    };
    let each = table.kids.iter().filter_map(|k| if let Kid::El(e) = k { Some(e) } else { None });
    let rows = each.map(|e| match e.tag.as_str() {
        "tr" => of(e),
        "tbody" | "thead" | "tfoot" => columns(e, depth + 1),
        _ => 0,
    });
    rows.max().unwrap_or(0).min(1_000)
}

/// The words of a drawing after it, each text of it apart: the drawing and they in an element that
/// looks as it does.
fn words(svg: &mut Node) -> bool {
    let mut found = Vec::new();
    texts(svg, &mut found, 0);
    if found.is_empty() {
        return false;
    }
    let attrs = svg.attrs.clone();
    let drawing = std::mem::take(svg);
    // (`text` isn't an element of HTML's: read as any other, for its words.)
    *svg = Node { tag: "text".into(), attrs, crossed: drawing.crossed, ..Default::default() };
    svg.kids.push(Kid::El(drawing));
    for t in found {
        svg.kids.push(Kid::Text(" ".into()));
        svg.kids.push(Kid::El(t));
    }
    svg.kids.push(Kid::Text(" ".into()));
    true
}

/// The texts under `n`, taken out of it, in order: not those only kept to be drawn elsewhere.
fn texts(n: &mut Node, found: &mut Vec<Node>, depth: usize) {
    if depth > MAX_OPEN {
        return;
    }
    for k in std::mem::take(&mut n.kids) {
        match k {
            Kid::El(mut e) if matches!(e.tag.as_str(), "text" | "foreignobject") => {
                e.tag = "text".into();
                found.push(e);
            }
            Kid::El(mut e) => {
                if !matches!(e.tag.as_str(), "defs" | "symbol" | "clippath" | "mask" | "pattern" | "marker" | "style" | "script") {
                    texts(&mut e, found, depth + 1);
                }
                n.kids.push(Kid::El(e));
            }
            k => n.kids.push(k),
        }
    }
}
