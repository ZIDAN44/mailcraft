//! Tables pasted into a message being written (issue #268): from another program's HTML (cells
//! copied in Excel, a table copied from a web page or a message), each a table of MailCraft's own
//! writing, from its layout (its rows and cells, their widths, colours, lines and alignment, and
//! each cell's text with its formatting), which goes into the message as it is; and its text,
//! each row a line and its cells apart by tabs, which stands for it in the message's text and is
//! its plain text. Nothing of the pasted HTML goes out as it came: no scripts, styles, classes or
//! pictures.

use serde::{Deserialize, Serialize};

use crate::layout::{self, Block, Table};
use crate::rich::{self, Styles};

mod editing;
pub use editing::{COLUMNS_MAX, ROWS_MAX, TableCells, TableChange, kept_table};

/// The text a table with nothing written in it stands as: a no-break space.
const BLANK: &str = "\u{a0}";

/// Longest table code kept: a bigger one is pasted as its text.
pub const TABLE_CODE_MAX: usize = 1 << 20;
/// Most cells in one table: a bigger one is pasted as its text.
pub const TABLE_CELLS_MAX: usize = 20_000;

/// A table in a message being written: its HTML code, of MailCraft's own writing, and its text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PastedTable {
    pub code: String,
    pub text: String,
    /// The blocks of its text that its code, read again, doesn't give back as they were written (a
    /// list, a line lined up on its own, an empty line at the end): which each is, and its text.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) written: Vec<(usize, (String, Styles))>,
}

/// By its code and text, and the texts its code doesn't give back (a space in an empty cell).
impl std::hash::Hash for PastedTable {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (&self.code, &self.text).hash(state);
        self.written.iter().for_each(|(n, (text, _))| (n, text).hash(state));
    }
}

/// A part of what was pasted, in its order.
#[derive(Clone, Debug, PartialEq)]
pub enum Pasted {
    /// Text, with its formatting.
    Text(String, Styles),
    Table(PastedTable),
}

/// What's pasted as HTML, in parts, when it holds a table (outside any other); `None` when it
/// holds none, and it's pasted as before.
pub fn pasted_tables(html: &str) -> Option<Vec<Pasted>> {
    let mut blocks = layout::html_layout(&layout::inline_css(html));
    if !blocks.iter().any(|b| matches!(b, Block::Table(_))) {
        return None;
    }
    // Pictures stay behind: the pasted HTML's are on the web or nowhere (`file:`).
    layout::each_span(&mut blocks, &mut |sp| sp.image = None);
    let mut out = Vec::new();
    for b in blocks {
        match b {
            Block::Text(mut t) => {
                // The empty line a browser leaves beside a table isn't written in: the table is on
                // lines of its own.
                while t.last().is_some_and(Vec::is_empty) {
                    t.pop();
                }
                let first = t.iter().position(|l| !l.is_empty()).unwrap_or(t.len());
                t.drain(..first);
                let (text, styles) = rich::from_rich(&t);
                if !text.trim().is_empty() {
                    out.push(Pasted::Text(text, styles));
                }
            }
            Block::Table(t) => match table_of(t) {
                Ok(table) => out.push(Pasted::Table(table)),
                // Too big to keep as a table: its text, as it was pasted before.
                Err(text) if !text.trim().is_empty() => {
                    let styles = Styles::plain(&text);
                    out.push(Pasted::Text(text, styles));
                }
                Err(_) => {}
            },
        }
    }
    Some(out)
}

/// A table of MailCraft's writing from one laid out, with its text; its text alone (`Err`) when
/// it's too big to keep as a table.
fn table_of(mut t: Table) -> Result<PastedTable, String> {
    let text = text_of(&t);
    let cells: usize = t.rows.iter().map(Vec::len).sum();
    if cells == 0 || text.trim().is_empty() {
        return Err(String::new());
    }
    if cells > TABLE_CELLS_MAX {
        return Err(text);
    }
    no_pictures_behind(&mut t);
    let block = [Block::Table(t)];
    let texts: Vec<String> = layout::text_blocks(&block)
        .into_iter()
        .map(|(lines, align)| {
            let (text, styles) = layout::cell_text(lines, align);
            rich::to_html(&text, &styles)
        })
        .collect();
    let code = layout::table_html(&block, &mut |n| texts.get(n).cloned().unwrap_or_default());
    if code.len() > TABLE_CODE_MAX {
        return Err(text);
    }
    Ok(PastedTable { code, text, written: Vec::new() })
}

/// No pictures behind the table or its cells: they're on the web, or nowhere.
fn no_pictures_behind(t: &mut Table) {
    t.background_image = None;
    for cell in t.rows.iter_mut().flatten() {
        cell.background_image = None;
        cell.overlays.clear();
        for b in &mut cell.blocks {
            if let Block::Table(inner) = b {
                no_pictures_behind(inner);
            }
        }
    }
}

/// A table's text: each row a line, its cells apart by tabs, a cell's own lines and tabs as
/// spaces; where a cell above spans the row, a tab for each column it's in.
fn text_of(t: &Table) -> String {
    text_of_cells(t, &mut |cell| layout::text_blocks(&cell.blocks).into_iter().map(|(lines, _)| rich::from_rich(lines).0).collect())
}

/// [`text_of`], `written` giving what's in each cell, in their order.
fn text_of_cells(t: &Table, written: &mut dyn FnMut(&layout::Cell) -> Vec<String>) -> String {
    let mut cell_text = |cell: &layout::Cell| written(cell).join(" ").replace(['\n', '\t', '\r'], " ").trim().to_string();
    let spanning = layout::spans_rows(&t.rows);
    let line = |(row, starts): (&Vec<layout::Cell>, Vec<usize>)| {
        let mut line = String::new();
        let mut at = 0usize;
        for (i, (cell, start)) in row.iter().zip(starts).enumerate() {
            let tabs = if spanning { start.saturating_sub(at) } else { usize::from(i > 0) };
            line.extend(std::iter::repeat_n('\t', tabs));
            at = start;
            line.push_str(&cell_text(cell));
        }
        line
    };
    t.rows.iter().zip(layout::places(&t.rows)).map(line).filter(|r| !r.trim().is_empty()).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
