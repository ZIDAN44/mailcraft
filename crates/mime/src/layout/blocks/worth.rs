//! What makes a layout worth keeping, rather than text that flows, and the pictures behind it.

use super::*;

/// Whether a colour is seen as a box on a white page.
fn seen_as_a_box(c: [u8; 3]) -> bool {
    c.iter().any(|v| *v < 0xf8)
}

/// Whether any table puts content side by side (or beside an empty cell that sets it in, as a web
/// form's answers under their questions: flowing, the text drew that table in lines, #419), or a
/// picture behind it, or boxes over it, or is a set number of pixels wide (a centred 600-pixel
/// column), or a box of colour has round corners (a button), or puts what it holds in the middle
/// or at the right (a logo, a title, a date), or has justified words, which a table written in
/// lines can't (#607): a layout worth keeping (otherwise the text flows, the width of the window,
/// from its start).
pub(in crate::layout) fn has_columns(b: &[Block]) -> bool {
    b.iter().any(|b| match b {
        Block::Text(_) => false,
        Block::Table(t) => {
            matches!(t.width, Some(Width::Px(_)))
                || t.rows.iter().flatten().any(lined::moves_its_words)
                || t.background_image.is_some()
                || t.rows.iter().flatten().any(|c| c.blocks.iter().any(|b| matches!(b, Block::Text(l) if l.iter().flatten().any(|s| s.justify))))
                || t.rows.iter().any(|r| r.len() > 1 && r.iter().any(|c| !c.blocks.is_empty()))
                || (t.radius.is_some() && t.background.is_some())
                // A box of colour (a notice's bar): flowing, its colour was behind its words alone.
                || t.rows.iter().flatten().any(|c| c.background.or(t.background).is_some_and(seen_as_a_box) && !c.blocks.is_empty())
                || t.rows.iter().flatten().any(|c| {
                    c.background_image.is_some() || !c.overlays.is_empty() || (c.radius.is_some() && c.background.is_some()) || has_columns(&c.blocks)
                })
        }
    })
}

/// The pictures behind boxes in a layout (to be shown, or held back, like the message's others).
pub fn background_pictures(b: &[Block]) -> Vec<String> {
    fn add(src: &Option<String>, out: &mut Vec<String>) {
        if let Some(s) = src
            && !out.contains(s)
            && out.len() < 200
        {
            out.push(s.clone());
        }
    }
    fn walk(b: &[Block], out: &mut Vec<String>, depth: usize) {
        if depth > MAX_DEPTH * 2 {
            return;
        }
        for x in b {
            if let Block::Table(t) = x {
                add(&t.background_image, out);
                for c in t.rows.iter().flatten() {
                    add(&c.background_image, out);
                    walk(&c.blocks, out, depth + 1);
                    for o in &c.overlays {
                        walk(&o.blocks, out, depth + 1);
                    }
                }
            }
        }
    }
    let mut out = Vec::new();
    walk(b, &mut out, 0);
    out
}
