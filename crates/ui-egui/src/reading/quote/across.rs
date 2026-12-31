//! The text of a reply and the blocks of its original are text boxes each of its own, and one text
//! to who writes in them: Undo and Redo take back the last change wherever it was made (issue
//! #573: only the changes in the box with the cursor were taken back), and the arrows go from one
//! to the next (issue #571: the cursor stopped at the end of the text, over the original).

use egui::{Key, Modifiers};

use super::*;

/// One of a message's text boxes: its own text, or a block of its original.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Text,
    Cell(usize),
}

/// The blocks of the original drawn as text boxes, in their order (none sent as plain text).
fn cells(c: &Compose, eds: &QuoteEditors) -> Vec<usize> {
    if c.plain || c.quote.is_none() {
        return Vec::new();
    }
    let mut v: Vec<usize> = eds.keys().filter(|(of, _)| *of == c.id).map(|(_, n)| *n).collect();
    v.sort_unstable();
    v
}

/// The box with the keyboard, when it's one of these.
fn focused(ctx: &egui::Context, c: &Compose, cells: &[usize]) -> Option<At> {
    let f = ctx.memory(|m| m.focused())?;
    if f == rich_edit::body_id(c) {
        return Some(At::Text);
    }
    cells.iter().find(|n| f == rich_edit::text_id(cell_id(c.id, **n))).map(|n| At::Cell(*n))
}

fn editor<'a>(at: At, id: u64, ed: &'a mut rich_edit::Editor, eds: &'a mut QuoteEditors) -> Option<&'a mut rich_edit::Editor> {
    match at {
        At::Text => Some(ed),
        At::Cell(n) => eds.get_mut(&(id, n)),
    }
}

/// The keyboard to `at`, its cursor at `to`, scrolled to where it's out of view.
fn go(st: &mut UiState, c: &Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, at: At, to: usize) {
    let id = c.id;
    st.table_focus.remove(&id);
    let Some(e) = editor(at, id, ed, eds) else { return };
    e.refocus = Some(to..to);
    e.reveal = true;
    st.quote_focus = match at {
        At::Text => None,
        At::Cell(n) => Some((id, n)),
    };
}

/// Ctrl+Z and Ctrl+Y in the message, and its Undo and Redo buttons and menu items: the last
/// change made (or taken back) in any of its text boxes. Before they're drawn, so a box doesn't
/// take the keys for its own changes alone.
pub(crate) fn undo_redo(st: &mut UiState, ui: &mut Ui, c: &mut Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors) {
    let ctx = ui.ctx().clone();
    let cells = cells(c, eds);
    let boxes: Vec<At> = std::iter::once(At::Text).chain(cells.iter().map(|n| At::Cell(*n))).collect();
    changed_elsewhere(&boxes, c.id, ed, eds);
    let mut asked = None;
    for at in &boxes {
        let from = editor(*at, c.id, ed, eds).and_then(|e| e.asked.take());
        asked = asked.or(from);
    }
    if !c.sending && (focused(&ctx, c, &cells).is_some() || super::super::compose::in_a_table(st, &ctx, c)) {
        // Ctrl+Shift+Z clears the formatting, as in Outlook.
        let key = |k: Key| ui.input_mut(|i| !i.modifiers.shift && i.consume_key(Modifiers::COMMAND, k));
        let (undo, redo) = (key(Key::Z), key(Key::Y));
        asked = asked.or(undo.then_some(false)).or(redo.then_some(true));
    }
    if let Some(redo) = asked.filter(|_| !c.sending)
        && let Some(at) = next_step(&boxes, c.id, ed, eds, redo)
    {
        let tables = c.tables.clone();
        let to = match at {
            At::Text => rich_edit::step(ed, c, &ctx, redo),
            At::Cell(n) => with_cell(c, eds, n, |c, ed| rich_edit::step(ed, c, &ctx, redo)).unwrap_or(0),
        };
        if at != At::Text || !super::super::compose::stepped(st, c, &tables) {
            go(st, c, ed, eds, at, to);
        }
        ctx.request_repaint();
    }
    let can = [false, true].map(|redo| next_step(&boxes, c.id, ed, eds, redo).is_some());
    for at in &boxes {
        if let Some(e) = editor(*at, c.id, ed, eds) {
            e.can_step = can;
        }
    }
}

/// Tells the other boxes of the last change, when it was made after what they'd do again (left
/// there, it came back once that change was undone, and in its place).
fn changed_elsewhere(boxes: &[At], id: u64, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors) {
    let made: Vec<(u64, At)> = boxes.iter().filter_map(|at| Some((editor(*at, id, ed, eds)?.last_made()?, *at))).collect();
    let Some((last, here)) = made.into_iter().max_by_key(|(n, _)| *n) else { return };
    for at in boxes.iter().filter(|at| **at != here) {
        if let Some(e) = editor(*at, id, ed, eds).filter(|e| e.last_undone().is_none_or(|n| n < last)) {
            e.changed_elsewhere();
        }
    }
}

/// The box whose step is next to be undone (the last made of all of them) or done again (the last
/// undone, unless something was changed since, in any of them).
fn next_step(boxes: &[At], id: u64, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors, redo: bool) -> Option<At> {
    let (mut made, mut undone): (Option<(u64, At)>, Option<(u64, At)>) = (None, None);
    for at in boxes {
        let Some(e) = editor(*at, id, ed, eds) else { continue };
        if let Some(n) = e.last_made().filter(|n| made.is_none_or(|(m, _)| *n > m)) {
            made = Some((n, *at));
        }
        if let Some(n) = e.last_undone().filter(|n| undone.is_none_or(|(m, _)| *n < m)) {
            undone = Some((n, *at));
        }
    }
    if redo { undone.filter(|(n, _)| made.is_none_or(|(m, _)| *n > m)).map(|(_, at)| at) } else { made.map(|(_, at)| at) }
}

/// An arrow pressed at the end of one box, or at its start, goes to the next: right and left in
/// the order they're read, down and up to the one under or over it, near the same place across.
/// Before they're drawn.
pub(crate) fn arrows(st: &mut UiState, ui: &mut Ui, c: &Compose, ed: &mut rich_edit::Editor, eds: &mut QuoteEditors) {
    let pressed = |i: &egui::InputState| {
        // Typed in the same frame, the box has yet to take it: the arrow is the box's.
        if i.modifiers.any() || i.events.iter().any(|e| matches!(e, egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_))) {
            return None;
        }
        [Key::ArrowRight, Key::ArrowLeft, Key::ArrowDown, Key::ArrowUp].into_iter().find(|k| i.key_pressed(*k))
    };
    let Some(key) = ui.input(pressed).filter(|_| !c.sending) else { return };
    let ctx = ui.ctx().clone();
    let cells = cells(c, eds);
    let Some(now) = focused(&ctx, c, &cells).filter(|_| !cells.is_empty()) else { return };
    let texts = c.quote.as_ref().map(|q| q.cell_texts()).unwrap_or_default();
    let len = |at: At| match at {
        At::Text => c.body.chars().count(),
        At::Cell(n) => texts.get(n).map_or(0, |(t, _)| t.chars().count()),
    };
    let Some(here) = editor(now, c.id, ed, eds).filter(|e| e.sel.is_empty() && !e.suggesting()) else { return };
    let caret = here.sel.start;
    let order: Vec<At> = std::iter::once(At::Text).chain(cells.iter().map(|n| At::Cell(*n))).collect();
    let place = order.iter().position(|at| *at == now);
    let to = match key {
        Key::ArrowRight if caret >= len(now) => place.and_then(|p| order.get(p + 1)).map(|at| (*at, 0)),
        Key::ArrowLeft if caret == 0 => place.and_then(|p| p.checked_sub(1)).and_then(|p| order.get(p)).map(|at| (*at, len(*at))),
        Key::ArrowDown | Key::ArrowUp => {
            let down = key == Key::ArrowDown;
            let Some(from) = here.leaving(caret, down) else { return };
            let own = here.shown(&ctx);
            let mut best: Option<(f32, f32, At)> = None;
            for at in order.iter().filter(|at| **at != now) {
                let Some(r) = editor(*at, c.id, ed, eds).and_then(|e| e.shown(&ctx)) else { continue };
                let Some(own) = own else { break };
                let gap = if down { r.min.y - own.max.y } else { own.min.y - r.max.y };
                if gap < -4.0 {
                    continue;
                }
                let aside = (r.min.x - from.x).max(from.x - r.max.x).max(0.0);
                // Of those side by side (a table's cells), the one nearest across.
                let nearer = best.is_none_or(|(g, a, _)| gap < g - 4.0 || (gap < g + 4.0 && aside < a));
                if nearer {
                    best = Some((gap, aside, *at));
                }
            }
            match best {
                Some((.., at)) => editor(at, c.id, ed, eds).map(|e| (at, e.arriving(from.x, down))),
                // The next that way isn't in view: the next in the order they're read that isn't.
                None => {
                    let place = place.unwrap_or(0);
                    let mut hidden = |at: &At| editor(*at, c.id, ed, eds).is_some_and(|e| e.shown(&ctx).is_none());
                    let next =
                        if down { order.iter().skip(place + 1).find(|at| hidden(at)) } else { order.iter().take(place).rev().find(|at| hidden(at)) };
                    next.map(|at| (*at, if down { 0 } else { len(*at) }))
                }
            }
        }
        _ => None,
    };
    let Some((at, to)) = to else { return };
    ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let to = to.min(len(at));
    go(st, c, ed, eds, at, to);
}
