//! How words line up, as a browser works it out (checked against one, with and without a
//! doctype): told from what's around a part down to its words, so that each stands where it's
//! put whatever box it's in. A box in the layout lines up its text one way: text in it that lines
//! up another way stands in a box of its own that draws nothing ([`piece`]).

use super::*;

/// Words of no more letters than this are one line.
const ONE_LINE: usize = 60;

/// How words line up, and what put them so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Lined {
    pub(in crate::layout) words: Align,
    pub(in crate::layout) by: By,
}

/// What lines words up, which is how far down it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum By {
    /// Nothing did, or a style that says to start afresh: a heading cell's are in the middle.
    #[default]
    Nothing,
    /// A style's `text-align`: into a table too, in a page with a doctype.
    Style,
    /// `<center>`, or a box's `align` attribute: it moves the tables in it, and the words in those
    /// start at the left.
    Attribute,
}

/// Where the words of a part of a message stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Place {
    /// It has none.
    Wordless,
    All(Align),
    /// Some one way, some another.
    Apart,
}

/// As the value of `text-align`, or of an `align` that moves boxes too (`attribute`), says; inside,
/// `None`: as around it.
fn said(v: &str, attribute: bool) -> Option<Option<Lined>> {
    let v = v.trim().to_ascii_lowercase();
    Some(super::justified::read(&v)?.map(|(words, _)| {
        let by = match v.as_str() {
            _ if attribute || v.starts_with("-webkit-") || v.starts_with("-moz-") => By::Attribute,
            "start" | "initial" => By::Nothing,
            _ => By::Style,
        };
        Lined { words, by }
    }))
}

impl Node {
    /// How the words in it line up, given how those around it do, in a page with no doctype or an
    /// old one (`quirks`) or not.
    pub(in crate::layout) fn lined(&self, around: Lined, quirks: bool) -> Lined {
        let table = self.tag == "table";
        if !table && !self.is_box() {
            return around;
        }
        let says = self.says();
        // (One that says to go by what's around it does, in an old page too.)
        let afresh = table && (around.by == By::Attribute || (quirks && says != Some(None)));
        let around = if afresh { Lined::default() } else { around };
        match says {
            Some(says) => says.unwrap_or(around),
            None if self.tag == "center" => Lined { words: Align::Center, by: By::Attribute },
            None if self.tag == "th" && around.by == By::Nothing => Lined { words: Align::Center, by: By::Style },
            None => around,
        }
    }

    /// As it says itself: its style's `text-align`, else its `align` (a table's is where it sits).
    fn says(&self) -> Option<Option<Lined>> {
        let style = self.styles_as_written("text-align").iter().find_map(|v| said(v, false));
        // (A heading's, or one on `<center>`, moves its words alone.)
        let boxes_too = matches!(self.tag.as_str(), "div" | "p" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot");
        style.or_else(|| self.attr("align").filter(|_| self.tag != "table").and_then(|v| said(v, boxes_too)))
    }

    /// Whether it puts what's in it in the middle itself.
    pub(super) fn centres(&self, around: Lined, quirks: bool) -> bool {
        self.lined(around, quirks).words == Align::Center && (self.tag == "center" || self.says().is_some_and(|s| s.is_some()))
    }

    /// How the words in `inner`, it or something in it, line up ([`Node::lined`]); `None` when it
    /// isn't in it.
    pub(in crate::layout) fn lined_down_to(&self, inner: &Node, around: Lined, quirks: bool, depth: usize) -> Option<Lined> {
        let here = self.lined(around, quirks);
        if std::ptr::eq(self, inner) {
            return Some(here);
        }
        let mut kids = self.kids.iter().filter(|_| depth <= 8);
        kids.find_map(|k| if let Kid::El(e) = k { e.lined_down_to(inner, here, quirks, depth + 1) } else { None })
    }

    /// How each of a table's [`Node::rows`] lines up its cells: as it says, else as its group (a
    /// `<tbody>`) does, else as the table, whose own is `around`.
    pub(super) fn rows_lined(&self, around: Lined, quirks: bool) -> Vec<Lined> {
        let mut out = Vec::new();
        for k in &self.kids {
            let Kid::El(n) = k else { continue };
            match n.tag.as_str() {
                "tr" if !n.hidden() => out.push(n.lined(around, quirks)),
                "tbody" | "thead" | "tfoot" | "form" => out.extend(n.rows_lined(n.lined(around, quirks), quirks)),
                _ => {}
            }
        }
        out
    }

    /// Whether it's a box in a line of words (`inline-block`), narrower than the line: it goes
    /// where the line does, and how it lines up its own words moves nothing around it.
    pub(super) fn in_line(&self) -> bool {
        self.style("display").is_some_and(|d| d.trim().starts_with("inline-"))
            && self.style("float").is_none_or(|f| f.trim() == "none")
            && !matches!(self.width(), Some(Width::Percent(p)) if p >= 100)
    }

    /// Where its words (and pictures) stand, `kids[i]` of what it's in. A box in a line goes where
    /// the line does, unless it has the line to itself and several of its own, that line up
    /// otherwise.
    pub(super) fn place(&self, kids: &[Kid], i: usize, around: Lined, quirks: bool, depth: usize) -> Place {
        let inside = self.place_inside(around, quirks, depth);
        let as_around = inside == Place::Wordless || inside == Place::All(around.words) || !self.in_line();
        match inside {
            place if as_around => place,
            _ if self.several_lines() && alone_on_its_line(kids, i) => Place::Apart,
            _ => Place::All(around.words),
        }
    }

    fn place_inside(&self, around: Lined, quirks: bool, depth: usize) -> Place {
        if self.hidden() {
            return Place::Wordless;
        }
        if matches!(self.tag.as_str(), "img" | "input" | "hr") {
            return Place::All(around.words);
        }
        let here = self.lined(around, quirks);
        if depth > MAX_DEPTH * 4 {
            return Place::All(here.words);
        }
        mailcraft_model::work::steps(self.kids.len());
        let mut all = Place::Wordless;
        for (i, k) in self.kids.iter().enumerate() {
            let of = match k {
                Kid::Text(t) if t.chars().all(unseen) => continue,
                Kid::Text(_) => Place::All(here.words),
                Kid::El(n) => n.place(&self.kids, i, here, quirks, depth + 1),
            };
            match (all, of) {
                (_, Place::Wordless) => {}
                (Place::Wordless, _) => all = of,
                (a, b) if a == b => {}
                // A list, a quote or what keeps its spaces stays in one piece.
                _ => all = Place::Apart,
            }
        }
        // (Also when it's all in one part of it: a quote's only box.)
        if all == Place::Apart && !self.comes_apart() { Place::All(here.words) } else { all }
    }

    /// Whether the parts in it can be read one by one: what it says of them is known apart from it
    /// ([`colored`]), or written around each ([`super::marks`]).
    pub(super) fn comes_apart(&self) -> bool {
        let wraps = matches!(
            self.tag.as_str(),
            "div"
                | "center"
                | "section"
                | "article"
                | "main"
                | "header"
                | "footer"
                | "aside"
                | "nav"
                | "address"
                | "form"
                | "figure"
                | "font"
                | "span"
        );
        let keeps_spaces = || self.style("white-space").is_some_and(|w| w.starts_with("pre") || w == "break-spaces");
        (wraps || self.marks_words()) && !keeps_spaces()
    }

    /// Whether it has more than one line of words, as far as can be told.
    fn several_lines(&self) -> bool {
        /// `None` once it has; `letters` so far, and how many more parts are looked at.
        fn look(n: &Node, letters: &mut usize, left: &mut usize) -> Option<()> {
            n.kids.iter().try_for_each(|k| {
                *left = left.checked_sub(1)?;
                match k {
                    Kid::Text(t) => {
                        *letters = letters.saturating_add(t.trim().len());
                        (*letters <= ONE_LINE).then_some(())
                    }
                    Kid::El(n) if n.tag == "br" || block_tag(&n.tag) => None,
                    Kid::El(n) => look(n, letters, left),
                }
            })
        }
        look(self, &mut 0, &mut 200).is_none()
    }

    /// Whether a box that draws something (on `on`) is somewhere inside, with something in it, or a
    /// divider, or room with nothing in it. Kept once it's known: each box around asks again.
    pub(super) fn holds_a_box(&self, on: Option<[u8; 3]>, depth: usize) -> bool {
        if let Some((_, known)) = self.boxed.get().filter(|(of, _)| *of == on) {
            return known;
        }
        mailcraft_model::work::steps(self.kids.len());
        let holds = depth < MAX_DEPTH * 4
            && self.kids.iter().any(|k| match k {
                Kid::El(n) => {
                    let seen = |n: &Node| if n.holds_something(0) { n.draws_a_box(on) } else { n.spacer().is_some() || n.rule().is_some() };
                    !n.hidden() && (seen(n) || (n.comes_apart() && n.holds_a_box(on, depth + 1)) || n.quotes_a_box(on))
                }
                Kid::Text(_) => false,
            });
        self.boxed.set(Some((on, holds)));
        holds
    }

    /// Whether words or a picture are somewhere inside; kept once it's known.
    pub(super) fn holds_something(&self, depth: usize) -> bool {
        *self.something.get_or_init(|| {
            mailcraft_model::work::steps(self.kids.len());
            depth < MAX_DEPTH * 4
                && self.kids.iter().any(|k| match k {
                    Kid::Text(t) => !t.trim().is_empty(),
                    Kid::El(n) => !n.hidden() && (n.tag == "img" || n.holds_something(depth + 1)),
                })
        })
    }
}

impl Ctx {
    /// How the words in `n`, here, line up.
    pub(super) fn lined_in(&self, n: &Node) -> Lined {
        n.lined(self.lined, self.quirks)
    }

    /// Where a box of a set width (or a table) sits: as it says, else as `<center>` or an `align`
    /// puts it. (A style's `text-align` moves words alone, and a box in a line of them.)
    pub(super) fn sits(&self, n: &Node) -> Align {
        if n.in_line() {
            return self.lined.words;
        }
        n.own_place().unwrap_or(if self.lined.by == By::Attribute { self.lined.words } else { Align::Left })
    }

    /// `t` put `at` its place across the room here. One at the left is drawn where what it's in
    /// lines up its words ([`Table::align`]), so in centred words it's in a [`piece`] of its own.
    pub(super) fn put(&mut self, at: Align, mut t: Table) -> Block {
        t.align = at;
        let narrower = t.fit || t.width.is_some_and(|w| !matches!(w, Width::Percent(p) if p >= 100));
        if at == Align::Left && self.around.align != Align::Left && narrower {
            self.cells += 1;
            return piece(at, Block::Table(t));
        }
        Block::Table(t)
    }

    /// Whether the box in a line `kids[i]` is laid out as one: what it holds is laid out itself, or
    /// it has several lines that line up otherwise than what's around it and the line to itself.
    pub(super) fn stands_out(&self, kids: &[Kid], i: usize, n: &Node) -> bool {
        if !n.in_line() {
            return false;
        }
        if n.has_table(0) || (n.comes_apart() && n.holds_a_box(self.around.colour, 0)) {
            return true;
        }
        n.place(kids, i, self.lined, self.quirks, 0) == Place::Apart
    }

    /// `f` with words lined up as a table's row lines them up.
    pub(super) fn in_row<R>(&mut self, row: Option<Lined>, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let saved = self.lined;
        self.lined = row.unwrap_or(saved);
        let r = f(self);
        self.lined = saved;
        r
    }
}

/// Whether nothing is beside `kids[i]` on its line.
fn alone_on_its_line(kids: &[Kid], i: usize) -> bool {
    // (A line ends at a `<br>` or a box; past a few parts not seen, it's taken to.)
    const LOOKED_AT: usize = 20;
    let ends = |k: &Kid| match k {
        Kid::Text(t) if t.chars().all(unseen) => None,
        Kid::Text(_) => Some(false),
        Kid::El(n) if n.hidden() => None,
        Kid::El(n) => Some(n.tag == "br" || (n.is_box() && !n.in_line())),
    };
    let before = kids.get(..i).unwrap_or_default().iter().rev().take(LOOKED_AT).find_map(ends);
    let after = kids.get(i.saturating_add(1)..).unwrap_or_default().iter().take(LOOKED_AT).find_map(ends);
    before.unwrap_or(true) && after.unwrap_or(true)
}

/// Text (or a box) that lines up as `at`, otherwise than what it's in: as wide as its room, drawing
/// nothing.
pub(super) fn piece(at: Align, what: Block) -> Block {
    let cell = Cell { blocks: vec![what], align: at, span: 1, ..Default::default() };
    Block::Table(Table { rows: vec![vec![cell]], spacing: Some(0), padding: Some(0), ..Default::default() })
}

/// `b` as the words it is alone; else the table it is.
pub(crate) fn words_aside(b: Block) -> Result<Aside, Table> {
    let mut t = match b {
        Block::Text(lines) => return Ok(Aside { lines, own: None, beside: 0 }),
        Block::Table(t) => t,
    };
    let beside = std::mem::take(&mut t.beside);
    let (at, mut one) = settled(Align::Left, vec![Block::Table(t)]);
    match one.pop() {
        Some(Block::Text(lines)) => Ok(Aside { lines, own: Some(at), beside: beside[1] }),
        Some(Block::Table(t)) => Err(Table { beside, ..t }),
        None => Err(Table::default()),
    }
}

/// A block that's words alone ([`words_aside`]).
pub(crate) struct Aside {
    pub(crate) lines: crate::RichText,
    /// How they line up, when they're a [`piece`].
    pub(crate) own: Option<Align>,
    /// The room left of them, in pixels.
    pub(crate) beside: u16,
}

/// What a box that lines its text up as `at` holds: when that's one [`piece`], its text, lined up
/// as it is.
pub(super) fn settled(at: Align, mut blocks: Vec<Block>) -> (Align, Vec<Block>) {
    if let [Block::Table(t)] = blocks.as_mut_slice()
        && is_piece(t)
        && let Some(c) = t.rows.first_mut().and_then(|r| r.first_mut())
    {
        return (c.align, std::mem::take(&mut c.blocks));
    }
    (at, blocks)
}

/// Whether a table is a [`piece`] of words.
pub(in crate::layout) fn is_piece(t: &Table) -> bool {
    draws_nothing(t) && t.rows.iter().flatten().all(|c| matches!(c.blocks.as_slice(), [Block::Text(_)]))
}

/// Whether a table is one cell as wide as its room, with nothing drawn, and no room, around what
/// it holds.
fn draws_nothing(t: &Table) -> bool {
    t.width.is_none() && !t.fit && seen_through(t)
}

/// Whether a table, however wide, is one cell with nothing drawn, and no room, around what it
/// holds.
pub(super) fn seen_through(t: &Table) -> bool {
    let [row] = t.rows.as_slice() else { return false };
    let [c] = row.as_slice() else { return false };
    let no_room = |p: Option<u16>| p.is_none_or(|p| p == 0);
    no_room(t.spacing)
        && c.padding.map_or_else(|| no_room(t.padding), |p| p == [0; 4])
        && t.background.is_none()
        && t.background_image.is_none()
        && t.border.is_none()
        && t.radius.is_none()
        && t.beside == [0, 0]
        && c.beside == [0, 0]
        && c.background.is_none()
        && c.background_image.is_none()
        && c.radius.is_none()
        && c.height.is_none()
        && c.overlays.is_empty()
        && c.borders.iter().all(Option::is_none)
}

/// Whether a browser reads a page as old ones were written: one that says no doctype, or an old
/// one. (A style's `text-align` doesn't go into its tables.)
pub(crate) fn quirks(html: &str) -> bool {
    let start = crate::capped(html, 2_000).to_ascii_lowercase();
    let Some(d) = start.split_once("<!doctype").and_then(|(_, d)| d.split_once('>')).map(|(d, _)| d) else { return true };
    let old = ["dtd html 3", "dtd html 2", "dtd html 4.0 transitional", "dtd html 4.0 frameset", "//ietf//"];
    let loose = ["dtd html 4.01 transitional", "dtd html 4.01 frameset"];
    !d.trim_start().starts_with("html") || old.iter().any(|o| d.contains(o)) || (loose.iter().any(|l| d.contains(l)) && !d.contains("http"))
}

/// Whether a cell puts what it holds elsewhere than flowing text stands: in the middle, or at the
/// right (where Hebrew and Arabic stand by themselves).
pub(super) fn moves_its_words(c: &Cell) -> bool {
    match c.align {
        Align::Left => false,
        Align::Center => !c.blocks.is_empty(),
        Align::Right => c.blocks.iter().any(|b| match b {
            Block::Text(lines) => lines.iter().any(|l| !l.is_empty() && !right_to_left(l)),
            Block::Table(_) => true,
        }),
    }
}

/// Whether a line's first letter is one written from the right.
fn right_to_left(line: &[crate::Span]) -> bool {
    let first = line.iter().flat_map(|s| s.text.chars()).find(|c| c.is_alphabetic());
    first.is_some_and(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{feff}' | '\u{10800}'..='\u{10fff}' | '\u{1e800}'..='\u{1efff}'))
}
