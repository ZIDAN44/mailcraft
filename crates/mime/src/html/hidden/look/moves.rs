//! How far an element is moved from where it would be, by less than what's surely off the page:
//! where that takes it, and what comes after it, is for [`super::super::reach`] to tell.

use super::{ANY, Look, Own, Range, SIDE, range};

/// How far up, in pixels, and what's taken along.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in super::super) struct Moves {
    /// The element itself, from where it would be.
    pub(in super::super) up: f32,
    /// Or from the top of the page.
    pub(in super::super) from_top: bool,
    /// All that comes after where it starts, and after where it ends.
    pub(in super::super) after: (f32, f32),
    /// The rest of its line goes to the left.
    pub(in super::super) left: bool,
}

impl Own<'_> {
    /// Those of an element that looks like `look`: a box or not, `placed` or not, one of a
    /// flex box's (`flexed`) or not.
    pub(super) fn moves(&self, boxed: bool, placed: bool, look: &Look, flexed: bool) -> Moves {
        let px = |prop: &str| -> Range { self.set(prop).map_or((0.0, 0.0), |v| range(v, look.size, (0.0, 0.0))) };
        let up = |prop: &str| (-px(prop).0).clamp(0.0, ANY);
        let mut moves = Moves::default();
        if boxed || placed {
            // (By the top of what it's in, when that's placed itself.)
            moves.from_top = !look.anchored && self.beside() && self.set("top").is_some();
            moves.up = up("margin-top");
        }
        if placed {
            moves.up += up("top") + if self.beside() { 0.0 } else { px("bottom").1.clamp(0.0, ANY) };
        }
        if !look.beside {
            moves.after = (up("margin-top"), (up("margin-bottom") - px("padding-bottom").1).max(0.0));
            moves.left = (!boxed || flexed) && up("margin-left").max(up("margin-right")) >= SIDE;
        }
        moves
    }
}
