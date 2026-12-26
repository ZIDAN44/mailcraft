//! An event dragged to another time or day (issue #192), as in Outlook: while it's dragged, where
//! it would go is outlined with its new times; let go there, it moves (`event.move`), all of it,
//! as long as it was; of a repeating event, the occurrence dragged alone (issue #241). Esc while
//! dragging leaves it where it was. Let go with Ctrl held (issue #539), it stays and a copy of it
//! opens there, to save or send. Its edges, dragged, change when it starts or ends alone
//! (issue #318).

use super::*;

/// A drag of an event's box, this frame.
pub(super) struct Drag {
    /// Where the pointer is.
    pub pointer: Pos2,
    /// Where the box's top left would be: the pointer, less where in the box it was grabbed.
    pub top_left: Pos2,
    /// Let go this frame.
    pub done: bool,
}

/// What a drag of an event's box can do: move it (`movable`), or copy it alone (someone else's
/// meeting, one in a calendar that can't be changed), as Ctrl does with any of them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Grip {
    Moves,
    Copies,
    /// A task, or a colleague's time taken: neither.
    None,
}

pub(super) fn grip(s: &Session, it: &AgendaItem) -> Grip {
    match (s.movable(it), it.task || it.busy_only) {
        (true, _) => Grip::Moves,
        (false, false) => Grip::Copies,
        (false, true) => Grip::None,
    }
}

/// The box `resp` (drawn at `rect`) being dragged: where, and whether it was let go. `None` when
/// it isn't, Esc called the drag off, or it can only be copied and Ctrl isn't held.
pub(super) fn dragged(ui: &Ui, resp: &egui::Response, rect: Rect, grip: Grip) -> Option<Drag> {
    let grab_id = resp.id.with("grab");
    let off_id = resp.id.with("called-off");
    if resp.drag_started() {
        // Where the button went down: a drag starts only once the pointer has gone a little way,
        // and taken from there, the box jumped by that much (a quarter of an hour lost).
        let down = ui.input(|i| i.pointer.press_origin()).or_else(|| resp.interact_pointer_pos());
        let grab = down.map_or(Vec2::ZERO, |p| p - rect.min);
        ui.data_mut(|d| {
            d.insert_temp(grab_id, grab);
            d.insert_temp(off_id, false);
        });
    }
    if !(resp.dragged() || resp.drag_stopped()) {
        return None;
    }
    // egui ends a drag at Esc itself, as if it were let go there: that frame too is called off.
    if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
        ui.data_mut(|d| d.insert_temp(off_id, true));
    }
    if ui.data(|d| d.get_temp::<bool>(off_id)).unwrap_or(false) {
        return None;
    }
    if grip != Grip::Moves && !copies(ui) {
        return None;
    }
    let pointer = ui.ctx().pointer_latest_pos().or_else(|| resp.interact_pointer_pos())?;
    let grab = ui.data(|d| d.get_temp::<Vec2>(grab_id)).unwrap_or(Vec2::ZERO);
    ui.ctx().set_cursor_icon(if copies(ui) { egui::CursorIcon::Copy } else { egui::CursorIcon::Grabbing });
    Some(Drag { pointer, top_left: pointer - grab, done: resp.drag_stopped() })
}

/// Whether the drag copies the event (Ctrl, Cmd on a Mac, as messages dragged to a folder): held
/// now, or as it was let go (the key let go in the same frame was gone from the input's).
fn copies(ui: &Ui) -> bool {
    ui.input(|i| {
        let released = i.events.iter().rev().find_map(|e| match e {
            egui::Event::PointerButton { pressed: false, modifiers, .. } => Some(*modifiers),
            _ => None,
        });
        released.unwrap_or(i.modifiers).command
    })
}

/// The event `it` let go `by` seconds from where it was: moved there, or its copy opened there
/// with Ctrl held; none when it's where it was.
pub(super) fn moved(ui: &Ui, s: &Session, it: &AgendaItem, by: i64) -> Option<Action> {
    if by != 0 && copies(ui) {
        return crate::pim_dialogs::copy_dragged(s, it, by).map(|f| Action::Dialog(Dialog::Event(Box::new(f))));
    }
    moved_at(it, by, None)
}

/// Seconds to the nearest quarter of an hour, as a dragged event steps.
pub(super) fn quarters(secs: f32) -> i64 {
    (secs / 900.0).round() as i64 * 900
}

/// Where the event being dragged would go: `r` outlined in the accent, over everything else, with
/// `label` (its new times, or its new day) in it.
pub(super) fn ghost(ui: &Ui, t: &Tokens, r: Rect, label: &str) {
    // Over the other events, within what's shown of the calendar (not over the ribbon above it
    // when dragged past the hours shown).
    let p =
        ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::unique("calendar-event-moved"))).with_clip_rect(ui.clip_rect());
    // On the pane's own colour first: an edge dragged outlines the event over itself, and its
    // title showed through the new times (issue #318).
    p.rect_filled(r, 4.0, t.surface);
    p.rect(r, 4.0, t.accent.gamma_multiply(0.25), egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    p.with_clip_rect(r.shrink(1.0)).text(r.min + vec2(6.0, 3.0), Align2::LEFT_TOP, label, theme::semibold(crate::sizes::CAPTION), t.text);
}

/// The event `it` moved by `by` seconds: none when it stays where it was. With `edge` (`start` or
/// `end`), that end of it alone (issue #318).
fn moved_at(it: &AgendaItem, by: i64, edge: Option<&str>) -> Option<Action> {
    (by != 0).then(|| {
        // That account's copy (two of the user's accounts may each have one, issue #429).
        let mut p = json!({"account": it.account, "uid": it.uid, "by": by, "shownIn": it.calendar});
        if it.recurring {
            p["occurrence"] = json!(it.occurrence);
        }
        if let Some(edge) = edge {
            p["edge"] = json!(edge);
        }
        Action::Run("event.move", p)
    })
}

/// How an event's box's edges are dragged (issue #318): its top and bottom in the day and week
/// views, its left and right in the Schedule view, as Outlook's.
pub(super) struct Edges<'a> {
    /// Left and right (the Schedule view's), or top and bottom.
    pub across: bool,
    /// Across, later is to the left: the start's edge at the right (the Schedule view in Arabic
    /// and Hebrew).
    pub leftward: bool,
    /// Where a moment is, along the way the edges move.
    pub at: &'a dyn Fn(i64) -> f32,
    /// An hour's length there, in points.
    pub hour: f32,
    /// Whether its start's and its end's edges are drawn: not where a day's edge cuts it.
    pub ends: (bool, bool),
    /// The outline's words for a start and an end.
    pub label: &'a dyn Fn(i64, i64) -> String,
}

/// The shortest an event is made by its edge, unless it was shorter: a quarter of an hour.
const SHORTEST: i64 = 900;

/// The edges of `it`'s box at `r`, each dragged to change when it starts or ends alone (issue
/// #318), in quarter hours, a quarter of an hour long at least: while one is dragged, the event
/// is outlined with its new times; let go, it changes (`event.move` with its `edge`); Esc leaves
/// it as it was. Whether one was clicked: it opens, as the rest of the box does.
pub(super) fn edges(ui: &mut Ui, t: &Tokens, it: &AgendaItem, r: Rect, e: &Edges, acts: &mut Vec<Action>) -> bool {
    let grip = (if e.across { r.width() } else { r.height() } / 4.0).clamp(2.0, 5.0);
    let cursor = if e.across { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical };
    let mut clicked = false;
    for (edge, own) in [("start", e.ends.0), ("end", e.ends.1)] {
        if !own {
            continue;
        }
        let handle = match (edge, e.across) {
            ("start", false) => r.with_max_y(r.min.y + grip),
            (_, false) => r.with_min_y(r.max.y - grip),
            (edge, true) if (edge == "start") != e.leftward => r.with_max_x(r.min.x + grip),
            (_, true) => r.with_min_x(r.max.x - grip),
        };
        let id = ui.scope_id().with(("edge", &it.account, &it.calendar, &it.uid, it.start, edge));
        // The pointer's alone: no stop for Tab, and nothing told to a screen reader, which has the
        // event itself, its times to change in its window.
        let resp = ui.interact(handle, id, Sense::click_and_drag() - Sense::FOCUSABLE).on_hover_cursor(cursor);
        clicked |= resp.clicked();
        let Some(drag) = dragged(ui, &resp, handle, Grip::Moves) else { continue };
        ui.ctx().set_cursor_icon(cursor);
        let went = match (e.across, e.leftward) {
            (true, false) => drag.top_left.x - handle.min.x,
            (true, true) => handle.min.x - drag.top_left.x,
            (false, _) => drag.top_left.y - handle.min.y,
        };
        let most = it.end.saturating_sub(it.start).saturating_sub(SHORTEST).max(0);
        let by = quarters(went / e.hour.max(1.0) * 3600.0);
        let (by, start, end) = if edge == "start" {
            let by = by.min(most);
            (by, it.start.saturating_add(by), it.end)
        } else {
            let by = by.max(-most);
            (by, it.start, it.end.saturating_add(by))
        };
        let (a, b) = ((e.at)(start), (e.at)(end));
        let ghost_r = match (e.across, e.leftward) {
            (true, false) => Rect::from_x_y_ranges(a..=b.max(a + 6.0), r.y_range()),
            (true, true) => Rect::from_x_y_ranges(b.min(a - 6.0)..=a, r.y_range()),
            (false, _) => Rect::from_x_y_ranges(r.x_range(), a..=b.max(a + 18.0)),
        };
        ghost(ui, t, ghost_r, &(e.label)(start, end));
        if drag.done
            && let Some(act) = moved_at(it, by, Some(edge))
        {
            acts.push(act);
        }
    }
    clicked
}
