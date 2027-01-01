//! The layout of HTML mail built from tables: newsletters and receipts put their content in
//! columns with layout tables (a centred 600-pixel table, rows of two or three cells, coloured
//! bands). [`html_layout`] keeps that structure as [`Block`]s: tables with rows and cells (their
//! widths, colours and alignment) around formatted text, which is [`crate::html_to_rich`]'s.
//! Mail without tables of more than one column has no layout: it flows as text. Background
//! pictures (a banner behind a heading) and boxes positioned over others (`position: absolute`
//! inside `position: relative`, a label on a picture) are kept as well.
//!
//! The HTML is read with html5ever's tokenizer into a small tree of its own (a layout needs no
//! more than elements, attributes and text); like everything from mail it is hostile input, so
//! sizes, depth and counts are capped and nothing here panics.

use serde::{Deserialize, Serialize};

use crate::RichText;

mod back;
mod blocks;
mod box_row;
mod collapse;
mod drawn;
mod flat;
mod justified;
mod node;
mod note;
mod parse;
mod ready;
mod row_spans;
mod settled;
mod sheet;
mod write;
pub(crate) use back::read_back;
pub(crate) use blocks::background_pictures;
pub(crate) use blocks::lined::{Aside, quirks, words_aside};
use blocks::*;
pub use flat::{cell_text, flatten, lined_up, text_blocks, text_blocks_of};
pub(crate) use flat::{each_span, with_text};
pub(crate) use node::unseen;
pub(crate) use note::made_of_text;
pub use note::note_text;
pub(crate) use parse::void;
use parse::{parse, parse_as};
use ready::{How, write_as};
pub(crate) use ready::{Ready, hidden_written, ready, seen, sized_html};
pub use row_spans::{places, spans_rows};
use settled::{Family, element};
pub use sheet::is_sheet;
pub(crate) use write::table_html;
pub use write::to_html;

/// Tables nested deeper than this are flattened into text.
const MAX_DEPTH: usize = 12;
/// The deepest block of text [`text_blocks`] reads.
pub(crate) const DEEPEST: usize = MAX_DEPTH * 2;
/// Boxes on the way to a part taken for wrappers, at most: past it they count for depth.
const MAX_UNWRAPPED: usize = 24;
/// Tables nested one in another in Outlook's copy of a message, at most: past that, the message
/// is read as it came, without it (each table nested deeper makes its text slower to read).
const MAX_COPY_TABLES: usize = 24;
/// More cells than this in a message, but for its sheets' ([`is_sheet`]): no layout (it flows
/// as text).
const MAX_CELLS: usize = 1_500;
/// More cells than this in all: none either.
const MAX_SHEET_CELLS: usize = 20_000;
/// Elements kept open at once while reading.
const MAX_OPEN: usize = 256;
/// Elements read at most.
const MAX_NODES: usize = 200_000;
/// Boxes placed over one container, at most.
const MAX_OVERLAYS: usize = 16;
/// Links drawn as buttons in a message, at most (each a box of its own to lay out); past that,
/// a button is its words on its colour, as before.
const MAX_BUTTONS: usize = 500;
/// How far a placed box may be moved, in pixels.
const MAX_OFFSET: i32 = 4_000;

/// A part of a laid-out message.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Block {
    /// Formatted lines.
    Text(RichText),
    Table(Table),
}

/// How wide something wants to be.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Width {
    Px(u32),
    Percent(u8),
}

/// Where a cell's content sits down its row (`valign`, `vertical-align`): a table cell's in its
/// middle unless it says otherwise, as HTML has it; a box laid out with CSS at its top.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Where content sits across its space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// A line around a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Line {
    /// In pixels.
    pub width: u8,
    pub color: [u8; 3],
}

fn no_lines(b: &[Option<Line>; 4]) -> bool {
    b.iter().all(Option::is_none)
}

/// The widest line drawn around a box, in pixels.
const MAX_LINE: u32 = 8;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
    pub width: Option<Width>,
    /// Where the table sits (`align`, or `margin: 0 auto`).
    pub align: Align,
    pub background: Option<[u8; 3]>,
    /// A picture behind it (`background`, `background-image: url(…)`), covering it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_image: Option<String>,
    /// Room between its cells, and around them, in pixels (`cellspacing`, HTML's 2 when not
    /// said; none with `border-collapse: collapse`); `None` for a box laid out with CSS: none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub spacing: Option<u16>,
    /// Room inside each of its cells that sets none of its own (`cellpadding`, HTML's 1).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<u16>,
    /// As wide as what it holds, at most the room it's in, when it sets no width: CSS's
    /// shrink-to-fit, as a browser sizes a `<table>` or a button (`inline-block`); a box laid out
    /// with CSS (`<div>`) fills its room instead.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fit: bool,
    /// The radius of its corners, in pixels (`border-radius`), drawn no more than half its shorter
    /// side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u16>,
    /// The line around it (`border`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub border: Option<Line>,
    /// Room kept beside it, outside its line, `[right, left]` in pixels (a box's `margin-right`
    /// and `margin-left`): what's next to it stands that far off, as in a browser (#445). Kept on
    /// the table rather than in another table around it, which made a box two tables deep, and
    /// a box set a share of its room wide took that share of what the room left.
    #[serde(default, skip_serializing_if = "no_room_beside")]
    pub beside: [u16; 2],
}

fn no_room_beside(beside: &[u16; 2]) -> bool {
    *beside == [0, 0]
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Cell {
    pub blocks: Vec<Block>,
    pub width: Option<Width>,
    pub background: Option<[u8; 3]>,
    /// How its content lines up.
    pub align: Align,
    /// Columns it spans.
    pub span: u16,
    /// Rows it spans (`rowspan`; none is one): the rows under its own have no cell for the columns
    /// it's in ([`places`]).
    #[serde(default, skip_serializing_if = "one_row")]
    pub rows: u16,
    /// A picture behind its content, covering the cell.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_image: Option<String>,
    /// Boxes placed over the content (`position: absolute` in a `position: relative` box).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overlays: Vec<Overlay>,
    /// Room inside it, in pixels (top, right, bottom, left), when its style sets some
    /// (`padding`, as mail sets each block's): else its table's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub padding: Option<[u16; 4]>,
    /// Where its content sits down the row (the row as tall as its tallest cell).
    #[serde(default, skip_serializing_if = "is_top")]
    pub valign: VAlign,
    /// How tall it is at least, in pixels (`height`, its own or its row's): a cell taller than
    /// that grows, as in a browser.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u16>,
    /// The radius of its corners, in pixels (`border-radius`, or a VML button's `arcsize`), drawn
    /// no more than half its shorter side.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub radius: Option<u16>,
    /// The lines along its sides: top, right, bottom, left.
    #[serde(default, skip_serializing_if = "no_lines")]
    pub borders: [Option<Line>; 4],
    /// Room kept beside it in its column, outside its line and colour, `[right, left]` in pixels
    /// (a box's side margins, in a line of boxes, #445): its column that much wider than it.
    #[serde(default, skip_serializing_if = "no_room_beside")]
    pub beside: [u16; 2],
}

fn one_row(rows: &u16) -> bool {
    *rows <= 1
}

fn is_top(v: &VAlign) -> bool {
    *v == VAlign::Top
}

/// The tallest a cell is asked to be at least, in pixels.
pub const MAX_CELL_HEIGHT: u16 = 2_000;

/// The most room kept inside or between boxes, in pixels.
pub const MAX_ROOM: u16 = 200;

/// A box placed over its container: `x` pixels from its left edge (from the right when
/// `from_right`), `y` from its top (from the bottom when `from_bottom`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Overlay {
    pub x: i32,
    pub y: i32,
    pub from_right: bool,
    pub from_bottom: bool,
    pub width: Option<Width>,
    pub background: Option<[u8; 3]>,
    pub blocks: Vec<Block>,
}

#[derive(Default)]
struct Node {
    tag: String,
    attrs: Vec<(String, String)>,
    kids: Vec<Kid>,
    /// Its `style`'s declarations, read the first time one is asked for ([`Node::styles_as_written`]):
    /// each property asked for split the whole of it again, and a layout asks dozens of each
    /// element. Emptied when its `style` is written.
    styles: std::cell::OnceCell<Vec<StyleDecl>>,
    /// Whether it holds something that's seen, and a box that draws something on a colour
    /// ([`Node::holds_a_box`]), once they're asked for.
    something: std::cell::OnceCell<bool>,
    boxed: std::cell::Cell<Option<(Option<[u8; 3]>, bool)>>,
    /// Whether it holds a box that stands out ([`Node::holds_apart`]), and that or a picture.
    apart: std::cell::OnceCell<bool>,
    pictured: std::cell::OnceCell<bool>,
    /// Whether it's hidden ([`Node::hidden`]), once asked for as it's read.
    hides: std::cell::OnceCell<bool>,
    /// A browser may end it elsewhere than here, later or sooner ([`settled::Nesting`]).
    crossed: bool,
}

/// One declaration of an element's `style`: its property (lower case), its value as written
/// (without `!important`), and whether it was marked so.
struct StyleDecl {
    prop: String,
    value: String,
    important: bool,
}

enum Kid {
    El(Node),
    Text(String),
}

/// `#rgb`, `#rrggbb`, `rgb(r, g, b)`, or a colour's name: HTML's sixteen (Excel writes a fill of
/// one of them by its name) and a few more.
pub(crate) fn color(v: &str) -> Option<[u8; 3]> {
    let v = v.trim().trim_end_matches(';');
    if let Some(hex) = v.strip_prefix('#') {
        let n = |s: &str| u8::from_str_radix(s, 16).ok();
        return match hex.len() {
            3 => {
                let c: Vec<u8> = hex.chars().filter_map(|c| c.to_digit(16)).map(|d| u8::try_from(d * 17).unwrap_or(0)).collect();
                Some([*c.first()?, *c.get(1)?, *c.get(2)?])
            }
            6 => Some([n(hex.get(0..2)?)?, n(hex.get(2..4)?)?, n(hex.get(4..6)?)?]),
            _ => None,
        };
    }
    if let Some(args) = v.strip_prefix("rgb(").or_else(|| v.strip_prefix("rgba(")) {
        let parts: Vec<f32> = args.trim_end_matches(')').split(',').take(4).filter_map(|p| p.trim().parse::<f32>().ok()).collect();
        // A colour that shows through (`rgba(15, 17, 17, 0.03)`, a tint) is what it is on white.
        let through = 1.0 - parts.get(3).map_or(1.0, |a| a.clamp(0.0, 1.0));
        let on_white = |c: f32| (c.clamp(0.0, 255.0) + (255.0 - c.clamp(0.0, 255.0)) * through).round() as u8;
        return Some([on_white(*parts.first()?), on_white(*parts.get(1)?), on_white(*parts.get(2)?)]);
    }
    match v.to_ascii_lowercase().as_str() {
        "white" => Some([255, 255, 255]),
        "black" => Some([0, 0, 0]),
        "red" => Some([255, 0, 0]),
        "green" => Some([0, 128, 0]),
        "blue" => Some([0, 0, 255]),
        "gray" | "grey" => Some([128, 128, 128]),
        "silver" => Some([192, 192, 192]),
        "lightgray" | "lightgrey" => Some([211, 211, 211]),
        "yellow" => Some([255, 255, 0]),
        "lime" => Some([0, 255, 0]),
        "aqua" | "cyan" => Some([0, 255, 255]),
        "fuchsia" | "magenta" => Some([255, 0, 255]),
        "maroon" => Some([128, 0, 0]),
        "navy" => Some([0, 0, 128]),
        "olive" => Some([128, 128, 0]),
        "purple" => Some([128, 0, 128]),
        "teal" => Some([0, 128, 128]),
        "orange" => Some([255, 165, 0]),
        _ => None,
    }
}

/// A gradient's colour stops: what's between its commas, those inside a colour's brackets
/// (`rgba(15, 17, 17, 0.03)`) left alone. (Split at every comma, such a colour was no colour, and
/// a picture's tinted box had no tint.)
fn stops(inner: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut from) = (0usize, 0usize);
    for (i, c) in inner.char_indices().take(2000) {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => {
                out.push(inner.get(from..i).unwrap_or(""));
                return out;
            }
            ')' => depth -= 1,
            ',' if depth == 0 => {
                out.push(inner.get(from..i).unwrap_or(""));
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(inner.get(from..).unwrap_or(""));
    out
}

/// Elements whose content is text taken as it is, not markup.
fn raw_text(tag: &str) -> bool {
    matches!(tag, "style" | "script" | "title" | "textarea" | "xmp" | "noembed" | "noframes" | "iframe")
}

/// How big text is, in pixels, from a CSS `font-size` (`20px`, `15pt`, `1.5em`, `x-large`).
pub(crate) fn font_px(v: &str) -> Option<f32> {
    let v = v.trim().to_ascii_lowercase();
    let num = |s: &str| s.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n > 0.0);
    let px = if let Some(n) = v.strip_suffix("px") {
        num(n)?
    } else if let Some(n) = v.strip_suffix("pt") {
        num(n)? * 4.0 / 3.0
    } else if let Some(n) = v.strip_suffix("rem").or_else(|| v.strip_suffix("em")) {
        num(n)? * 16.0
    } else if let Some(n) = v.strip_suffix('%') {
        num(n)? * 0.16
    } else {
        match v.as_str() {
            "large" => 18.0,
            "x-large" => 24.0,
            "xx-large" => 32.0,
            "xxx-large" => 48.0,
            _ => return None,
        }
    };
    Some(px.min(400.0))
}

/// `<font size="…">` in pixels (1 to 7, as browsers size them; `+n` and `-n` from 3).
pub(crate) fn font_attr_px(v: &str) -> Option<f32> {
    let v = v.trim();
    let n: i32 = if let Some(d) = v.strip_prefix('+') {
        3i32.saturating_add(d.parse::<i32>().ok()?)
    } else if let Some(d) = v.strip_prefix('-') {
        3i32.saturating_sub(d.parse::<i32>().ok()?)
    } else {
        v.parse().ok()?
    };
    Some(match n.clamp(1, 7) {
        1 => 10.0,
        2 => 13.0,
        3 => 16.0,
        4 => 18.0,
        5 => 24.0,
        6 => 32.0,
        _ => 48.0,
    })
}

/// The heading level text of this size reads as (`0`: body text): mail sizes its titles with
/// CSS or `<font size>` rather than `<h1>`.
fn heading_for(px: f32) -> u8 {
    if px >= 26.0 {
        1
    } else if px >= 21.0 {
        2
    } else if px >= 18.0 {
        3
    } else {
        0
    }
}

/// Elements that start a block of their own (a heading can't hold them).
fn block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "table"
            | "tr"
            | "td"
            | "th"
            | "tbody"
            | "thead"
            | "tfoot"
            | "div"
            | "p"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "center"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "hr"
            | "form"
            | "dl"
    )
}

/// The message with its style sheets' rules written into each element's `style` (inline
/// declarations still win, `!important` ones over both), and text sized as a title made a
/// heading, so the layout and the text converter both see them. Unchanged when it has no style
/// sheet and no sizes.
pub fn inline_css(html: &str) -> String {
    if !sets_styles(&html.to_ascii_lowercase()) {
        return html.to_string();
    }
    let capped = crate::capped(html, crate::HTML_MAX);
    let done = std::panic::catch_unwind(|| {
        let mut root = parse(capped);
        without_others_sheets(&mut root, false, 0);
        let mut text = String::new();
        style_text(&root, &mut text, 0);
        let sheet = crate::css::Sheet::parse(&text).hiding_by(crate::html::hidden::could_hide);
        apply_css(&mut root, &sheet, &mut Family::default(), 0);
        make_headings(&mut root, 0);
        let mut out = String::with_capacity(capped.len() + capped.len() / 4);
        // How a browser lines up words in its tables goes by it ([`blocks::lined::quirks`]).
        if !blocks::lined::quirks(capped) {
            out.push_str("<!doctype html>");
        }
        write(&Kid::El(root), &mut out);
        out
    });
    done.unwrap_or_else(|_| html.to_string())
}

/// Whether HTML (lower-cased) sets the size or the typeface of its text (`font-size`,
/// `font-family`, `<font>`).
fn sets_sizes(lower: &str) -> bool {
    lower.contains("font-size") || lower.contains("font-family") || lower.contains("<font")
}

/// Whether HTML (lower-cased) has something its rich text is marked with: sizes, typefaces, or
/// justified text.
fn sets_marks(lower: &str) -> bool {
    sets_sizes(lower) || lower.contains("justify")
}

/// Whether HTML (lower-cased) has a style sheet or sets sizes: what writing styles in changes.
fn sets_styles(lower: &str) -> bool {
    lower.contains("<style") || sets_sizes(lower)
}

/// Each `<style>` element under `n` handed to `each` with what's gathered from them so far
/// (`out`), until that's 256 KB.
fn each_style(n: &Node, out: &mut String, depth: usize, each: &impl Fn(&Node, &mut String)) {
    if depth > MAX_DEPTH * 4 || out.len() > 256 * 1024 {
        return;
    }
    if n.tag == "style" {
        each(n, out);
        return;
    }
    for k in &n.kids {
        if let Kid::El(e) = k {
            each_style(e, out, depth + 1, each);
        }
    }
}

/// Leaves out of `n` the style sheets that aren't for its page on a screen: one for another medium
/// (`<style media="print">`, one for a phone's width), one a `<template>` holds.
fn without_others_sheets(n: &mut Node, in_template: bool, depth: usize) {
    if depth > MAX_OPEN {
        return;
    }
    let others = |e: &Node| in_template || e.attr("media").is_some_and(|m| crate::css::for_window(m) != crate::css::Is::Yes);
    n.kids.retain(|k| !matches!(k, Kid::El(e) if e.tag == "style" && others(e)));
    for k in &mut n.kids {
        if let Kid::El(e) = k {
            without_others_sheets(e, in_template || e.tag == "template", depth + 1);
        }
    }
}

/// The text of every `<style>` element, a line break after each piece.
fn style_text(n: &Node, out: &mut String, depth: usize) {
    each_style(n, out, depth, &|style, out| {
        for k in &style.kids {
            if let Kid::Text(t) = k {
                out.push_str(t);
                out.push('\n');
            }
        }
    });
}

/// The style sheet's rules written into each element under `n`, `around` it the elements it's in
/// (each pushed as it's gone into, popped after: not built again for every element).
fn apply_css(n: &mut Node, sheet: &crate::css::Sheet, around: &mut Family, depth: usize) {
    // As deep as the tree goes ([`MAX_OPEN`]): a template nests its boxes deep, and past four
    // dozen levels none of its style sheets' rules reached them (a product's picture kept the size
    // its style sets for a phone, a title its plain weight).
    // (And the page's own elements around it, [`settled::settled`].)
    if depth > MAX_OPEN + 2 || matches!(n.tag.as_str(), "head" | "style" | "script" | "title" | "template") {
        return;
    }
    let mut places = if sheet.asks_place() { settled::places(n) } else { Vec::new() }.into_iter();
    around.before.push(Vec::new());
    for k in &mut n.kids {
        let Kid::El(kid) = k else { continue };
        // A row right in its table is in a `<tbody>` to a selector, as in a browser.
        let implied = n.tag == "table" && kid.tag == "tr";
        if implied {
            around.chain.push(crate::css::El { tag: "tbody".into(), ..Default::default() });
        }
        around.chain.push(element(kid, sheet.reads_all()));
        sheet.meets(&mut around.chain, &around.before, places.next().unwrap_or_default(), |name| kid.attr(name));
        let own = kid.attr("style").unwrap_or("");
        sheet.note_own(own);
        if let Some(written) = sheet.written(&around.chain, &around.before, own) {
            match kid.attrs.iter_mut().find(|(k, _)| k == "style") {
                Some(a) => a.1 = written.to_string(),
                None => kid.attrs.push(("style".into(), written.to_string())),
            }
            kid.styles = std::cell::OnceCell::new();
        }
        apply_css(kid, sheet, around, depth + 1);
        let me = around.chain.pop();
        if implied {
            around.chain.pop();
        }
        if sheet.asks_place()
            && let Some(before) = around.before.last_mut()
        {
            before.extend(me);
        }
    }
    around.before.pop();
}

/// Text sized as a title made a heading of that level (once the styles are written in): a
/// block's content goes inside one; a lone inline element (`<td><font size="5">Title</font></td>`)
/// goes inside one itself.
fn make_headings(n: &mut Node, depth: usize) {
    // (In a hidden paragraph a heading would end it, and what's in it was shown.)
    if depth > MAX_DEPTH * 4 || n.hidden() {
        return;
    }
    for k in &mut n.kids {
        if let Kid::El(kid) = k {
            make_headings(kid, depth + 1);
        }
    }
    let only_child = n
        .kids
        .iter()
        .filter(|k| match k {
            Kid::Text(t) => !t.trim().is_empty(),
            Kid::El(_) => true,
        })
        .count()
        == 1;
    let parent_is_block = block_tag(&n.tag);
    for k in &mut n.kids {
        let Kid::El(kid) = k else { continue };
        let level = kid.font_size().or_else(|| kid.wrapped_font_size(0)).map_or(0, heading_for);
        if level == 0 || kid.is_title() || !kid.has_text(0) || kid.has_block_inside(0) {
            continue;
        }
        let h = format!("h{level}");
        // (Without a title's margins: what it's made of has its own.)
        let attrs = vec![("style".to_string(), "margin:0".to_string())];
        if block_tag(&kid.tag) {
            let inner = std::mem::take(&mut kid.kids);
            kid.kids = vec![Kid::El(Node { tag: h, attrs, kids: inner, ..Default::default() })];
        } else if only_child && parent_is_block {
            let inner = std::mem::take(kid);
            *kid = Node { tag: h, attrs, kids: vec![Kid::El(inner)], ..Default::default() };
        }
    }
}

/// Markup for a part of the tree (to hand to the text converter).
fn write(k: &Kid, out: &mut String) {
    write_as(k, out, How::as_written());
}

/// [`write`], as it's shown ([`How::shown`]).
fn write_shown(k: &Kid, out: &mut String, ctx: &Ctx) {
    write_as(k, out, How::shown(ctx));
}

/// [`write_shown`], every table in it written as blocks.
fn write_flat(k: &Kid, out: &mut String, ctx: &Ctx) {
    write_as(k, out, How::flat(ctx));
}

/// A copy of a part of the tree, all of what's under it too (a deep copy).
fn copy(k: &Kid) -> Kid {
    mailcraft_model::work::steps(1);
    match k {
        Kid::Text(t) => Kid::Text(t.clone()),
        Kid::El(n) => Kid::El(Node { tag: n.tag.clone(), attrs: n.attrs.clone(), kids: n.kids.iter().map(copy).collect(), ..Default::default() }),
    }
}

impl Node {
    /// The element without its background (the cell around it carries that).
    fn without_background(&self) -> Node {
        let attrs = self
            .attrs
            .iter()
            .filter(|(k, _)| k != "background" && k != "bgcolor")
            .map(|(k, v)| {
                if k != "style" {
                    return (k.clone(), v.clone());
                }
                let kept: Vec<&str> = crate::css::pieces(v)
                    .filter(|d| d.split_once(':').is_none_or(|(p, _)| !p.trim().to_ascii_lowercase().starts_with("background")))
                    .collect();
                (k.clone(), kept.join(";"))
            })
            .collect();
        Node { tag: self.tag.clone(), attrs, kids: self.kids.iter().map(copy).collect(), ..Default::default() }
    }

    /// The element without its placement (to draw it inside the box placed over another).
    fn unplaced(&self) -> Node {
        let attrs = self.attrs.iter().filter(|(k, _)| k != "style").cloned().collect();
        Node { tag: self.tag.clone(), attrs, kids: self.kids.iter().map(copy).collect(), ..Default::default() }
    }
}

/// The layout of an HTML message: empty when it has no columns (the text flows instead).
pub fn html_layout(html: &str) -> Vec<Block> {
    html_layout_within(html, crate::HTML_MAX)
}

/// [`html_layout`], up to `max` characters of `html` (as [`crate::html::html_to_rich_within`]).
pub(crate) fn html_layout_within(html: &str, max: usize) -> Vec<Block> {
    match laid_out(html, max) {
        Some((b, _)) if has_columns(&b) => b,
        Some((b, true)) if !b.is_empty() && drawn_in_lines(html, max) => b,
        _ => Vec::new(),
    }
}

/// A table's own `code` laid out, one of a single column too (which a message's text flows as).
pub(crate) fn table_layout(code: &str) -> Vec<Block> {
    laid_out(code, crate::HTML_MAX).map(|(b, _)| b).unwrap_or_default()
}

/// `html` laid out, and whether a table in it has cells side by side; `None` when there's nothing
/// to lay out, or too much.
fn laid_out(html: &str, max: usize) -> Option<(Vec<Block>, bool)> {
    // Nested deeper than any mail is: no layout, its words read flat (the layout's time grows
    // with each table nested, as the text converter's does).
    if crate::html::too_deep(crate::capped(html, max)) {
        return None;
    }
    // A table's footer at its end, as in the message's text (`html::footers_last`).
    let html = &*crate::html::footers_last(html);
    let lower = html.to_ascii_lowercase();
    if !(lower.contains("<table")
        || lower.contains("center")
        || lower.contains("flex")
        || lower.contains("grid")
        || lower.contains("inline-block")
        || lower.contains("float")
        || lower.contains("background")
        || lower.contains("absolute")
        || lower.contains("width")
        // (A letter's date at the right.)
        || (lower.contains("align") && lower.contains("right")))
    {
        return None;
    }
    let html = crate::capped(html, max);
    std::panic::catch_unwind(|| {
        let root = parse(html);
        let mut css = String::new();
        if !crate::html::slow_sheets(html) {
            collect_css(&root, &mut css, 0);
        }
        let mut ctx = Ctx {
            css,
            css_read: Default::default(),
            copied: 0,
            cells: 0,
            buttons: 0,
            color: None,
            around: Around::default(),
            unwrapped: 0,
            size: 0,
            bold: false,
            italic: false,
            lined: Default::default(),
            quirks: blocks::lined::quirks(html),
            marks: Vec::new(),
            justify: false,
            face: None,
            faces: Default::default(),
        };
        let body = find(&root, "body", 0).unwrap_or(&root);
        ctx.justify = root.justifies_down_to(body, false, 0).unwrap_or(false);
        ctx.lined = root.lined_down_to(body, ctx.lined, ctx.quirks, 0).unwrap_or_default();
        let out = if body.tag == "body" && strays(&root, body, 0) {
            // Words outside the body as well (#389): everything, in the order it comes.
            blocks(&opened(&root.kids, 0), &mut ctx, 0)
        } else if body.tag == "body" && matches!(body.width(), Some(Width::Px(_))) {
            blocks(&[Kid::El(column(body))], &mut ctx, 0)
        } else {
            blocks(&body.kids, &mut ctx, 0)
        };
        let too_many = ctx.cells > MAX_SHEET_CELLS || (ctx.cells > MAX_CELLS && sheet::cells_at_once(&out) > MAX_CELLS);
        if too_many { (Vec::new(), false) } else { (out, cells_side_by_side(&root, 0)) }
    })
    .ok()
}

/// Whether some table under `n` has a row of several cells, empty or not.
fn cells_side_by_side(n: &Node, depth: usize) -> bool {
    let kids = || n.kids.iter().filter_map(|k| if let Kid::El(e) = k { Some(e) } else { None });
    depth <= MAX_OPEN
        && ((n.tag == "tr" && kids().filter(|k| matches!(k.tag.as_str(), "td" | "th")).count() > 1)
            || kids().any(|k| cells_side_by_side(k, depth + 1)))
}

/// Whether the message's text, flowing, has a table drawn in lines: one with no columns of words,
/// but a row of empty cells among its rows (#419).
fn drawn_in_lines(html: &str, max: usize) -> bool {
    crate::html::html_to_rich_within(html, max, false, &[]).iter().flatten().any(|s| s.text.contains(['┬', '┴', '┼', '│']))
}

/// A CSS or attribute width: `600`, `600px`, `450pt` (as Outlook writes them), `37.5em`, `80%`.
fn parse_width(v: &str) -> Option<Width> {
    let v = v.trim();
    if let Some(p) = v.strip_suffix('%') {
        return p.trim().parse::<f32>().ok().filter(|p| p.is_finite() && *p > 0.0).map(|p| Width::Percent(p.min(100.0) as u8));
    }
    let px = length_px(v)?;
    (px >= 1.0).then(|| Width::Px(px.min(4000.0) as u32))
}

/// A CSS length in pixels: a bare number or `px`, and the absolute units (`pt`, `pc`, `in`,
/// `cm`, `mm`) and `em` / `rem` (of a 16-pixel font), as mail written by Outlook and by email
/// frameworks sizes its columns; `None` for anything else (`auto`, `50%`, `10vw`).
pub(crate) fn length_px(v: &str) -> Option<f32> {
    let v = v.trim().to_ascii_lowercase();
    let units: [(&str, f32); 8] =
        [("px", 1.0), ("pt", 4.0 / 3.0), ("pc", 16.0), ("in", 96.0), ("cm", 96.0 / 2.54), ("mm", 96.0 / 25.4), ("rem", 16.0), ("em", 16.0)];
    let (number, scale) = units.iter().find_map(|(u, k)| v.strip_suffix(u).map(|n| (n, *k))).unwrap_or((v.as_str(), 1.0));
    let n = number.trim().parse::<f32>().ok().filter(|n| n.is_finite() && *n >= 0.0)?;
    Some((n * scale).min(100_000.0))
}

fn find<'a>(n: &'a Node, tag: &str, depth: usize) -> Option<&'a Node> {
    if n.tag == tag {
        return Some(n);
    }
    if depth > 8 {
        return None;
    }
    n.kids.iter().find_map(|k| if let Kid::El(e) = k { find(e, tag, depth + 1) } else { None })
}

/// Whether `n` (the tree's root, or its `<html>`) shows something outside `body`, the body that
/// was found: a help desk's lines before the `<html>` of the description it was sent (#389),
/// between its `<head>` and `<body>`, after its `</html>`, or a second body.
fn strays(n: &Node, body: &Node, depth: usize) -> bool {
    depth <= 8
        && n.kids.iter().any(|k| match k {
            Kid::Text(t) => !t.trim().is_empty(),
            Kid::El(e) if std::ptr::eq(e, body) || e.hidden() => false,
            Kid::El(e) if e.tag == "html" => strays(e, body, depth + 1),
            Kid::El(e) => e.has_text(0) || e.has_picture(0),
        })
}

/// `kids` with the `<html>` and `<body>` elements among them opened: what they hold in their
/// place, everything in the order it comes, as a browser reads it into one body. A body of a set
/// width stays a column of that width.
fn opened(kids: &[Kid], depth: usize) -> Vec<Kid> {
    let mut out = Vec::new();
    for k in kids {
        match k {
            Kid::El(e) if e.tag == "html" && depth < 8 => out.extend(opened(&e.kids, depth + 1)),
            Kid::El(e) if e.tag == "body" && matches!(e.width(), Some(Width::Px(_))) => out.push(Kid::El(column(e))),
            Kid::El(e) if e.tag == "body" => out.extend(e.kids.iter().map(copy)),
            k => out.push(copy(k)),
        }
    }
    out
}

/// A body of a set width as a column of that width, as a box would be.
fn column(body: &Node) -> Node {
    Node { tag: "div".into(), attrs: body.attrs.clone(), kids: body.kids.iter().map(copy).collect(), ..Default::default() }
}

/// Every `<style>` element, written again (without a `</` that could end it early).
fn collect_css(n: &Node, out: &mut String, depth: usize) {
    each_style(n, out, depth, &|style, out| {
        out.push_str("<style>");
        for k in &style.kids {
            if let Kid::Text(t) = k {
                out.push_str(&t.replace("</", ""));
            }
        }
        out.push_str("</style>");
    });
}

#[cfg(test)]
mod tests;
