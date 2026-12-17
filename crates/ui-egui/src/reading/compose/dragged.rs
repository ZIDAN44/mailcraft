//! Messages dragged from the list onto a message being written (issue #270): attached to it, each
//! an `.eml`, as Outlook attaches a message dropped on one. On a message written in the main
//! window egui sees the drop; on one in a window of its own it doesn't (the main window has the
//! mouse until the button is let go), so where the drag ends is found on the screen.

use egui::{Pos2, ViewportId};

use crate::panes::list::DragKeys;

use super::*;

/// Whether messages from the list are being dragged.
pub(crate) fn dragging(ctx: &egui::Context) -> bool {
    egui::DragAndDrop::has_payload_of_type::<DragKeys>(ctx)
}

/// Where the last pass a drag was over a message being written is kept ([`over_message`]).
fn over_id() -> egui::Id {
    egui::Id::unique("messages-over-a-message")
}

/// A drag from the list is over a message being written this pass: what it carries is attached
/// when it's let go, and the drag says so.
pub(crate) fn note_over(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(over_id(), pass));
}

/// Whether the drag from the list was over a message being written, this pass or the one before
/// (the list draws its drag before the message is drawn).
pub(crate) fn over_message(ctx: &egui::Context) -> bool {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<u64>(over_id())).is_some_and(|at| at.saturating_add(1) >= pass)
}

/// The message being written in the main window: messages let go over it are attached, and its
/// edge says it takes them while they're over it.
pub(super) fn onto_message(ui: &mut Ui, t: &Tokens, acts: &mut Vec<Action>) {
    if !dragging(ui.ctx()) {
        return;
    }
    let rect = ui.max_rect();
    let resp = ui.interact(rect, ui.scope_id().with("messages-dropped"), Sense::hover());
    if resp.contains_pointer() {
        note_over(ui.ctx());
        ui.painter().rect_stroke(
            rect.shrink(2.0),
            f32::from(crate::sizes::CONTROL_RADIUS),
            egui::Stroke::new(2.0, t.accent),
            egui::StrokeKind::Inside,
        );
    }
    if resp.dnd_release_payload::<DragKeys>().is_some() {
        acts.push(Action::Run("compose.attachMessages", json!({})));
    }
}

/// Where the pointer is on the screen, in egui's points: the system's cursor where it's known
/// (`os`, in physical pixels, Windows), else egui's last place for it in the main window plus
/// where that window is (the main window keeps getting the pointer while a drag holds the
/// button, on every system). `None` where windows aren't placed on a screen (Wayland).
pub(crate) fn pointer_on_screen(ctx: &egui::Context, os: Option<[i32; 2]>) -> Option<Pos2> {
    if let Some([x, y]) = os {
        let ppp = ctx.pixels_per_point();
        return (ppp > 0.0).then(|| egui::pos2(x as f32 / ppp, y as f32 / ppp));
    }
    let local = ctx.input(|i| i.pointer.latest_pos())?;
    let window = ctx.input(|i| i.viewport().inner_rect)?;
    Some(window.min + local.to_vec2())
}

/// Where the drag was last seen on the screen: `now` when it's known (kept), else the place kept.
/// Let go outside the main window, the pointer leaves it in the same frame (X11's grab ends
/// with the button), and where it was let go would be lost.
pub(crate) fn last_place(ctx: &egui::Context, now: Option<Pos2>) -> Option<Pos2> {
    let id = egui::Id::unique("messages-dragged-on-screen");
    match now {
        Some(at) => {
            ctx.data_mut(|d| d.insert_temp(id, at));
            Some(at)
        }
        None => ctx.data(|d| d.get_temp::<Pos2>(id)),
    }
}

/// Where the words a drag over a message in a window of its own says are kept ([`note_label`]).
fn label_id() -> egui::Id {
    egui::Id::unique("messages-dragged-label")
}

/// What the drag from the list says over a message being written ("Attach 2 messages"), kept for
/// the window of its own it may go over ([`label_in_window`]).
pub(crate) fn note_label(ctx: &egui::Context, words: String) {
    ctx.data_mut(|d| d.insert_temp(label_id(), words));
}

/// Whether the drag's label is drawn by the main window: the pointer is in it. Out of it, egui
/// keeps the label at the window's edge (issue #438: on two screens it stopped at the edge of the
/// first while the pointer went on to a message on the other); there the window under the
/// pointer, a message being written, draws it ([`label_in_window`]).
pub(crate) fn label_in_main(ctx: &egui::Context) -> bool {
    let window = ctx.content_rect();
    ctx.input(|i| i.pointer.latest_pos()).is_none_or(|p| window.contains(p))
}

/// A window's place on the screen in pixels (`inner`: its inside, else the whole of it): egui
/// gives each in points of that window's own scale, which differ between screens scaled
/// differently (issue #438: the label stood away from the pointer in a window on the other one).
fn in_pixels(ctx: &egui::Context, v: ViewportId, inner: bool) -> Option<egui::Rect> {
    ctx.input_for(v, |i| {
        let r = if inner { i.viewport().inner_rect } else { i.viewport().outer_rect.or(i.viewport().inner_rect) }?;
        let ppp = i.pixels_per_point;
        Some(egui::Rect::from_min_max((r.min.to_vec2() * ppp).to_pos2(), (r.max.to_vec2() * ppp).to_pos2()))
    })
}

/// A place on the screen ([`pointer_on_screen`], in the main window's points) in pixels.
fn pixels_of(ctx: &egui::Context, at: Pos2) -> Pos2 {
    (at.to_vec2() * ctx.input_for(ViewportId::ROOT, |i| i.pixels_per_point)).to_pos2()
}

/// Where in a message's window of its own the drag's label goes, in its points (`ppp` pixels
/// each), for the drag at `at` on the screen: the pointer's place in it (`mine`, its inside),
/// unless it's out of it or the main window (`main`) is over it there ([`window_under`]). All
/// three on the screen, in pixels.
pub(crate) fn label_place(at: Pos2, main: Option<egui::Rect>, mine: egui::Rect, ppp: f32) -> Option<Pos2> {
    (ppp > 0.0 && mine.contains(at) && !main.is_some_and(|r| r.contains(at))).then(|| ((at - mine.min) / ppp).to_pos2())
}

/// The drag's label by the pointer in this window, a message's of its own, while the drag from
/// the list is over it (issue #438).
pub(crate) fn label_in_window(ctx: &egui::Context) {
    let here = ctx.viewport_id();
    if !dragging(ctx) || here == ViewportId::ROOT {
        return;
    }
    let Some(at) = last_place(ctx, None) else { return };
    let at = pixels_of(ctx, at);
    let main = in_pixels(ctx, ViewportId::ROOT, false);
    let Some(mine) = in_pixels(ctx, here, true) else { return };
    let Some(place) = label_place(at, main, mine, ctx.pixels_per_point()) else { return };
    let Some(words) = ctx.data(|d| d.get_temp::<String>(label_id())) else { return };
    let id = egui::Id::unique("messages-dragged-label-here");
    egui::Tooltip::always_open(ctx.clone(), egui::LayerId::background(), id, egui::PopupAnchor::Position(place)).show(|ui| {
        ui.label(words);
    });
}

/// Of the messages being written in windows of their own (each its id and its window's), the
/// one whose window is under `at` on the screen. Where the main window is, it's the main
/// window's: a drag from its list brought it to the front, over any message window it overlaps
/// (one let go over a folder there went into a message behind it). Compared in pixels, as the
/// windows may be on screens scaled differently.
pub(crate) fn window_under(ctx: &egui::Context, windows: &[(u64, ViewportId)], at: Pos2) -> Option<(u64, ViewportId)> {
    let at = pixels_of(ctx, at);
    if in_pixels(ctx, ViewportId::ROOT, false).is_some_and(|r| r.contains(at)) {
        return None;
    }
    windows.iter().copied().find(|(_, v)| in_pixels(ctx, *v, false).is_some_and(|r| r.contains(at)))
}
