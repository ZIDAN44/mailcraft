//! HTML laid out as blocks: paragraphs, tables and their columns, colours, background pictures.

use super::justified::justified_by;
use super::*;

mod divider;
mod gaps;
pub(super) mod lined;
mod marks;
mod worth;

use divider::{rule, rule_of};
use gaps::Stack;
use lined::{By, Lined, Place, piece, settled};
pub use worth::background_pictures;
pub(super) use worth::has_columns;

/// Bytes of the message's `<style>` blocks its pieces of text read in all, each piece all of
/// them: past it, they're read without (what the sheets say is in the elements' own styles by
/// then, [`super::inline_css`]). A thousand cells and 40 KB of rules took ten seconds.
const CSS_READ_MAX: usize = 8 << 20;

pub(super) struct Ctx {
    /// The message's `<style>` blocks, given to each piece of text (for colours and hidden parts).
    pub(super) css: String,
    /// How much of them the pieces have read so far ([`CSS_READ_MAX`]).
    pub(super) css_read: std::cell::Cell<usize>,
    pub(super) cells: usize,
    /// Links drawn as buttons so far ([`MAX_BUTTONS`]).
    pub(super) buttons: usize,
    /// The text colour the boxes around inherit to the text inside (a cell's `color`).
    pub(super) color: Option<String>,
    /// What's known of the box around: for telling a box that only wraps what it holds.
    pub(super) around: Around,
    /// Boxes taken for wrappers on the way here ([`MAX_UNWRAPPED`]).
    pub(super) unwrapped: usize,
    /// The size of text here, in pixels, as the boxes around set it (`0`: not set).
    pub(super) size: u16,
    /// Text here is bold, as the boxes around set it (a cell's `font-weight`).
    pub(super) bold: bool,
    /// Text here is in italics, as the boxes around set it (a cell's `font-style`).
    pub(super) italic: bool,
    /// How words here line up, as what's around sets it (`text-align`, `align`).
    pub(super) lined: Lined,
    /// The page is read as old ones were written ([`lined::quirks`]).
    pub(super) quirks: bool,
    /// What the elements around, read part by part, say of how their words look.
    pub(super) marks: Vec<marks::Mark>,
    /// The bytes written again around the items in what holds them so far ([`crate::html::COPIED`]).
    pub(super) copied: usize,
    /// Words here are justified, as the boxes around set it (`text-align: justify`, #607).
    pub(super) justify: bool,
    /// The typefaces of text here, as the boxes around write them (a cell's `font-family`).
    pub(super) face: Option<String>,
    /// The typefaces the text's marks are of, as they came ([`crate::html::typeface_mark`]).
    pub(super) faces: std::cell::RefCell<Vec<String>>,
}

/// What's known of the box a part is in.
#[derive(Clone, Copy, Default)]
pub(super) struct Around {
    /// How wide it is inside, in pixels, when that's known.
    pub(super) room: Option<u32>,
    /// The colour it's on, when that's the box's own.
    pub(super) colour: Option<[u8; 3]>,
    /// How it lines up its text: text that lines up otherwise is a [`piece`] of its own.
    pub(super) align: Align,
}

impl Ctx {
    /// `f` with `around` as the box around.
    fn within<R>(&mut self, around: Around, f: impl FnOnce(&mut Ctx) -> R) -> R {
        let saved = std::mem::replace(&mut self.around, around);
        let r = f(self);
        self.around = saved;
        r
    }

    /// The box around a table's cell `c`, whose words line up as `lined`: its share of the table's
    /// room, less its own.
    fn around_cell(&self, n: &Node, c: &Node, alone: bool, lined: Lined) -> Around {
        let table = match n.width() {
            Some(Width::Px(w)) => Some(self.around.room.map_or(w, |r| r.min(w))),
            Some(Width::Percent(p)) => self.around.room.map(|r| r.saturating_mul(u32::from(p)) / 100),
            None => None,
        };
        let cell = match c.width() {
            Some(Width::Px(w)) => Some(table.map_or(w, |t| t.min(w))),
            Some(Width::Percent(p)) => table.map(|t| t.saturating_mul(u32::from(p)) / 100),
            None => table.filter(|_| alone),
        };
        let room = c.padding().unwrap_or([n.cell_padding(); 4]);
        let less = u32::from(room[1]).saturating_add(u32::from(room[3])).saturating_add(u32::from(n.cell_spacing()).saturating_mul(2));
        Around { room: cell.map(|w| w.saturating_sub(less)), colour: c.background().or(n.background()), align: lined.words }
    }

    /// Whether a box of this colour, this wide, adds nothing to the box around: a colour it's
    /// on already, the whole of its room.
    fn adds_nothing(&self, colour: Option<[u8; 3]>, width: Option<Width>) -> bool {
        let full = match width {
            Some(Width::Percent(p)) => p >= 100,
            Some(Width::Px(w)) => self.around.room.is_some_and(|r| w >= r),
            None => false,
        };
        full && (colour.is_none() || colour == self.around.colour)
    }

    /// What a table holds, when all it does is wrap it (issue #47: a newsletter made with MJML
    /// has a table in a box in a table for each part of it, none of them drawing anything, and
    /// past the depth laid out its last parts were text tables): one row of one cell, as wide as
    /// the room there is, with no room, colour, corners or height of its own.
    fn wrapped<'a>(&self, n: &'a Node) -> Option<&'a Node> {
        if self.unwrapped >= MAX_UNWRAPPED || n.background_image().is_some() || n.radius().is_some() || n.cell_spacing() != 0 {
            return None;
        }
        let rows = n.rows();
        let [(tr, cells)] = rows.as_slice() else { return None };
        let [c] = cells.as_slice() else { return None };
        let c: &'a Node = c;
        let quiet = c.background_image().is_none()
            && c.radius().is_none()
            && c.min_height().is_none()
            && tr.min_height().is_none()
            && !c.has_overlays()
            && n.table_line().is_none()
            && c.cell_lines(tr, n).iter().all(Option::is_none);
        let no_room = c.padding().map_or(n.cell_padding() == 0, |p| p == [0; 4]);
        let colours = [n.background(), tr.background(), c.background()];
        let same_colour = colours.iter().flatten().all(|b| Some(*b) == self.around.colour);
        // (Where nothing lines up its words, they're a piece of their own in what's around.)
        let row = n.rows_lined(self.lined_in(n), self.quirks).first().copied().unwrap_or_default();
        let lined = c.lined(row, self.quirks);
        let in_line = lined.by == By::Nothing || lined.words == self.around.align;
        let full = self.adds_nothing(None, n.width()) && (c.width().is_none() || self.adds_nothing(None, c.width()));
        (quiet && no_room && same_colour && in_line && full).then_some(c)
    }
}

/// `f` with the text colour, size, weight, slant, typeface and place across its line `n` sets, if
/// it sets them, as CSS inherits them.
pub(super) fn colored<R>(ctx: &mut Ctx, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
    let size = n.text_size(ctx.size);
    let saved_size = std::mem::replace(&mut ctx.size, size);
    let bold = n.bold(ctx.bold);
    let saved_bold = std::mem::replace(&mut ctx.bold, bold);
    let italic = n.italic(ctx.italic);
    let saved_italic = std::mem::replace(&mut ctx.italic, italic);
    let lined = ctx.lined_in(n);
    let saved_lined = std::mem::replace(&mut ctx.lined, lined);
    let justify = n.justifies(ctx.justify);
    let saved_justify = std::mem::replace(&mut ctx.justify, justify);
    let saved_face = n.typefaces().map(|face| ctx.face.replace(face.to_string()));
    let r = colored_only(ctx, n, f);
    ctx.size = saved_size;
    ctx.bold = saved_bold;
    ctx.italic = saved_italic;
    ctx.lined = saved_lined;
    ctx.justify = saved_justify;
    if let Some(face) = saved_face {
        ctx.face = face;
    }
    r
}

/// [`colored`], for a table.
fn colored_table<R>(ctx: &mut Ctx, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
    ctx.in_table(n, |ctx| colored(ctx, n, f))
}

fn colored_only<R>(ctx: &mut Ctx, n: &Node, f: impl FnOnce(&mut Ctx) -> R) -> R {
    // Only what a colour is written with: it goes back into markup.
    let own = n
        .style_as_written("color")
        .or_else(|| (n.tag == "font").then(|| n.attr("color").map(str::to_string)).flatten())
        .filter(|c| c.len() < 40 && c.chars().all(|ch| ch.is_ascii_alphanumeric() || "#(),. %".contains(ch)));
    match own {
        Some(c) => {
            let saved = ctx.color.replace(c);
            let r = f(ctx);
            ctx.color = saved;
            r
        }
        None => f(ctx),
    }
}

/// Whether a cell holds its place in its row: one with something in it or behind it, a line
/// along it, or one that says how wide or tall it is (a spacer). An empty cell that says none of
/// these is left out ([`super::row_spans::without_idle`]); one that does was too, and what came after it in the row moved into its
/// place (a progress bar's first step stood at its column's edge, its line gone from before it;
/// a signature's line between its logo and its details, discussion #275).
fn held(c: &Cell) -> bool {
    !c.blocks.is_empty()
        || c.background.is_some()
        || c.background_image.is_some()
        || c.width.is_some()
        || c.height.is_some()
        || c.borders.iter().any(Option::is_some)
}

/// The room inside a `table`'s cell: its own (`padding`), and above its first box the room that
/// box asks for (`<div style="margin-top: 20px">`: a footer's first line stood against the top
/// of its box).
fn room(c: &Node, table: &Node) -> Option<[u16; 4]> {
    let first = c.kids.iter().find(|k| !matches!(k, Kid::Text(t) if t.trim().is_empty()));
    let above = match first {
        Some(Kid::El(n)) if n.spacer().is_none() && n.rule().is_none() => n.room_above(),
        _ => 0,
    };
    if above == 0 {
        return c.padding();
    }
    let mut room = c.padding().unwrap_or([table.cell_padding(); 4]);
    room[0] = room[0].saturating_add(above).min(MAX_ROOM);
    Some(room)
}

/// A box with room above it (`margin-top`, a line's height or more) after text that leaves none
/// after it: an empty line between them, as a browser parts them. (Paragraphs and line breaks
/// leave their own, and a browser gives the larger of two, not both.)
fn parted(n: &Node, pending: &str) -> bool {
    let before = pending.trim_end();
    // What the box before it ends with, inside its own closing tags.
    let within = before.trim_end_matches("</div>").trim_end();
    n.room_above() >= 12
        && before.ends_with("</div>")
        && !["</p>", "</ul>", "</ol>", "</h1>", "</h2>", "</h3>", "</h4>", "</h5>", "</h6>", "<br>", "<br/>"].iter().any(|t| within.ends_with(t))
        && !matches!(n.kids.iter().find(|k| !matches!(k, Kid::Text(t) if t.trim().is_empty())), Some(Kid::El(c)) if c.tag == "p")
}

pub(super) fn blocks(kids: &[Kid], ctx: &mut Ctx, depth: usize) -> Vec<Block> {
    // More cells than are laid out: none of it is used ([`super::html_layout_within`]).
    if ctx.cells > MAX_SHEET_CELLS {
        return Vec::new();
    }
    mailcraft_model::work::steps(kids.len());
    // Boxes side by side (`inline-block`, floated) straight in a cell or the body, with no box
    // around them: columns as they are in any box (issue #47: a newsletter's three
    // `inline-block` notes under its products stacked one under another).
    let boxes = kids.iter().filter(|k| matches!(k, Kid::El(n) if !n.hidden())).count();
    if boxes >= 2 && depth < MAX_DEPTH {
        let around = Node { tag: "div".into(), attrs: Vec::new(), kids: kids.iter().map(copy).collect(), ..Default::default() };
        if around.columns().is_some() {
            return blocks(&[Kid::El(around)], ctx, depth);
        }
    }
    let mut out = Stack::new(kids, ctx.quirks);
    let mut pending = String::new();
    // How what's in `pending` lines up, and how what this is in lines up its text.
    let mut at = ctx.lined.words;
    let within = ctx.around.align;
    let read = |pending: &mut String, at: Align, ctx: &mut Ctx| {
        let mut text = None;
        if pending.chars().any(|c| !c.is_whitespace()) || pending.contains("<img") {
            // With the sizes the text was marked with as it was written ([`super::ready`]).
            let rich = |html: &str| crate::html::piece_to_rich(html, &ctx.faces.borrow());
            let marked = crate::html::link_color::mark_links(pending);
            let read = ctx.css_read.get().saturating_add(ctx.css.len());
            ctx.css_read.set(read);
            let css = if crate::css::past(read, CSS_READ_MAX) { "" } else { ctx.css.as_str() };
            let marked = ctx.marked(&marked);
            let rich = match &ctx.color {
                Some(c) => rich(&format!("{css}<div style=\"color:{c}\">{marked}</div>")),
                None => rich(&format!("{css}{marked}")),
            };
            if !rich.is_empty() {
                let words = Block::Text(rich);
                text = Some(if at == within {
                    words
                } else {
                    ctx.cells += 1;
                    piece(at, words)
                });
            } else if pending.contains("<br") {
                // Line breaks alone between two boxes: the empty lines a browser leaves there.
                let n = pending.matches("<br").count().clamp(1, 4);
                text = Some(Block::Text(vec![Vec::new(); n]));
            }
        }
        pending.clear();
        text
    };
    // What's pending, and a box after it.
    macro_rules! flush {
        () => {{
            let text = read(&mut pending, at, ctx);
            out.text(text);
        }};
    }
    for (i, k) in kids.iter().enumerate() {
        out.at = i;
        match k {
            Kid::El(n) if n.hidden() => {}
            // A link around boxes (issue #225: an Apple Mail rich link card, a table with a
            // picture in a link): read as a box, what it holds opens the link where it has none
            // of its own. The table came out with no link at all.
            Kid::El(n) if depth < MAX_DEPTH && n.box_link().is_some() => {
                let Some(link) = n.box_link() else { continue };
                flush!();
                let mut inner = blocks(&[Kid::El(n.unlinked())], ctx, depth + 1);
                super::each_span(&mut inner, &mut |s| {
                    if s.link.is_none() {
                        s.link = Some(link.clone());
                    }
                });
                out.extend(inner);
            }
            // A divider: a line as wide as the box says (one for each way of writing it that a
            // template gives, the one for Outlook and the one for the others).
            Kid::El(n) if n.rule().is_some() => {
                let Some(line) = n.rule() else { continue };
                flush!();
                if !out.last().is_some_and(|b| rule_of(b) == Some(line)) {
                    out.push(rule(line, n.width().or(Some(Width::Percent(100)))));
                }
            }
            // Room with nothing in it, or a bar of colour.
            Kid::El(n) if n.spacer().is_some() => {
                flush!();
                let cell =
                    Cell { background: n.background(), span: 1, padding: Some([0; 4]), height: n.spacer(), radius: n.radius(), ..Default::default() };
                let bar = Table { rows: vec![vec![cell]], width: n.width(), ..Default::default() };
                out.push(ctx.put(ctx.sits(n), bar));
            }
            // A table that only wraps what it holds: what it holds, at this depth.
            Kid::El(n) if n.tag == "table" && ctx.wrapped(n).is_some() => {
                let Some(c) = ctx.wrapped(n) else { continue };
                flush!();
                ctx.unwrapped += 1;
                let inner = colored(ctx, n, |ctx| {
                    let (row, justify) = (n.rows_lined(ctx.lined, ctx.quirks).first().copied(), n.rows_justify(ctx.justify).first().copied());
                    justified_by(ctx, justify, |ctx| ctx.in_row(row, |ctx| colored(ctx, c, |ctx| blocks(&c.kids, ctx, depth))))
                });
                ctx.unwrapped -= 1;
                out.extend(inner);
            }
            Kid::El(n) if n.tag == "table" && depth < MAX_DEPTH => {
                flush!();
                // Cells spanning rows (#544): what stands under one is found by counting those before
                // it, so its empty cells and rows hold their places too.
                let left = n.rows_left();
                let spans = |c: &Node, left: usize| super::row_spans::rows_spanned(c.attr("rowspan"), left);
                let spanning = n.rows().iter().zip(&left).any(|((_, row), left)| row.iter().any(|c| spans(c, *left) > 1));
                let mut rows: Vec<Vec<Cell>> = colored_table(ctx, n, |ctx| {
                    n.rows()
                        .into_iter()
                        .zip(&left)
                        .zip(n.rows_lined(ctx.lined, ctx.quirks))
                        .zip(n.rows_justify(ctx.justify))
                        .map(|((((tr, row), left), row_lined), justify)| {
                            // A row's colour (`<tr bgcolor>`, a striped row's class) is its cells', as
                            // is where their content sits and how tall it is at least.
                            let row_bg = tr.background();
                            let (row_valign, row_height) = (tr.valign(), tr.min_height());
                            let alone = row.len() == 1;
                            row.into_iter()
                                .map(|c| {
                                    ctx.cells += 1;
                                    if ctx.cells > MAX_SHEET_CELLS {
                                        return Cell::default();
                                    }
                                    // Its own, its row's, its group's, the table's.
                                    let lined = c.lined(row_lined, ctx.quirks);
                                    let around = ctx.around_cell(n, c, alone, lined);
                                    let justify = justify && (c.tag != "th" || row_lined.by != By::Nothing);
                                    let content = justified_by(ctx, Some(justify), |ctx| {
                                        let inner = |ctx: &mut Ctx| ctx.within(around, |ctx| blocks(&c.kids, ctx, depth + 1));
                                        ctx.in_row(Some(row_lined), |ctx| colored(ctx, c, inner))
                                    });
                                    let (align, mut content) = settled(lined.words, content);
                                    // A heading cell's words: bold unless it says otherwise.
                                    if c.tag == "th" && c.style("font-weight").is_none_or(|w| w != "normal" && w != "400") {
                                        each_span(&mut content, &mut |s| s.bold = true);
                                    }
                                    Cell {
                                        width: c.width().or_else(|| picture_width(&content)),
                                        blocks: content,
                                        background: c.background().or(row_bg),
                                        borders: c.cell_lines(tr, n),
                                        align,
                                        span: c.attr("colspan").and_then(|s| s.trim().parse::<u16>().ok()).unwrap_or(1).clamp(1, 50),
                                        rows: spans(c, *left),
                                        background_image: c.background_image(),
                                        overlays: Vec::new(),
                                        padding: room(c, n),
                                        valign: c.valign().or(row_valign).unwrap_or(VAlign::Middle),
                                        height: c.min_height().max(row_height),
                                        radius: c.radius(),
                                        // A table's cell keeps no margins, as in a browser.
                                        beside: [0, 0],
                                    }
                                })
                                .collect::<Vec<Cell>>()
                        })
                        .collect()
                });
                if !spanning {
                    super::row_spans::without_idle(&mut rows, held);
                }
                if !rows.iter().flatten().any(held) {
                    continue;
                }
                // Laid out as cells are, and counted with them ([`MAX_SHEET_CELLS`]).
                ctx.cells += super::row_spans::without_empty(&mut rows);
                // The widths its `<col>`s give its columns: the first row's cells', where they set
                // none (a width in one row is its column's). Google Sheets' (sent from Gmail) sets
                // them there alone, its columns shrunk to their words (#393).
                let cols = n.column_widths();
                if let Some(first) = rows.first_mut() {
                    let mut at = 0usize;
                    for c in first.iter_mut() {
                        let span = usize::from(c.span.max(1));
                        if span == 1 && c.width.is_none() {
                            c.width = cols.get(at).copied().flatten();
                        }
                        at = at.saturating_add(span);
                    }
                }
                if n.collapses() {
                    super::collapse::share_lines(&mut rows);
                }
                // Where it says, else where the cell it's in puts its boxes (`<td align="right">`: a
                // header's link stood at the left of its cell).
                let at = ctx.sits(n);
                let table = Table {
                    rows,
                    width: n.width(),
                    align: at,
                    background: n.background(),
                    background_image: n.background_image(),
                    spacing: Some(n.cell_spacing()),
                    padding: Some(n.cell_padding()),
                    // A table that sets no width is as wide as what it holds, as in a browser.
                    fit: n.width().is_none(),
                    radius: n.radius(),
                    border: n.table_line(),
                    beside: [0, 0],
                };
                out.push(ctx.put(at, table));
            }
            // A box with others placed over it: its content, and theirs on top.
            Kid::El(n) if depth < MAX_DEPTH && n.has_overlays() => {
                flush!();
                let (placed, base): (Vec<&Kid>, Vec<&Kid>) = n.kids.iter().partition(|k| matches!(k, Kid::El(c) if c.placed()));
                let base: Vec<Kid> = base.into_iter().map(copy).collect();
                let overlays: Vec<Overlay> = colored(ctx, n, |ctx| {
                    placed
                        .into_iter()
                        .filter_map(|k| if let Kid::El(c) = k { Some(c) } else { None })
                        .filter(|c| !c.hidden())
                        .take(MAX_OVERLAYS)
                        .map(|c| {
                            let (x, y, from_right, from_bottom) = c.overlay_at();
                            // Its content: its children, or the element itself (a picture).
                            let content = colored(ctx, c, |ctx| {
                                ctx.within(Around::default(), |ctx| {
                                    ctx.lined = Lined::default();
                                    if c.kids.is_empty() { blocks(&[Kid::El(c.unplaced())], ctx, depth + 1) } else { blocks(&c.kids, ctx, depth + 1) }
                                })
                            });
                            Overlay { x, y, from_right, from_bottom, width: c.width(), background: c.background(), blocks: content }
                        })
                        .filter(|o| !o.blocks.is_empty() || o.background.is_some())
                        .collect()
                });
                ctx.cells += 1;
                let align = ctx.lined_in(n).words;
                let cell = Cell {
                    blocks: colored(ctx, n, |ctx| ctx.within(Around { align, ..Default::default() }, |ctx| blocks(&base, ctx, depth + 1))),
                    background: n.background(),
                    background_image: n.background_image(),
                    align,
                    span: 1,
                    overlays,
                    padding: n.padding(),
                    radius: n.radius(),
                    ..Default::default()
                };
                let banner = Table { rows: vec![vec![cell]], width: n.width(), beside: n.side_margins(), ..Default::default() };
                out.push(ctx.put(ctx.sits(n), banner));
            }
            // A box with a picture behind it (a banner): one cell that carries it.
            Kid::El(n) if depth < MAX_DEPTH && !matches!(n.tag.as_str(), "img" | "td" | "th" | "tr") && n.background_image().is_some() => {
                flush!();
                ctx.cells += 1;
                // Its content is the box itself without the picture, so columns in it stay columns;
                // else what it holds, so a box in it (its own colour, a VML banner's text) stays a box.
                let content = if n.columns().is_some() { vec![Kid::El(n.without_background())] } else { n.kids.iter().map(copy).collect() };
                let align = ctx.lined_in(n).words;
                let cell = Cell {
                    blocks: colored(ctx, n, |ctx| ctx.within(Around { align, ..Default::default() }, |ctx| blocks(&content, ctx, depth + 1))),
                    background: n.background(),
                    background_image: n.background_image(),
                    align,
                    span: 1,
                    padding: n.padding(),
                    radius: n.radius(),
                    ..Default::default()
                };
                let banner = Table { rows: vec![vec![cell]], width: n.width(), beside: n.side_margins(), ..Default::default() };
                out.push(ctx.put(ctx.sits(n), banner));
            }
            // A link drawn as a button (in wrappers that hold nothing else): a box of its own, as
            // wide as its words and room unless it sets a width, as tall as it says at least.
            Kid::El(n) if depth < MAX_DEPTH && ctx.buttons < MAX_BUTTONS && n.only_button(ctx.lined, ctx.quirks, 0).is_some() => {
                let Some((b, Lined { words: align, .. })) = n.only_button(ctx.lined, ctx.quirks, 0) else { continue };
                flush!();
                let width = b.width();
                let block = b.style("display").is_some_and(|d| d == "block");
                let beside = b.side_margins();
                let cell = ctx.in_box(b, |ctx| button_cell(b, ctx, depth));
                let button = Table { rows: vec![vec![cell]], width, fit: width.is_none() && !block, beside, ..Default::default() };
                out.push(ctx.put(align, button));
            }
            // Boxes side by side with CSS: a table of one row per line of boxes.
            Kid::El(n) if depth < MAX_DEPTH && n.columns().is_some() => {
                flush!();
                // As wide as what it holds, unless its boxes ask for the room there is.
                let fitted = n.fitted(ctx.lined.words, ctx.lined_in(n).words, ctx.size);
                let beside = |i: usize, c: &Node| fitted.as_ref().map_or(c.side_margins(), |f| f.beside(i, c.side_margins()));
                let columns = |ctx: &mut Ctx| {
                    n.columns()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|row| {
                            row.into_iter()
                                .enumerate()
                                .map(|(i, c)| {
                                    ctx.cells += 1;
                                    // Buttons side by side: each its box, its words still a link.
                                    if c.button() && ctx.buttons < MAX_BUTTONS && ctx.cells <= MAX_SHEET_CELLS {
                                        return Cell {
                                            width: c.width(),
                                            valign: c.valign().unwrap_or_default(),
                                            beside: beside(i, c),
                                            ..button_cell(c, ctx, depth)
                                        };
                                    }
                                    // A box's own content (its children when it has them, else itself).
                                    let align = ctx.lined_in(c).words;
                                    let content = if c.kids.is_empty() {
                                        vec![]
                                    } else {
                                        let around = Around { align, ..Default::default() };
                                        colored(ctx, c, |ctx| ctx.within(around, |ctx| blocks(&c.kids, ctx, depth + 1)))
                                    };
                                    let (align, content) = settled(align, content);
                                    Cell {
                                        blocks: if ctx.cells > MAX_SHEET_CELLS { Vec::new() } else { content },
                                        width: c.width(),
                                        borders: c.lines(),
                                        background: c.background(),
                                        align,
                                        span: 1,
                                        rows: 1,
                                        background_image: c.background_image(),
                                        overlays: Vec::new(),
                                        padding: c.padding(),
                                        valign: c.valign().unwrap_or_default(),
                                        height: c.min_height(),
                                        radius: c.radius(),
                                        // The room beside it, outside its line and colour (#445).
                                        beside: beside(i, c),
                                    }
                                })
                                .filter(held)
                                .collect::<Vec<Cell>>()
                        })
                        .filter(|r| !r.is_empty())
                        .collect()
                };
                let rows: Vec<Vec<Cell>> = ctx.in_columns(n, |ctx| colored(ctx, n, columns));
                if !rows.is_empty() {
                    let at = fitted.as_ref().map_or_else(|| ctx.sits(n), |f| f.align);
                    let line = Table {
                        rows,
                        width: n.width(),
                        fit: fitted.is_some(),
                        background: n.background(),
                        background_image: n.background_image(),
                        ..Default::default()
                    };
                    out.push(ctx.put(at, line));
                }
            }
            // Pictures, or text, centred in a block of their own (a report's charts, a title
            // `text-align: center` in a newsletter's column, issue #41; a logo and a title over
            // a message that otherwise flows, issue #74): a centred cell.
            Kid::El(n)
                if depth < MAX_DEPTH
                    && (matches!(n.tag.as_str(), "div" | "p" | "center") || n.is_title())
                    && n.centres(ctx.lined, ctx.quirks)
                    && !n.in_line()
                    && (n.has_picture(0) || n.has_text(0))
                    && (!n.has_block_inside(0) || n.holds_a_title()) =>
            {
                flush!();
                ctx.cells += 1;
                // A title stays one: itself, without what centres it, in the cell.
                let title = n.is_title().then(|| [Kid::El(n.unaligned())]);
                let kids = title.as_ref().map_or(n.kids.as_slice(), |t| t.as_slice());
                let around = Around { align: Align::Center, ..Default::default() };
                let inner = ctx.in_box(n, |ctx| colored(ctx, n, |ctx| ctx.within(around, |ctx| blocks(kids, ctx, depth + 1))));
                if !inner.is_empty() {
                    out.push(Block::Table(Table {
                        rows: vec![vec![Cell {
                            blocks: inner,
                            align: Align::Center,
                            background: n.background(),
                            span: 1,
                            padding: n.padding(),
                            radius: n.radius(),
                            borders: n.lines(),
                            ..Default::default()
                        }]],
                        width: None,
                        align: Align::Center,
                        background: None,
                        background_image: None,
                        beside: n.side_margins(),
                        ..Default::default()
                    }));
                }
            }
            // A box of a set width no wider than the room, that draws nothing: what it holds.
            Kid::El(n)
                if n.fixed_width()
                    && ctx.unwrapped < MAX_UNWRAPPED
                    && n.lines().iter().all(Option::is_none)
                    && ctx.adds_nothing(n.background(), n.width())
                    && n.background_image().is_none()
                    && n.radius().is_none()
                    && n.padding().is_none_or(|p| p == [0; 4]) =>
            {
                flush!();
                ctx.unwrapped += 1;
                let inner = colored(ctx, n, |ctx| blocks(&n.kids, ctx, depth));
                ctx.unwrapped -= 1;
                out.extend(inner);
            }
            // A column of a set width (`max-width: 600px; margin: 0 auto`): a one-cell table that
            // wide, so it isn't stretched across the window (issue #10). One that holds only a
            // divider between two parts is one too: its line ran the width of the window, past
            // the column it divides, or wasn't drawn.
            Kid::El(n)
                if depth < MAX_DEPTH
                    && n.fixed_width()
                    && (n.has_text(0)
                        || n.has_picture(0)
                        || n.has_table(0)
                        || n.kids.iter().any(|k| matches!(k, Kid::El(c) if c.rule().is_some()))) =>
            {
                flush!();
                ctx.cells += 1;
                let room = n.padding().unwrap_or_default();
                let wide = match n.width() {
                    Some(Width::Px(w)) => Some(ctx.around.room.map_or(w, |r| r.min(w))),
                    _ => None,
                };
                let align = ctx.lined_in(n).words;
                let around = Around {
                    room: wide.map(|w| w.saturating_sub(u32::from(room[1]).saturating_add(u32::from(room[3])))),
                    colour: n.background(),
                    align,
                };
                let inner = ctx.in_columns(n, |ctx| colored(ctx, n, |ctx| ctx.within(around, |ctx| blocks(&n.kids, ctx, depth + 1))));
                if !inner.is_empty() {
                    let (words, inner) = settled(align, inner);
                    let column = Table {
                        rows: vec![vec![Cell {
                            blocks: inner,
                            align: words,
                            background: n.background(),
                            span: 1,
                            padding: n.padding(),
                            radius: n.radius(),
                            borders: n.lines(),
                            ..Default::default()
                        }]],
                        width: n.width(),
                        // The room beside it, outside its line, as a box of no set width keeps.
                        beside: n.side_margins(),
                        ..Default::default()
                    };
                    out.push(ctx.put(ctx.sits(n), column));
                }
            }
            // A box that draws something around what it holds (a card, a note, a round dot behind
            // a white check mark, issue #47): one cell that carries it. Only a box of a set width
            // kept its colour, and what was white on it couldn't be seen.
            Kid::El(n) if depth < MAX_DEPTH && n.draws_a_box(ctx.around.colour) && (n.has_text(0) || n.has_picture(0)) => {
                flush!();
                ctx.cells += 1;
                let room = n.padding().unwrap_or_default();
                let beside = n.side_margins();
                let wide = match n.width() {
                    Some(Width::Px(w)) => Some(ctx.around.room.map_or(w, |r| r.min(w))),
                    Some(Width::Percent(p)) => ctx.around.room.map(|r| r.saturating_mul(u32::from(p)) / 100),
                    None => ctx.around.room.map(|r| r.saturating_sub(u32::from(beside[0]).saturating_add(u32::from(beside[1])))),
                };
                let align = ctx.lined_in(n).words;
                let around = Around {
                    room: wide.map(|w| w.saturating_sub(u32::from(room[1]).saturating_add(u32::from(room[3])))),
                    colour: n.background(),
                    align,
                };
                let inner = ctx.in_box(n, |ctx| colored(ctx, n, |ctx| ctx.within(around, |ctx| blocks(&n.kids, ctx, depth + 1))));
                let (align, inner) = settled(align, inner);
                let cell = Cell {
                    blocks: inner,
                    align,
                    background: n.background(),
                    span: 1,
                    padding: Some(room),
                    radius: n.radius(),
                    borders: n.lines(),
                    ..Default::default()
                };
                let fit = n.width().is_none() && n.in_line();
                let card = Table { rows: vec![vec![cell]], width: n.width(), fit, beside, ..Default::default() };
                out.push(ctx.put(ctx.sits(n), card));
            }
            // A box in a line of words that's more than they are: as wide as what it holds, where
            // the line goes, what's in it lined up as it says.
            Kid::El(n) if depth < MAX_DEPTH && ctx.stands_out(kids, i, n) => {
                flush!();
                ctx.cells += 1;
                let align = ctx.lined_in(n).words;
                let around = Around { align, colour: ctx.around.colour, ..Default::default() };
                let inner = colored(ctx, n, |ctx| ctx.apart(n, |ctx| ctx.within(around, |ctx| blocks(&n.kids, ctx, depth + 1))));
                let (align, inner) = settled(align, inner);
                if !inner.is_empty() {
                    let cell = Cell { blocks: inner, align, span: 1, padding: n.padding(), ..Default::default() };
                    let fit = n.width().is_none();
                    let line = Table { rows: vec![vec![cell]], width: n.width(), fit, beside: n.side_margins(), ..Default::default() };
                    let at = ctx.lined.words;
                    let line = ctx.put(at, line);
                    // (In a cell that says so, it's seen to be moved: [`has_columns`].)
                    out.push(if at == within { line } else { piece(at, line) });
                }
            }
            // A wrapper around tables (`<div>`, `<center>`), or around a box that draws something:
            // its parts in turn.
            Kid::El(n)
                if depth < MAX_DEPTH
                    && (n.has_table(0) || (n.comes_apart() && n.holds_a_box(ctx.around.colour, 0)) || n.quotes_a_box(ctx.around.colour)) =>
            {
                flush!();
                let centres = n.centres(ctx.lined, ctx.quirks);
                let around = Around { align: if centres { Align::Center } else { within }, ..ctx.around };
                let parts =
                    |ctx: &mut Ctx| if matches!(n.tag.as_str(), "ul" | "ol") { marks::list(n, ctx, depth) } else { blocks(&n.kids, ctx, depth) };
                let inner = colored(ctx, n, |ctx| ctx.apart(n, |ctx| ctx.within(around, parts)));
                if centres {
                    // Centred: as a one-cell table that sits in the middle.
                    out.push(Block::Table(Table {
                        rows: vec![vec![Cell { blocks: inner, align: Align::Center, span: 1, ..Default::default() }]],
                        width: n.width(),
                        align: Align::Center,
                        background: n.background(),
                        background_image: None,
                        ..Default::default()
                    }));
                } else {
                    out.extend(inner);
                }
            }
            k => {
                let place = match k {
                    Kid::Text(t) if t.chars().all(unseen) => Place::Wordless,
                    Kid::Text(_) => Place::All(ctx.lined.words),
                    Kid::El(n) => n.place(kids, i, ctx.lined, ctx.quirks, 0),
                };
                match (place, k) {
                    (Place::Apart, Kid::El(n)) => {
                        flush!();
                        out.extend(colored(ctx, n, |ctx| ctx.apart(n, |ctx| blocks(&n.kids, ctx, depth))));
                        continue;
                    }
                    (Place::All(to), _) if to != at => {
                        if !pending.trim().is_empty() {
                            let text = read(&mut pending, at, ctx);
                            out.part(text);
                        }
                        at = to;
                    }
                    _ => {}
                }
                if matches!(k, Kid::El(n) if parted(n, &pending)) {
                    pending.push_str("<br>");
                }
                match k {
                    // A table past what's laid out: read as blocks, one cell after another. A text
                    // table here, of box-drawing lines in a monospace font, is no part of a layout.
                    Kid::El(n) if n.tag == "table" || n.has_table(0) => write_flat(k, &mut pending, ctx),
                    _ => write_shown(k, &mut pending, ctx),
                }
            }
        }
    }
    out.at = kids.len();
    flush!();
    out.blocks
}

/// A link drawn as a button: one cell of its colour, with its room, corners and height, its words
/// (the link, without the box's own styles) in the middle of it.
fn button_cell(b: &Node, ctx: &mut Ctx, depth: usize) -> Cell {
    ctx.buttons += 1;
    let link = b.as_link();
    // Its words without the message's style sheets: their rules are in each element's style
    // already ([`inline_css`]), and read again for each of a newsletter's buttons they made it
    // a third slower to read.
    let sheets = std::mem::take(&mut ctx.css);
    let align = ctx.lined_in(b).words;
    let around = Around { align, ..Default::default() };
    let words = colored(ctx, b, |ctx| ctx.within(around, |ctx| blocks(&[Kid::El(link)], ctx, depth + 1)));
    ctx.css = sheets;
    Cell {
        blocks: words,
        background: b.background(),
        align,
        span: 1,
        padding: Some(b.padding().unwrap_or_default()),
        valign: VAlign::Middle,
        height: b.button_height(),
        radius: b.radius(),
        ..Default::default()
    }
}

/// The width of a cell that holds a picture of a set width and nothing else (a business card's
/// photo beside its details): the picture's and a little room, as a browser fits the column to
/// it, rather than half the table.
fn picture_width(blocks: &[Block]) -> Option<Width> {
    let [Block::Text(lines)] = blocks else { return None };
    let mut widest = 0;
    for sp in lines.iter().flatten() {
        match (&sp.image, sp.image_size.and_then(|z| z.width)) {
            (Some(_), Some(Width::Px(w))) => widest = widest.max(w),
            (Some(_), _) => return None,
            (None, _) if !sp.text.trim().is_empty() => return None,
            (None, _) => {}
        }
    }
    (widest > 0).then(|| Width::Px(widest.saturating_add(16)))
}
