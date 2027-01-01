//! The empty line between text and the box before or after it. Text is read a piece at a time,
//! between the boxes around it, and a piece keeps no empty lines at its ends: a paragraph stood
//! straight on the coloured table under it, where a browser leaves the paragraph's margin.

use super::*;

/// A margin of this many pixels or more is drawn as an empty line, as it is between two
/// paragraphs: nearer to one than to none.
const LINE: u16 = 8;
/// A paragraph's margins where it sets none (a browser's `1em`).
const PARAGRAPH: u16 = 16;
/// Parts looked at for what's at one end of a piece, at most (a hostile message's empty boxes).
const MAX_LOOKED_AT: usize = 500;

/// Which end of a part of a message.
#[derive(Clone, Copy, PartialEq, Eq)]
enum End {
    Top,
    Bottom,
}

/// The blocks made of `kids` so far, an empty line between two where a browser leaves room.
pub(super) struct Stack<'a> {
    kids: &'a [Kid],
    /// Which of `kids` is being read (past the last: all are).
    pub(super) at: usize,
    /// The first of them since the last box.
    from: usize,
    /// The box being read: what's under it counts once it's in `blocks`.
    boxed: Option<usize>,
    /// There's room between the last of `blocks` and what comes next.
    gap: bool,
    pub(super) blocks: Vec<Block>,
}

impl<'a> Stack<'a> {
    pub(super) fn new(kids: &'a [Kid]) -> Stack<'a> {
        Stack { kids, at: 0, from: 0, boxed: None, gap: false, blocks: Vec::new() }
    }

    /// A box comes next, or the end: `text`, what was read since the last one, goes before it.
    pub(super) fn text(&mut self, text: Option<Block>) {
        self.leave();
        let piece = self.kids.get(self.from..self.at).unwrap_or_default();
        self.gap |= room_at(piece, End::Top);
        if let Some(text) = text {
            self.push(text);
        }
        self.gap |= room_at(piece, End::Bottom);
        self.from = self.at.saturating_add(1);
        if let Some(next) = self.kids.get(self.at) {
            self.gap |= room_at(std::slice::from_ref(next), End::Top);
            self.boxed = Some(self.at);
        }
    }

    /// The last box is in: the room under it.
    fn leave(&mut self) {
        if let Some(k) = self.boxed.take().and_then(|i| self.kids.get(i)) {
            self.gap |= room_at(std::slice::from_ref(k), End::Bottom);
        }
    }

    /// `block` under the others, after an empty line where there's room between them: one, the
    /// larger of two margins, kept with the text beside it.
    pub(super) fn push(&mut self, mut block: Block) {
        if std::mem::take(&mut self.gap) {
            match (self.blocks.last_mut(), &mut block) {
                (None, _) => {}
                (Some(Block::Text(above)), _) if above.last().is_none_or(Vec::is_empty) => {}
                (_, Block::Text(under)) if under.first().is_none_or(Vec::is_empty) => {}
                (Some(Block::Text(above)), _) => above.push(Vec::new()),
                (_, Block::Text(under)) => under.insert(0, Vec::new()),
                _ => self.blocks.push(Block::Text(vec![Vec::new()])),
            }
        }
        self.blocks.push(block);
    }

    pub(super) fn extend(&mut self, blocks: Vec<Block>) {
        blocks.into_iter().for_each(|b| self.push(b));
    }

    pub(super) fn last(&self) -> Option<&Block> {
        self.blocks.last()
    }
}

/// Whether a browser leaves room at one end of `kids`: a margin there, or an empty line.
fn room_at(kids: &[Kid], end: End) -> bool {
    let (mut line, mut left) = (false, MAX_LOOKED_AT);
    look(kids, end, &mut line, &mut left).unwrap_or(line)
}

/// [`room_at`], `None` while there's nothing to see: `line`, whether what was passed on the way
/// makes a line of its own (`<br>`, a no-break space) unless there are words on it.
fn look(kids: &[Kid], end: End, line: &mut bool, left: &mut usize) -> Option<bool> {
    (0..kids.len()).find_map(|i| {
        let k = kids.get(if end == End::Top { i } else { kids.len() - 1 - i })?;
        let Some(fewer) = left.checked_sub(1) else { return Some(false) };
        *left = fewer;
        mailcraft_model::work::steps(1);
        let n = match k {
            Kid::Text(t) if t.chars().any(|c| !unseen(c)) => return Some(false),
            Kid::Text(t) => {
                *line |= t.chars().any(|c| !c.is_ascii_whitespace());
                return None;
            }
            Kid::El(n) => n,
        };
        match n.tag.as_str() {
            _ if n.hidden() => None,
            // First in its piece, or after another: an empty line. After words, it ends theirs.
            "br" if end == End::Top || *line => Some(true),
            "br" => {
                *line = true;
                None
            }
            "img" | "hr" | "input" | "embed" => Some(false),
            tag if void(tag) => None,
            tag if !block_tag(tag) => look(&n.kids, end, line, left),
            _ if *line || n.margin(end) >= LINE => Some(true),
            _ if n.keeps_its_margins() => Some(false),
            _ => {
                let mut inside = false;
                look(&n.kids, end, &mut inside, left).or(inside.then_some(true))
            }
        }
    })
}

impl Node {
    /// The room a browser keeps over or under it, outside it, in pixels.
    fn margin(&self, end: End) -> u16 {
        let px = |v: &str| {
            let v = v.trim();
            // (`auto` is none there; and one that goes over what's beside it leaves none.)
            let none = matches!(v, "auto" | "inherit" | "initial" | "unset" | "revert") || v.starts_with('-') || v.ends_with('%');
            if none { Some(0) } else { length_px(v).map(|n| (n.round() as u16).min(MAX_ROOM)) }
        };
        let (own, place) = if end == End::Top { ("margin-top", 0) } else { ("margin-bottom", 2) };
        let all = |v: &String| {
            let sides: Vec<&str> = v.split_whitespace().take(4).collect();
            sides.get(place).or(sides.first()).copied().and_then(px)
        };
        let unset = match self.tag.as_str() {
            "p" | "ul" | "ol" | "dl" | "blockquote" | "pre" => PARAGRAPH,
            _ if self.is_title() => PARAGRAPH,
            _ => 0,
        };
        let lower = |prop: &str| self.styles_as_written(prop).into_iter().map(|v| v.to_ascii_lowercase()).collect::<Vec<_>>();
        lower(own).iter().find_map(|v| px(v)).or_else(|| lower("margin").iter().find_map(all)).unwrap_or(unset)
    }

    /// Whether the margins of what's in it stay inside it: a table, or a box with something
    /// drawn, or room, around what it holds.
    fn keeps_its_margins(&self) -> bool {
        self.tag == "table"
            || self.background().is_some()
            || self.background_image().is_some()
            || self.lines().iter().any(Option::is_some)
            || self.padding().is_some_and(|p| p != [0; 4])
            || self.min_height().is_some()
    }
}
