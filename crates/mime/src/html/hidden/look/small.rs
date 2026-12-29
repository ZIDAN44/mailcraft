//! Whether a box leaves what's in it any room: its size, and what it does with what's past it.

use super::*;

impl Own<'_> {
    /// Whether a side of a box (`width`, `height`) leaves what's in it no room: under two pixels.
    /// Not a share of what's around it (`width: 1%`).
    pub(super) fn small(&self, side: &str, size: Range) -> Seen {
        let long = |prop: &str| {
            let v = self.set(prop)?;
            let share = v.strip_suffix('%').and_then(|s| s.trim().parse::<f32>().ok());
            match share {
                // (Nothing of what's as high as what's in it is as high as that, and any other
                // share of it is no height at all.)
                Some(n) if side == "height" => (n <= 0.0).then_some((0.0, SMALL)),
                _ => Some(range(v, size, (100.0, WHOLE.1))),
            }
        };
        let least = match self.set(&format!("min-{side}")) {
            // As large as what's in it.
            Some("max-content") => (ANY, ANY),
            // Of a height that isn't known here, or of none.
            Some(v) if side == "height" && v.ends_with('%') => (0.0, if v.starts_with(['0', '-']) { 0.0 } else { ANY }),
            _ => long(&format!("min-{side}")).unwrap_or((0.0, 0.0)),
        };
        if least.0 >= SMALL {
            return Seen::Shown;
        }
        let one = |prop: &str| match long(prop) {
            Some((_, most)) if most < SMALL => Seen::Hidden,
            Some((least, most)) if least <= 0.0 && most <= SMALL => Seen::Doubted,
            // (Less wide than a letter or two.)
            Some((least, _)) if least < if side == "width" { size.1 } else { SMALL } => Seen::Unsure,
            _ => Seen::Shown,
        };
        let small = one(&format!("max-{side}")).max(one(side));
        if least.1 >= SMALL { small.min(Seen::Unsure) } else { small }
    }

    /// Whether its size leaves its text no room, its overflow hidden: it's `part` of a table, and so
    /// `narrow`, and its lines are `line` high.
    pub(super) fn no_room(&self, size: Range, part: Part, narrow: Seen, line: f32) -> Seen {
        let clips = |axis: &str| match self.get(axis) {
            None | Some("visible" | "initial" | "unset" | "revert") => None,
            Some("hidden" | "clip") => Some(Seen::Hidden),
            // It can be scrolled to, in a box that has any size.
            _ => Some(Seen::Unsure),
        };
        let (x, y) = match (clips("overflow-x"), clips("overflow-y")) {
            (None, None) => return Seen::Shown,
            // One that's hidden has the other scroll.
            (x, y) => (x.unwrap_or(Seen::Unsure), y.unwrap_or(Seen::Unsure)),
        };
        let padded = |one: &str, other: &str| {
            let of = |side: &str| self.set(&format!("padding-{side}")).map_or(0.0, |v| range(v, size, WHOLE).1);
            of(one) + of(other) >= SMALL
        };
        let mut high = self.small("height", size);
        let flat = y == Seen::Hidden && line < SMALL;
        // A table and its cells are as high as their lines at least, and as the cells beside them.
        let grows = matches!(part, Part::Table | Part::Cell);
        high = match high {
            Seen::Shown if flat && self.set("line-height").is_some() => Seen::Unsure,
            _ if grows && !flat => Seen::Shown,
            high => high,
        };
        // (Scrolled to in a box lower than half a line, it's still not read.)
        let least = |prop: &str| self.set(prop).filter(|v| !v.ends_with('%')).map(|v| range(v, size, WHOLE).1 >= (size.1 / 2.0).max(LOW));
        let low = [least("height"), least("max-height")].contains(&Some(false)) && least("min-height") != Some(true);
        if y == Seen::Unsure && low && !grows {
            high = high.max(Seen::Unsure);
        }
        let mut wide = narrow;
        // Its padding is room too.
        if padded("top", "bottom") {
            high = high.min(Seen::Doubted);
        }
        if padded("left", "right") {
            wide = wide.min(Seen::Doubted);
        }
        let room = x.min(wide).max(y.min(high));
        if self.get("flex") == Some("set") { room.min(Seen::Doubted) } else { room }
    }
}
