//! A table in a message being written, changed where it stands (issue #603): what's written in
//! its cells, and its rows and columns, put in and taken out as Outlook does, cells over several
//! rows or columns growing and shrinking with them.

use super::*;
use crate::layout::{Cell, Line, Width};

type Written = (String, Styles);

/// The most rows a table is made with, or grows to; and columns.
pub const ROWS_MAX: usize = 1_000;
pub const COLUMNS_MAX: usize = 50;

/// What's done to a table's rows and columns, by the cell it's asked in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableChange {
    RowAbove,
    RowBelow,
    ColumnLeft,
    ColumnRight,
    DeleteRow,
    DeleteColumn,
}

/// A table laid out to be changed: its layout, and each block of its text
/// ([`layout::text_blocks`]' order) with its formatting.
#[derive(Clone, Debug)]
pub struct TableCells {
    block: Vec<Block>,
    texts: Vec<Written>,
}

/// A cell with what's written in it, while rows and columns move.
type Whole = (Cell, Vec<Written>);

impl TableCells {
    /// `table` laid out; `None` when its code holds no table.
    pub fn of(table: &PastedTable) -> Option<TableCells> {
        let t = layout::table_layout(&table.code).into_iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None })?;
        let mut cells = TableCells::laid_out(t);
        for (n, (text, styles)) in &table.written {
            cells.set_text(*n, text.clone(), styles.clone());
        }
        Some(cells)
    }

    fn laid_out(mut t: Table) -> TableCells {
        // An empty cell is one to write in.
        for c in t.rows.iter_mut().flatten().filter(|c| layout::text_blocks(&c.blocks).is_empty()) {
            c.blocks.push(Block::Text(Vec::new()));
        }
        let (t, texts) = joined::joined(t);
        TableCells { block: vec![Block::Table(t)], texts }
    }

    /// An empty table of `rows` rows and `columns` columns, as wide as the message, a line around
    /// each cell.
    pub fn blank(rows: usize, columns: usize) -> TableCells {
        let columns = columns.clamp(1, COLUMNS_MAX);
        let line = Some(Line { width: 1, color: [0x80; 3] });
        let cell = Cell {
            width: Some(Width::Percent(u8::try_from(100 / columns).unwrap_or(2))),
            span: 1,
            rows: 1,
            padding: Some([3, 6, 3, 6]),
            borders: [line; 4],
            ..Default::default()
        };
        let rows = vec![vec![cell; columns]; rows.clamp(1, ROWS_MAX)];
        TableCells::laid_out(Table { rows, width: Some(Width::Percent(100)), ..Default::default() })
    }

    pub fn blocks(&self) -> &[Block] {
        &self.block
    }

    /// Its layout with each block of its text as `lines` gives it, to be drawn: its columns are
    /// measured by what's written in them now.
    pub fn drawn(&self, lines: &mut dyn FnMut(usize, &(String, Styles)) -> crate::RichText) -> Vec<Block> {
        layout::with_text(&self.block, &mut |n| self.texts.get(n).map_or_else(Vec::new, |t| lines(n, t)))
    }

    /// Each block of its text, with its formatting.
    pub fn texts(&self) -> &[Written] {
        &self.texts
    }

    /// The row and column of the cell each block of its text is in, from 1.
    pub fn places(&self) -> Vec<(usize, usize)> {
        let Some(Block::Table(t)) = self.block.first() else { return Vec::new() };
        let mut out = Vec::with_capacity(self.texts.len());
        for (r, (row, at)) in t.rows.iter().zip(layout::places(&t.rows)).enumerate() {
            for (cell, column) in row.iter().zip(at) {
                out.extend(std::iter::repeat_n((r + 1, column + 1), layout::text_blocks(&cell.blocks).len()));
            }
        }
        out
    }

    /// Block of text `n` is now `text`.
    pub fn set_text(&mut self, n: usize, text: String, styles: Styles) {
        if let Some(t) = self.texts.get_mut(n) {
            *t = (text, styles);
        }
    }

    /// The table it is now, to keep in the message; `None` when it grew past what a message keeps.
    pub fn table(&self) -> Option<PastedTable> {
        let Some(Block::Table(t)) = self.block.first() else { return None };
        if t.rows.iter().map(Vec::len).fold(0, usize::saturating_add) > TABLE_CELLS_MAX {
            return None;
        }
        let mut t = t.clone();
        joined::cells_as_their_words(&mut t, &self.texts);
        let block = [Block::Table(t)];
        let [Block::Table(t)] = &block else { return None };
        let aligned: Vec<layout::Align> = layout::text_blocks(&block).into_iter().map(|(_, align)| align).collect();
        let html = |n: usize| {
            let within = aligned.get(n).copied().map(layout::lined_up).unwrap_or_default();
            match self.texts.get(n) {
                Some((text, styles)) if spaces_alone(text) => rich::cell_html(&"\n".repeat(text.matches('\n').count()), styles, within),
                Some((text, styles)) => rich::cell_html(text, styles, within),
                None => String::new(),
            }
        };
        let code = layout::table_html(&block, &mut |n| html(n));
        if code.len() > TABLE_CODE_MAX {
            return None;
        }
        let mut n = 0usize;
        let mut text = text_of_cells(t, &mut |cell| {
            let from = n;
            n += layout::text_blocks(&cell.blocks).len();
            self.texts.get(from..n).unwrap_or_default().iter().map(|(t, _)| t.clone()).collect()
        });
        // One with nothing in it stands in the message's text all the same.
        if text.trim().is_empty() {
            text = BLANK.to_string();
        }
        let written = self.texts.iter().zip(aligned).enumerate().filter(|(_, (t, align))| !reads_back(t, *align));
        let written = written.map(|(n, (t, _))| (n, t.clone())).collect();
        Some(PastedTable { code, text, written })
    }

    /// Whether there's room for `change`: a table of the most rows, or columns, gets no more.
    pub fn has_room(&self, change: TableChange) -> bool {
        let Some(Block::Table(t)) = self.block.first() else { return false };
        match change {
            TableChange::RowAbove | TableChange::RowBelow => t.rows.len() < ROWS_MAX,
            TableChange::ColumnLeft | TableChange::ColumnRight => {
                let ends = t.rows.iter().zip(layout::places(&t.rows)).flat_map(|(row, at)| row.iter().zip(at).map(|(c, at)| at + wide(c)));
                ends.max().unwrap_or(0) < COLUMNS_MAX
            }
            TableChange::DeleteRow | TableChange::DeleteColumn => true,
        }
    }

    /// Rows and columns changed at the cell with block of text `n`: the block to go on writing in,
    /// or `None` when no cell is left.
    pub fn change(&mut self, n: usize, change: TableChange) -> Option<usize> {
        let Some(Block::Table(t)) = self.block.first_mut() else { return None };
        let mut texts = std::mem::take(&mut self.texts).into_iter();
        let mut rows: Vec<Vec<Whole>> = Vec::with_capacity(t.rows.len());
        let (mut first, mut here) = (0usize, (0usize, 0usize));
        for (r, row) in std::mem::take(&mut t.rows).into_iter().enumerate() {
            let mut out = Vec::with_capacity(row.len());
            for (i, cell) in row.into_iter().enumerate() {
                let of = layout::text_blocks(&cell.blocks).len();
                if (first..first + of).contains(&n) {
                    here = (r, i);
                }
                first += of;
                out.push((cell, texts.by_ref().take(of).collect()));
            }
            rows.push(out);
        }
        let (r, i) = here;
        let at = starts(&rows);
        let column = at.get(r).and_then(|row| row.get(i)).copied().unwrap_or(0);
        let (down, across) = rows.get(r).and_then(|row| row.get(i)).map_or((1, 1), |(c, _)| (tall(c), wide(c)));
        let count = columns(&rows, &at);
        let to = match change {
            TableChange::RowAbove if rows.len() < ROWS_MAX => {
                add_row(&mut rows, r, r);
                (r, column)
            }
            TableChange::RowBelow if rows.len() < ROWS_MAX => {
                add_row(&mut rows, r + down, r + down - 1);
                (r + down, column)
            }
            TableChange::ColumnLeft if count < COLUMNS_MAX => {
                add_column(&mut rows, column, column);
                (r, column)
            }
            TableChange::ColumnRight if count < COLUMNS_MAX => {
                add_column(&mut rows, column + across, column + across - 1);
                (r, column + across)
            }
            TableChange::DeleteRow => {
                (0..down).for_each(|_| take_row(&mut rows, r));
                (r.min(rows.len().saturating_sub(1)), column)
            }
            TableChange::DeleteColumn => {
                (0..across).for_each(|_| take_column(&mut rows, column));
                (r.min(rows.len().saturating_sub(1)), column.saturating_sub(usize::from(column + across >= count)))
            }
            _ => (r, column),
        };
        let go = covering(&rows, &starts(&rows), to.0, to.1);
        let mut on = None;
        let mut count = 0usize;
        for (r, row) in rows.into_iter().enumerate() {
            let mut out = Vec::with_capacity(row.len());
            for (i, (cell, written)) in row.into_iter().enumerate() {
                if on.is_none() && go.is_none_or(|g| g == (r, i)) {
                    on = Some(count);
                }
                count += written.len();
                self.texts.extend(written);
                out.push(cell);
            }
            t.rows.push(out);
        }
        on
    }
}

/// A table of a draft opened again (`code`, as its server gave it), laid out and written as
/// MailCraft writes one; its pictures are the message's own alone. `None` when it holds none.
pub fn kept_table(code: &str) -> Option<PastedTable> {
    let mut blocks = layout::table_layout(&layout::inline_css(code));
    layout::each_span(&mut blocks, &mut |sp| sp.image = sp.image.take().filter(|src| src.starts_with("cid:")));
    let mut t = blocks.into_iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None })?;
    no_pictures_behind(&mut t);
    let mut cells = TableCells::laid_out(t);
    // Typefaces, sizes, quoted lines, lists, indents and spaces, which its layout doesn't tell,
    // from each block as MailCraft wrote it (when it's still as it was).
    let blocks = rich::blocks_written(code);
    let plain = cells.texts.clone();
    let aligned = layout::text_blocks(&cells.block).into_iter().map(|(_, align)| layout::lined_up(align));
    let aligned: Vec<rich::Align> = aligned.collect();
    let mut texts: Vec<(&mut Written, rich::Align)> = cells.texts.iter_mut().zip(aligned).collect();
    if blocks.len() != texts.len() {
        // An empty cell of a table still as it was pasted in has no block.
        texts.retain(|((text, _), _)| !text.chars().all(layout::unseen));
    }
    if blocks.len() == texts.len() {
        for ((text, cell), html) in texts.into_iter().zip(blocks) {
            // Past the block's own typeface and size.
            let inside = html.split_once('>').map_or("", |(_, inside)| inside);
            let quoted = inside.contains(rich::cited::CITE_CLASS);
            let ours = rich::in_our_font(html);
            // Lined up as their cell is, but those lined up on their own.
            let (t, styles) = match rich::read_back_in(html, cell) {
                Some(whole) if quoted || laid_out_as(&whole, &text.0) => whole,
                Some(_) => continue,
                None if ours && !quoted && !inside.contains("font-") => continue,
                None => {
                    let (t, mut styles) = rich::cited::written(html);
                    if !quoted && t != text.0 {
                        continue;
                    }
                    for s in styles.palette.iter_mut().filter(|_| ours) {
                        s.size = s.size.filter(|size| *size != rich::DEFAULT_SIZE);
                    }
                    for p in styles.paras.iter_mut().filter(|p| p.align == rich::Align::Left) {
                        p.align = cell;
                    }
                    (t, styles)
                }
            };
            if rich::pictures(&t, &styles).iter().all(|p| !rich::web_picture(p)) {
                *text = (t, styles);
            }
        }
    }
    cells.table().or_else(|| {
        // Too big with a typeface said in each cell: a table without them, rather than its text.
        cells.texts = plain;
        cells.table()
    })
}

/// Whether `laid` is what the layout makes of a text MailCraft wrote: the same letters, but for its
/// spaces, the marks through struck ones, the `#` of big ones, and a list's bullets and numbers.
fn laid_out_as((text, styles): &Written, laid: &str) -> bool {
    let seen = |c: &char| !layout::unseen(*c) && *c != '\u{336}';
    let marked = styles.paras.iter().any(|p| p.list != rich::List::None || p.rule);
    let mut letters = text.chars().filter(seen).peekable();
    let known = |c: char| letters.next_if_eq(&c).is_some() || c == '#' || (marked && !c.is_alphabetic());
    laid.chars().filter(seen).all(known) && letters.next().is_none()
}

/// Whether `text` is spaces and other letters not seen. It's written as an empty text: read
/// again, a block of them beside a table in its cell isn't there, and each text after it was in
/// the place of the one before.
fn spaces_alone(text: &str) -> bool {
    text.chars().all(layout::unseen) && text.contains(|c| c != '\n')
}

/// Whether a block of text lined up as `align` is, once its HTML is read again, as it was.
fn reads_back((text, styles): &Written, align: layout::Align) -> bool {
    if spaces_alone(text) {
        return false;
    }
    let (_, plain) = layout::cell_text(&Vec::new(), align);
    let edge = |c: Option<char>| c.is_some_and(char::is_whitespace);
    let spaced = text.split('\n').any(|l| edge(l.chars().next()) || edge(l.chars().next_back()) || l.contains("  ") || l.contains('\t'));
    let faces = styles.palette.iter().any(|s| s.font.is_some() || s.size.is_some() || s.underline || s.strike || s.mono);
    let empty_line = !text.is_empty() && text.split('\n').any(str::is_empty);
    !spaced && !faces && !empty_line && styles.paras.iter().all(|p| Some(p) == plain.paras.first())
}

fn wide(c: &Cell) -> usize {
    usize::from(c.span.max(1))
}

fn tall(c: &Cell) -> usize {
    usize::from(c.rows.max(1))
}

fn grown(n: u16) -> u16 {
    n.max(1).saturating_add(1)
}

fn shrunk(n: u16) -> u16 {
    n.saturating_sub(1).max(1)
}

/// The column each cell starts in.
fn starts(rows: &[Vec<Whole>]) -> Vec<Vec<usize>> {
    mailcraft_model::grid::places(rows, |(c, _)| wide(c), |(c, _)| tall(c))
}

fn columns(rows: &[Vec<Whole>], at: &[Vec<usize>]) -> usize {
    let ends = rows.iter().zip(at).flat_map(|(row, at)| row.iter().zip(at).map(|((c, _), at)| at + wide(c)));
    ends.max().unwrap_or(0)
}

/// The cell over row `r` and column `column`: its row, and its place there.
fn covering(rows: &[Vec<Whole>], at: &[Vec<usize>], r: usize, column: usize) -> Option<(usize, usize)> {
    rows.iter().zip(at).enumerate().take(r + 1).find_map(|(top, (row, at))| {
        let i = row.iter().zip(at).position(|((c, _), at)| top + tall(c) > r && (*at..at + wide(c)).contains(&column))?;
        Some((top, i))
    })
}

/// An empty cell that looks as `like` does, `span` columns wide.
fn empty_like(like: &Cell, span: u16) -> Whole {
    let cell = Cell { blocks: vec![Block::Text(Vec::new())], span, rows: 1, overlays: Vec::new(), background_image: None, ..like.clone() };
    let text = layout::cell_text(&Vec::new(), like.align);
    (cell, vec![text])
}

/// A row put in as row `at`, each cell of it as the one over row `like`; a cell over the rows on
/// both sides grows instead.
fn add_row(rows: &mut Vec<Vec<Whole>>, at: usize, like: usize) {
    let placed = starts(rows);
    let mut new: Vec<(usize, Whole)> = Vec::new();
    for (top, (row, placed)) in rows.iter_mut().zip(&placed).enumerate() {
        for ((cell, _), column) in row.iter_mut().zip(placed) {
            let over = top..top + tall(cell);
            if over.contains(&like) {
                if top < at && over.contains(&at) {
                    cell.rows = grown(cell.rows);
                } else {
                    new.push((*column, empty_like(cell, cell.span.max(1))));
                }
            }
        }
    }
    new.sort_by_key(|(column, _)| *column);
    rows.insert(at.min(rows.len()), new.into_iter().map(|(_, cell)| cell).collect());
}

/// Row `at` taken out: a cell that starts in it and goes on below starts in the next.
fn take_row(rows: &mut Vec<Vec<Whole>>, at: usize) {
    if at >= rows.len() {
        return;
    }
    let placed = starts(rows);
    for (top, row) in rows.iter_mut().enumerate().take(at) {
        for (cell, _) in row.iter_mut().filter(|(c, _)| top + tall(c) > at) {
            cell.rows = shrunk(cell.rows);
        }
    }
    let gone = rows.remove(at);
    let Some(next) = rows.get_mut(at) else { return };
    let mut all: Vec<(usize, Whole)> = std::mem::take(next).into_iter().zip(placed.get(at + 1).into_iter().flatten()).map(|(c, i)| (*i, c)).collect();
    for ((mut cell, text), column) in gone.into_iter().zip(placed.get(at).into_iter().flatten()) {
        if tall(&cell) > 1 {
            cell.rows = shrunk(cell.rows);
            all.push((*column, (cell, text)));
        }
    }
    all.sort_by_key(|(column, _)| *column);
    next.extend(all.into_iter().map(|(_, cell)| cell));
}

/// A column put in as column `at`, each cell of it as the one over column `like`; a cell over the
/// columns on both sides grows instead.
fn add_column(rows: &mut [Vec<Whole>], at: usize, like: usize) {
    let placed = starts(rows);
    let count = columns(rows, &placed);
    // For each row, the cell to put in and where in it.
    let mut new: Vec<Option<Whole>> = vec![None; rows.len()];
    for (top, (row, placed)) in rows.iter_mut().zip(&placed).enumerate() {
        for ((cell, _), column) in row.iter_mut().zip(placed) {
            let over = *column..column + wide(cell);
            if !over.contains(&like) {
                continue;
            }
            if *column < at && over.contains(&at) {
                cell.span = grown(cell.span);
            } else {
                for n in new.iter_mut().skip(top).take(tall(cell)) {
                    *n = Some(empty_like(cell, 1));
                }
            }
        }
    }
    for ((row, placed), new) in rows.iter_mut().zip(&placed).zip(new) {
        if let Some(cell) = new {
            let i = placed.iter().position(|c| *c >= at).unwrap_or(row.len());
            row.insert(i.min(row.len()), cell);
        }
    }
    share_width(rows, count, count + 1);
}

/// Column `at` taken out: a cell over others too is a column narrower.
fn take_column(rows: &mut Vec<Vec<Whole>>, at: usize) {
    let placed = starts(rows);
    let count = columns(rows, &placed);
    for (row, placed) in rows.iter_mut().zip(&placed) {
        let mut columns = placed.iter();
        row.retain_mut(|(cell, _)| {
            let from = columns.next().copied().unwrap_or(0);
            let over = (from..from + wide(cell)).contains(&at);
            let goes = over && wide(cell) == 1;
            if over && !goes {
                cell.span = shrunk(cell.span);
            }
            !goes
        });
    }
    // Rows with nothing left in them go, but where a cell above goes on into them.
    let (mut r, mut covered) = (0usize, 0usize);
    rows.retain(|row| {
        let goes = row.is_empty() && covered <= r;
        covered = row.iter().map(|(cell, _)| r + tall(cell)).fold(covered, usize::max);
        r += 1;
        !goes
    });
    share_width(rows, count, count.saturating_sub(1));
}

/// Widths given as a share of the table, once it has `now` columns in place of `was`.
fn share_width(rows: &mut [Vec<Whole>], was: usize, now: usize) {
    for (cell, _) in rows.iter_mut().flatten() {
        if let Some(Width::Percent(share)) = &mut cell.width {
            *share = u8::try_from(usize::from(*share) * was.max(1) / now.max(1)).unwrap_or(100).clamp(1, 100);
        }
    }
}

#[cfg(test)]
mod tests;
