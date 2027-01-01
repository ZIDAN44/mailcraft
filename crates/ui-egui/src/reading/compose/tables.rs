//! Tables in the message being written (issues #268, #603): drawn as the reading pane draws a
//! table (its rows and cells, their lines and colours), where its text stands, so what's written
//! looks as it goes, each of its cells a text box of its own ([`super::super::quote`]'s, as those
//! of a reply's original are). Its text stays in the message, unseen (the editor's
//! [`rich_edit::Card`]): what's sent as text, and every place in the text, are what they were.
//! Backspace after it takes it out whole; a table whose text is changed (Undo past it) is that
//! text. What's changed in a table is a step of the message's own Undo.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use mailcraft_engine::Compose;
use mailcraft_engine::mime::TableCells;
use rich_edit::CardFor;

use super::super::quote::{Cells, QuoteEditors, cell_editor, cell_id, cell_index};
use super::*;

mod keys;
mod widths;
pub(super) use keys::keys;
pub(crate) use keys::{in_a_table, stepped};

/// A table laid out, the text boxes of its cells, and how big it was drawn, in how wide a text.
pub(crate) struct TableView {
    /// Which table it's of.
    stamp: u64,
    cells: TableCells,
    /// Where each block of its text is in it: its row and column.
    places: Vec<(usize, usize)>,
    drawn: widths::Drawn,
    eds: QuoteEditors,
    size: Option<(f32, egui::Vec2)>,
    /// The cell with the cursor stays in view while the rows above it are measured again: from a
    /// change in it, or the cursor brought to it, till a moment after they are (a scroll of egui's
    /// goes on until then), or the reader scrolls the message.
    follow: Option<f64>,
}

/// How long a cell is followed once nothing moves (seconds): egui's longest scroll, and more.
const FOLLOWED: f64 = 0.5;
/// Followed from the next frame on: what was done shows in it.
const FROM_NOW: f64 = f64::INFINITY;

/// Per message being written: its tables laid out, by which of its tables each is.
pub(crate) type TableCards = HashMap<u64, HashMap<usize, TableView>>;

/// The cell to bring the cursor to: the table, its block of text, and what's selected in it
/// (`None`: all of it, as Tab does).
#[derive(Clone, Debug)]
pub(crate) struct TableGo {
    pub(crate) table: usize,
    pub(crate) cell: usize,
    pub(crate) sel: Option<std::ops::Range<usize>>,
}

/// The room kept before a table has been drawn once.
const FIRST_GUESS: egui::Vec2 = vec2(480.0, 120.0);

fn stamp(table: &mime::PastedTable) -> u64 {
    let mut h = std::hash::DefaultHasher::new();
    table.hash(&mut h);
    h.finish()
}

/// What the ids of table `i`'s cells come from, in message `compose`.
pub(crate) fn table_id(compose: u64, i: usize) -> u64 {
    cell_id(compose, i).rotate_left(23)
}

/// Where the cursor is in block `n` of table `i` of message `compose`.
pub(crate) fn table_cursor(st: &UiState, compose: u64, i: usize, n: usize) -> usize {
    let view = st.table_cards.get(&compose).and_then(|v| v.get(&i));
    view.and_then(|v| v.eds.get(&(table_id(compose, i), n))).map_or(0, |e| e.sel.start)
}

/// The text box of that block.
pub(crate) fn table_cell_editor(st: &mut UiState, compose: u64, i: usize, n: usize) -> Option<&mut rich_edit::Editor> {
    st.table_cards.get_mut(&compose)?.get_mut(&i)?.eds.get_mut(&(table_id(compose, i), n))
}

/// A table can't be made any bigger: said, and it stays as it was.
fn too_big(acts: &mut Vec<Action>) {
    acts.push(Action::Notice(tl!("The table can't be made any bigger").to_string()));
}

impl TableView {
    /// The box of block `n` of the table whose cells' ids come from `of`.
    #[cfg(test)]
    pub(crate) fn cell(&self, of: u64, n: usize) -> Option<&rich_edit::Editor> {
        self.eds.get(&(of, n))
    }

    #[cfg(test)]
    pub(crate) fn cell_mut(&mut self, of: u64, n: usize) -> Option<&mut rich_edit::Editor> {
        self.eds.get_mut(&(of, n))
    }

    fn of(table: &mime::PastedTable) -> Option<TableView> {
        let cells = TableCells::of(table)?;
        Some(TableView {
            stamp: stamp(table),
            places: cells.places(),
            cells,
            drawn: widths::Drawn::default(),
            eds: QuoteEditors::new(),
            size: None,
            follow: None,
        })
    }
}

/// Before the editor is drawn: the text each table stands for, and the room it took when it was
/// last drawn.
pub(super) fn place(st: &mut UiState, c: &Compose, ed: &mut rich_edit::Editor) {
    ed.cards.retain(|k| !matches!(k.what, CardFor::Table(_)));
    let places = c.table_places();
    if places.is_empty() {
        st.table_cards.remove(&c.id);
        return;
    }
    let views = st.table_cards.entry(c.id).or_default();
    let mut used = Vec::new();
    for (i, range) in places {
        let Some(table) = c.tables.get(i) else { continue };
        // Another table than the one laid out (pasted, or changed by Undo): laid out again.
        if views.get(&i).is_none_or(|v| v.stamp != stamp(table)) {
            let size = views.remove(&i).and_then(|v| v.size);
            let Some(view) = TableView::of(table) else { continue };
            views.insert(i, TableView { size, ..view });
        }
        used.push(i);
        let size = views.get(&i).and_then(|v| v.size).map_or(FIRST_GUESS, |(_, size)| size);
        ed.cards.push(rich_edit::Card { what: CardFor::Table(i), range: range.clone(), whole: range, size });
    }
    views.retain(|i, _| used.contains(i));
}

/// Do `f` (the ribbon) with the table's cell that has the cursor standing in for the message's
/// text; `None` when none has.
pub(super) fn on_cell<R>(
    st: &mut UiState,
    c: &mut Compose,
    ed: &mut rich_edit::Editor,
    f: impl FnOnce(&mut Compose, &mut rich_edit::Editor) -> R,
) -> Option<R> {
    let (i, n) = st.table_focus.get(&c.id).copied()?;
    let mut view = st.table_cards.get_mut(&c.id)?.remove(&i)?;
    let of = table_id(c.id, i);
    let r = view.cells.texts().get(n).cloned().map(|(text, styles)| {
        let mut cell = view.eds.remove(&(of, n)).unwrap_or_else(|| cell_editor(of, n));
        cell.can_step = ed.can_step;
        let body = std::mem::replace(&mut c.body, text);
        let own = std::mem::replace(&mut c.styles, styles);
        let quote = c.quote.take();
        let tables = std::mem::take(&mut c.tables);
        let id = std::mem::replace(&mut c.id, cell_id(of, n));
        let r = f(c, &mut cell);
        c.id = id;
        c.quote = quote;
        c.tables = tables;
        let text = std::mem::replace(&mut c.body, body);
        let styles = std::mem::replace(&mut c.styles, own);
        view.eds.insert((of, n), cell);
        written(c, ed, i, &mut view, vec![(n, text, styles)], None);
        r
    });
    st.table_cards.entry(c.id).or_default().insert(i, view);
    r
}

/// What was changed in the cells of table `i` is kept in the message, a step to undo (`now`: when,
/// for what may have been typed; `None` for what the ribbon did). Whether there was room for it.
fn written(
    c: &mut Compose,
    ed: &mut rich_edit::Editor,
    i: usize,
    view: &mut TableView,
    cells: Vec<(usize, String, mime::rich::Styles)>,
    now: Option<f64>,
) -> bool {
    let of = table_id(c.id, i);
    let mut last = None;
    for (n, text, mut styles) in cells {
        styles.fit(&text);
        let is = (text, styles);
        let was = view.cells.texts().get(n).filter(|was| **was != is && !mailcraft_engine::same_text(was, &is));
        if let Some(was) = was {
            // A shortcut's look is a step of its own, as in the message's text, and so is a new
            // line.
            let typed = now.filter(|t| view.eds.get(&(of, n)).is_some_and(|cell| cell.typed_at(*t)));
            let lines = was.0.matches('\n').count() == is.0.matches('\n').count();
            last = Some((n, typed.filter(|_| lines)));
            view.cells.set_text(n, is.0, is.1);
        }
    }
    // Its boxes' own steps are the message's.
    let mut asked = None;
    for cell in view.eds.values_mut() {
        cell.forget_steps();
        asked = cell.asked.take().or(asked);
    }
    ed.asked = ed.asked.or(asked);
    let Some((n, typed)) = last else { return true };
    match view.cells.table() {
        Some(table) => {
            ed.remember_cell(c, (i, n), typed);
            view.follow = Some(FROM_NOW);
            view.stamp = stamp(&table);
            c.set_table(i, Some(table));
        }
        // Past what a message keeps: as it was, laid out again.
        None => {
            view.stamp = 0;
            return false;
        }
    }
    true
}

/// Rows and columns of table `i` changed as asked in its cell `n`, or the table taken out.
/// Whether it was.
fn change(
    st: &mut UiState,
    c: &mut Compose,
    ed: &mut rich_edit::Editor,
    (i, n): (usize, usize),
    ask: rich_edit::TableAsk,
    acts: &mut Vec<Action>,
) -> bool {
    let Some(mut cells) = st.table_cards.get(&c.id).and_then(|v| v.get(&i)).map(|v| v.cells.clone()) else { return false };
    let on = match ask {
        rich_edit::TableAsk::Change(change) if !cells.has_room(change) => {
            too_big(acts);
            return false;
        }
        rich_edit::TableAsk::Change(change) => cells.change(n, change),
        rich_edit::TableAsk::Delete => None,
    };
    let at = c.table_places().into_iter().find(|(k, _)| *k == i).map_or(0, |(_, r)| r.start);
    let table = on.and_then(|_| cells.table());
    if on.is_some() && table.is_none() {
        too_big(acts);
        return false;
    }
    ed.remember_table(c);
    if !c.set_table(i, table) {
        return false;
    }
    match on {
        Some(cell) => drop(st.table_go.insert(c.id, TableGo { table: i, cell, sel: Some(0..0) })),
        None => {
            st.table_focus.remove(&c.id);
            ed.refocus = Some(at..at);
        }
    }
    true
}

/// After the editor: each table drawn in the room the editor kept for it, its cells written in.
pub(super) fn show(s: &Session, st: &mut UiState, ui: &mut Ui, c: &mut Compose, ed: &mut rich_edit::Editor, acts: &mut Vec<Action>) {
    let rects: Vec<(usize, Rect)> = ed
        .card_rects
        .iter()
        .filter_map(|(what, r)| match what {
            CardFor::Table(i) => Some((*i, *r)),
            CardFor::Signature => None,
        })
        .collect();
    let mut asked = None;
    for (i, rect) in rects {
        let Some(card) = ed.cards.iter().find(|k| k.what == CardFor::Table(i)).map(|k| k.size) else { continue };
        let Some(mut view) = st.table_cards.get_mut(&c.id).and_then(|v| v.remove(&i)) else { continue };
        if let Some(ask) = table(s, st, ui, c, ed, (i, rect, card), &mut view, acts) {
            asked = Some((i, ask));
        }
        st.table_cards.entry(c.id).or_default().insert(i, view);
    }
    // Not come to: it's gone.
    if st.table_go.get(&c.id).is_some_and(|g| c.tables.get(g.table).is_none()) {
        st.table_go.remove(&c.id);
    }
    if let Some((i, (n, ask))) = asked {
        change(st, c, ed, (i, n), ask, acts);
        ui.ctx().request_repaint();
    }
}

/// One selection is shown in the message, that of its box with the keyboard: a cell Tab selected
/// stayed so once the cursor went on, and so did the text's when a cell was clicked. (All of the
/// text and the original under it are selected together, by Ctrl+A.)
pub(super) fn one_selection(st: &mut UiState, ctx: &egui::Context, c: &Compose, ed: &mut rich_edit::Editor, quote: &mut QuoteEditors) {
    let here = keys::writing_in(st, ctx, c);
    let in_text = ctx.memory(|m| m.has_focus(rich_edit::body_id(c)));
    let in_quote = super::super::quote::in_a_block(st, ctx, c);
    if here.is_none() && !in_text && !in_quote {
        return;
    }
    let gone = |ctx: &egui::Context, e: &mut rich_edit::Editor| {
        if !e.sel.is_empty() {
            let end = e.sel.end;
            rich_edit::select(ctx, e, end..end);
        }
    };
    for (i, view) in st.table_cards.get_mut(&c.id).into_iter().flatten() {
        for (_, cell) in view.eds.iter_mut().filter(|((_, n), _)| here != Some((*i, *n))) {
            gone(ctx, cell);
        }
    }
    if st.all_selected == Some(c.id) {
        return;
    }
    let block = st.quote_focus.filter(|_| in_quote);
    for (_, cell) in quote.iter_mut().filter(|(k, _)| k.0 == c.id && block != Some(**k)) {
        gone(ctx, cell);
    }
    if here.is_some() || in_quote {
        gone(ctx, ed);
    }
}

/// The cell being written in is no longer kept in view: message `id` is being scrolled.
pub(super) fn let_go(st: &mut UiState, id: u64) {
    for view in st.table_cards.get_mut(&id).into_iter().flat_map(|v| v.values_mut()) {
        view.follow = None;
    }
}

/// One table drawn; what its cells' menu asked for, and in which.
#[allow(clippy::too_many_arguments)]
fn table(
    s: &Session,
    st: &mut UiState,
    ui: &mut Ui,
    c: &mut Compose,
    ed: &mut rich_edit::Editor,
    (i, rect, card): (usize, Rect, egui::Vec2),
    view: &mut TableView,
    acts: &mut Vec<Action>,
) -> Option<(usize, rich_edit::TableAsk)> {
    let t = st.tokens;
    let of = table_id(c.id, i);
    // The cursor brought here (Tab, an arrow, a table just made).
    if st.table_go.get(&c.id).is_some_and(|g| g.table == i)
        && let Some(go) = st.table_go.remove(&c.id)
    {
        let n = go.cell.min(view.cells.texts().len().saturating_sub(1));
        let long = view.cells.texts().get(n).map_or(0, |(t, _)| t.chars().count());
        let sel = go.sel.map_or(0..long, |s| s.start.min(long)..s.end.min(long));
        let cell = view.eds.entry((of, n)).or_insert_with(|| cell_editor(of, n));
        (cell.refocus, cell.reveal) = (Some(sel), true);
        view.follow = Some(FROM_NOW);
        st.table_focus.insert(c.id, (i, n));
        st.quote_focus = None;
        ui.ctx().request_repaint();
    }
    // A message of its own to the drawing: nothing of another message's is drawn in it.
    let msg = MessageKey { account: "table-card".into(), folder: String::new(), validity: 0, uid: u32::try_from(of & 0xFFFF_FFFF).unwrap_or(0) };
    let parsed = mime::Parsed::default();
    let mut shown: Vec<String> = Vec::new();
    // On a light page, as it will be read: a table's colours are for one (a header's yellow
    // under text in the page's colour), and the dark theme's white text on it didn't show.
    let page = if t.dark { theme::Tokens::light() } else { t };
    if t.dark {
        // Up and down no further than the table's row: it covered the tails of the letters above.
        ui.painter().rect_filled(Rect::from_min_size(rect.min, card).expand2(vec2(4.0, 2.0)), 4.0, page.surface);
    }
    // Under its cells: a click beside a cell's text puts the cursor in the nearest.
    let under = ui.interact(Rect::from_min_size(rect.min, card), egui::Id::unique(("table-card", of)), Sense::CLICK);
    if let Some(p) = under.interact_pointer_pos().filter(|_| under.clicked() && !c.sending) {
        let boxes = view.eds.iter().filter_map(|((_, n), cell)| Some((*n, cell.shown(ui.ctx())?)));
        let nearest = boxes.min_by(|(_, a), (_, b)| a.distance_sq_to_pos(p).total_cmp(&b.distance_sq_to_pos(p))).map(|(n, _)| n);
        if let Some(cell) = nearest {
            st.table_go.insert(c.id, TableGo { table: i, cell, sel: Some(usize::MAX..usize::MAX) });
            ui.ctx().request_repaint();
        }
    }
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt(("table", of)).max_rect(rect).layout(egui::Layout::top_down(Align::Min)));
    // Within its room: drawn before its size is known, it isn't over the text under it.
    child.set_clip_rect(rect.expand2(vec2(1.0, 0.0)).intersect(ui.clip_rect()));
    if t.dark {
        *child.visuals_mut() = theme::visuals(&page);
    }
    let keyboard = ui.memory(|m| m.focused());
    let blocks = view.drawn.get(view.stamp, &view.cells, &view.eds, of, c);
    let index = cell_index(blocks);
    let has_keys = |n: usize| keyboard == Some(rich_edit::text_id(cell_id(of, n))) || view.eds.get(&(of, n)).is_some_and(|e| e.refocus.is_some());
    let written_in = index.iter().find(|(_, n)| has_keys(**n)).map(|(at, _)| *at);
    for cell in view.eds.values_mut() {
        cell.can_step = ed.can_step;
        cell.view = Some(ui.clip_rect().y_range());
    }
    st.tokens = page;
    let (changed, focus, settling) = {
        let TableView { cells: table, places, eds, drawn, .. } = &mut *view;
        let mut cells = Cells {
            c,
            of,
            texts: table.texts(),
            index,
            eds,
            tokens: page,
            changed: Vec::new(),
            focus: None,
            written_in,
            places: Some(places),
            settling: None,
            sideways: false,
        };
        let mut body = Body { s, key: &msg, p: &parsed, allowed: false, shown: &mut shown, acts, cells: Some(&mut cells), held: None };
        body.blocks(st, &mut child, drawn.blocks(), rect.width(), theme::surface_rgb(&page), mime::layout::Align::Left, 0);
        (cells.changed, cells.focus, cells.settling)
    };
    st.tokens = t;
    if let Some(n) = focus {
        st.table_focus.insert(c.id, (i, n));
        st.quote_focus = None;
    }
    let grew = settling.unwrap_or_default();
    let drawn = child.min_rect().size() + vec2(0.0, grew.all);
    let size = vec2(drawn.x.clamp(1.0, rect.width().max(1.0)), drawn.y.clamp(1.0, MOST_TALL));
    // Its room is its size from the next frame on.
    let another = (size - card).length() > 0.5;
    if another {
        ui.ctx().request_repaint();
    }
    // What's above the cursor took another room, and the cursor went out of view.
    let (now, wheel) = ui.input(|i| (i.time, i.smooth_scroll_delta != egui::Vec2::ZERO));
    let mut shift = grew.above;
    let followed = view.follow.take().filter(|_| !wheel).zip(focus.and_then(|n| view.eds.get_mut(&(of, n))));
    if let Some((until, cell)) = followed {
        shift += cell.away;
        let until = if settling.is_some() || another || until == FROM_NOW { now + FOLLOWED } else { until };
        // (Not for as long as it's out of view: at the message's end it can't come any nearer.)
        cell.steady = now < until;
        view.follow = cell.steady.then_some(until);
    }
    if shift != 0.0 {
        *st.compose_shift.entry(c.id).or_default() += shift;
    }
    view.size = Some((rect.width(), size));
    let asked = view.eds.iter_mut().find_map(|((_, n), cell)| cell.table_asked.take().map(|ask| (*n, ask)));
    if !written(c, ed, i, view, changed, Some(ui.input(|i| i.time))) {
        too_big(acts);
    }
    asked.filter(|_| !c.sending)
}

/// The most room a table is given in the text.
const MOST_TALL: f32 = 200_000.0;
