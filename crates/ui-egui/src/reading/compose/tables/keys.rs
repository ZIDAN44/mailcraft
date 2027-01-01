//! The keyboard in a message's tables: Tab goes to the next cell and Shift+Tab to the one before,
//! a new row made after the last, as in Outlook; an arrow at a cell's edge goes to the cell
//! there, and out of the table at the table's; and from the text beside it, into it.

use std::collections::BTreeMap;

use egui::{Key, Modifiers};
use mailcraft_engine::mime::TableChange;

use super::*;

/// The table and the cell of `c` with the keyboard.
pub(super) fn writing_in(st: &UiState, ctx: &egui::Context, c: &Compose) -> Option<(usize, usize)> {
    let (i, n) = st.table_focus.get(&c.id).copied()?;
    let has = ctx.memory(|m| m.has_focus(rich_edit::text_id(cell_id(table_id(c.id, i), n))));
    has.then_some((i, n))
}

/// Whether a cell of a table of `c` has the keyboard.
pub(crate) fn in_a_table(st: &UiState, ctx: &egui::Context, c: &Compose) -> bool {
    writing_in(st, ctx, c).is_some()
}

/// Before the message is drawn: the keys that go from cell to cell, taken before a text box does.
pub(in super::super) fn keys(st: &mut UiState, ui: &mut Ui, c: &mut Compose, ed: &mut rich_edit::Editor, acts: &mut Vec<Action>) {
    if let Some(table) = ed.table_made.take() {
        st.table_go.insert(c.id, TableGo { table, cell: 0, sel: Some(0..0) });
    }
    if c.sending || c.plain || c.tables.is_empty() {
        return;
    }
    let ctx = ui.ctx().clone();
    match writing_in(st, &ctx, c) {
        Some(at) => in_a_cell(st, ui, c, ed, at, acts),
        None if ctx.memory(|m| m.has_focus(rich_edit::body_id(c))) => into_a_table(st, ui, c, ed),
        None => {}
    }
}

fn arrow(ui: &Ui) -> Option<Key> {
    ui.input(|i| {
        // Typed in the same frame, the box has yet to take it: the arrow is the box's.
        if i.modifiers.any() || i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_))) {
            return None;
        }
        [Key::ArrowRight, Key::ArrowLeft, Key::ArrowDown, Key::ArrowUp].into_iter().find(|k| i.key_pressed(*k))
    })
}

fn in_a_cell(st: &mut UiState, ui: &mut Ui, c: &mut Compose, ed: &mut rich_edit::Editor, (i, n): (usize, usize), acts: &mut Vec<Action>) {
    let ctx = ui.ctx().clone();
    let of = table_id(c.id, i);
    let Some(view) = st.table_cards.get(&c.id).and_then(|v| v.get(&i)) else { return };
    let (cells, last) = (view.cells.texts().len(), view.places.last().map_or(0, |(row, _)| *row));
    let Some(cell) = view.eds.get(&(of, n)).filter(|e| !e.suggesting()) else { return };
    let (back, on) = ui.input_mut(|i| (i.consume_key(Modifiers::SHIFT, Key::Tab), i.consume_key(Modifiers::NONE, Key::Tab)));
    if back || on {
        match if back { n.checked_sub(1) } else { Some(n + 1) } {
            Some(cell) if cell < cells => drop(st.table_go.insert(c.id, TableGo { table: i, cell, sel: None })),
            // Tab in the last cell: a row more, from its first cell.
            Some(_) => {
                let made = change(st, c, ed, (i, n), rich_edit::TableAsk::Change(TableChange::RowBelow), acts);
                if let Some(go) = st.table_go.get_mut(&c.id).filter(|_| made) {
                    go.cell = cells;
                }
            }
            None => {}
        }
        return;
    }
    let Some(key) = arrow(ui).filter(|_| cell.sel.is_empty()) else { return };
    let caret = cell.sel.start;
    let long = view.cells.texts().get(n).map_or(0, |(t, _)| t.chars().count());
    let (row, _) = view.places.get(n).copied().unwrap_or((1, 1));
    // `None`: out of the table; else the cell to go to and where in it.
    let to: Option<(usize, usize)> = match key {
        Key::ArrowRight if caret >= long => Some(n + 1).filter(|n| *n < cells).map(|n| (n, 0)),
        Key::ArrowLeft if caret == 0 => n.checked_sub(1).map(|n| (n, usize::MAX)),
        Key::ArrowDown | Key::ArrowUp => {
            let down = key == Key::ArrowDown;
            let (Some(from), Some(own)) = (cell.leaving(caret, down), cell.shown(&ctx)) else { return };
            let gap = |r: Rect| if down { r.min.y - own.max.y } else { own.min.y - r.max.y };
            let aside = |r: Rect| (r.min.x - from.x).max(from.x - r.max.x).max(0.0);
            let there = view.eds.iter().filter(|((_, k), _)| *k != n).filter_map(|((_, k), e)| Some((*k, e, e.shown(&ctx)?)));
            let there = there.filter(|(.., r)| gap(*r) >= -4.0);
            // The nearest row that way, and in it the cell nearest across.
            let near = there.clone().map(|(.., r)| gap(r)).min_by(f32::total_cmp);
            let best = there.filter(|(.., r)| near.is_some_and(|g| gap(*r) < g + 4.0)).min_by(|(.., a), (.., b)| aside(*a).total_cmp(&aside(*b)));
            match best {
                Some((k, e, _)) => Some((k, e.arriving(from.x, down))),
                // The row that way is out of view: its cell in this column.
                None if (if down { row < last } else { row > 1 }) => out_of_view(view, n, down).map(|k| (k, if down { 0 } else { usize::MAX })),
                None => None,
            }
        }
        _ => return,
    };
    ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    match to {
        Some((cell, at)) => drop(st.table_go.insert(c.id, TableGo { table: i, cell, sel: Some(at..at) })),
        None => {
            let Some((_, r)) = c.table_places().into_iter().find(|(k, _)| *k == i) else { return };
            let after = matches!(key, Key::ArrowRight | Key::ArrowDown);
            // The line after the table (made when it ends the message), or the one before it.
            let at = if after { c.line_after_table(r.end) } else { r.start.saturating_sub(1) };
            st.table_focus.remove(&c.id);
            (ed.refocus, ed.reveal) = (Some(at..at), true);
        }
    }
}

/// The block of text in the nearest row under the one of block `n` (or over it) that has a cell in
/// its column; none when its cell goes on to the table's end.
fn out_of_view(view: &TableView, n: usize, down: bool) -> Option<usize> {
    let (own, column) = view.places.get(n).copied()?;
    let there = view.places.iter().enumerate().filter(|(_, (row, k))| *k == column && if down { *row > own } else { *row < own });
    let nearest = |(k, (row, _)): &(usize, &(usize, usize))| (row.abs_diff(own), if down { *k } else { usize::MAX - *k });
    there.min_by_key(nearest).map(|(k, _)| k)
}

/// The cursor beside a table, and an arrow towards it.
fn into_a_table(st: &mut UiState, ui: &mut Ui, c: &Compose, ed: &rich_edit::Editor) {
    if !ed.sel.is_empty() || ed.suggesting() {
        return;
    }
    let Some(key) = arrow(ui) else { return };
    let caret = ed.sel.start;
    let end = c.body.chars().count();
    let mut tables: Vec<_> = c.table_places().into_iter().collect();
    // The one above first: with one right after another, the cursor after the last is on the row
    // of the one between them.
    if matches!(key, Key::ArrowUp | Key::ArrowLeft) {
        tables.reverse();
    }
    for (i, r) in tables {
        let before = if r.start > 0 { r.start - 1 } else { 0 };
        let after = (r.end + 1).min(end);
        let down = match key {
            Key::ArrowRight if caret == before => true,
            Key::ArrowDown if caret <= before && ed.same_row(caret, before) => true,
            Key::ArrowLeft if caret == after || caret == r.end => false,
            Key::ArrowUp if caret == r.end || (caret >= after && ed.same_row(caret, after)) => false,
            _ => continue,
        };
        let Some(view) = st.table_cards.get(&c.id).and_then(|v| v.get(&i)) else { return };
        let cell = if down { 0 } else { view.cells.texts().len().saturating_sub(1) };
        ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        let at = if down { 0 } else { usize::MAX };
        st.table_go.insert(c.id, TableGo { table: i, cell, sel: Some(at..at) });
        return;
    }
}

/// Where the one at `n` in `was` is in `is`, some of them put in or taken out somewhere: where they
/// first differ. The place of one that's gone, when it is; and one that came back just there, as
/// when a row was deleted by accident, before the one at `n` (`true`: it's another one).
fn moved<T: PartialEq>(was: &[T], is: &[T], n: usize) -> (usize, bool) {
    let first = was.iter().zip(is).take_while(|(a, b)| a == b).count();
    let more = is.len() > was.len();
    let by = is.len().abs_diff(was.len());
    let back = more && n == first && was.get(n).is_some_and(|a| is.get(n + by) == Some(a));
    let at = if n < first || was.len() == is.len() || back {
        n
    } else if more {
        n + by
    } else {
        n.saturating_sub(by).max(first)
    };
    (at.min(is.len().saturating_sub(1)), back)
}

/// What a table's cells hold, by the row and the column each starts in.
type Held<'a> = BTreeMap<usize, BTreeMap<usize, Vec<&'a str>>>;

/// The block of a table as it `is` that block `n` of it as it `was` is now: by its row, its column
/// and which of its cell's own it is (a table in a cell has one for each of its cells).
fn same_place(was: &TableView, is: &TableView, n: usize) -> usize {
    fn held(view: &TableView, by_rows: bool) -> Held<'_> {
        let mut held = Held::new();
        for ((r, k), (text, _)) in view.places.iter().zip(view.cells.texts()) {
            let (a, b) = if by_rows { (*r, *k) } else { (*k, *r) };
            held.entry(a).or_default().entry(b).or_default().push(text.as_str());
        }
        held
    }
    // From the row (or column) it was in to the one it's in, and how many came or went.
    let line = |by_rows: bool, at: usize| {
        let (old, new) = (held(was, by_rows), held(is, by_rows));
        let (a, b): (Vec<_>, Vec<_>) = (old.values().collect(), new.values().collect());
        let (to, back) = moved(&a, &b, old.keys().take_while(|k| **k < at).count());
        (new.keys().nth(to).copied().unwrap_or(at), back, a.len().abs_diff(b.len()))
    };
    let Some(place @ (row, column)) = was.places.get(n) else { return n };
    let (r, back, rows) = line(true, *row);
    let (k, beside, columns) = if rows == 0 { line(false, *column) } else { (*column, false, 1) };
    let far = |p: &(usize, usize)| (p.0.abs_diff(r), p.1.abs_diff(k));
    let block = was.places.iter().take(n).filter(|p| *p == place).count();
    let here: Vec<&str> = was.places.iter().zip(was.cells.texts()).filter(|(p, _)| *p == place).map(|(_, (t, _))| t.as_str()).collect();
    // One beside it that holds what it did, when rows of merged or fewer cells moved otherwise.
    let same = is.places.iter().enumerate().zip(is.cells.texts()).filter(|((_, p), (text, _))| {
        let (down, across) = far(p);
        down <= rows && across <= columns && here == [text.as_str()]
    });
    if rows + columns > 0
        && !back
        && !beside
        && let Some(((n, _), _)) = same.min_by_key(|((_, p), _)| far(p))
    {
        return n;
    }
    // (A cell over several has the place of the first: the nearest there is.)
    let Some((first, at)) = is.places.iter().enumerate().min_by_key(|(_, p)| far(p)) else { return n };
    let there: Vec<&str> = is.places.iter().zip(is.cells.texts()).filter(|(p, _)| *p == at).map(|(_, (t, _))| t.as_str()).collect();
    if here.len() > 1 { first + moved(&here, &there, block).0 } else { first }
}

/// After Undo or Redo: when what it changed was in a table that's there still, the cursor stays
/// in the cell it was in: by its row and column, as the blocks after a column put in or taken out
/// are other ones. Whether it does.
pub(crate) fn stepped(st: &mut UiState, c: &Compose, was: &[mime::PastedTable]) -> bool {
    let Some((table, mut cell)) = st.table_focus.get(&c.id).copied().filter(|(i, _)| *i < c.tables.len()) else { return false };
    if was.len() != c.tables.len() || was == c.tables.as_slice() {
        return false;
    }
    // Laid out as it is now, once: it's drawn so.
    if let Some(view) = st.table_cards.get_mut(&c.id).and_then(|v| v.get_mut(&table))
        && let Some(is) = c.tables.get(table).filter(|t| super::stamp(t) != view.stamp).and_then(TableView::of)
    {
        cell = same_place(view, &is, cell);
        *view = TableView { size: view.size, ..is };
    }
    st.table_go.insert(c.id, TableGo { table, cell, sel: Some(usize::MAX..usize::MAX) });
    true
}
