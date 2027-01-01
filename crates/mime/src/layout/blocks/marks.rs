//! What an element says of its words that the layout doesn't know by itself: that they're bold, or
//! struck out, a quote's, an item of a list. An element read part by part, with a table or a box
//! in it, is written around each part of its words, so that they say so still.

use std::borrow::Cow;
use std::rc::Rc;

use super::*;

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
    /// quote's `>`, a list's bullets.
    Words,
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
            return Some(Mark { open: format!("<{tag}>"), close: format!("</{tag}>"), goes: Goes::Words, item: None });
        }
        if matches!(tag, "dd" | "dt") {
            return Some(Mark { open: format!("<dl><{tag}>"), close: format!("</{tag}></dl>"), goes: Goes::Words, item: None });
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

    /// Whether a table has a look of its own: columns, a colour or a set width, not only words one
    /// under another.
    fn own_look(&self) -> bool {
        let drawn = |n: &Node| n.background_image().is_some() || n.background().is_some();
        let row = |(tr, row): &(&Node, Vec<&Node>)| {
            (row.len() > 1 || drawn(tr) || row.iter().any(|c| drawn(c))) && row.iter().any(|c| c.holds_something(0))
        };
        matches!(self.width(), Some(Width::Px(_))) || drawn(self) || self.rows().iter().any(row)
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
            Goes::Words => !own_look,
            Goes::Nowhere => false,
        })
    }

    /// `f`, for a column of a set width or the boxes side by side in `n`: a look of their own (one
    /// box with words, beside empty ones, has none).
    pub(super) fn in_columns<R>(&mut self, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let held = |row: &Vec<&Node>| row.iter().filter(|c| c.holds_something(0)).count();
        let alone = !self.marks.is_empty() && n.columns().is_some_and(|rows| rows.iter().all(|r| held(r) <= 1));
        self.only_marks(f, |goes| matches!(goes, Goes::Everywhere | Goes::Inherited) || (alone && goes == Goes::Words))
    }

    fn only_marks<R>(&mut self, f: impl FnOnce(&mut Ctx) -> R, on: impl Fn(Goes) -> bool) -> R {
        if self.marks.iter().all(|m| on(m.goes)) {
            return f(self);
        }
        let kept = self.marks.iter().filter(|m| on(m.goes)).cloned().collect();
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
    let first = n.attr("start").and_then(|s| s.trim().parse::<i32>().ok()).unwrap_or(1);
    let numbered =
        |from: i32, kids: Vec<Kid>| Kid::El(Node { tag: n.tag.clone(), attrs: vec![("start".into(), from.to_string())], kids, ..Default::default() });
    let (mut out, mut number) = (Vec::new(), first);
    let (mut between, mut from) = (Vec::new(), first);
    for k in &n.kids {
        let item = matches!(k, Kid::El(li) if li.tag == "li" && !li.hidden());
        match k {
            Kid::El(li) if item && li.is_laid_out(0) => {
                if !between.is_empty() {
                    out.extend(blocks(&[numbered(from, std::mem::take(&mut between))], ctx, depth));
                }
                let open = format!("<{} start=\"{number}\"><li>", n.tag);
                let mark = Mark { open, close: format!("</li></{}>", n.tag), goes: Goes::Words, item: Some(Rc::new(std::cell::Cell::new(true))) };
                // (One whose own parts are side by side is read whole.)
                let parts = if li.columns().is_some() { std::slice::from_ref(k) } else { li.kids.as_slice() };
                out.extend(colored(ctx, li, |ctx| ctx.under(mark, |ctx| blocks(parts, ctx, depth))));
                from = number.saturating_add(1);
            }
            // What's in no item is read by itself: in a numbered list, the text converter leaves it
            // out. (And a table in a list made again here would be read so for ever.)
            k if !item && !matches!(k, Kid::Text(t) if t.chars().all(unseen)) => {
                // (A list straight after an item stands under it.)
                if let Kid::El(inner) = k
                    && matches!(inner.tag.as_str(), "ul" | "ol")
                    && !inner.is_laid_out(0)
                    && let Some(Kid::El(above)) = between.iter_mut().rev().find(|k| matches!(k, Kid::El(_)))
                    && !above.hidden()
                {
                    above.kids.push(copy(k));
                    continue;
                }
                if !between.is_empty() {
                    out.extend(blocks(&[numbered(from, std::mem::take(&mut between))], ctx, depth));
                }
                let inner = |ctx: &mut Ctx| blocks(std::slice::from_ref(k), ctx, depth);
                out.extend(ctx.under(Mark { open: "<dl><dd>".into(), close: "</dd></dl>".into(), goes: Goes::Words, item: None }, inner));
                from = number;
            }
            k => between.push(copy(k)),
        }
        number = number.saturating_add(i32::from(item));
    }
    if !between.is_empty() {
        out.extend(blocks(&[numbered(from, between)], ctx, depth));
    }
    out
}
