//! A laid-out message as one column of formatted text, to edit (the original under a reply or
//! forward): its tables' cells one after another, row by row, each lined up as it was, with its
//! pictures, links and colours, rather than the table drawn in lines.

use super::*;
use crate::rich::{self, Styles};

/// `blocks` as editable text and styles.
pub fn flatten(blocks: &[Block]) -> (String, Styles) {
    let mut text = String::new();
    let mut styles = Styles::plain("");
    for (lines, align) in text_blocks(blocks) {
        let (t, st) = cell_text(lines, align);
        if t.trim().is_empty() && !t.contains(rich::PICTURE) {
            continue;
        }
        // Each piece to styles that fit what's gathered (it's they that are built here).
        if !text.is_empty() {
            rich::append_to_fitted(&mut text, &mut styles, "\n", &Styles::plain("\n"));
        }
        rich::append_to_fitted(&mut text, &mut styles, &t, &st);
    }
    styles.fit(&text);
    (text, styles)
}

/// The formatted text of `blocks`, in order: each table's cells row by row, a cell's own text
/// then the boxes placed over it, each with how it lines up: as its own cell says, as it's shown
/// (words in a centred newsletter's column stand at its left). What the original under a reply is
/// edited and written out by, a cell at a time.
pub fn text_blocks(blocks: &[Block]) -> Vec<(&RichText, Align)> {
    fn walk<'a>(blocks: &'a [Block], align: Align, out: &mut Vec<(&'a RichText, Align)>, depth: usize) {
        if depth > MAX_DEPTH * 2 {
            return;
        }
        for b in blocks {
            match b {
                Block::Text(lines) => out.push((lines, align)),
                Block::Table(t) => {
                    for cell in t.rows.iter().flatten() {
                        walk(&cell.blocks, cell.align, out, depth + 1);
                        for o in &cell.overlays {
                            walk(&o.blocks, cell.align, out, depth + 1);
                        }
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, Align::Left, &mut out, 0);
    out
}

/// `blocks` with each block of text ([`text_blocks`]' order) as `lines` gives it.
pub(crate) fn with_text(blocks: &[Block], lines: &mut dyn FnMut(usize) -> RichText) -> Vec<Block> {
    fn walk(blocks: &mut [Block], n: &mut usize, lines: &mut dyn FnMut(usize) -> RichText, depth: usize) {
        if depth > MAX_DEPTH * 2 {
            return;
        }
        for b in blocks {
            match b {
                Block::Text(t) => {
                    *t = lines(*n);
                    *n += 1;
                }
                Block::Table(t) => {
                    for cell in t.rows.iter_mut().flatten() {
                        walk(&mut cell.blocks, n, lines, depth + 1);
                        for o in &mut cell.overlays {
                            walk(&mut o.blocks, n, lines, depth + 1);
                        }
                    }
                }
            }
        }
    }
    let mut out = blocks.to_vec();
    walk(&mut out, &mut 0, lines, 0);
    out
}

/// The blocks of text of a table's `row`, in order.
pub fn text_blocks_of(row: &[Cell]) -> Vec<&RichText> {
    let blocks = |b| text_blocks(b).into_iter().map(|(lines, _)| lines);
    row.iter().flat_map(|c| blocks(&c.blocks).chain(c.overlays.iter().flat_map(move |o| blocks(&o.blocks))).collect::<Vec<_>>()).collect()
}

/// A block of formatted lines as text and styles to edit, its paragraphs lined up as `align`.
pub fn cell_text(lines: &RichText, align: Align) -> (String, Styles) {
    let (t, mut st) = rich::from_rich(lines);
    for p in &mut st.paras {
        p.align = lined_up(align);
    }
    (t, st)
}

/// How a paragraph in what lines up its text as `align` is, unless it says.
pub fn lined_up(align: Align) -> rich::Align {
    match align {
        Align::Left => rich::Align::Left,
        Align::Center => rich::Align::Center,
        Align::Right => rich::Align::Right,
    }
}

/// Every formatted run in `blocks`, its cells' and the boxes over them, for `f` to change.
pub(crate) fn each_span(blocks: &mut [Block], f: &mut dyn FnMut(&mut crate::Span)) {
    fn go(blocks: &mut [Block], f: &mut dyn FnMut(&mut crate::Span), depth: usize) {
        if depth > MAX_DEPTH * 2 {
            return;
        }
        for b in blocks {
            match b {
                Block::Text(lines) => lines.iter_mut().flatten().for_each(&mut *f),
                Block::Table(t) => {
                    for cell in t.rows.iter_mut().flatten() {
                        go(&mut cell.blocks, f, depth + 1);
                        for o in &mut cell.overlays {
                            go(&mut o.blocks, f, depth + 1);
                        }
                    }
                }
            }
        }
    }
    go(blocks, f, 0);
}
