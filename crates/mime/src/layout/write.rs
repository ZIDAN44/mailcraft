//! A laid-out message written out as HTML again: its tables, rows and cells with their widths,
//! heights, colours, pictures behind them, lines, room and alignment, and the boxes placed over
//! cells, around text the caller writes (the original under a reply, its cells edited in place, as
//! it goes out). [`super::read_back`] has the same layout from it.

use super::*;
use crate::css::hex;
use crate::html::escaped;

/// `blocks` as HTML, the `n`th block of text ([`text_blocks`]' order) as `text(n)` writes it.
pub fn to_html(blocks: &[Block], text: &mut dyn FnMut(usize) -> String) -> String {
    written(&frame(blocks, 0), text, true)
}

/// A table of one's own ([`crate::tables`]) as HTML: its cells' content at their top with the same
/// room around it, and one line between two.
pub(crate) fn table_html(blocks: &[Block], text: &mut dyn FnMut(usize) -> String) -> String {
    written(blocks, text, false)
}

fn written(blocks: &[Block], text: &mut dyn FnMut(usize) -> String, whole: bool) -> String {
    let (mut out, mut n) = (String::new(), 0usize);
    Writer { text, n: &mut n, out: &mut out, whole, within: Align::Left }.blocks(blocks, 0);
    out
}

/// `blocks` without their text, as they're written: what nothing says in HTML said otherwise, the
/// room beside a box as that inside a table around it.
pub(super) fn frame(blocks: &[Block], depth: usize) -> Vec<Block> {
    if depth > MAX_DEPTH * 2 {
        return Vec::new();
    }
    let room = |beside: [u16; 2]| Some([0, beside[0], 0, beside[1]]);
    let around = |inner: Table, cell: Cell| Table { rows: vec![vec![Cell { blocks: vec![Block::Table(inner)], ..cell }]], ..Default::default() };
    // (One with the mark that stands for a text in it would be taken for one.)
    let address = |a: &Option<String>| a.as_deref().map(|a| crate::html::marks::without(a, |c| c == crate::html::marks::EDITED).into_owned());
    let mut out = Vec::with_capacity(blocks.len());
    for b in blocks {
        let Block::Table(t) = b else {
            out.push(Block::Text(Vec::new()));
            continue;
        };
        // (Each table around one is a level more: none where they would be too many.)
        let wraps = depth < MAX_DEPTH;
        let centred = t.align == Align::Center;
        let margins = matches!(t.width, Some(Width::Percent(_))) && !centred;
        let wrap = wraps && !margins && t.beside != [0, 0];
        let depth = depth + usize::from(wrap);
        let count = t.rows.len();
        let mut rows = Vec::with_capacity(count);
        for (i, row) in t.rows.iter().enumerate() {
            let left = u16::try_from(count - i).unwrap_or(u16::MAX);
            let cell = |c: &Cell| {
                let wrap = wraps && c.beside != [0, 0];
                let depth = depth + 1 + usize::from(wrap);
                let overlays = c.overlays.iter().map(|o| Overlay {
                    x: o.x,
                    y: o.y,
                    from_right: o.from_right,
                    from_bottom: o.from_bottom,
                    width: o.width,
                    background: o.background,
                    blocks: frame(&o.blocks, depth),
                });
                let (span, spans) = (c.span.max(1), c.rows.clamp(1, left));
                let framed = Cell {
                    blocks: frame(&c.blocks, depth),
                    overlays: overlays.collect(),
                    width: c.width,
                    background: c.background,
                    align: c.align,
                    span,
                    rows: spans,
                    background_image: address(&c.background_image),
                    padding: c.padding,
                    valign: c.valign,
                    height: c.height,
                    radius: c.radius,
                    borders: c.borders,
                    beside: [0, 0],
                };
                if !wrap {
                    return framed;
                }
                let width = c.width.map(|w| match w {
                    Width::Px(px) => Width::Px(px.saturating_add(u32::from(c.beside[0]) + u32::from(c.beside[1]))),
                    share => share,
                });
                // (Its table's room inside, which the table around it has none of.)
                let padding = framed.padding.or(t.padding.map(|p| [p; 4]));
                let inner = Table { rows: vec![vec![Cell { span: 1, rows: 1, width: None, padding, ..framed }]], ..Default::default() };
                Cell { blocks: vec![Block::Table(inner)], width, span, rows: spans, padding: room(c.beside), valign: c.valign, ..Default::default() }
            };
            rows.push(row.iter().map(cell).collect());
        }
        let framed = Table {
            rows,
            width: t.width,
            align: t.align,
            background: t.background,
            background_image: address(&t.background_image),
            spacing: t.spacing.filter(|s| *s > 0),
            padding: t.padding.filter(|p| *p > 0),
            fit: t.fit && t.width.is_none(),
            radius: t.radius,
            border: t.border,
            beside: if margins { t.beside } else { [0, 0] },
        };
        out.push(Block::Table(if wrap { around(framed, Cell { span: 1, rows: 1, padding: room(t.beside), ..Default::default() }) } else { framed }));
    }
    out
}

fn width(w: Option<Width>) -> String {
    match w {
        Some(Width::Px(px)) => format!(" width=\"{px}\""),
        Some(Width::Percent(pc)) => format!(" width=\"{pc}%\""),
        None => String::new(),
    }
}

fn align(a: Align) -> &'static str {
    match a {
        Align::Left => "",
        Align::Center => " align=\"center\"",
        Align::Right => " align=\"right\"",
    }
}

struct Writer<'a> {
    text: &'a mut dyn FnMut(usize) -> String,
    n: &'a mut usize,
    out: &'a mut String,
    /// All the layout says ([`to_html`]), not a table of one's own ([`table_html`]).
    whole: bool,
    /// How the cell around lines up what's in it.
    within: Align,
}

impl Writer<'_> {
    fn blocks(&mut self, blocks: &[Block], depth: usize) {
        if depth > MAX_DEPTH * 2 {
            return;
        }
        for b in blocks {
            match b {
                Block::Text(_) => {
                    let text = (self.text)(*self.n);
                    self.out.push_str(&text);
                    *self.n += 1;
                }
                Block::Table(t) => self.table(t, depth),
            }
        }
    }

    fn table(&mut self, t: &Table, depth: usize) {
        // One's own is written with one line between two cells, as it's read again; an original
        // where it has no room between them nor a line on both sides there: the one around the
        // table is drawn beside its cells' otherwise.
        let shared = super::collapse::shared_lines(&t.rows);
        let once = || t.rows.iter().flatten().map(|c| &c.borders).eq(shared.iter().flatten());
        let mut style = Vec::new();
        if !self.whole || (t.spacing.is_none() && t.radius.is_none() && once()) {
            style.push("border-collapse:collapse".to_string());
        }
        if self.whole && t.width.is_none() && !t.fit {
            // A box with no width of its own fills its room; a table is as wide as what it holds.
            style.push("width:100%".to_string());
        }
        if t.align == Align::Center {
            style.push("margin:0 auto".to_string());
        } else if self.whole && t.beside != [0, 0] {
            style.push(format!("margin:0 {}px 0 {}px", t.beside[0], t.beside[1]));
        }
        style.extend(t.border.as_ref().map(|l| format!("border:{}px solid {}", l.width, hex(l.color))));
        style.extend(t.radius.filter(|_| self.whole).map(|r| format!("border-radius:{r}px")));
        let room = |r: Option<u16>| r.filter(|_| self.whole).unwrap_or(0);
        self.out.push_str(&format!(
            "<table cellpadding=\"{}\" cellspacing=\"{}\" border=\"0\"{}{}{}{}{}>",
            room(t.padding),
            room(t.spacing),
            width(t.width),
            align(t.align),
            t.background.map(|c| format!(" bgcolor=\"{}\"", hex(c))).unwrap_or_default(),
            t.background_image.as_deref().map(|s| format!(" background=\"{}\"", escaped(s))).unwrap_or_default(),
            if style.is_empty() { String::new() } else { format!(" style=\"{}\"", style.join(";")) },
        ));
        for (i, row) in t.rows.iter().enumerate() {
            self.out.push_str("<tr>");
            for (j, c) in row.iter().enumerate() {
                let lines = shared.get(i).and_then(|r| r.get(j)).filter(|_| !self.whole).unwrap_or(&c.borders);
                self.cell(c, lines, depth);
            }
            self.out.push_str("</tr>");
        }
        self.out.push_str("</table>");
    }

    fn cell(&mut self, c: &Cell, borders: &[Option<Line>; 4], depth: usize) {
        let mut span = if c.span > 1 { format!(" colspan=\"{}\"", c.span) } else { String::new() };
        if c.rows > 1 {
            span.push_str(&format!(" rowspan=\"{}\"", c.rows));
        }
        let valign = match c.valign {
            VAlign::Middle if self.whole => "middle",
            VAlign::Bottom if self.whole => "bottom",
            _ => "top",
        };
        // Its room inside and the lines along its sides, as it has them (a table pasted from
        // Excel, issue #268, keeps its cells' lines).
        let mut style = Vec::new();
        match c.padding {
            None if self.whole => {}
            None => style.push("padding:6px".to_string()),
            Some([t, r, b, l]) if t == r && r == b && b == l => style.push(format!("padding:{t}px")),
            Some([t, r, b, l]) => style.push(format!("padding:{t}px {r}px {b}px {l}px")),
        }
        for (side, l) in ["top", "right", "bottom", "left"].iter().zip(borders) {
            style.extend(l.as_ref().map(|l| format!("border-{side}:{}px solid {}", l.width, hex(l.color))));
        }
        style.extend(c.radius.map(|r| format!("border-radius:{r}px")));
        self.out.push_str(&format!(
            "<td valign=\"{valign}\"{}{}{span}{}{}{}{}>",
            width(c.width),
            c.height.filter(|_| self.whole).map(|h| format!(" height=\"{h}\"")).unwrap_or_default(),
            c.background.map(|c| format!(" bgcolor=\"{}\"", hex(c))).unwrap_or_default(),
            if self.whole && c.align == Align::Left && self.within != Align::Left { " align=\"left\"" } else { align(c.align) },
            c.background_image.as_deref().map(|s| format!(" background=\"{}\"", escaped(s))).unwrap_or_default(),
            if style.is_empty() { String::new() } else { format!(" style=\"{}\"", style.join(";")) },
        ));
        // Boxes placed over the cell's content: in a box of its own they're placed in.
        if !c.overlays.is_empty() {
            self.out.push_str("<div style=\"position:relative\">");
        }
        let within = std::mem::replace(&mut self.within, c.align);
        self.blocks(&c.blocks, depth + 1);
        for o in &c.overlays {
            let x = if o.from_right { format!("right:{}px", o.x) } else { format!("left:{}px", o.x) };
            let y = if o.from_bottom { format!("bottom:{}px", o.y) } else { format!("top:{}px", o.y) };
            let w = match o.width {
                Some(Width::Px(px)) => format!(";width:{px}px"),
                Some(Width::Percent(pc)) => format!(";width:{pc}%"),
                None => String::new(),
            };
            let bg = o.background.map(|c| format!(";background-color:{}", hex(c))).unwrap_or_default();
            self.out.push_str(&format!("<div style=\"position:absolute;{x};{y}{w}{bg};padding:4px\">"));
            self.blocks(&o.blocks, depth + 1);
            self.out.push_str("</div>");
        }
        if !c.overlays.is_empty() {
            self.out.push_str("</div>");
        }
        self.within = within;
        self.out.push_str("</td>");
    }
}
