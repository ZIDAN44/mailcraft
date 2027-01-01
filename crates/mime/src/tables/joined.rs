//! A cell's text to write in: one, whatever its paragraphs line up as. The layout gives each run
//! of them lined up otherwise than their cell a box of its own, which draws nothing
//! ([`layout::words_aside`]); here they're one text again, each paragraph lined up as it was.

use super::*;
use crate::layout::{Align, Cell};

type Written = (String, Styles);

/// A step of a paragraph's indent, in pixels: `2em`, as MailCraft writes it.
const STEP: u16 = 32;

/// `t` with the texts next to each other in a cell made one, and each block of its text
/// ([`layout::text_blocks`]' order) to edit.
pub(super) fn joined(mut t: Table) -> (Table, Vec<Written>) {
    let mut out = Vec::new();
    cells(&mut t, &mut out, 0);
    (t, out)
}

fn cells(t: &mut Table, out: &mut Vec<Written>, depth: usize) {
    for cell in t.rows.iter_mut().flatten() {
        let Cell { blocks, overlays, align, .. } = cell;
        join(blocks, *align, out, depth);
        overlays.iter_mut().for_each(|o| join(&mut o.blocks, *align, out, depth));
    }
}

fn join(blocks: &mut Vec<Block>, align: Align, out: &mut Vec<Written>, depth: usize) {
    // As deep as [`layout::text_blocks`] reads.
    if depth >= layout::DEEPEST {
        return;
    }
    let mut kept: Vec<Block> = Vec::with_capacity(blocks.len());
    for b in std::mem::take(blocks) {
        let layout::Aside { lines, own, beside } = match layout::words_aside(b) {
            Ok(words) => words,
            Err(mut t) => {
                cells(&mut t, out, depth + 1);
                kept.push(Block::Table(t));
                continue;
            }
        };
        let (text, mut styles) = layout::cell_text(&lines, own.unwrap_or(align));
        // (The room left of it, as a text here has it.)
        let steps = u8::try_from((beside.saturating_add(STEP / 2)) / STEP).unwrap_or(u8::MAX).min(rich::MAX_INDENT);
        styles.paras.iter_mut().filter(|p| p.indent == 0).for_each(|p| p.indent = steps);
        match (kept.last_mut(), out.last_mut()) {
            (Some(Block::Text(above)), Some((over, over_styles))) => {
                rich::append_to_fitted(over, over_styles, "\n", &Styles::plain("\n"));
                rich::append_to_fitted(over, over_styles, &text, &styles);
                above.extend(lines);
            }
            _ => {
                out.push((text, styles));
                kept.push(Block::Text(lines));
            }
        }
    }
    *blocks = kept;
}

/// Each cell of `t` that holds one text, all of it lined up one way, lined up so itself: as it is
/// once its code is read again. `texts`: its blocks of text.
pub(super) fn cells_as_their_words(t: &mut Table, texts: &[Written]) {
    let mut n = 0usize;
    for cell in t.rows.iter_mut().flatten() {
        let of = layout::text_blocks(&cell.blocks).len() + cell.overlays.iter().map(|o| layout::text_blocks(&o.blocks).len()).sum::<usize>();
        if let ([Block::Text(_)], Some((text, styles))) = (cell.blocks.as_slice(), texts.get(n))
            && let Some(first) = styles.paras.first()
            && !spaces_alone(text)
            && styles.paras.iter().all(|p| p.align == first.align)
        {
            cell.align = match first.align {
                rich::Align::Center => Align::Center,
                rich::Align::Right => Align::Right,
                _ => Align::Left,
            };
        }
        n += of;
    }
}

/// Whether `text` is spaces and other letters not seen, or none.
fn spaces_alone(text: &str) -> bool {
    text.chars().all(layout::unseen)
}
