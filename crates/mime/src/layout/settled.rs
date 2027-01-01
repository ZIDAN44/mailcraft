//! A message's tree as a browser has it, for the text an AI agent reads (issue #255): a rule can
//! go by an element's place (`p:nth-child(2)`, `body > table > tbody`), so what a message leaves
//! out is put in: its `<html>`, `<head>` and `<body>`, and the `<tbody>` around a table's rows.
//! What a browser would build otherwise than it's written (tags crossed, a box in a paragraph) is
//! noticed as it's read ([`Nesting`]).

use std::cell::Cell;

use super::*;

/// Elements whose end tag may be left out.
fn ends_unsaid(tag: &str) -> bool {
    matches!(tag, "p" | "li" | "td" | "th" | "tr" | "tbody" | "thead" | "tfoot" | "head" | "body" | "html")
}

/// Elements that end a paragraph left open.
pub(super) fn ends_paragraph(tag: &str) -> bool {
    block_tag(tag) && !matches!(tag, "tr" | "td" | "th" | "tbody" | "thead" | "tfoot")
        || matches!(
            tag,
            "address"
                | "aside"
                | "details"
                | "dialog"
                | "dir"
                | "fieldset"
                | "figcaption"
                | "figure"
                | "hgroup"
                | "main"
                | "menu"
                | "nav"
                | "search"
                | "listing"
                | "summary"
                | "li"
                | "dd"
                | "dt"
                | "xmp"
                | "plaintext"
        )
}

/// Whether the elements read are nested as a browser would nest them: as far as can be told as
/// they come, and no when in doubt.
pub(super) struct Nesting(Cell<bool>);

impl Default for Nesting {
    fn default() -> Nesting {
        Nesting(Cell::new(true))
    }
}

impl Nesting {
    pub(super) fn tidy(&self) -> bool {
        self.0.get()
    }

    /// A browser would have it otherwise.
    pub(super) fn otherwise(&self) {
        self.0.set(false);
    }

    /// `open`, the elements open from the one an end tag, or the next element, ends: those in it
    /// end with it. In a browser they may not: `<p><b></p>` leaves the `<b>` open for what comes
    /// next, and `</span>` ends nothing across a `<div>` or an `<li>`.
    pub(super) fn ended(&self, open: &mut [Node]) {
        let holds = open.first().is_some_and(|n| n.tag != "p" && (block_tag(&n.tag) || ends_unsaid(&n.tag)));
        if open.len() > 1 && !(holds && open.iter().skip(1).all(|n| ends_unsaid(&n.tag))) {
            self.otherwise();
            open.iter_mut().for_each(|n| n.crossed = true);
        }
    }

    /// An end tag ended nothing in `open`: its element is `at` there, past what it can't end
    /// across, or it has none (a browser ends any heading by it).
    pub(super) fn not_ended(&self, open: &mut [Node], at: Option<usize>) {
        self.otherwise();
        let at = at.or_else(|| open.iter().rposition(|n| heading(&n.tag)));
        self.cross(open, at);
    }

    /// What comes next in a table's part is before the table in a browser.
    pub(super) fn moved_out(&self, open: &mut [Node]) {
        self.otherwise();
        let table = open.iter().rposition(|n| n.tag == "table");
        self.cross(open, table);
    }

    fn cross(&self, open: &mut [Node], from: Option<usize>) {
        if let Some(open) = from.and_then(|i| open.get_mut(i..)) {
            open.iter_mut().for_each(|n| n.crossed = true);
        }
    }

    /// `tag` starts in `open`, what it ends ended: whether it's elsewhere in a browser.
    pub(super) fn starts(&self, open: &mut [Node], tag: &str, closes_itself: bool) -> bool {
        let within = |tags: &[&str], of: &[&str]| {
            let last = |tags: &[&str]| open.iter().rposition(|n| tags.contains(&n.tag.as_str()));
            last(tags).is_some_and(|i| last(of).is_none_or(|o| o < i))
        };
        let parent = open.last().map_or("", |n| n.tag.as_str());
        let otherwise = (closes_itself && !void(tag))
            || (ends_paragraph(tag) && within(&["p"], &["td", "th", "caption", "table", "button", "object"]))
            || match tag {
                "li" => within(&["li"], &["ul", "ol", "table"]),
                "dd" | "dt" => within(&["dd", "dt"], &["dl", "table"]),
                "a" | "nobr" | "button" | "form" | "option" => within(&[tag], &[]),
                "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => heading(parent),
                "col" => parent != "colgroup",
                // (It ends the one it's in, not being in a cell: the rows after it are in none.)
                "table" => matches!(parent, "table" | "tbody" | "thead" | "tfoot" | "tr"),
                "tbody" | "thead" | "tfoot" | "caption" | "colgroup" => parent != "table",
                "tr" => !matches!(parent, "table" | "tbody" | "thead" | "tfoot"),
                "td" | "th" => !matches!(parent, "table" | "tbody" | "thead" | "tfoot" | "tr"),
                "svg" | "math" | "select" | "frameset" | "image" => true,
                _ => false,
            }
            || (matches!(parent, "colgroup" | "caption") && matches!(tag, "tr" | "td" | "th" | "tbody" | "thead" | "tfoot" | "colgroup"))
            || (matches!(parent, "table" | "tbody" | "thead" | "tfoot" | "tr") && matches!(tag, "form" | "input"));
        if otherwise {
            self.otherwise();
            // Whichever it ends there: at the furthest, one of its own kind or a paragraph.
            let kin = |n: &Node| n.tag == "p" || n.tag == tag || (heading(tag) && heading(&n.tag)) || matches!(n.tag.as_str(), "dd" | "dt" | "table");
            let from = open.iter().position(kin).or_else(|| open.len().checked_sub(1));
            self.cross(open, from);
        }
        otherwise
    }
}

/// An element as a selector is asked of it, with `every` class it has or the first of them.
pub(super) fn element(n: &Node, every: bool) -> crate::css::El {
    let classes = || n.attr("class").unwrap_or("");
    crate::css::El {
        tag: n.tag.clone(),
        id: n.attr("id").map(str::to_string),
        classes: match every {
            true => {
                let mut had = std::collections::HashSet::new();
                classes().split_ascii_whitespace().map(str::to_ascii_lowercase).filter(|c| had.insert(c.clone())).collect()
            }
            false => classes().split_whitespace().take(16).map(str::to_string).collect(),
        },
        met: 0,
    }
}

/// The elements around one being styled, and those before each of them in its parent, kept for a
/// sheet that asks for them alone ([`crate::css::Sheet::asks_place`]).
#[derive(Default)]
pub(super) struct Family {
    pub(super) chain: Vec<crate::css::El>,
    pub(super) before: Vec<Vec<crate::css::El>>,
}

/// Whether what's shown under `n` can be hidden in a browser, by an element it ends elsewhere
/// than here: one that hides what's in it, by its own style or by a rule of `sheet`; or one in
/// something hidden, which can show what's in it again; or by a cell or a row out of any table,
/// which is no element to a browser (`stray`: `n` is one). `hidden`: `n` is in one that hides.
pub(super) fn crossed_hides(n: &Node, sheet: Option<&crate::css::Sheet>, hidden: bool, stray: bool, depth: usize) -> bool {
    let part = |tag: &str| matches!(tag, "tr" | "td" | "th" | "tbody" | "thead" | "tfoot" | "caption");
    // (One in such a row is none either.)
    let astray = !(part(&n.tag) || n.tag == "table") || n.crossed || stray;
    let hides = |n: &Node| {
        n.attr("hidden").is_some() || n.attr("style").is_some_and(|s| crate::html::hidden::could_hide(&crate::css::hiding_declarations(s)))
    };
    depth <= MAX_OPEN + 2
        && n.kids.iter().any(|k| {
            let Kid::El(n) = k else { return false };
            let hidden = hidden || hides(n);
            let stray = astray && part(&n.tag);
            let crossed = n.crossed || stray;
            (crossed && (hidden || sheet.is_some_and(|s| s.may_hide_in(&element(n, true))))) || crossed_hides(n, sheet, hidden, stray, depth + 1)
        })
}

fn heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

/// What stays in the `<head>` when a message writes none.
fn heads(tag: &str) -> bool {
    matches!(tag, "meta" | "link" | "style" | "script" | "title" | "base" | "template" | "basefont" | "bgsound")
}

/// Whether `n` is a `<noscript>` with nothing but what a `<head>` holds.
fn for_head(n: &Node) -> bool {
    let holds = |k: &Kid| match k {
        Kid::Text(t) => t.trim().is_empty(),
        Kid::El(e) => matches!(e.tag.as_str(), "meta" | "link" | "style" | "basefont" | "bgsound"),
    };
    n.tag == "noscript" && n.kids.iter().all(holds)
}

/// The page as it's put together.
struct Page {
    html: Node,
    head: Node,
    body: Node,
    in_body: bool,
}

impl Page {
    /// What's in `kids`, right in the page, its `<html>`, its `<head>` or its `<body>`.
    fn take(&mut self, kids: Vec<Kid>) {
        for kid in kids {
            match kid {
                Kid::El(mut n) if matches!(n.tag.as_str(), "html" | "head" | "body") => {
                    self.in_body |= n.tag == "body";
                    let kids = std::mem::take(&mut n.kids);
                    let into = match n.tag.as_str() {
                        "html" => &mut self.html,
                        "head" => &mut self.head,
                        _ => &mut self.body,
                    };
                    for (k, v) in n.attrs {
                        if into.attr(&k).is_none() {
                            into.attrs.push((k, v));
                        }
                    }
                    self.take(kids);
                }
                Kid::El(n) if !self.in_body && (heads(&n.tag) || for_head(&n)) => self.head.kids.push(Kid::El(n)),
                Kid::Text(t) if !self.in_body && t.trim().is_empty() => {}
                kid => {
                    self.in_body = true;
                    self.body.kids.push(kid);
                }
            }
        }
    }
}

/// `root`, with what it left out.
pub(super) fn settled(mut root: Node) -> Node {
    let named = |tag: &str| Node { tag: tag.into(), ..Default::default() };
    let mut page = Page { html: named("html"), head: named("head"), body: named("body"), in_body: false };
    page.take(std::mem::take(&mut root.kids));
    rows_in_bodies(&mut page.body, 0);
    page.html.kids = vec![Kid::El(page.head), Kid::El(page.body)];
    root.kids.push(Kid::El(page.html));
    root
}

fn unshown(tag: &str) -> bool {
    matches!(tag, "style" | "script" | "template")
}

/// The rows right in a table put in a `<tbody>`, those one after another in the same.
fn rows_in_bodies(n: &mut Node, depth: usize) {
    if depth > MAX_OPEN {
        return;
    }
    if n.tag == "table" && n.kids.iter().any(|k| matches!(k, Kid::El(e) if e.tag == "tr")) {
        let mut kids: Vec<Kid> = Vec::with_capacity(n.kids.len());
        // Whether the last of them is a body put in here.
        let mut open = false;
        for kid in std::mem::take(&mut n.kids) {
            let row = matches!(&kid, Kid::El(e) if e.tag == "tr");
            if row && !open {
                kids.push(Kid::El(Node { tag: "tbody".into(), ..Default::default() }));
                open = true;
            }
            match kids.last_mut() {
                // (What isn't shown is left where it is.)
                Some(Kid::El(body)) if open && (row || matches!(&kid, Kid::Text(_)) || matches!(&kid, Kid::El(e) if unshown(&e.tag))) => {
                    body.kids.push(kid)
                }
                _ => {
                    open = false;
                    kids.push(kid);
                }
            }
        }
        n.kids = kids;
    }
    for k in &mut n.kids {
        if let Kid::El(e) = k {
            rows_in_bodies(e, depth + 1);
        }
    }
}

/// The style sheets in the page under `n`, each with whether it's for the screen: not those a
/// `<template>` holds. Whether there are others that aren't read: in a link's own address, or
/// written as a drawing's are (`<![CDATA[`, `&lt;`).
pub(super) fn sheets(n: &Node, found: &mut Vec<(String, crate::css::Is)>, in_drawing: bool, depth: usize) -> bool {
    if depth > MAX_OPEN + 2 || n.tag == "template" {
        // (In a box whose own tree it's to be, it's shown in place of what the box holds.)
        return n.attr("shadowrootmode").is_some();
    }
    if n.tag == "link" {
        let sheet = n.attr("rel").is_some_and(|r| r.split_ascii_whitespace().any(|r| r.eq_ignore_ascii_case("stylesheet")));
        let data = |h: &str| h.trim_start().get(..5).is_some_and(|h| h.eq_ignore_ascii_case("data:"));
        return sheet && n.attr("href").is_some_and(data);
    }
    if n.tag == "style" {
        let text: String = n.kids.iter().filter_map(|k| if let Kid::Text(t) = k { Some(t.as_str()) } else { None }).collect();
        // One of another kind is none to browsers, and one to the window.
        let css = n.attr("type").is_none_or(|t| t.is_empty() || t.eq_ignore_ascii_case("text/css"));
        let is = crate::css::for_screen(n.attr("media").unwrap_or(""));
        let written = in_drawing && text.contains(['<', '&']);
        found.push((text, if css { is } else { is.min(crate::css::Is::Unsure) }));
        return written;
    }
    let in_drawing = in_drawing || matches!(n.tag.as_str(), "svg" | "math");
    let mut others = false;
    for k in &n.kids {
        if let Kid::El(e) = k {
            others |= sheets(e, found, in_drawing, depth + 1);
        }
    }
    others
}

/// The place of each element right in `n`, in order.
pub(super) fn places(n: &Node) -> Vec<crate::css::Place> {
    let kids = || n.kids.iter().filter_map(|k| if let Kid::El(e) = k { Some(e) } else { None });
    let mut of_type: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    let mut found: Vec<crate::css::Place> = Vec::new();
    for (i, e) in kids().enumerate() {
        let nth_of_type = of_type.entry(e.tag.as_str()).or_default();
        *nth_of_type += 1;
        found.push(crate::css::Place { nth: i + 1, nth_of_type: *nth_of_type, empty: e.kids.is_empty(), ..Default::default() });
    }
    let all = found.len();
    for (p, e) in found.iter_mut().zip(kids()) {
        p.nth_last = all + 1 - p.nth;
        p.nth_last_of_type = of_type.get(e.tag.as_str()).copied().unwrap_or(0) + 1 - p.nth_of_type;
    }
    found
}
