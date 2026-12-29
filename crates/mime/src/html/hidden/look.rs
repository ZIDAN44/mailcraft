//! How what's in an element looks: whether its reader sees it, as far as can be told from the
//! element's own style and from what it's in.

mod moves;

use moves::Moves;

use super::clipped::Room;
use super::reach::Away;
use crate::css::{By, Decl, FAINT, Length, length_of, number_of, pick};

/// Text moved this far left or up, in pixels, is off the page.
const OFF_PAGE: f32 = 500.0;
/// Moved this far, some of it may be.
const SIDE: f32 = 100.0;
/// Moved this far the other way, it's likely to be.
const FAR_RIGHT: f32 = 1024.0;
/// Text smaller than this can't be seen, nor in a box with less room.
const SMALL: f32 = 2.0;
/// No line is seen in a box lower than this, though it scrolls.
const LOW: f32 = 5.0;
/// Text smaller than this can hardly be.
const TINY: f32 = 5.0;
/// How high a line is when nothing says, of its text's size.
const LINE: f32 = 1.2;
/// How wide a message's text is taken to be, at most, when nothing says.
const COLUMN: f32 = 600.0;
/// The widest and narrowest what shares (`50%`) are of is taken to be.
const WHOLE: (f32, f32) = (0.0, 1024.0);
/// As far as a length that can't be told may go.
const ANY: f32 = 1e6;

/// Whether something is seen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Seen {
    #[default]
    Shown,
    /// It can't be told: for an AI agent, given and said to be.
    Unsure,
    /// It can't be told for sure, and is hidden as far as the message's reader is warned.
    Doubted,
    Hidden,
}

/// How an element is laid out, as far as it matters here.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Kind {
    /// In a line of text: it has no size of its own.
    Inline,
    InlineBlock,
    #[default]
    Block,
    /// A table or a part of one: it grows to what's in it.
    Table,
    /// It's as if it weren't there, but for what's in it.
    Contents,
}

/// From the least it can be to the most.
type Range = (f32, f32);

#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    /// It takes no place on the page at all, nor does anything in it.
    pub(super) absent: bool,
    /// It hides all it holds, whatever that says of itself.
    gone: Seen,
    opacity: f32,
    /// `visibility: hidden` here, its own or inherited: an element in it can be visible again.
    invisible: Seen,
    /// The size of its text. It's inherited until something sets its own: a template sets
    /// `font-size: 0` on its columns, to close the gaps between them, and a size on the text in
    /// them (issue #47: every word of a shipping notice was taken for hidden).
    size: Range,
    /// Its text is too small to see as a size is read elsewhere here, a share being of 16 pixels.
    tiny: bool,
    /// How far its first line starts from its edge (inherited).
    indent: Range,
    /// It starts further to the left than there's room for beside it.
    outdented: bool,
    /// In a box with no room, or in a line that's off the page: something in it can be placed
    /// elsewhere.
    moved: Seen,
    /// Off the page by where it's placed, or what it's in is.
    off: Seen,
    /// It's placed, or in something that is: what's placed in it is by where that is.
    anchored: bool,
    /// How far, when that's its own doing.
    pub(super) away: Option<Away>,
    /// How far, when that may still be on it, and what goes with it.
    pub(super) moves: Moves,
    /// It's off to the left in a box of no width of its own: a table in it with a column of
    /// `100%` makes it as wide as there's room for, and its other columns are on the page.
    stretches: bool,
    /// In something shown when the reader opens it, or in place of what can't be played.
    folded: Seen,
    /// The same, around the nearest `<details>`: its `<summary>` is shown.
    folded_outside: Seen,
    /// Its text is drawn in no colour.
    clear: bool,
    clear_fill: Option<bool>,
    pub(super) kind: Kind,
    /// What's in it is each in a box of its own (`display: flex`).
    pub(super) flexes: bool,
    /// It's beside the lines of what it's in, not between them.
    pub(super) beside: bool,
    /// How wide its text can be.
    pub(super) wide: f32,
    /// Its text isn't broken into lines where they don't fit (`white-space: nowrap`).
    pub(super) on_one_line: bool,
    /// It is where it's written on another (`white-space: pre`).
    pub(super) keeps_lines: bool,
    /// How high its lines are: so many times its text's size, or so many pixels (inherited).
    line: Result<f32, f32>,
    /// The room in it, when what's past it isn't shown.
    pub(super) room: Option<Room>,
    /// The room in the box it's in, of those: what's placed past it isn't shown.
    within: Option<Room>,
    /// The room above it, and above what's in it.
    pub(super) above: f32,
    pub(super) inside: f32,
    /// How high it is at least, whatever is in it.
    pub(super) high: f32,
}

impl Default for Look {
    fn default() -> Look {
        Look {
            absent: false,
            gone: Seen::Shown,
            opacity: 1.0,
            invisible: Seen::Shown,
            size: (16.0, 16.0),
            tiny: false,
            indent: (0.0, 0.0),
            outdented: false,
            moved: Seen::Shown,
            off: Seen::Shown,
            anchored: false,
            away: None,
            moves: Moves::default(),
            stretches: false,
            folded: Seen::Shown,
            folded_outside: Seen::Shown,
            clear: false,
            clear_fill: None,
            kind: Kind::Block,
            flexes: false,
            beside: false,
            wide: COLUMN,
            on_one_line: false,
            keeps_lines: false,
            line: Ok(LINE),
            room: None,
            within: None,
            above: 0.0,
            inside: 0.0,
            high: 0.0,
        }
    }
}

/// How an element is laid out when nothing says.
fn usual(name: &str) -> Kind {
    match name {
        "table" | "tbody" | "thead" | "tfoot" | "tr" | "td" | "th" | "caption" | "col" | "colgroup" => Kind::Table,
        "img" | "input" | "button" | "textarea" | "select" | "object" | "video" | "audio" | "canvas" | "iframe" | "meter" | "progress" => {
            Kind::InlineBlock
        }
        "html" | "body" | "address" | "article" | "aside" | "blockquote" | "center" | "dd" | "details" | "dialog" | "dir" | "div" | "dl" | "dt"
        | "fieldset" | "figcaption" | "figure" | "footer" | "form" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "header" | "hgroup" | "hr"
        | "legend" | "li" | "listing" | "main" | "marquee" | "menu" | "nav" | "ol" | "optgroup" | "option" | "p" | "plaintext" | "pre" | "search"
        | "section" | "summary" | "ul" | "xmp" => Kind::Block,
        _ => Kind::Inline,
    }
}

/// A declared value that leaves a property as if it weren't declared, for one not inherited.
fn none(value: &str) -> bool {
    matches!(value, "initial" | "unset" | "revert" | "auto")
}

/// `value`'s length in `size`d text, a share of it one of `whole`; between any when it can't be
/// told.
fn range(value: &str, size: Range, whole: Range) -> Range {
    let of = |em, whole| length_of(value, By { em, whole });
    match (of(size.0, whole.0), of(size.1, whole.1)) {
        (Length::Px(a), Length::Px(b)) => (a.min(b), a.max(b)),
        _ => (-ANY, ANY),
    }
}

/// Whether text is moved off the page, `by` so far to the left or up.
fn off_page(by: Range) -> Seen {
    match by {
        (_, most) if most <= -OFF_PAGE => Seen::Hidden,
        (least, most) if least <= -SIDE || most >= FAR_RIGHT => Seen::Unsure,
        _ => Seen::Shown,
    }
}

/// How big `<font size="…">` makes text, as a browser reads it: digits, a sign before them or not.
fn font_attr(value: &str) -> Option<f32> {
    let value = value.trim_start();
    let digits = value.strip_prefix(['+', '-']).unwrap_or(value);
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    crate::layout::font_attr_px(value.get(..value.len() - digits.len() + end)?)
}

/// Whether an element has the attribute `name`, whatever it says: looked for with the quoted
/// values left out.
fn has(tag: &str, name: &str) -> bool {
    if !tag.contains(|c: char| c.is_whitespace() || c == '/') {
        return false;
    }
    let mut names = String::with_capacity(tag.len());
    let mut quote = None;
    for c in tag.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, c) => names.push(c.to_ascii_lowercase()),
        }
    }
    names.split(|c: char| c.is_whitespace() || c == '/').skip(1).any(|a| a.split('=').next() == Some(name))
}

/// An element's own style.
struct Own<'d>(&'d [Decl]);

impl<'d> Own<'d> {
    fn get(&self, prop: &str) -> Option<&'d str> {
        pick(self.0, prop)
    }

    /// The same, `None` when it says nothing of its own.
    fn set(&self, prop: &str) -> Option<&'d str> {
        self.get(prop).filter(|v| !none(v))
    }

    /// Whether a side of a box (`width`, `height`) leaves what's in it no room: under two pixels.
    /// Not a share of what's around it (`width: 1%`).
    fn small(&self, side: &str, size: Range) -> Seen {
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

    /// Whether its size leaves its text no room, its overflow hidden.
    fn no_room(&self, size: Range) -> Seen {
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
        // (A number alone is that many times its text's size.)
        let line = |v: &str| if let Length::Px(times) = number_of(v) { times * size.1 } else { range(v, size, size).1 };
        if high == Seen::Shown && y == Seen::Hidden && self.set("line-height").is_some_and(|v| line(v) < SMALL) {
            high = Seen::Unsure;
        }
        // (Scrolled to in a box lower than half a line, it's still not read.)
        let least = |prop: &str| self.set(prop).filter(|v| !v.ends_with('%')).map(|v| range(v, size, WHOLE).1 >= (size.1 / 2.0).max(LOW));
        let low = [least("height"), least("max-height")].contains(&Some(false)) && least("min-height") != Some(true);
        if y == Seen::Unsure && low {
            high = high.max(Seen::Unsure);
        }
        let mut wide = self.small("width", size);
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

    /// Whether what's past it to its right, and below it, isn't shown, its own or by being in one
    /// that is: `None` when all is.
    fn room(&self, wide: f32, size: Range) -> Option<Room> {
        let cuts = |axis: &str| matches!(self.get(axis), Some("hidden" | "clip"));
        let (x, y) = (cuts("overflow-x"), cuts("overflow-y"));
        if !x && !y {
            return None;
        }
        let px = |prop: &str| {
            let v = self.set(prop).filter(|v| !v.ends_with('%'))?;
            Some(range(v, size, (0.0, 0.0)).1).filter(|px| *px < ANY)
        };
        let least = |a: Option<f32>, b: Option<f32>| a.into_iter().chain(b).reduce(f32::min);
        let mut high = least(px("height"), px("max-height")).filter(|_| y).unwrap_or(f32::INFINITY);
        high = match self.get("min-height") {
            Some("max-content") => f32::INFINITY,
            _ => high.max(px("min-height").unwrap_or(0.0)),
        };
        for side in ["padding-top", "padding-bottom"] {
            high += px(side).unwrap_or(0.0);
        }
        Some(Room { high, wide: if x { wide } else { ANY } })
    }

    /// How far its own place puts it off the page; `grows`: its lines are as long as what's in them.
    fn away(&self, size: Range, grows: bool) -> Away {
        let far = |prop: &str| self.set(prop).map(|v| -range(v, size, WHOLE).1).filter(|by| *by >= OFF_PAGE);
        Away { left: far("left"), up: far("top"), from_there: false, grows }
    }

    /// Whether it's placed by a side of what it's in, not by where it would be.
    fn beside(&self) -> bool {
        matches!(self.get("position"), Some("absolute" | "fixed" | "var()" | "inherit"))
    }

    /// Whether its own place puts it off the page: `left: -9999px`.
    fn off_page(&self, placed: bool, size: Range) -> Seen {
        let by = |prop: &str| self.set(prop).map_or((0.0, 0.0), |v| range(v, size, WHOLE));
        // (A page goes down as far as what's on it.)
        // (And up from where it is on it, a little may be nothing: [`Look::up`].)
        let up = |prop: &str| match off_page((by(prop).0, by(prop).1.min(0.0))) {
            Seen::Unsure if by(prop).0 > -OFF_PAGE => Seen::Shown,
            seen => seen,
        };
        let pushed = off_page((0.0, by("padding-left").1));
        // To the right, out of a box that's on that side, or as far as anything goes.
        // (One that's inherited is no further than what it's in is.)
        let right = if self.get("margin-right") == Some("inherit") { 0.0 } else { by("margin-right").0 };
        let sided = placed || matches!(self.get("float"), Some("right" | "inline-end" | "var()"));
        let right = if right <= if sided { -SIDE } else { -FAR_RIGHT } { Seen::Unsure } else { Seen::Shown };
        let margins = off_page(by("margin-left")).max(up("margin-top")).max(pushed).max(right).min(Seen::Unsure);
        if !placed {
            return margins;
        }
        let back = |prop: &str| {
            let (least, most) = by(prop);
            match (-most, -least) {
                // (From where it would be: to the left.)
                (least, _) if prop == "right" && !self.beside() && least <= -SIDE => Seen::Unsure,
                // (So far from its other side, it's still on the page.)
                (least, most) if prop == "bottom" && least > -OFF_PAGE && most < FAR_RIGHT => Seen::Shown,
                (least, most) if least > -OFF_PAGE && most < SIDE => Seen::Shown,
                _ => Seen::Unsure,
            }
        };
        let off = off_page(by("left")).max(up("top")).max(back("right")).max(back("bottom")).max(margins);
        // (One takes it back from the other.)
        if right == Seen::Shown { off } else { off.min(Seen::Unsure) }
    }

    /// Whether it could be back on the page, in something off it.
    fn comes_back(&self, size: Range) -> bool {
        let far = |prop: &str| self.set(prop).is_some_and(|v| range(v, size, WHOLE).1 >= OFF_PAGE);
        let right = self.set("margin-right").is_some_and(|v| range(v, size, WHOLE).0 <= -SIDE);
        right || self.get("transform") == Some("set") || ["left", "top", "margin-left", "margin-top"].into_iter().any(far)
    }
}

impl Look {
    /// How what's in an element looks, `self` being how what's around it does: its opening `tag`,
    /// its `name` and its own style's `decls` (`mso_hide`: hidden from Outlook counts).
    pub(super) fn within(&self, tag: &str, name: &str, decls: &[Decl], mso_hide: bool) -> Look {
        let mut me = Look { room: None, above: 0.0, inside: 0.0, high: 0.0, ..*self };
        (me.beside, me.away, me.moves) = (false, None, Moves::default());
        let own = Own(decls);
        let hidden = has(tag, "hidden");
        // `hidden` is a `display: none` any other takes the place of.
        let display = own.get("display");
        let (kind, gone) = match display {
            Some("none") => (Kind::Contents, Seen::Hidden),
            None | Some("revert") if hidden => (Kind::Contents, Seen::Hidden),
            None | Some("revert") => (usual(name), Seen::Shown),
            Some("initial" | "unset" | "inline") => (Kind::Inline, Seen::Shown),
            Some("inherit") => (self.kind, Seen::Shown),
            Some("contents") => (Kind::Contents, Seen::Shown),
            Some("inline-block" | "inline-flex") => (Kind::InlineBlock, Seen::Shown),
            Some("table" | "inline-table") => (Kind::Table, Seen::Shown),
            Some("block" | "flex") => (Kind::Block, Seen::Shown),
            _ => (usual(name), Seen::Unsure),
        };
        me.absent |= gone == Seen::Hidden;
        me.gone = me.gone.max(gone);
        if mso_hide && own.get("mso-hide") == Some("all") {
            me.gone = Seen::Hidden;
        }
        let position = own.get("position");
        me.beside = own.beside() || own.set("float").is_some_and(|f| f != "none");
        me.kind = match kind {
            Kind::Inline if me.beside || self.flexes => Kind::Block,
            // A cell on its own there is no part of a table.
            Kind::Table if self.flexes && name != "table" && display != Some("table") => Kind::Block,
            kind => kind,
        };
        if me.kind == Kind::Table && me.stretches {
            me.off = me.off.min(Seen::Doubted);
        }
        me.flexes = match display {
            Some("flex" | "inline-flex") => true,
            Some("inherit" | "contents") => self.flexes,
            _ => false,
        };
        me.folds(tag, name);
        me.sized(tag, name, &own);
        // (A cell laid out as something else has a box around it that isn't written.)
        if usual(name) == Kind::Table && kind != Kind::Table && off_page(me.indent).max(off_page(self.indent)) != Seen::Shown {
            me.gone = me.gone.max(Seen::Unsure);
        }
        me.inked(tag, name, &own);
        me.lined(name, &own);
        if own.get("x-other") == Some("set") {
            me.gone = me.gone.max(Seen::Unsure);
        }
        me.invisible = match own.get("visibility") {
            Some("hidden" | "collapse") => Seen::Hidden,
            Some("visible" | "initial") => Seen::Shown,
            None | Some("inherit" | "unset" | "revert") => me.invisible,
            _ => Seen::Unsure,
        };
        if me.kind == Kind::Contents {
            return me;
        }
        me.measured(tag, name, &own);
        if decls.is_empty() {
            return me;
        }
        match own.set("opacity").map(number_of) {
            None => {}
            Some(Length::Px(n)) => me.opacity *= n.clamp(0.0, 1.0),
            Some(_) => me.gone = me.gone.max(Seen::Unsure),
        }
        if me.opacity < 0.05 {
            me.gone = Seen::Hidden;
        } else if me.opacity < FAINT {
            me.gone = me.gone.max(Seen::Unsure);
        }
        let set = |prop: &str| matches!(own.get(prop), Some("set" | "var()"));
        let boxed = me.kind != Kind::Inline;
        if set("clip-path")
            || set("filter")
            || set("mask")
            || set("zoom")
            || (set("clip") && me.beside)
            || (boxed && (set("transform") || set("scale") || set("translate") || own.get("content-visibility") == Some("hidden")))
        {
            me.gone = me.gone.max(Seen::Unsure);
        }
        let placed = !matches!(position, None | Some("static" | "sticky" | "-webkit-sticky" | "initial" | "unset" | "revert"));
        // Placed by itself, it isn't cut off with what it's in, nor moved with it for sure.
        if own.beside() || own.comes_back(me.size) {
            (me.moved, me.off) = (me.moved.min(Seen::Doubted), me.off.min(Seen::Doubted));
            me.indent.1 = me.indent.1.max(0.0);
        }
        let off = own.off_page(placed, me.size);
        if off == Seen::Hidden {
            me.stretches = me.beside && own.set("width").is_none() && own.set("max-width").is_none();
            let from_there = me.anchored || !me.beside;
            me.away = Some(Away { from_there, ..own.away(me.size, me.stretches) });
        }
        me.moves = own.moves(boxed, placed, &me, self.flexes);
        me.anchored |= placed;
        me.off = me.off.max(off);
        me.placed(&own, placed, position == Some("fixed"));
        if matches!(me.kind, Kind::Block | Kind::InlineBlock) {
            // (A cell stays one on a page that doesn't say it follows the standard, and grows.)
            let most = if usual(name) == Kind::Table { Seen::Doubted } else { Seen::Hidden };
            me.moved = me.moved.max(own.no_room(me.size).min(most));
        }
        me
    }

    /// Whether where it's placed is past what's shown: of the box it's in, or of the window for
    /// one that stays where it is as the page is scrolled.
    fn placed(&mut self, own: &Own<'_>, placed: bool, fixed: bool) {
        if !placed {
            return;
        }
        let far = |prop: &str, room: f32| {
            let share = if fixed { WHOLE } else { (0.0, 0.0) };
            own.set(prop).map(|v| range(v, self.size, share).1).is_some_and(|by| by >= room)
        };
        let room = if fixed { Some(Room { high: OFF_PAGE, wide: FAR_RIGHT }) } else { self.within };
        // (One that grows to what's in it doesn't for what's placed.)
        if room.is_some_and(|r| far("top", if r.high.is_finite() { r.high } else { OFF_PAGE }) || far("left", r.wide)) {
            self.moved = self.moved.max(Seen::Unsure);
        }
    }

    /// The room in it, for the lines of its text, and what it takes of the one it's in.
    fn measured(&mut self, tag: &str, name: &str, own: &Own<'_>) {
        if self.kind == Kind::Inline && name != "img" {
            return;
        }
        let px = |prop: &str, whole: f32| own.set(prop).map(|v| range(v, self.size, (whole, whole)).1).filter(|px| *px < ANY);
        let high = |prop: &str| own.set(prop).filter(|v| !v.ends_with('%')).and_then(|_| px(prop, 0.0));
        let written = |side: &str| {
            let said = matches!(name, "img" | "table" | "td" | "th" | "tr").then(|| crate::html::tag_attr(tag, side)).flatten()?;
            said.trim().trim_end_matches("px").trim().parse::<f32>().ok().filter(|px| *px >= 0.0)
        };
        let wide = [px("width", self.wide).or_else(|| written("width")), px("max-width", self.wide)].into_iter().flatten().reduce(f32::min);
        let above = (high("margin-top").unwrap_or(0.0).max(0.0), high("padding-top").unwrap_or(0.0));
        let least = high("height").or_else(|| written("height")).unwrap_or(0.0).max(high("min-height").unwrap_or(0.0));
        if let Some(wide) = wide {
            self.wide = wide.max(px("min-width", self.wide).unwrap_or(0.0));
        }
        (self.above, self.inside) = above;
        self.high = least;
        // (A cell grows to what's in it.)
        let grows = usual(name) == Kind::Table || self.kind == Kind::Table;
        self.room = own.room(self.wide, self.size).filter(|_| !grows);
        self.within = self.room.or(self.within);
    }

    pub(super) fn size(&self) -> Range {
        self.size
    }

    /// How high a line of its text is.
    pub(super) fn line(&self) -> f32 {
        match self.line {
            Ok(times) => times * self.size.1,
            Err(px) => px,
        }
    }

    /// It isn't shown in the window, and it is in a browser.
    pub(super) fn doubted(&mut self) {
        self.gone = self.gone.max(Seen::Doubted);
    }

    /// What's shown once the reader opens it, or never where it isn't needed: MailCraft's window
    /// shows it all.
    fn folds(&mut self, tag: &str, name: &str) {
        match name {
            // (Shown when something opens it.)
            _ if has(tag, "popover") => self.folded = Seen::Unsure,
            "summary" => self.folded = self.folded_outside,
            "details" | "dialog" if !has(tag, "open") => {
                self.folded_outside = self.folded;
                self.folded = Seen::Unsure;
            }
            "details" => self.folded_outside = self.folded,
            // (In a drawing, or a formula, words can be anywhere, or nowhere.)
            "title" | "datalist" | "select" | "video" | "audio" | "canvas" | "object" | "iframe" | "noembed" | "noframes" | "rp" | "meter"
            | "progress" | "svg" | "text" | "annotation" | "annotation-xml" => {
                self.folded = Seen::Unsure;
            }
            _ => {}
        }
    }

    /// The size of its text, and how far its first line starts from its edge.
    fn sized(&mut self, tag: &str, name: &str, own: &Own<'_>) {
        let around = self.size;
        let mut set = |size: Range| {
            self.size = size;
            // (As the layout has it, where a share is one of 16 pixels.)
            self.tiny &= size.0 < SMALL;
        };
        match own.get("font-size") {
            Some("inherit" | "unset") => {}
            None | Some("revert") => match name {
                "font" if own.get("font-size").is_none() => {
                    if let Some(px) = crate::html::tag_attr(tag, "size").and_then(font_attr) {
                        set((px, px));
                    }
                }
                // Theirs, whatever is around them.
                "button" | "textarea" | "select" | "input" => set((13.0, 13.0)),
                // A page that doesn't say it follows the standard starts again in a table.
                "table" if around.0 < SMALL => self.size.1 = around.1.max(16.0),
                _ => {}
            },
            Some(v) => {
                let px = |v: &str| {
                    Some(match v {
                        "xx-small" => 9.0,
                        "x-small" => 10.0,
                        "small" => 13.0,
                        "medium" | "initial" => 16.0,
                        "large" => 18.0,
                        "x-large" => 24.0,
                        "xx-large" => 32.0,
                        "xxx-large" => 48.0,
                        _ => return None,
                    })
                };
                match (px(v), v) {
                    (Some(px), _) => set((px, px)),
                    (_, "smaller") => set((around.0 / 1.2, around.1 / 1.2)),
                    (_, "larger") => set((around.0 * 1.2, around.1 * 1.2)),
                    _ => {
                        let mut size = range(v, around, around);
                        size = (size.0.max(0.0), size.1.max(0.0));
                        let here = crate::layout::font_px(v);
                        // Where a share is one of 16 pixels, it can be seen.
                        if size.1 < SMALL && here.is_some_and(|px| px >= SMALL) {
                            size.1 = SMALL;
                        }
                        set(size);
                        let nothing = v.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%').parse::<f32>().is_ok_and(|n| n <= 0.0);
                        if nothing || size.1 < SMALL {
                            self.tiny = true;
                        } else if let Some(px) = here {
                            self.tiny = px < SMALL && size.0 < SMALL;
                        }
                    }
                }
            }
        }
        match own.get("text-indent") {
            Some("initial") => (self.indent, self.outdented) = ((0.0, 0.0), false),
            // These start with none, whatever is around them.
            None | Some("revert") if matches!(name, "table" | "button" | "textarea" | "select" | "input") => {
                (self.indent, self.outdented) = ((0.0, 0.0), false);
            }
            None | Some("inherit" | "unset" | "revert") => {}
            Some(v) => {
                self.indent = range(v, self.size, WHOLE);
                // (Word's hang by as much as the lines after them are moved in.)
                let beside = |side: &str| own.set(side).map_or(0.0, |v| range(v, self.size, WHOLE).0.max(0.0));
                self.outdented = self.indent.0 + beside("margin-left") + beside("padding-left") <= -SIDE;
            }
        }
    }

    /// How its text is broken into lines, and how high they are.
    fn lined(&mut self, name: &str, own: &Own<'_>) {
        match own.get("white-space") {
            Some("nowrap") => (self.on_one_line, self.keeps_lines) = (true, false),
            Some("pre") => (self.on_one_line, self.keeps_lines) = (true, true),
            Some("pre-wrap") => (self.on_one_line, self.keeps_lines) = (false, true),
            Some("normal" | "initial") => (self.on_one_line, self.keeps_lines) = (false, false),
            None | Some("revert") => match name {
                "pre" | "xmp" | "listing" | "plaintext" => (self.on_one_line, self.keeps_lines) = (true, true),
                "textarea" => (self.on_one_line, self.keeps_lines) = (false, true),
                "nobr" => self.on_one_line = true,
                _ => {}
            },
            _ => {}
        }
        match own.get("line-height") {
            None | Some("inherit" | "unset" | "revert") => {}
            Some("normal" | "initial") => self.line = Ok(LINE),
            // (A number alone is that many times each text's own size.)
            Some(v) => match (number_of(v), v.ends_with('%')) {
                (Length::Px(times), false) => self.line = Ok(times),
                _ => self.line = Err(range(v, self.size, self.size).1),
            },
        }
    }

    /// Whether its text is drawn in a colour.
    fn inked(&mut self, tag: &str, name: &str, own: &Own<'_>) {
        match own.get("color") {
            Some("transparent") => self.clear = true,
            Some("set" | "initial") => self.clear = false,
            // A link has its own colour, and a `<font>` can.
            None | Some("revert") if name == "a" || (name == "font" && has(tag, "color")) => self.clear = false,
            _ => {}
        }
        match own.get("-webkit-text-fill-color") {
            Some("transparent") => self.clear_fill = Some(true),
            Some("set") => self.clear_fill = Some(false),
            Some("initial") => self.clear_fill = None,
            _ => {}
        }
    }

    /// In a line of text that's moved, or not: with what's in it, whatever that says.
    pub(super) fn moved_with(&mut self, decls: &[Decl], line: Seen) {
        let inline = self.kind == Kind::InlineBlock || Own(decls).get("display") == Some("inline-table");
        if inline && !self.beside {
            self.moved = self.moved.max(line);
        }
    }

    /// Whether the element itself is seen.
    pub(super) fn seen(&self) -> Seen {
        self.gone.max(self.invisible).max(self.moved).max(self.off).max(self.folded)
    }

    /// Moved up, it may be above the page, or some of it.
    pub(super) fn raised(&mut self) {
        self.off = self.off.max(Seen::Unsure);
    }

    /// The same, in a part of a box off the page that may reach onto it.
    pub(super) fn reaching(&self) -> Look {
        Look { off: self.off.min(Seen::Doubted), ..*self }
    }

    /// Whether text right in it is, on its first line (`first`) or not.
    pub(super) fn text(&self) -> Seen {
        let small = match self.size {
            (_, most) if most < SMALL => Seen::Hidden,
            (least, _) if least < SMALL && self.tiny => Seen::Doubted,
            (least, _) if least < TINY => Seen::Unsure,
            _ => Seen::Shown,
        };
        let clear = if self.clear_fill.unwrap_or(self.clear) { Seen::Unsure } else { Seen::Shown };
        self.seen().max(small).max(clear)
    }

    /// Whether the first line of the text in it is on the page.
    pub(super) fn first_line(&self) -> Seen {
        match off_page(self.indent) {
            Seen::Shown if self.indent.1 >= OFF_PAGE => Seen::Unsure,
            Seen::Unsure if self.indent.0 > -OFF_PAGE && self.indent.1 < FAR_RIGHT && !self.outdented => Seen::Shown,
            seen => seen,
        }
    }

    /// How far to the left of the page that line begins.
    pub(super) fn line_away(&self) -> f32 {
        -self.indent.1
    }
}

/// Whether a picture is too small to see (what counts who opened a message), by its style's size,
/// or its attributes' where that sets none.
pub(super) fn dot(tag: &str, decls: &[Decl]) -> bool {
    let own = Own(decls);
    let least = |v: &str| range(v, (16.0, 16.0), (100.0, WHOLE.1)).1 <= SMALL;
    let written = |side: &str| {
        crate::html::tag_attr(tag, side).is_some_and(|v| v.trim().trim_end_matches("px").trim().parse::<f32>().is_ok_and(|n| n <= SMALL))
    };
    let tiny = |side: &str| own.set(&format!("max-{side}")).is_some_and(least) || own.set(side).map_or_else(|| written(side), least);
    tiny("width") && tiny("height")
}

/// Whether declarations could hide the words of what they're for, by themselves or with others: in
/// a rule that isn't read ([`crate::css::Sheet::unsure`]).
pub(crate) fn could_hide(decls: &[Decl]) -> bool {
    let text = (16.0, 16.0);
    decls.iter().any(|d| {
        let v = d.value.as_str();
        let long = || Some(v).filter(|v| !none(v)).map(|v| range(v, text, WHOLE));
        match d.prop.as_str() {
            // (What it's moved by is told by its own.)
            "animation" | "flex" | "float" | "position" | "line-height" => false,
            _ if v == "var()" => !d.prop.starts_with("padding") && !d.prop.starts_with("overflow") && !d.prop.contains("color"),
            "display" => matches!(v, "none" | "revert-layer"),
            "visibility" => matches!(v, "hidden" | "collapse"),
            "mso-hide" => v == "all",
            "opacity" => !none(v) && !matches!(number_of(v), Length::Px(n) if n >= FAINT),
            "font-size" => Look::default().within("", "", std::slice::from_ref(d), false).text() != Seen::Shown,
            "text-indent" | "left" | "top" | "margin-left" | "margin-right" | "margin-top" | "margin-bottom" | "right" | "bottom"
            | "padding-left" => long().is_some_and(|(a, b)| a <= -SIDE || b >= OFF_PAGE),
            "height" | "max-height" | "width" | "max-width" => long().is_some_and(|(a, _)| (a < TINY && !v.ends_with('%')) || v == "0%"),
            "x-other" => v == "set",
            "content-visibility" => v == "hidden",
            "clip" | "clip-path" | "transform" | "scale" | "translate" | "filter" | "mask" | "zoom" => v == "set",
            "color" | "-webkit-text-fill-color" => v == "transparent",
            _ => false,
        }
    })
}
