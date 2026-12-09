//! OpenDocument files (OASIS ODF 1.2 and 1.3, ISO/IEC 26300), for the same preview as Word,
//! Excel and PowerPoint files: a text's headings, paragraphs (bold, italic), lists and tables; a
//! spreadsheet's sheets as grids; a presentation's pages as their text.
//!
//! What a file says is in its `content.xml`; the bold and italic of its named styles are in
//! `styles.xml`. `craft-odf` opens the package, reading a part only when it's asked for and within
//! the preview's limits. A file whose parts are encrypted (its manifest says how) has no preview.

use std::collections::HashMap;

use super::*;

/// Most styles read, and parents followed from one style.
const MAX_STYLES: usize = 50_000;
const MAX_STYLE_PARENTS: usize = 16;
/// Most spaces one `text:s` stands for.
const MAX_SPACES: usize = 1_000;
/// Most text one paragraph or cell keeps (`text:s` and repeated cells make more than the file
/// holds), and most text and cells one preview lays out in all, however the file repeats them.
const MAX_LINE: usize = 64 << 10;
const MAX_TEXT: usize = 8 << 20;
const MAX_CELLS: usize = MAX_SHEETS * MAX_ROWS * MAX_COLS;
/// The package's limits: a part as large as an Office file's, the parts read (the manifest, the
/// content and the styles) at most three of them.
const LIMITS: craft_odf::Limits = craft_odf::Limits { max_entries: 20_000, max_entry: MAX_PART, max_total: 3 * MAX_PART };

/// An OpenDocument text: its paragraphs and tables, in order.
pub(super) fn text(data: &[u8]) -> Option<Preview> {
    let (content, styles) = parts(data, true)?;
    let styles = Styles::read(styles.as_deref(), &content);
    let mut blocks = Vec::new();
    let mut skip = Skip::default();
    let mut lists = 0usize;
    let mut tables = Tables::new(true);
    let mut para: Option<Para> = None;
    let mut nested = 0usize;
    for t in tokens(&content) {
        if blocks.len() >= MAX_BLOCKS {
            break;
        }
        if skip.over(&t) {
            continue;
        }
        match t {
            Tok::Start { name, attrs, empty } => match local(name) {
                "list" | "list-header" if !empty => lists = lists.saturating_add(1),
                "table" if !empty => tables.open(),
                "table-row" if !empty => tables.row_repeated(repeated(attrs, "number-rows-repeated")),
                "table-cell" | "covered-table-cell" => tables.cell(attrs, empty),
                "p" | "h" => {
                    if let Some(p) = para.as_mut() {
                        // A paragraph in one (a frame's caption): its text goes into the outer one,
                        // on a line of its own.
                        if !empty {
                            nested = nested.saturating_add(1);
                            p.line.new_line();
                        }
                    } else {
                        let (bold, italic) = styles.para(attrs);
                        let open = Para { line: Line::new(bold, italic), heading: local(name) == "h", list: lists > 0 };
                        if empty {
                            if !close(open, &mut tables, &mut blocks) {
                                break;
                            }
                        } else {
                            para = Some(open);
                        }
                    }
                }
                "span" if !empty => {
                    if let Some(p) = para.as_mut() {
                        p.line.span(styles.text(attrs));
                    }
                }
                other => {
                    if let (Some(p), Some(s)) = (para.as_mut(), inline(other, attrs)) {
                        p.line.push_raw(&s);
                    }
                }
            },
            Tok::Text(s) => {
                if let Some(p) = para.as_mut() {
                    p.line.push(&s);
                }
            }
            Tok::End(name) => match local(name) {
                "list" | "list-header" => lists = lists.saturating_sub(1),
                "span" => {
                    if let Some(p) = para.as_mut() {
                        p.line.unspan();
                    }
                }
                "p" | "h" if nested > 0 => {
                    nested -= 1;
                    // What follows the frame in the outer paragraph: a line of its own too.
                    if let Some(p) = para.as_mut() {
                        p.line.new_line();
                    }
                }
                "p" | "h" => {
                    if let Some(p) = para.take()
                        && !close(p, &mut tables, &mut blocks)
                    {
                        break;
                    }
                }
                "table-cell" | "covered-table-cell" => tables.end_cell(),
                "table-row" => tables.end_row(),
                "table" => {
                    if let Some(rows) = tables.close() {
                        blocks.push(Block::Table(rows));
                    }
                }
                _ => {}
            },
        }
    }
    // Trailing empty paragraphs say nothing.
    while matches!(blocks.last(), Some(Block::Paragraph { runs, .. }) if runs.iter().all(|r| r.text.trim().is_empty())) {
        blocks.pop();
    }
    Some(Preview::Document(blocks))
}

/// A paragraph read: into the table's cell it's in, or a block of its own. False once the
/// preview has all the text it lays out.
fn close(p: Para, tables: &mut Tables, blocks: &mut Vec<Block>) -> bool {
    let runs = p.line.done();
    if !tables.add_text(runs.iter().map(|r| r.text.as_str())) {
        if !tables.budget.take(runs.iter().map(|r| r.text.len()).sum(), 0) {
            return false;
        }
        blocks.push(Block::Paragraph { runs, heading: p.heading, list: p.list });
    }
    true
}

/// An OpenDocument spreadsheet: each sheet's name and its cells (rows of columns, from A1).
pub(super) fn spreadsheet(data: &[u8]) -> Option<Preview> {
    let (content, _) = parts(data, false)?;
    let mut sheets = Vec::new();
    let mut skip = Skip::default();
    let mut tables = Tables::new(false);
    let mut name = String::new();
    let mut cur: Option<Line> = None;
    let mut nested = 0usize;
    for t in tokens(&content) {
        if skip.over(&t) {
            continue;
        }
        match t {
            Tok::Start { name: tag, attrs, empty } => match local(tag) {
                "table" if !empty => {
                    if tables.depth == 0 {
                        if sheets.len() >= MAX_SHEETS {
                            break;
                        }
                        name = attr(attrs, "name").map(|n| unescape(n).into_owned()).unwrap_or_default();
                    }
                    tables.open();
                }
                "table-row" if !empty => tables.row_repeated(repeated(attrs, "number-rows-repeated")),
                "table-row" => tables.skip_rows(repeated(attrs, "number-rows-repeated")),
                "table-cell" | "covered-table-cell" => tables.cell(attrs, empty),
                // A paragraph in the cell's (a frame's caption): on a line of its own in it.
                "p" | "h" if !empty => match cur.as_mut() {
                    Some(c) => {
                        nested = nested.saturating_add(1);
                        c.new_line();
                    }
                    None => cur = Some(Line::new(false, false)),
                },
                other => {
                    if let (Some(c), Some(s)) = (cur.as_mut(), inline(other, attrs)) {
                        c.push_raw(&s);
                    }
                }
            },
            Tok::Text(s) => {
                if let Some(c) = cur.as_mut() {
                    c.push(&s);
                }
            }
            Tok::End(tag) => match local(tag) {
                "p" | "h" if nested > 0 => {
                    nested -= 1;
                    if let Some(c) = cur.as_mut() {
                        c.new_line();
                    }
                }
                "p" | "h" => {
                    if let Some(c) = cur.take() {
                        tables.add_text(c.done().iter().map(|r| r.text.as_str()));
                    }
                }
                "table-cell" | "covered-table-cell" => tables.end_cell(),
                "table-row" => tables.end_row(),
                "table" => {
                    if let Some(rows) = tables.close() {
                        let n = sheets.len() + 1;
                        let name = std::mem::take(&mut name);
                        sheets.push((if name.is_empty() { format!("Sheet{n}") } else { name }, rows));
                    }
                }
                _ => {}
            },
        }
    }
    Some(Preview::Workbook(sheets))
}

/// An OpenDocument presentation: each page's paragraphs (its speaker notes left out).
pub(super) fn presentation(data: &[u8]) -> Option<Preview> {
    let (content, _) = parts(data, false)?;
    let mut out: Vec<Vec<String>> = Vec::new();
    let mut skip = Skip::default();
    let mut page: Option<Vec<String>> = None;
    let mut cur: Option<Line> = None;
    let mut nested = 0usize;
    let mut budget = Budget::default();
    for t in tokens(&content) {
        if skip.over(&t) {
            continue;
        }
        match t {
            Tok::Start { name, attrs, empty } => match local(name) {
                "page" if !empty => {
                    if out.len() >= MAX_SLIDES {
                        break;
                    }
                    page = Some(Vec::new());
                }
                "page" => {
                    if out.len() >= MAX_SLIDES {
                        break;
                    }
                    out.push(Vec::new());
                }
                "p" | "h" if !empty && page.is_some() => match cur.as_mut() {
                    Some(c) => {
                        nested = nested.saturating_add(1);
                        c.new_line();
                    }
                    None => cur = Some(Line::new(false, false)),
                },
                other => {
                    if let (Some(c), Some(s)) = (cur.as_mut(), inline(other, attrs)) {
                        c.push_raw(&s);
                    }
                }
            },
            Tok::Text(s) => {
                if let Some(c) = cur.as_mut() {
                    c.push(&s);
                }
            }
            Tok::End(name) => match local(name) {
                "p" | "h" if nested > 0 => {
                    nested -= 1;
                    if let Some(c) = cur.as_mut() {
                        c.new_line();
                    }
                }
                "p" | "h" => {
                    let text: String = cur.take().map(|c| c.done().into_iter().map(|r| r.text).collect()).unwrap_or_default();
                    if let Some(paras) = page.as_mut()
                        && !text.trim().is_empty()
                        && paras.len() < MAX_SLIDE_PARAS
                    {
                        if !budget.take(text.len(), 0) {
                            // All the text the preview lays out: the page so far is the last.
                            out.extend(page.take());
                            break;
                        }
                        paras.push(text);
                    }
                }
                "page" => {
                    if let Some(paras) = page.take() {
                        out.push(paras);
                    }
                }
                _ => {}
            },
        }
    }
    (!out.is_empty()).then_some(Preview::Slides(out))
}

/// The file's `content.xml`, and its `styles.xml` when `styles` asks for it; `None` when it isn't
/// a package, has no content, or its parts are encrypted (its manifest has an `encryption-data`
/// element for one).
fn parts(data: &[u8], styles: bool) -> Option<(String, Option<String>)> {
    let mut package = craft_odf::Package::open(data, &LIMITS).ok()?;
    if package.is_encrypted() {
        return None;
    }
    let content = String::from_utf8_lossy(&package.read("content.xml").ok()??).into_owned();
    let styles = if styles { package.read("styles.xml").ok().flatten().map(|x| String::from_utf8_lossy(&x).into_owned()) } else { None };
    Some((content, styles))
}

/// What an element inside a paragraph stands for as text: `text:s`'s spaces (`text:c` of them),
/// a tab, a line break.
fn inline(name: &str, attrs: &str) -> Option<String> {
    match name {
        "s" => {
            let n = attr(attrs, "c").and_then(|c| c.trim().parse::<usize>().ok()).unwrap_or(1);
            Some(" ".repeat(n.clamp(1, MAX_SPACES)))
        }
        "tab" => Some("\t".into()),
        "line-break" => Some("\n".into()),
        _ => None,
    }
}

/// A cell's value as its attributes hold it, by its `office:value-type` (OpenDocument part 3,
/// 19.385): what shows when the cell has no paragraph of its own.
fn typed_value(attrs: &str) -> Option<String> {
    let name = match attr(attrs, "value-type")? {
        "float" | "currency" | "percentage" => "value",
        "date" => "date-value",
        "time" => "time-value",
        "boolean" => "boolean-value",
        "string" => "string-value",
        _ => return None,
    };
    let value = unescape(attr(attrs, name)?);
    Some(upto(&value, MAX_LINE).to_string())
}

/// The start of `s`, at most `room` bytes of it, cut between characters.
fn upto(s: &str, room: usize) -> &str {
    if s.len() <= room {
        return s;
    }
    let mut cut = room;
    while !s.is_char_boundary(cut) {
        cut -= 1;
    }
    s.get(..cut).unwrap_or_default()
}

/// What one preview may still lay out: bytes of text, and cells (each a string, however short).
struct Budget {
    text: usize,
    cells: usize,
}

impl Default for Budget {
    fn default() -> Budget {
        Budget { text: MAX_TEXT, cells: MAX_CELLS }
    }
}

impl Budget {
    /// Takes `text` bytes and `cells` cells from what's left; false, taking nothing, when that's
    /// more than there is.
    fn take(&mut self, text: usize, cells: usize) -> bool {
        match (self.text.checked_sub(text), self.cells.checked_sub(cells)) {
            (Some(t), Some(c)) => {
                (self.text, self.cells) = (t, c);
                true
            }
            _ => false,
        }
    }
}

/// A count in an attribute like `table:number-columns-repeated` (1 when it has none).
fn repeated(attrs: &str, name: &str) -> usize {
    attr(attrs, name).and_then(|n| n.trim().parse::<usize>().ok()).unwrap_or(1).max(1)
}

/// Elements whose text isn't the document's: a footnote, a comment, deleted text kept for
/// tracked changes, a page's speaker notes, a picture's title and description (its alt text,
/// `svg:title` and `svg:desc`; `text:title`, a field of the document's title, shows). Read past
/// whole.
#[derive(Default)]
struct Skip {
    depth: usize,
}

impl Skip {
    /// Whether this piece is in (or starts) one to read past.
    fn over(&mut self, t: &Tok<'_>) -> bool {
        match t {
            Tok::Start { empty: false, .. } if self.depth > 0 => self.depth = self.depth.saturating_add(1),
            Tok::End(_) if self.depth > 0 => self.depth -= 1,
            Tok::Start { name, empty: false, .. }
                if matches!(local(name), "note" | "annotation" | "tracked-changes" | "notes") || matches!(*name, "svg:title" | "svg:desc") =>
            {
                self.depth = 1
            }
            _ => return self.depth > 0,
        }
        true
    }
}

/// A paragraph being read.
struct Para {
    line: Line,
    heading: bool,
    list: bool,
}

/// A paragraph's text in runs, its spaces as ODF lays them out (part 3, 6.1.2): spaces, tabs and
/// line ends in the XML run together into one space, with none at the paragraph's start or end;
/// `text:s`, `text:tab` and `text:line-break` give theirs as they are.
struct Line {
    runs: Vec<Run>,
    /// The bold and italic of the paragraph, then of each span open in it.
    looks: Vec<(bool, bool)>,
    /// Spans open past the deepest `looks` keeps, closed before any it keeps is.
    deeper: usize,
    /// The last character added was a space the XML's own spacing gave.
    spaced: bool,
    /// The next text starts a new line (a frame's paragraph began or ended before it).
    new_line: bool,
    /// The text's length so far, up to [`MAX_LINE`].
    len: usize,
}

impl Line {
    fn new(bold: bool, italic: bool) -> Line {
        Line { runs: Vec::new(), looks: vec![(bold, italic)], deeper: 0, spaced: true, new_line: false, len: 0 }
    }

    /// What comes next goes on a line of its own, when there's text before it: none at the
    /// paragraph's start, nor at its end.
    fn new_line(&mut self) {
        self.new_line = true;
        self.spaced = true;
    }

    fn look(&self) -> (bool, bool) {
        self.looks.last().copied().unwrap_or_default()
    }

    /// A span opens: its own bold and italic where its style says, else what's around it.
    fn span(&mut self, (bold, italic): (Option<bool>, Option<bool>)) {
        let (b, i) = self.look();
        if self.looks.len() < 64 {
            self.looks.push((bold.unwrap_or(b), italic.unwrap_or(i)));
        } else {
            // Past the deepest kept: it looks as the one around it, and its end is counted so it
            // closes itself, not one kept.
            self.deeper = self.deeper.saturating_add(1);
        }
    }

    fn unspan(&mut self) {
        if self.deeper > 0 {
            self.deeper -= 1;
        } else if self.looks.len() > 1 {
            self.looks.pop();
        }
    }

    fn add(&mut self, s: &str) {
        if std::mem::take(&mut self.new_line) && self.len > 0 {
            self.put("\n");
        }
        self.put(s);
    }

    fn put(&mut self, s: &str) {
        let s = upto(s, MAX_LINE.saturating_sub(self.len));
        if s.is_empty() {
            return;
        }
        self.len = self.len.saturating_add(s.len());
        let (bold, italic) = self.look();
        match self.runs.last_mut() {
            Some(r) if r.bold == bold && r.italic == italic => r.text.push_str(s),
            _ => self.runs.push(Run { text: s.to_string(), bold, italic }),
        }
    }

    /// Text from the XML, its spacing run together.
    fn push(&mut self, s: &str) {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            if matches!(c, ' ' | '\t' | '\r' | '\n') {
                if !self.spaced {
                    out.push(' ');
                    self.spaced = true;
                }
            } else {
                out.push(c);
                self.spaced = false;
            }
        }
        if !out.is_empty() {
            self.add(&out);
        }
    }

    /// Text that keeps its spaces (what `text:s` and the like stand for).
    fn push_raw(&mut self, s: &str) {
        self.add(s);
        self.spaced = false;
    }

    /// The runs, without the space the XML's spacing left at the end.
    fn done(mut self) -> Vec<Run> {
        if self.spaced
            && let Some(r) = self.runs.last_mut()
            && r.text.ends_with(' ')
        {
            r.text.pop();
        }
        self.runs.retain(|r| !r.text.is_empty());
        self.runs
    }
}

/// Tables being read: a text's (nested ones flatten into the outer one's cell) or a sheet. Rows
/// and cells repeated (`number-rows-repeated`, `number-columns-repeated`: a sheet's empty rest is
/// written as one row a million times over) are laid out only as far as the preview shows; in a
/// sheet, empty ones only move along. Every cell laid out, and every copy of one, is taken from the
/// preview's [`Budget`], so a file can't repeat its way past it.
#[derive(Default)]
struct Tables {
    /// A text's table: every cell and row shows, empty or not, as its grid has them.
    every_cell: bool,
    budget: Budget,
    depth: usize,
    rows: Vec<Vec<String>>,
    /// The next row's index, and how many times the row being read repeats.
    row_at: usize,
    row_times: usize,
    row: Vec<String>,
    /// The next cell's column, how many times the cell being read repeats, and its text so far.
    col: usize,
    cell_times: usize,
    cell: Option<String>,
    /// The value a sheet's cell holds in its attributes (`office:value` and the like), for a cell
    /// with no paragraph to show it.
    value: Option<String>,
}

impl Tables {
    fn new(every_cell: bool) -> Tables {
        Tables { every_cell, ..Tables::default() }
    }

    fn open(&mut self) {
        self.depth = self.depth.saturating_add(1);
        if self.depth == 1 {
            let budget = std::mem::take(&mut self.budget);
            *self = Tables { every_cell: self.every_cell, budget, depth: 1, ..Tables::default() };
        }
    }

    /// The outer table's rows, when it's the outer table that ends.
    fn close(&mut self) -> Option<Vec<Vec<String>>> {
        self.depth = self.depth.checked_sub(1)?;
        (self.depth == 0).then(|| std::mem::take(&mut self.rows))
    }

    fn row_repeated(&mut self, times: usize) {
        if self.depth == 1 {
            self.row.clear();
            self.row_times = times;
            self.col = 0;
        }
    }

    /// An empty row element (`<table:table-row/>`), repeated or not.
    fn skip_rows(&mut self, times: usize) {
        if self.depth == 1 {
            self.row_at = self.row_at.saturating_add(times);
        }
    }

    fn cell(&mut self, attrs: &str, empty: bool) {
        if self.depth != 1 {
            return;
        }
        self.cell_times = repeated(attrs, "number-columns-repeated");
        self.cell = Some(String::new());
        self.value = typed_value(attrs);
        if empty {
            self.end_cell();
        }
    }

    /// A paragraph's text into the cell being read (on a line of its own); false when there's no
    /// cell open, so the text is a paragraph of the document's own.
    fn add_text<'a>(&mut self, text: impl Iterator<Item = &'a str>) -> bool {
        if self.depth == 0 {
            return false;
        }
        if let Some(cell) = self.cell.as_mut() {
            if !cell.is_empty() && cell.len() < MAX_LINE {
                cell.push('\n');
            }
            for t in text {
                let t = upto(t, MAX_LINE.saturating_sub(cell.len()));
                if t.is_empty() {
                    break;
                }
                cell.push_str(t);
            }
        }
        true
    }

    fn end_cell(&mut self) {
        if self.depth != 1 {
            return;
        }
        let Some(mut text) = self.cell.take() else { return };
        if let Some(value) = self.value.take()
            && text.is_empty()
        {
            text = value;
        }
        let times = self.cell_times.max(1);
        // Laid out, and taken from the budget, only in a row the grid shows: one past it is
        // dropped with its row, and would leave the next table less than it should have.
        if (self.every_cell || !text.is_empty()) && self.col < MAX_COLS && self.row_at < MAX_ROWS {
            while self.row.len() < self.col && self.budget.take(0, 1) {
                self.row.push(String::new());
            }
            for _ in 0..times.min(MAX_COLS - self.col) {
                if self.row.len() < self.col || !self.budget.take(text.len(), 1) {
                    break;
                }
                self.row.push(text.clone());
            }
        }
        self.col = self.col.saturating_add(times);
    }

    fn end_row(&mut self) {
        if self.depth != 1 {
            return;
        }
        let row = std::mem::take(&mut self.row);
        let times = self.row_times.max(1);
        if (self.every_cell || !row.is_empty()) && self.row_at < MAX_ROWS {
            while self.rows.len() < self.row_at && self.budget.take(0, 1) {
                self.rows.push(Vec::new());
            }
            // The row's own cells were taken as it was read (an empty row has none, so it takes
            // one for itself); each copy of it takes them again.
            let cost = (row.iter().map(String::len).sum::<usize>(), row.len().max(1));
            for n in 0..times.min(MAX_ROWS - self.row_at) {
                let paid = n == 0 && !row.is_empty();
                if self.rows.len() < self.row_at || (!paid && !self.budget.take(cost.0, cost.1)) {
                    break;
                }
                self.rows.push(row.clone());
            }
        }
        self.row_at = self.row_at.saturating_add(times);
    }
}

/// The bold and italic the file's styles give, by family and name: its named styles
/// (`styles.xml`) and the automatic ones of its content.
struct Styles {
    by_name: HashMap<(String, String), Style>,
}

#[derive(Default)]
struct Style {
    bold: Option<bool>,
    italic: Option<bool>,
    parent: Option<String>,
}

impl Styles {
    fn read(styles: Option<&str>, content: &str) -> Styles {
        let mut s = Styles { by_name: HashMap::new() };
        if let Some(x) = styles {
            s.add(x);
        }
        s.add(content);
        s
    }

    fn add(&mut self, xml: &str) {
        let mut open: Option<((String, String), Style)> = None;
        for t in tokens(xml) {
            if self.by_name.len() >= MAX_STYLES {
                break;
            }
            match t {
                Tok::Start { name, attrs, empty } => match local(name) {
                    "style" => {
                        let key =
                            (attr(attrs, "family").unwrap_or_default().to_string(), unescape(attr(attrs, "name").unwrap_or_default()).into_owned());
                        let style = Style { parent: attr(attrs, "parent-style-name").map(|p| unescape(p).into_owned()), ..Style::default() };
                        if empty {
                            self.by_name.insert(key, style);
                        } else {
                            open = Some((key, style));
                        }
                    }
                    "text-properties" => {
                        if let Some((_, style)) = open.as_mut() {
                            if let Some(w) = attr(attrs, "font-weight") {
                                style.bold = Some(w == "bold" || w.parse::<u32>().is_ok_and(|n| n >= 600));
                            }
                            if let Some(f) = attr(attrs, "font-style") {
                                style.italic = Some(f == "italic" || f == "oblique");
                            }
                        }
                    }
                    _ => {}
                },
                Tok::End(name) if local(name) == "style" => {
                    if let Some((key, style)) = open.take() {
                        self.by_name.insert(key, style);
                    }
                }
                _ => {}
            }
        }
    }

    /// A style's bold and italic, from it or the nearest style it's based on that says.
    fn look(&self, family: &str, name: Option<&str>) -> (Option<bool>, Option<bool>) {
        let (mut bold, mut italic) = (None, None);
        let mut name = name.map(|n| unescape(n).into_owned());
        for _ in 0..MAX_STYLE_PARENTS {
            let Some(style) = name.and_then(|n| self.by_name.get(&(family.to_string(), n))) else { break };
            bold = bold.or(style.bold);
            italic = italic.or(style.italic);
            name = style.parent.clone();
        }
        (bold, italic)
    }

    /// A paragraph's bold and italic, by its `text:style-name`.
    fn para(&self, attrs: &str) -> (bool, bool) {
        let (bold, italic) = self.look("paragraph", attr(attrs, "style-name"));
        (bold.unwrap_or(false), italic.unwrap_or(false))
    }

    /// A span's own bold and italic, by its `text:style-name`.
    fn text(&self, attrs: &str) -> (Option<bool>, Option<bool>) {
        self.look("text", attr(attrs, "style-name"))
    }
}

#[cfg(test)]
mod tests;
