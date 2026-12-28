//! A line of boxes laid out with CSS (`inline-block`, floats, a flex row): whether it's as wide as
//! what it holds, as a browser draws boxes that ask for no share of their room, where it then sits,
//! and what parts its boxes. Two buttons side by side were stretched across the whole message.

use super::{Align, Kid, MAX_ROOM, Node, Width, length_px};

/// A line of boxes as wide as what it holds.
#[derive(Debug, PartialEq, Eq)]
pub(super) struct Fitted {
    /// Where it sits across its room.
    pub(super) align: Align,
    /// The room between each of its boxes and the next, in pixels, past the boxes' own margins.
    gaps: Vec<u16>,
}

impl Fitted {
    /// The room beside box `i`, right and left, given its own `margins`.
    pub(super) fn beside(&self, i: usize, margins: [u16; 2]) -> [u16; 2] {
        let [right, left] = margins;
        [right.saturating_add(self.gaps.get(i).copied().unwrap_or(0)).min(MAX_ROOM), left]
    }
}

impl Node {
    /// How the boxes in this one ([`Node::columns`]) are drawn when they're as wide as what they
    /// hold; `None` when they fill its room: a box asks for a share of it, they're spread over it,
    /// or the line has a width or a colour of its own, drawn behind it. `around`: how what's in
    /// the box around lines up; `size`: the size of text there, in pixels (`0`: not set).
    pub(super) fn fitted(&self, around: Align, size: u16) -> Option<Fitted> {
        let display = self.style("display").unwrap_or_default();
        let shrinks = matches!(display.as_str(), "inline-flex" | "inline-block" | "inline-table");
        let coloured = self.background().is_some() || self.background_image().is_some();
        if display.ends_with("grid") || self.width().is_some() || self.asks_a_width() || (coloured && !shrinks) {
            return None;
        }
        let kids: Vec<&Node> = self.kids.iter().filter_map(|k| if let Kid::El(n) = k { Some(n) } else { None }).filter(|n| !n.hidden()).collect();
        let takes_a_share = |k: &Node| match k.width() {
            Some(Width::Px(_)) => false,
            Some(Width::Percent(_)) => true,
            None => k.asks_a_width(),
        };
        if kids.iter().any(|k| takes_a_share(k)) {
            return None;
        }
        // Boxes that start at the left whatever lines up the words around them: in centred words
        // they'd be centred, as a table is there, so they keep the whole room.
        let at_left = (shrinks || matches!(around, Align::Left | Align::Justify)).then_some(Align::Left);
        if display.ends_with("flex") {
            if kids.iter().any(|k| k.flexes()) {
                return None;
            }
            let align = match self.style("justify-content").as_deref().map(str::trim) {
                _ if shrinks => Align::Left,
                None | Some("normal" | "start" | "flex-start" | "left" | "stretch" | "initial") => at_left?,
                Some("center") => Align::Center,
                Some("end" | "flex-end" | "right") => Align::Right,
                Some(_) => return None,
            };
            let gap = self.flex_gap();
            return Some(Fitted { align, gaps: vec![gap; kids.len().saturating_sub(1)] });
        }
        if kids.iter().any(|k| k.style("float").is_some_and(|f| f == "right")) {
            return None;
        }
        // Boxes in a line of text go where its words do; floats and table cells, at the left.
        let in_words =
            kids.iter().all(|k| !k.style("float").is_some_and(|f| f == "left") && k.style("display").is_some_and(|d| d.starts_with("inline")));
        if !in_words {
            return Some(Fitted { align: at_left?, gaps: Vec::new() });
        }
        let align = match self.lines_up(around) {
            Align::Left | Align::Justify => at_left?,
            other => other,
        };
        Some(Fitted { align, gaps: self.spaces_between(&kids, size) })
    }

    /// How the words in it line up, as CSS inherits it, given how those around it do. (A table's
    /// own place across its room is not its words'.)
    pub(super) fn lines_up(&self, around: Align) -> Align {
        match self.tag.as_str() {
            "table" => Align::Left,
            "center" => self.own_align().unwrap_or(Align::Center),
            _ => self.own_align().unwrap_or(around),
        }
    }

    /// Whether its style asks for a width [`Node::width`] doesn't read (`calc(…)`, `50vw`), or for
    /// one at least.
    fn asks_a_width(&self) -> bool {
        let none = ["auto", "inherit", "initial", "unset", "fit-content", "max-content", "min-content", "0", "0px"];
        (self.width().is_none() && self.style("width").is_some_and(|v| !none.contains(&v.trim())))
            || self.style("min-width").is_some_and(|v| !none.contains(&v.trim()))
    }

    /// Whether it asks for a share of its flex row, or a size there (`flex: 1`, `flex-grow`,
    /// `flex-basis`), or takes the room left in it (a side margin of `auto`).
    fn flexes(&self) -> bool {
        let shares = self.style("flex").is_some_and(|v| !matches!(v.trim(), "none" | "initial" | "unset" | "inherit" | "0 1 auto" | "0 0 auto"));
        let grows = self.style("flex-grow").is_some_and(|v| v.trim().parse::<f32>().map_or(true, |n| n > 0.0));
        let based = self.style("flex-basis").is_some_and(|v| !matches!(v.trim(), "auto" | "content" | "max-content" | "fit-content"));
        let pushed = ["margin", "margin-left", "margin-right"].iter().any(|p| self.style(p).is_some_and(|v| v.contains("auto")));
        shares || grows || based || pushed
    }

    /// The room a flex row puts between its boxes (`column-gap`, or `gap`'s last length), in pixels.
    fn flex_gap(&self) -> u16 {
        let both = self.style("gap");
        let gap = self.style("column-gap").or_else(|| both.as_deref().and_then(|v| v.split_whitespace().last()).map(str::to_string));
        gap.as_deref().and_then(length_px).map_or(0, |n| (n.round() as u16).min(MAX_ROOM))
    }

    /// The space between boxes in a line of text, after each of `kids` that has one: a quarter of
    /// the text's size, as most typefaces have it. None where a box sets a width: a newsletter's
    /// columns come to its width exactly, with no size given to the space between them.
    fn spaces_between(&self, kids: &[&Node], size: u16) -> Vec<u16> {
        let mut gaps = vec![0u16; kids.len().saturating_sub(1)];
        let no_size = self.style("font-size").as_deref().and_then(length_px).is_some_and(|n| n < 1.0);
        if no_size || kids.iter().any(|k| k.width().is_some()) {
            return gaps;
        }
        let size = match self.text_size(size) {
            0 => 16,
            n => n,
        };
        let space = size.div_ceil(4).min(MAX_ROOM);
        let mut shown = 0usize;
        for k in &self.kids {
            match k {
                Kid::El(n) if !n.hidden() => shown = shown.saturating_add(1),
                Kid::Text(t) if !t.is_empty() => {
                    if let Some(gap) = shown.checked_sub(1).and_then(|i| gaps.get_mut(i)) {
                        *gap = space;
                    }
                }
                _ => {}
            }
        }
        gaps
    }
}
