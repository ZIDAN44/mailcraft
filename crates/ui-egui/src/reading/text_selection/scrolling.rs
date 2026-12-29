//! The keys that scroll a message while it has the keyboard, as in Outlook's reading pane
//! (issue #559): Up and Down a few lines, the page keys a page, Home and End to its ends.

use egui::{Pos2, Rect, Ui, vec2};

use crate::UiState;
use crate::app::keys::combo_of;
use crate::app::keys::keymap::{Bound, Keymap};

/// How far a press of Up or Down goes, in points.
const LINES: f32 = 60.0;
/// Farther than any message is long, in presses; the scroll area stops at its ends.
const ALL: f32 = 1.0e5;

/// A message shown: whether it's in a window of its own, and its key.
pub(crate) type Shown = (bool, String);

/// How far a page is in a view so high: a line or two of the last one kept in sight.
pub(super) fn page(view: f32) -> f32 {
    (view - 40.0).max(LINES)
}

/// Scrolls the view `ui` is in by steps of a few lines and by pages, down when above zero. At
/// once: a press while egui still animated the last one cut that one short.
pub(crate) fn by(ui: &Ui, steps: f32, pages: f32) {
    let down = steps * LINES + pages * page(ui.clip_rect().height());
    ui.scroll_with_delta_animation(vec2(0.0, -down), egui::style::ScrollAnimation::none());
}

/// How a key scrolls a message, in steps and pages; `None` when it doesn't. In the main window, a
/// key the user's own keys give something to do (alone, or as one of two) does that. A message's
/// own window runs no commands by their keys: those the user has for scrolling scroll it there,
/// and these scroll it even when they run another command in the main window; only one taken
/// away (`null`) does nothing.
fn motion(keymap: &Keymap, combo: &str, window: bool) -> Option<(f32, f32)> {
    let own = match combo {
        "Up" => Some((-1.0, 0.0)),
        "Down" => Some((1.0, 0.0)),
        "PageUp" => Some((0.0, -1.0)),
        "PageDown" => Some((0.0, 1.0)),
        "Home" | "Mod+Home" => Some((-ALL, 0.0)),
        "End" | "Mod+End" => Some((ALL, 0.0)),
        _ => None,
    };
    let bound = keymap.key(combo);
    if !window {
        return own.filter(|_| bound.is_none() && !keymap.in_pair(combo));
    }
    match bound {
        Some(Bound::Off) => None,
        Some(Bound::Run { id: id @ ("reading.scrollDown" | "reading.scrollUp"), params }) => {
            let way = if *id == "reading.scrollDown" { 1.0 } else { -1.0 };
            let paged = params.as_ref().and_then(|p| p.get("page")).and_then(serde_json::Value::as_bool).unwrap_or(false);
            Some(if paged { (0.0, way) } else { (way, 0.0) })
        }
        _ => own,
    }
}

/// Whether a message with the keyboard takes this key to scroll.
pub(crate) fn takes(keymap: &Keymap, combo: &str, window: bool) -> bool {
    motion(keymap, combo, window).is_some()
}

/// Whether the message `ui` draws always has the keyboard: in a window of its own (its keys its
/// own), or on a browser's page of its own.
pub(super) fn always(st: &UiState, ui: &Ui, window: bool) -> bool {
    window && (ui.ctx().viewport_id() != egui::ViewportId::ROOT || st.page_message.is_some())
}

/// The message list's row has the keyboard: gone to with F6 or Tab since the message was
/// clicked into (a press in the message takes it from the row).
pub(super) fn row_has_it(st: &UiState, ui: &Ui) -> bool {
    st.row_keyboard.is_some() && ui.memory(|m| m.focused()) == st.row_keyboard
}

/// Where a press in this frame leaves the scrolling keys: with the message drawn in `pane` when
/// it's anywhere in it (its header, its files, its text, the space around them; a window drawn in
/// the main one, its bars too), but not at an edge the pane is made larger by; elsewhere in the
/// window, not with it. A menu or a notice over it changes nothing.
pub(crate) fn pressed(st: &mut UiState, ui: &Ui, pane: Rect, shown: &Shown) {
    let ts = &mut st.text_selection;
    // Another message shown in its place has them only once it's clicked into.
    if ts.clicked.as_ref().is_some_and(|c| c.0 == shown.0 && c.1 != shown.1) && !shown.0 {
        ts.clicked = None;
    }
    let press = ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.press_origin().or(i.pointer.latest_pos())).flatten());
    let Some(p) = press else { return };
    let at = ui.ctx().layer_id_at(p);
    let on_layer = at.is_none_or(|l| l == ui.layer_id());
    let here = on_layer && (pane.contains(p) || (shown.0 && at.is_some()));
    if here && (shown.0 || !at_an_edge(ui, pane, p)) {
        ts.clicked = Some(shown.clone());
        if let Some(row) = st.row_keyboard {
            ui.memory_mut(|m| m.surrender_focus(row));
        }
    } else if !here && ts.a_window(at) && ts.clicked.as_ref() == Some(shown) {
        ts.clicked = None;
    }
}

/// Whether `p` is where dragging moves an edge of `pane` it shares with another pane.
fn at_an_edge(ui: &Ui, pane: Rect, p: Pos2) -> bool {
    let all = ui.ctx().content_rect();
    let grab = ui.style().interaction.resize_grab_radius_side;
    let near = |edge: f32, end: f32, at: f32| (edge - end).abs() > grab && (at - edge).abs() <= grab;
    near(pane.left(), all.left(), p.x) || near(pane.right(), all.right(), p.x) || near(pane.top(), all.top(), p.y)
}

/// The message drawn (or its attachment `previewed` in place of its text) scrolls by its keys
/// when it has them. Called in the view that scrolls.
pub(crate) fn scroll(st: &mut UiState, ui: &Ui, shown: &Shown, previewed: bool) {
    let window = shown.0;
    let text = std::mem::take(&mut st.text_selection.text_active);
    let clicked = st.text_selection.clicked.as_ref() == Some(shown);
    if clicked && !window && row_has_it(st, ui) {
        st.text_selection.clicked = None;
        return;
    }
    let ctx = ui.ctx();
    let mut typing = false;
    if ctx.text_edit_focused() {
        // A text file previewed is a text box, with a caret for the arrows but nothing for the
        // page keys.
        let its_own = previewed && ctx.memory(|m| m.focused()).is_some_and(|f| in_view(ui, f));
        if !its_own {
            // Not another message's (a window over this one, drawn after it).
            if clicked {
                st.text_selection.clicked = None;
            }
            return;
        }
        typing = true;
    }
    if !(text || always(st, ui, window) || clicked) {
        return;
    }
    keys(st, ui, window, typing);
    if ctx.viewport_id() == egui::ViewportId::ROOT {
        st.text_selection.scrolls = Some(window);
    }
}

/// Whether the control `id` was drawn in the view `ui` is in.
fn in_view(ui: &Ui, id: egui::Id) -> bool {
    let at = ui.ctx().viewport(|v| v.prev_pass.widgets.get(id).map(|w| (w.layer_id, w.rect)));
    at.is_some_and(|(layer, r)| layer == ui.layer_id() && ui.clip_rect().intersects(r))
}

/// The scrolling keys pressed this frame, done and taken. Not with a menu or a dialog open over
/// the message, nor while a control has the keyboard (a button reached with Tab, from which egui's
/// arrows go to the next); the main window's list under a message's window doesn't count.
/// `typing`: a text box of its own has the keyboard, and everything but the page keys.
fn keys(st: &UiState, ui: &Ui, window: bool, typing: bool) {
    let ctx = ui.ctx();
    let list = st.row_keyboard.filter(|_| window);
    let elsewhere = ctx.memory(|m| m.top_modal_layer().is_some() || (!typing && m.focused().is_some_and(|f| Some(f) != list)));
    if elsewhere || st.dialog.is_some() || egui::Popup::is_any_open(ctx) {
        return;
    }
    let (mut steps, mut pages) = (0.0_f32, 0.0_f32);
    ui.input_mut(|i| {
        i.events.retain(|e| {
            let egui::Event::Key { key, pressed: true, modifiers, .. } = e else { return true };
            if typing && !matches!(key, egui::Key::PageUp | egui::Key::PageDown) {
                return true;
            }
            let Some((s, p)) = motion(&st.keymap, &combo_of(*key, *modifiers), window) else { return true };
            steps += s;
            pages += p;
            false
        });
    });
    if steps != 0.0 || pages != 0.0 {
        by(ui, steps, pages);
    }
}
