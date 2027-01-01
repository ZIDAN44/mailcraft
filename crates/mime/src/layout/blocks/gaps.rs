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
    /// The page is read as old ones were written ([`super::lined::quirks`]).
    quirks: bool,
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
    pub(super) fn new(kids: &'a [Kid], quirks: bool) -> Stack<'a> {
        Stack { kids, quirks, at: 0, from: 0, boxed: None, gap: false, blocks: Vec::new() }
    }

    /// A box comes next, or the end: `text`, what was read since the last one, goes before it.
    pub(super) fn text(&mut self, text: Option<Block>) {
        self.part(text);
        self.from = self.at.saturating_add(1);
        if let Some(next) = self.kids.get(self.at) {
            self.gap |= self.room_at(std::slice::from_ref(next), End::Top);
            self.boxed = Some(self.at);
        }
    }

    /// More text comes next, that lines up otherwise than `text`, what was read since the last.
    pub(super) fn part(&mut self, text: Option<Block>) {
        self.leave();
        let piece = self.kids.get(self.from..self.at).unwrap_or_default();
        self.gap |= self.room_at(piece, End::Top);
        if let Some(text) = text {
            self.push(text);
        }
        self.gap |= self.room_at(piece, End::Bottom);
        self.from = self.at;
    }

    /// The last box is in: the room under it.
    fn leave(&mut self) {
        if let Some(k) = self.boxed.take().and_then(|i| self.kids.get(i)) {
            self.gap |= self.room_at(std::slice::from_ref(k), End::Bottom);
        }
    }

    /// `block` under the others, after an empty line where there's room between them: one, the
    /// larger of two margins, kept with the text beside it.
    pub(super) fn push(&mut self, mut block: Block) {
        if std::mem::take(&mut self.gap) {
            match (self.blocks.last_mut(), &mut block) {
                (None, _) => {}
                // There's one there already.
                (Some(above), _) if blank_at(above, End::Bottom) => {}
                (_, under) if blank_at(under, End::Top) => {}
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

    /// Whether a browser leaves room at one end of `kids`: a margin there, or an empty line.
    fn room_at(&self, kids: &[Kid], end: End) -> bool {
        let mut line = false;
        Look { end, quirks: self.quirks, in_cell: false, left: MAX_LOOKED_AT }.at(kids, &mut line).unwrap_or(line)
    }

    pub(super) fn last(&self) -> Option<&Block> {
        self.blocks.last()
    }
}

/// Whether `block` has an empty line at one end: in a box that draws nothing (`<center><br>`), too.
fn blank_at(block: &Block, end: End) -> bool {
    match block {
        Block::Text(lines) => (if end == End::Top { lines.first() } else { lines.last() }).is_none_or(Vec::is_empty),
        Block::Table(t) => {
            let inside = t.rows.first().and_then(|r| r.first()).filter(|_| super::lined::seen_through(t)).map(|c| &c.blocks);
            inside.and_then(|b| if end == End::Top { b.first() } else { b.last() }).is_some_and(|b| blank_at(b, end))
        }
    }
}

/// A look at one end of a part, for the room there ([`Stack::room_at`]).
struct Look {
    end: End,
    quirks: bool,
    /// At the end of a table's cell: in an old page, the margins a paragraph has of itself (not
    /// those it's given) aren't drawn there.
    in_cell: bool,
    /// How many more parts are looked at.
    left: usize,
}

impl Look {
    /// `None` while there's nothing to see: `line`, whether what was passed on the way makes a
    /// line of its own (`<br>`, a no-break space) unless there are words on it.
    fn at(&mut self, kids: &[Kid], line: &mut bool) -> Option<bool> {
        (0..kids.len()).find_map(|i| {
            let end = self.end;
            let k = kids.get(if end == End::Top { i } else { kids.len() - 1 - i })?;
            let Some(fewer) = self.left.checked_sub(1) else { return Some(false) };
            self.left = fewer;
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
                // (One that only tells the sender it was opened isn't seen.)
                "img" if n.a_speck() => None,
                "img" | "hr" | "input" | "embed" => Some(false),
                tag if void(tag) => None,
                _ if !n.is_box() => self.at(&n.kids, line),
                // What ends floats, or a hairline of room: no line, whatever is on it.
                _ if n.a_hairline() => self.margin(n).then_some(true),
                _ if *line || self.margin(n) => Some(true),
                "table" => Some(self.in_table(n)),
                _ if n.keeps_its_margins() => Some(false),
                _ => {
                    let mut inside = false;
                    self.at(&n.kids, &mut inside).or(inside.then_some(true))
                }
            }
        })
    }

    /// Whether `n`'s own margin is an empty line.
    fn margin(&self, n: &Node) -> bool {
        let (room, said) = n.margin(self.end);
        // (At its foot, a paragraph's alone.)
        let dropped = || self.quirks && self.in_cell && if self.end == End::Top { n.tag != "figure" } else { matches!(n.tag.as_str(), "p" | "pre") };
        room >= LINE && (said || !dropped())
    }

    /// Whether what a table holds keeps room at this end of it: one that draws nothing there (the
    /// room in one that does is in it).
    fn in_table(&mut self, n: &Node) -> bool {
        let rows = n.rows();
        mailcraft_model::work::steps(rows.len());
        let Some((tr, cells)) = (if self.end == End::Top { rows.first() } else { rows.last() }) else { return false };
        let side = if self.end == End::Top { 0 } else { 2 };
        let drawn = |n: &Node| n.background().is_some() || n.background_image().is_some();
        if drawn(n) || drawn(tr) || n.table_line().is_some() {
            return false;
        }
        let outer = std::mem::replace(&mut self.in_cell, true);
        let room = cells.iter().any(|c| {
            let own = c.padding().map_or(n.cell_padding(), |p| p[side]);
            let quiet = own < LINE && !drawn(c) && c.cell_lines(tr, n).iter().all(Option::is_none) && c.min_height().is_none();
            let mut line = false;
            quiet && self.at(&c.kids, &mut line).unwrap_or(line)
        });
        self.in_cell = outer;
        room
    }
}

impl Node {
    /// The room a browser keeps over or under it, outside it, in pixels; and whether its style
    /// says so.
    fn margin(&self, end: End) -> (u16, bool) {
        let px = |v: &str| {
            let v = v.trim().to_ascii_lowercase();
            // (`auto` is none there; and one that goes over what's beside it leaves none.)
            let none = matches!(v.as_str(), "auto" | "inherit" | "initial" | "unset" | "revert") || v.starts_with('-') || v.ends_with('%');
            if none { Some(0) } else { length_px(&v).map(|n| (n.round() as u16).min(MAX_ROOM)) }
        };
        let (own, place) = if end == End::Top { ("margin-top", 0) } else { ("margin-bottom", 2) };
        let mut room = match self.tag.as_str() {
            "p" | "ul" | "ol" | "dl" | "blockquote" | "pre" | "figure" => PARAGRAPH,
            _ if self.is_title() => PARAGRAPH,
            _ => 0,
        };
        // The last that counts, `margin` or its side's own: an `!important` one over the rest.
        let (mut marked, mut told) = (false, false);
        for d in self.decls().iter() {
            let said = match d.prop.as_str() {
                "margin" => {
                    let sides: Vec<&str> = d.value.split_whitespace().take(4).collect();
                    sides.get(place).or(sides.first()).copied().and_then(px)
                }
                p if p == own => px(&d.value),
                _ => None,
            };
            if let Some(n) = said.filter(|_| d.important || !marked) {
                (room, marked, told) = (n, d.important, true);
            }
        }
        (room, told)
    }

    /// Whether the lines in it are next to nothing tall (`line-height: 0`, `font-size: 1px`).
    fn a_hairline(&self) -> bool {
        let under = |prop: &str, most: f32| {
            let v = self.style(prop)?;
            let v = v.trim();
            // (A bare number is a share of the text's size, for a line's height.)
            let length = v.ends_with(|c: char| c.is_ascii_alphabetic()) || v == "0";
            length_px(v).filter(|_| length).map(|n| n < most)
        };
        under("line-height", f32::from(LINE)).or_else(|| under("font-size", f32::from(LINE) / 2.0)).unwrap_or(false)
    }

    /// Whether a picture is next to nothing wide and tall.
    fn a_speck(&self) -> bool {
        let little =
            |side: &str| self.style(side).or_else(|| self.attr(side).map(str::to_string)).as_deref().and_then(length_px).is_some_and(|n| n <= 2.0);
        little("width") && little("height")
    }

    /// Whether the margins of what's in it stay inside it: a box with a line or room around what
    /// it holds. (A colour alone doesn't keep them.)
    fn keeps_its_margins(&self) -> bool {
        self.style("display").is_some_and(|d| d.contains("inline-") || d.contains("flex") || d.contains("grid"))
            || self.lines().iter().any(Option::is_some)
            || self.padding().is_some_and(|p| p != [0; 4])
            || self.min_height().is_some()
    }
}
