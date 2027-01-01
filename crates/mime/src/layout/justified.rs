//! How a box's words line up, and whether they're justified (`text-align: justify`, #607): told
//! of the text itself, as its size and typeface are, so that it's justified wherever it's read
//! (flowing, in a cell, a list's item, a quote) and nothing else about the message changes.

use super::blocks::Ctx;
use super::*;

/// An alignment's place for words, and whether it justifies them (`text-align`, `align`):
/// justified words start where they'd start at the left. Inside, `None`: as around it
/// (`inherit`); outside: no alignment there is.
fn read(v: &str) -> Option<Option<(Align, bool)>> {
    match v.trim().to_ascii_lowercase().as_str() {
        "center" | "middle" | "-webkit-center" | "-moz-center" => Some(Some((Align::Center, false))),
        "right" | "end" | "-webkit-right" | "-moz-right" => Some(Some((Align::Right, false))),
        "left" | "start" | "initial" | "-webkit-left" | "-moz-left" => Some(Some((Align::Left, false))),
        "justify" => Some(Some((Align::Left, true))),
        "inherit" | "unset" | "revert" | "revert-layer" | "match-parent" => Some(None),
        _ => None,
    }
}

impl Node {
    /// Whether the words in it are justified, given whether those around it are.
    pub(super) fn justifies(&self, around: bool) -> bool {
        // Words line up as the box they're in says: on a `<span>` or a link, `text-align` does
        // nothing (Chrome writes `text-align: start` on the spans it pastes).
        if !self.is_box() {
            return around;
        }
        let style = self.words_style();
        let said = match self.tag.as_str() {
            // A table's `align` says where it sits, not how its words do.
            "table" => style,
            _ => style.or_else(|| self.attr_align()),
        };
        match said {
            Some(Some((_, justified))) => justified,
            Some(None) => around,
            // A heading cell's words, and `<center>`'s, are centred where it says nothing.
            None => around && !matches!(self.tag.as_str(), "center" | "th"),
        }
    }

    /// Whether the words in `inner`, it or something in it, are justified, given whether those
    /// around it are; `None` when it isn't in it.
    pub(super) fn justifies_down_to(&self, inner: &Node, around: bool, depth: usize) -> Option<bool> {
        let here = self.justifies(around);
        if std::ptr::eq(self, inner) {
            return Some(here);
        }
        let mut kids = self.kids.iter().filter(|_| depth <= 8);
        kids.find_map(|k| if let Kid::El(e) = k { e.justifies_down_to(inner, here, depth + 1) } else { None })
    }

    /// Whether it's a box of its own, not a part of its line: as its `display` says, else its tag.
    fn is_box(&self) -> bool {
        match self.style("display").as_deref().map(str::trim) {
            Some("inline" | "contents") => false,
            Some(_) => true,
            None => {
                block_tag(&self.tag)
                    || matches!(
                        self.tag.as_str(),
                        "html"
                            | "body"
                            | "dt"
                            | "dd"
                            | "address"
                            | "main"
                            | "nav"
                            | "aside"
                            | "figure"
                            | "figcaption"
                            | "fieldset"
                            | "caption"
                            | "details"
                            | "summary"
                            | "legend"
                            | "dialog"
                            | "menu"
                            | "dir"
                            | "hgroup"
                            | "search"
                            | "listing"
                            | "button"
                    )
            }
        }
    }

    /// How its words line up, and whether they're justified, when it says: its style's
    /// `text-align`, which a browser puts before the `align` attribute.
    pub(super) fn words_align(&self) -> Option<(Align, bool)> {
        // (`inherit` is a style's word too: the attribute doesn't count beside it.)
        self.words_style().or_else(|| self.attr_align()).flatten()
    }

    /// [`Node::words_align`], as its `align` attribute says.
    fn attr_align(&self) -> Option<Option<(Align, bool)>> {
        self.attr("align").and_then(read)
    }

    /// How its words line up, where it isn't known how those around it do: one that says to go by
    /// them (`inherit`) goes by its attribute.
    pub(super) fn align(&self) -> Align {
        self.own_align().or_else(|| self.attr_align().flatten().map(|(a, _)| a)).unwrap_or_default()
    }

    /// How a cell's words line up: as it says, else as its `row` does (first, when it says to go
    /// by it), else a heading cell's in the middle.
    pub(super) fn cell_align(&self, row: &Node) -> Align {
        match self.own_align().or(row.own_align()) {
            Some(align) => align,
            None if self.tag == "th" && self.attr_align().is_none() => Align::Center,
            None => self.align(),
        }
    }

    /// [`Node::words_align`], as its style says.
    fn words_style(&self) -> Option<Option<(Align, bool)>> {
        self.styles_as_written("text-align").iter().find_map(|v| read(v))
    }

    /// Whether each of a table's [`Node::rows`] has its words justified, as it and its group (a
    /// `<tbody>`) say, given whether those around the group are.
    pub(super) fn rows_justify(&self, around: bool) -> Vec<bool> {
        let mut out = Vec::new();
        for k in &self.kids {
            let Kid::El(n) = k else { continue };
            match n.tag.as_str() {
                "tr" if !n.hidden() => out.push(n.justifies(around)),
                "tbody" | "thead" | "tfoot" | "form" => out.extend(n.rows_justify(n.justifies(around))),
                _ => {}
            }
        }
        out
    }
}

/// `f` with words justified or not, for a row's cells ([`Node::rows_justify`]).
pub(super) fn justified_by<R>(ctx: &mut Ctx, row: Option<bool>, f: impl FnOnce(&mut Ctx) -> R) -> R {
    let saved = ctx.justify;
    ctx.justify = row.unwrap_or(saved);
    let r = f(ctx);
    ctx.justify = saved;
    r
}
