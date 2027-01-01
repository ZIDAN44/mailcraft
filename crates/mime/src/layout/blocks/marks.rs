//! What an element says of its words that the layout doesn't know by itself: that they're bold, or
//! struck out, a quote's, an item of a list. An element read part by part, with a table or a box
//! in it, is written around each part of its words, so that they say so still.

use std::borrow::Cow;
use std::rc::Rc;

use super::*;
use crate::html::COPIED;

/// The most written around a part of a message (a hostile one's thousand elements, each around a
/// thousand parts).
const MOST: usize = 1_000;

/// What's written around each part of an element.
#[derive(Clone)]
pub(crate) struct Mark {
    open: String,
    close: String,
    goes: Goes,
    /// An item of a list: its bullet or number is before its first part alone.
    item: Option<Rc<std::cell::Cell<bool>>>,
}

/// The tables in the element a mark goes into.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Goes {
    /// All: a line under or through the words, their typeface.
    Everywhere,
    /// Those of a page with a doctype: in others, size, weight and slant start afresh.
    Inherited,
    /// Those that only put words one under another, as they'd be written without a layout: a
    /// list's bullets.
    Items,
    /// Those too, but no box that stands out: a quote's `>`.
    Quoted,
    /// The one it's written around, for its first words alone: the number of an item that starts
    /// with a table or columns, which a browser puts beside them. (It stood before what came after
    /// the table, or nowhere.)
    First,
    /// None: a colour behind the words.
    Nowhere,
}

impl Node {
    /// Whether it's an element that says how the words in it look.
    pub(super) fn marks_words(&self) -> bool {
        matches!(
            self.tag.as_str(),
            "b" | "strong"
                | "i"
                | "em"
                | "cite"
                | "u"
                | "ins"
                | "s"
                | "strike"
                | "del"
                | "big"
                | "small"
                | "sub"
                | "sup"
                | "code"
                | "tt"
                | "kbd"
                | "samp"
        )
    }

    /// What's written around each part of it: what [`colored`] doesn't tell of its words.
    fn mark(&self) -> Option<Mark> {
        let tag = self.tag.as_str();
        if self.is_title() || matches!(tag, "blockquote" | "pre") {
            let goes = if tag == "blockquote" { Goes::Quoted } else { Goes::Inherited };
            return Some(Mark { open: format!("<{tag}>"), close: format!("</{tag}>"), goes, item: None });
        }
        if matches!(tag, "dd" | "dt") {
            return Some(Mark { open: format!("<dl><{tag}>"), close: format!("</{tag}></dl>"), goes: Goes::Items, item: None });
        }
        if !self.marks_words() && !matches!(tag, "font" | "span") {
            return None;
        }
        // (A colour behind them, as far as their style goes: the rest of it [`colored`] tells.)
        let css: Vec<&str> = crate::css::pieces(self.attr("style").unwrap_or(""))
            .filter(|d| d.split_once(':').is_some_and(|(p, _)| p.trim().to_ascii_lowercase().starts_with("background")))
            .collect();
        let size = self.attr("size").filter(|_| tag == "font");
        if css.is_empty() && size.is_none() && !self.marks_words() {
            return None;
        }
        let goes = match tag {
            "u" | "ins" | "s" | "strike" | "del" | "code" | "tt" | "kbd" | "samp" => Goes::Everywhere,
            _ if css.is_empty() => Goes::Inherited,
            _ => Goes::Nowhere,
        };
        let mut attrs = Vec::new();
        if !css.is_empty() {
            attrs.push(("style".to_string(), css.join(";")));
        }
        attrs.extend(size.map(|s| ("size".to_string(), s.to_string())));
        let (mut open, close) = (String::new(), format!("</{tag}>"));
        write(&Kid::El(Node { tag: tag.to_string(), attrs, ..Default::default() }), &mut open);
        open.truncate(open.strip_suffix(close.as_str()).map_or(open.len(), str::len));
        Some(Mark { open, close, goes, item: None })
    }

    /// Whether it's a box that stands out from what's around it (a header, a button): a line around
    /// it, a picture or a colour behind it, other than a page's white.
    fn stands_apart(&self) -> bool {
        self.background_image().is_some() || self.lines().iter().any(Option::is_some) || self.background().is_some_and(|c| c.iter().any(|c| *c < 250))
    }

    /// Whether a box that stands out is somewhere inside, or a picture when `pictured`; kept once
    /// it's known (each quote around asks again).
    fn holds_apart(&self, pictured: bool, depth: usize) -> bool {
        let known = if pictured { &self.pictured } else { &self.apart };
        *known.get_or_init(|| {
            mailcraft_model::work::steps(self.kids.len());
            depth < MAX_DEPTH * 4
                && self.kids.iter().any(|k| match k {
                    Kid::El(n) => !n.hidden() && ((pictured && n.tag == "img") || n.stands_apart() || n.holds_apart(pictured, depth + 1)),
                    Kid::Text(_) => false,
                })
        })
    }

    /// Whether it's a quote with a box in it that stands out: read part by part, for the box to
    /// be one.
    pub(super) fn quotes_a_box(&self, on: Option<[u8; 3]>) -> bool {
        self.tag == "blockquote" && self.holds_a_box(on, 0) && self.holds_apart(false, 0)
    }

    /// Whether a table has a look of its own: columns, a colour or a set width, a picture or a
    /// button, not only words one under another.
    fn own_look(&self) -> bool {
        let drawn = |n: &Node| n.background_image().is_some() || n.background().is_some();
        let row = |(tr, row): &(&Node, Vec<&Node>)| {
            (row.len() > 1 || drawn(tr) || row.iter().any(|c| drawn(c))) && row.iter().any(|c| c.holds_something(0))
        };
        matches!(self.width(), Some(Width::Px(_))) || drawn(self) || self.rows().iter().any(row) || self.holds_apart(true, 0)
    }
}

impl Ctx {
    /// `f` with what `n` says of its words written around each part of it.
    pub(super) fn apart<R>(&mut self, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
        match n.mark() {
            Some(mark) => self.under(mark, f),
            None => f(self),
        }
    }

    fn under<R>(&mut self, mark: Mark, f: impl FnOnce(&mut Ctx) -> R) -> R {
        if self.marks.iter().map(|m| m.open.len()).sum::<usize>() + mark.open.len() > MOST {
            return f(self);
        }
        self.marks.push(mark);
        let r = f(self);
        self.marks.pop();
        r
    }

    /// `f` with the marks around a table that go on in it.
    pub(super) fn in_table<R>(&mut self, table: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
        if self.marks.is_empty() {
            return f(self);
        }
        let (quirks, own_look) = (self.quirks, table.own_look());
        self.only_marks(f, |goes| match goes {
            Goes::Everywhere => true,
            Goes::Inherited => !quirks,
            Goes::Items | Goes::Quoted => !own_look,
            Goes::First => true,
            Goes::Nowhere => false,
        })
    }

    /// `f`, for a column of a set width or the boxes side by side in `n`: a look of their own (one
    /// box with words, beside empty ones, has none).
    pub(super) fn in_columns<R>(&mut self, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let held = |row: &Vec<&Node>| row.iter().filter(|c| c.holds_something(0)).count();
        let rows = if self.marks.is_empty() { None } else { n.columns() };
        let alone = rows.as_ref().is_some_and(|rows| rows.iter().all(|r| held(r) <= 1));
        let apart = n.stands_apart() || rows.iter().flatten().flatten().any(|c| c.stands_apart());
        self.only_marks(f, |goes| match goes {
            Goes::Everywhere | Goes::Inherited => true,
            Goes::Items => alone,
            Goes::Quoted => alone && !apart,
            Goes::First => true,
            Goes::Nowhere => false,
        })
    }

    /// `f`, for what's in the box `n`.
    pub(super) fn in_box<R>(&mut self, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let apart = !self.marks.is_empty() && n.stands_apart();
        self.only_marks(f, |goes| goes != Goes::Quoted || !apart)
    }

    fn only_marks<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R, on: impl Fn(Goes) -> bool) -> R {
        if self.marks.iter().all(|m| on(m.goes)) {
            return f(self);
        }
        let unsaid = |m: &Mark| m.item.as_ref().is_some_and(|first| first.get());
        let kept = self.marks.iter().filter(|m| on(m.goes) || unsaid(m));
        let kept = kept.map(|m| Mark { goes: if on(m.goes) { m.goes } else { Goes::First }, ..m.clone() }).collect();
        let saved = std::mem::replace(&mut self.marks, kept);
        let r = f(self);
        self.marks = saved;
        r
    }

    /// `html`, a part of what's around it, as it's read.
    pub(super) fn marked<'a>(&self, html: &'a str) -> Cow<'a, str> {
        if self.marks.is_empty() {
            return html.into();
        }
        // (Spaces at its ends aren't seen; struck out, they were. In a `<pre>` they're its words'.)
        let pre = self.marks.iter().any(|m| m.open == "<pre>");
        let html = if pre { html } else { html.trim_matches(|c: char| c.is_ascii_whitespace()) };
        let (mut before, mut after) = (String::new(), Vec::with_capacity(self.marks.len()));
        // (In a title the text converter writes no quote's or list's marks.)
        let lists = ["<blockquote", "<ul", "<ol"].iter().any(|t| html.contains(t));
        for m in self.marks.iter().filter(|m| !(lists && m.open.starts_with("<h"))) {
            // An item's next part stands under its first.
            let next = m.item.as_ref().is_some_and(|first| !first.replace(false));
            if next && m.goes == Goes::First {
                continue;
            }
            let (open, close) = if next { ("<dl><dd>", "</dd></dl>") } else { (m.open.as_str(), m.close.as_str()) };
            before.push_str(open);
            after.push(close);
        }
        before.push_str(html);
        after.iter().rev().for_each(|close| before.push_str(close));
        before.into()
    }
}

/// A list with a table in it: each item that holds one read part by part, those between as they
/// are, all with their numbers.
pub(super) fn list(n: &Node, ctx: &mut Ctx, depth: usize) -> Vec<Block> {
    let counts = n.tag == "ol";
    let back = counts && n.attr("reversed").is_some();
    let kids: Vec<Kid> = n.kids.iter().flat_map(|k| parts(k, &mut ctx.copied, 0)).collect();
    let is_item = |k: &Kid| matches!(k, Kid::El(li) if li.tag == "li" && !li.hidden());
    let said = |v: Option<&str>| v.and_then(crate::html::number);
    let counted = || i32::try_from(kids.iter().filter(|k| is_item(k)).count()).unwrap_or(i32::MAX);
    let mut number = said(n.attr("start")).unwrap_or_else(|| if back { counted() } else { 1 });
    let mut parted = Parted { tag: &n.tag, out: Vec::new(), between: Vec::new(), from: number, next: number, loose: Vec::new() };
    for k in &kids {
        let Some(li) = (if let Kid::El(li) = k { Some(li) } else { None }).filter(|_| is_item(k)) else {
            parted.beside(k, ctx, depth);
            continue;
        };
        number = said(li.attr("value")).filter(|_| counts).unwrap_or(number);
        if li.is_laid_out(0) {
            parted.flush(ctx, depth);
            let open = format!("<{} start=\"{number}\"><li>", n.tag);
            let mark = Mark { open, close: format!("</li></{}>", n.tag), goes: Goes::Items, item: Some(Rc::new(std::cell::Cell::new(true))) };
            // (One whose own parts are side by side is read whole.)
            let inside = if li.columns().is_some() { std::slice::from_ref(k) } else { li.kids.as_slice() };
            parted.out.extend(colored(ctx, li, |ctx| ctx.under(mark, |ctx| blocks(inside, ctx, depth))));
        } else {
            if !parted.loose.is_empty() || (counts && number != parted.next) {
                parted.flush(ctx, depth);
            }
            if parted.between.is_empty() {
                parted.from = number;
            }
            parted.between.push(copy(k));
            parted.next = number.saturating_add(1);
        }
        number = if back { number.saturating_sub(1) } else { number.saturating_add(1) };
    }
    parted.flush(ctx, depth);
    parted.out
}

/// A list as [`list`] reads it, so far.
struct Parted<'a> {
    tag: &'a str,
    out: Vec<Block>,
    /// The items since, with no table in them, the number of their first, and that of the next.
    between: Vec<Kid>,
    from: i32,
    next: i32,
    /// What's in no item since.
    loose: Vec<Kid>,
}

impl Parted<'_> {
    /// What's in no item is read by itself. (A table in a list made again here would be read so for
    /// ever.)
    fn beside(&mut self, k: &Kid, ctx: &mut Ctx, depth: usize) {
        // (What's hidden is left out: a table in it, in a list made again here, was read so for ever.)
        if matches!(k, Kid::El(n) if n.hidden()) {
            return;
        }
        if matches!(k, Kid::Text(t) if t.chars().all(unseen)) {
            let to = if self.loose.is_empty() { &mut self.between } else { &mut self.loose };
            to.push(copy(k));
            return;
        }
        // (A list straight after an item stands under it.)
        if let Kid::El(inner) = k
            && matches!(inner.tag.as_str(), "ul" | "ol")
            && !inner.is_laid_out(0)
            && self.loose.is_empty()
            && let Some(Kid::El(above)) = self.between.iter_mut().rev().find(|k| matches!(k, Kid::El(li) if li.tag == "li"))
            && !above.hidden()
        {
            above.kids.push(copy(k));
            return;
        }
        if self.loose.is_empty() {
            self.flush(ctx, depth);
        }
        self.loose.push(copy(k));
    }

    fn flush(&mut self, ctx: &mut Ctx, depth: usize) {
        let kids = std::mem::take(&mut self.between);
        if kids.iter().any(|k| matches!(k, Kid::El(_))) {
            let list = Node { tag: self.tag.into(), attrs: vec![("start".into(), self.from.to_string())], kids, ..Default::default() };
            // (Each list made is one deeper: whatever's in it, they come to an end.)
            self.out.extend(blocks(&[Kid::El(list)], ctx, depth + 1));
        }
        let loose = std::mem::take(&mut self.loose);
        if !loose.is_empty() {
            let mark = Mark { open: "<dl><dd>".into(), close: "</dd></dl>".into(), goes: Goes::Items, item: None };
            self.out.extend(ctx.under(mark, |ctx| blocks(&loose, ctx, depth)));
        }
    }
}

/// `k` of a list as it is, or, when it holds items itself (`<b><li>`), each of those with it
/// inside, and what's between them in one of its own. (`copied`: the bytes written again so far,
/// at most [`COPIED`].)
fn parts(k: &Kid, copied: &mut usize, depth: usize) -> Vec<Kid> {
    /// How deep that's looked through.
    const DEEPEST: usize = 8;
    /// How many parts it comes apart in; `0` when it holds no item.
    fn held(n: &Node, depth: usize) -> usize {
        mailcraft_model::work::steps(n.kids.len());
        if depth >= DEEPEST || !n.comes_apart() {
            return 0;
        }
        let (mut parts, mut any) = (0usize, false);
        for k in &n.kids {
            let inside = match k {
                Kid::El(n) if n.tag == "li" => 1,
                Kid::El(n) => held(n, depth + 1),
                Kid::Text(_) => 0,
            };
            any |= inside > 0;
            parts = parts.saturating_add(inside.max(1));
        }
        if any { parts } else { 0 }
    }
    let Kid::El(n) = k else { return vec![copy(k)] };
    let held = if n.tag == "li" || n.hidden() { 0 } else { held(n, depth) };
    let again = n.attrs.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>().saturating_mul(held);
    if held == 0 || again > COPIED.saturating_sub(*copied) {
        return vec![copy(k)];
    }
    *copied += again;
    let shell = |kids: Vec<Kid>| Kid::El(Node { tag: n.tag.clone(), attrs: n.attrs.clone(), kids, ..Default::default() });
    let each: Vec<Kid> = n.kids.iter().flat_map(|k| parts(k, copied, depth + 1)).collect();
    let each = each.into_iter();
    each.map(|part| match part {
        Kid::El(mut li) if li.tag == "li" => {
            li.kids = vec![shell(std::mem::take(&mut li.kids))];
            Kid::El(li)
        }
        part => shell(vec![part]),
    })
    .collect()
}
