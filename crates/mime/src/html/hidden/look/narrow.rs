//! How wide what's in an element can be: a box is as wide as it says, or as what it's in, and a
//! table's cell grows to what's in it, but for one with a `max-width` or in a table whose columns
//! are as wide as they say (`table-layout: fixed`). What's cut off in one with no width isn't seen.
//!
//! What's here was measured in browsers. Where a cell may still have the width of those above it,
//! or what others leave of the table's, it's never told for sure.

use super::{Kind, Look, Own, Range, SMALL, Seen, WHOLE, range};

/// What an element is in a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Part {
    Table,
    Caption,
    Cell,
    /// A row or a column, or some of them.
    Rows,
    /// It's none.
    No,
}

impl Part {
    /// That of an element called `name` whose style has it laid out as `display`, if it says.
    pub(super) fn of(name: &str, display: Option<&str>) -> Part {
        match (display, name) {
            (Some("table" | "inline-table"), _) | (None | Some("revert"), "table") => Part::Table,
            (Some("table-cell"), _) | (None | Some("revert"), "td" | "th") => Part::Cell,
            (Some("table-caption"), _) | (None | Some("revert"), "caption") => Part::Caption,
            (Some("table-row"), _) | (None | Some("revert"), "tr" | "tbody" | "thead" | "tfoot" | "col" | "colgroup") => Part::Rows,
            _ => Part::No,
        }
    }
}

/// How wide a table's columns are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Columns {
    /// As what's in them.
    #[default]
    Grow,
    /// The same, and they share what's left of the width the table has.
    Share,
    /// As they say.
    Fixed,
}

/// Whether a box `width` wide leaves its text no room: a share of what's around it is one of a
/// window's.
fn tight(width: &str, size: Range) -> Seen {
    match range(width, size, (100.0, WHOLE.1)) {
        (_, most) if most < SMALL => Seen::Hidden,
        (least, most) if least <= 0.0 && most <= SMALL => Seen::Doubted,
        // (Less wide than a letter or two.)
        (least, _) if least < size.1 => Seen::Unsure,
        _ => Seen::Shown,
    }
}

impl Look {
    /// How narrow it is, with its opening `tag` and its `own` style, `self` having what's around
    /// it told so far; what's in it is told of it.
    pub(super) fn narrows(&mut self, tag: &str, name: &str, own: &Own<'_>, part: Part) -> Seen {
        let size = self.size;
        let written = || {
            let width = matches!(part, Part::Table | Part::Cell).then(|| crate::html::tag_attr(tag, "width")).flatten()?.trim();
            let digits = width.trim_end_matches(|c: char| !c.is_ascii_digit());
            let much = digits.parse::<f32>().is_ok_and(|n| n > 0.0);
            much.then(|| format!("{digits}{}", if width.ends_with('%') { "%" } else { "px" }))
        };
        let width = if own.get("width").is_some() { own.set("width").map(str::to_string) } else { written() };
        let share = width.as_deref().and_then(|w| w.strip_suffix('%')).and_then(|n| n.trim().parse::<f32>().ok());
        let said = width.as_deref().map_or(Seen::Shown, |w| tight(w, size));
        let most = own.set("max-width").filter(|v| !v.ends_with('%')).map_or(Seen::Shown, |w| tight(w, size));
        // (No narrower than that, whatever else it says.)
        let least = own.set("min-width").filter(|w| *w != "auto").map(|w| if w == "max-content" { Seen::Shown } else { tight(w, size) });
        let least = least.unwrap_or(Seen::Hidden);
        // Of what it's in, when it doesn't say by itself.
        let around = if width.is_none() || share.is_some() { self.narrow } else { Seen::Shown };
        let columns = std::mem::take(&mut self.columns);
        let narrow = match part {
            Part::Rows => {
                self.columns = columns;
                return self.narrow;
            }
            Part::Table => {
                let fixed = width.is_some() && own.get("table-layout") == Some("fixed");
                self.columns = match said.max(around) {
                    _ if fixed => Columns::Fixed,
                    Seen::Shown if width.is_some() => Columns::Share,
                    _ => Columns::Grow,
                };
                // (One off nothing is nothing, whatever it's in.)
                let most = most.max(own.set("max-width").filter(|v| v.ends_with('%')).map_or(Seen::Shown, |w| tight(w, size)));
                if fixed { said.max(most).max(around).min(least).min(Seen::Doubted) } else { Seen::Shown }
            }
            Part::Cell if columns == Columns::Fixed => {
                let most = match (&width, share) {
                    (Some(_), None) => most,
                    // (Others may take all of the table's.)
                    (None, _) => most.min(Seen::Unsure),
                    _ => Seen::Shown,
                };
                said.max(most).max(around).min(Seen::Doubted)
            }
            Part::Cell if least == Seen::Shown => Seen::Shown,
            Part::Cell => match share {
                Some(share) if share >= 10.0 && columns == Columns::Share => Seen::Shown,
                Some(share) if share >= 10.0 => most.min(Seen::Unsure),
                // (Others may take all of it.)
                None if width.is_none() && columns == Columns::Share => most.min(Seen::Unsure),
                _ => most.min(Seen::Doubted),
            },
            Part::Caption | Part::No => {
                let own = own.small("width", size).max(said.max(most).min(least).min(Seen::Unsure));
                let around = match self.kind {
                    // (As wide as what's in it, or as something else it's in.)
                    Kind::InlineBlock if share.is_none() => Seen::Shown,
                    _ if self.beside => {
                        if share.is_some() {
                            around.min(Seen::Unsure)
                        } else {
                            Seen::Shown
                        }
                    }
                    _ => around,
                };
                let narrow = own.max(around.min(least));
                if part == Part::Caption { narrow.min(Seen::Doubted) } else { narrow }
            }
        };
        // (A box ends a paragraph left open, and isn't in it.)
        self.narrow = if name == "p" { narrow.min(Seen::Unsure) } else { narrow };
        narrow
    }
}
