//! Dialogs: how each is framed and shown: its window over the app, its title, the part that
//! scrolls and its row of buttons.

use super::*;

/// A field's label, over it: one style for every dialog's fields (there were five: grey words
/// ending in a colon, small bold, small grey, the body's size, and a hint inside the box alone,
/// gone once something was typed).
/// Its id, for what it names (`labelled_by`).
pub(crate) fn label_over(ui: &mut Ui, t: &Tokens, text: &str) -> egui::Id {
    ui.label(RichText::new(tl!(text)).size(crate::sizes::BODY).color(t.text)).id
}

/// What's wrong, under what it's about: translated where it's known, as a sentence ("no access"
/// and "already open" were shown as the mail engine said them), in the danger colour, wrapped.
pub(crate) fn field_error(ui: &mut Ui, t: &Tokens, e: &str) {
    ui.add(egui::Label::new(RichText::new(sentence(e)).color(t.danger).small()).wrap());
}

/// An error in the user's language, begun as a sentence.
pub(crate) fn sentence(e: &str) -> String {
    let said = crate::i18n::error(e);
    let mut chars = said.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// A dialog's title: a subtitle of the type ramp, with room under it.
pub(crate) fn title(ui: &mut Ui, t: &Tokens, s: &str) {
    title_as_is(ui, t, tl!(s));
}

/// [`title`] in words that aren't the interface's, shown as they are (an item's own name, which
/// may be long: it wraps).
pub(crate) fn title_as_is(ui: &mut Ui, t: &Tokens, s: &str) -> egui::Response {
    let r = ui.add(egui::Label::new(RichText::new(s).font(theme::semibold(crate::sizes::SUBTITLE)).color(t.text)).wrap());
    // What the dialog is called, to a screen reader ([`show`] names the dialog after it).
    ui.ctx().data_mut(|d| d.insert_temp(title_id(), Some(r.id)));
    ui.add_space(6.0);
    r
}

pub(super) fn title_id() -> egui::Id {
    egui::Id::unique("dialog-title")
}

/// A row of buttons' height.
const ROW_H: f32 = 30.0;
/// The space between the part of a dialog that scrolls and its buttons under it.
const FOOTER_GAP: f32 = 12.0;

/// Where a dialog's row of buttons goes, under the part of it that scrolls, so they're always in
/// sight: as [`show`] laid it out the frame before (`None` as it opens), and whether a row took
/// it this frame.
#[derive(Clone, Copy, Debug, Default)]
struct Footer {
    at: Option<Rect>,
    taken: bool,
}

fn footer_id() -> egui::Id {
    egui::Id::unique("dialog-footer")
}

/// Take the dialog's place for its buttons, if there is one and no row has it yet this frame:
/// `Some(None)` as the dialog opens, its place not known yet.
fn take_footer(ui: &Ui) -> Option<Option<Rect>> {
    let f = ui.data(|d| d.get_temp::<Footer>(footer_id())).filter(|f| !f.taken)?;
    ui.data_mut(|d| d.insert_temp(footer_id(), Footer { taken: true, ..f }));
    Some(f.at)
}

/// A dialog's bottom row, against its end (the right, or the left in Arabic and Hebrew) and one
/// row tall: a layout given all the room left made every dialog as tall as the last one shown,
/// with its buttons floating halfway down. In a dialog shown by [`show`], under the part that
/// scrolls, where it stays in sight (the whole dialog scrolled, and a tall one's buttons were out
/// of sight below the window).
///
/// `add` adds Cancel (or Close) first and the main button last: the row puts them in the system's
/// order, the main button first on Windows (from the row's end back), last elsewhere (from the
/// start, at the row's end, as wide as it was the frame before); mirrored right to left, as those
/// systems mirror their own.
pub(crate) fn button_row<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    button_row_from(ui, |_| {}, add)
}

/// [`button_row`] with `start` at the row's other end (a form's Delete, apart from Save and
/// Cancel).
pub(crate) fn button_row_from<R>(ui: &mut Ui, start: impl FnOnce(&mut Ui), add: impl FnOnce(&mut Ui) -> R) -> R {
    let whole = match take_footer(ui) {
        Some(Some(rect)) => rect,
        _ => {
            let tall =
                if two_lines(ui.data(|d| d.get_temp(footer_need_id())).unwrap_or_default(), ui.available_width()) { TWO_ROWS_H } else { ROW_H };
            ui.allocate_exact_size(vec2(ui.available_width(), tall), Sense::hover()).0
        }
    };
    // Too narrow for both ends side by side (long words, a narrow window): the start's buttons
    // on a line of their own, over the others, where they were drawn over each other (#426).
    let (top, rect) = if whole.height() > ROW_H * 1.5 {
        (Rect::from_min_size(whole.min, vec2(whole.width(), ROW_H)), Rect::from_min_max(egui::pos2(whole.left(), whole.bottom() - ROW_H), whole.max))
    } else {
        (whole, whole)
    };
    let mut first = ui.new_child(egui::UiBuilder::new().max_rect(top).layout(crate::bidi::row_from_start(egui::Align::Center)));
    first.set_clip_rect(top.expand(3.0));
    start(&mut first);
    let first_wide = if first.min_rect().width() > 0.5 && first.min_rect().is_positive() { first.min_rect().width() } else { 0.0 };
    if MAIN_FIRST {
        let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(crate::bidi::row_from_end(egui::Align::Center)));
        row.set_clip_rect(rect.expand(3.0));
        let out = add(&mut row);
        needs(ui, row.min_rect().width(), first_wide);
        return out;
    }
    let width_id = ui.scope_id().with("button-row-width");
    let width: f32 = ui.data(|d| d.get_temp(width_id)).unwrap_or(0.0);
    let from = egui::Rect::from_min_max(egui::pos2((rect.right() - width).max(rect.left()), rect.top()), rect.max);
    let from = crate::bidi::Mirror::new(rect).rect(from);
    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(from).layout(crate::bidi::row_from_start(egui::Align::Center)));
    row.set_clip_rect(rect.expand(3.0));
    let out = add(&mut row);
    let wide = row.min_rect().width();
    if (wide - width).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(width_id, wide));
        ui.ctx().request_discard("a dialog's buttons were measured");
    }
    needs(ui, wide, first_wide);
    out
}

/// How wide a dialog's row of buttons was: its main buttons, and those at its start (none: 0).
#[derive(Clone, Copy, Debug, Default)]
struct Need {
    end: f32,
    start: f32,
}

impl Need {
    /// Both ends on one line, with room between.
    fn both(self) -> f32 {
        self.end + self.start + if self.start > 0.0 { ROW_GAP_X } else { 0.0 }
    }
}

/// Room between a row's two ends.
const ROW_GAP_X: f32 = 16.0;
/// A row of buttons on two lines ([`two_lines`]).
const TWO_ROWS_H: f32 = ROW_H * 2.0 + 8.0;

/// Whether a row of buttons that `need`s so much goes on two lines in `wide`: its two ends don't
/// fit side by side (one end alone too wide gains nothing).
fn two_lines(need: Need, wide: f32) -> bool {
    need.start > 0.0 && need.both() > wide + 0.5
}

/// How wide the dialog's row of buttons was, for its place under the part that scrolls (as wide
/// as what's in it, or as the row, when that's wider), and whether it takes two lines.
fn needs(ui: &Ui, end: f32, start: f32) {
    ui.data_mut(|d| d.insert_temp(footer_need_id(), Need { end, start }));
}

fn footer_need_id() -> egui::Id {
    egui::Id::unique("dialog-footer-need")
}

/// Whether a row of buttons drawn now goes under the part that scrolls (not after the rest).
fn in_footer(ui: &Ui) -> bool {
    ui.data(|d| d.get_temp::<Footer>(footer_id())).is_some_and(|f| !f.taken && f.at.is_some())
}

/// A Close button on its own row; whether the dialog stays open.
pub(super) fn close_row(ui: &mut Ui) -> bool {
    let t = Tokens::of(ui);
    button_row(ui, |ui| !widgets::secondary_button(ui, "Close", &t, true).clicked())
}

/// Whether a dialog's main button comes before Cancel, as Windows' own dialogs have it; a Mac's
/// and GNOME's have Cancel first, the main button at the end.
pub(crate) const MAIN_FIRST: bool = cfg!(target_os = "windows");

/// A dialog's main button `ok` and Cancel: whether each was clicked.
pub(super) fn buttons(ui: &mut Ui, t: &Tokens, ok: &str, ok_enabled: bool) -> (bool, bool) {
    pair(ui, t, widgets::ButtonKind::Primary, ok, ok_enabled)
}

/// A dialog's button `ok` that deletes or removes for good (red, and not Enter's) and Cancel.
pub(super) fn danger_buttons(ui: &mut Ui, t: &Tokens, ok: &str, ok_enabled: bool) -> (bool, bool) {
    pair(ui, t, widgets::ButtonKind::Danger, ok, ok_enabled)
}

/// A dialog's main button `ok` and another that leaves it as it is, called `other` where Cancel
/// isn't what it does (AutoArchive's question: Not now, which asks again later).
pub(super) fn buttons_or(ui: &mut Ui, t: &Tokens, ok: &str, other: &str, ok_enabled: bool) -> (bool, bool) {
    pair_named(ui, t, widgets::ButtonKind::Primary, ok, other, ok_enabled)
}

/// A dialog's main button `ok`, another beside it when there's `also` (an account's Add anyway),
/// and Cancel: whether each was clicked. `busy`: what it's doing, with a spinner at the row's
/// other end, in sight however far the form scrolls (an account's settings being checked).
pub(super) fn buttons_also(ui: &mut Ui, t: &Tokens, ok: &str, ok_enabled: bool, also: Option<&str>, busy: Option<&str>) -> (bool, bool, bool) {
    let mut res = (false, false, false);
    if !in_footer(ui) {
        ui.add_space(10.0);
    }
    let start = |ui: &mut Ui| {
        if let Some(busy) = busy {
            ui.spinner();
            ui.label(RichText::new(tl!(busy)).color(t.dim).small());
        }
    };
    // In the system's order (the row's own): Cancel at the far end, the other beside the main
    // button.
    button_row_from(ui, start, |ui| {
        res.2 = widgets::secondary_button(ui, "Cancel", t, true).clicked();
        res.1 = also.is_some_and(|also| widgets::secondary_button(ui, also, t, true).clicked());
        res.0 = widgets::dialog_button(ui, widgets::ButtonKind::Primary, ok, t, ok_enabled).clicked();
    });
    if enter_pressed(ui) && ok_enabled && ui.memory(|m| m.focused().is_none()) {
        res.0 = true;
    }
    res
}

/// Whether Enter was pressed in this frame, for a dialog's main button: not the Enter still held
/// from the question before (it answered the next one too, so a message went out past the warning
/// that came after "Send without a subject?"), nor the Ctrl+Enter that brought the dialog up.
pub(crate) fn enter_pressed(ui: &Ui) -> bool {
    ui.input(|i| {
        i.events.iter().any(|e| {
            matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, repeat: false, modifiers, .. } if !modifiers.command && !modifiers.alt)
        })
    })
}

fn pair(ui: &mut Ui, t: &Tokens, kind: widgets::ButtonKind, ok: &str, ok_enabled: bool) -> (bool, bool) {
    pair_named(ui, t, kind, ok, "Cancel", ok_enabled)
}

fn pair_named(ui: &mut Ui, t: &Tokens, kind: widgets::ButtonKind, ok: &str, other: &str, ok_enabled: bool) -> (bool, bool) {
    let mut res = (false, false);
    if !in_footer(ui) {
        ui.add_space(10.0);
    }
    button_row(ui, |ui| {
        res.1 = widgets::secondary_button(ui, other, t, true).clicked();
        res.0 = widgets::dialog_button(ui, kind, ok, t, ok_enabled).clicked();
    });
    // Enter: the main button of a question (nothing in it has the keys), never one that deletes.
    if enter_pressed(ui) && ok_enabled && kind == widgets::ButtonKind::Primary && ui.memory(|m| m.focused().is_none()) {
        res.0 = true;
    }
    res
}

/// Show the dialog; returns whether it stays open. `pics` draws a picture it previews.
pub(crate) fn show(
    ctx: &egui::Context,
    d: &mut Dialog,
    s: &Session,
    pics: &mut crate::reading::Pictures,
    t: &Tokens,
    acts: &mut Vec<Action>,
) -> bool {
    let frame = dialog_frame(t);
    // Each kind of dialog keeps its own size: one id for all let a small one open at the size
    // of the last big one.
    // Never taller than the window (issue #1: an invitation's notes put the dialog's title and
    // buttons off a 2160-pixel screen), 24 points clear of its top and bottom, its frame's
    // margins counted (they weren't, and a tall one touched both): what doesn't fit scrolls.
    let max = (ctx.content_rect().height() - 48.0 - frame.total_margin().sum().y).max(200.0);
    // A screen reader hears the dialog's title as it opens; a question that must be answered
    // (delete for good? save before closing?) is an alert, as wordcraft's save prompt is.
    let id = egui::Id::unique(("dialog", std::mem::discriminant(d)));
    let role = if d.is_alert() { egui::accesskit::Role::AlertDialog } else { egui::accesskit::Role::Dialog };
    let modal = egui::Modal::new(id).frame(frame).show(ctx, |ui| laid_out(ui, id, role, max, false, |ui| body(ui, d, s, pics, t, acts)));
    let keep = named_by_title(ctx, modal.inner, true);
    // The part of a compaction that has a data file to itself can't be stopped, and nothing of
    // its account can be done meanwhile: Escape or a click beside it doesn't put it away.
    let stays = matches!(d, Dialog::Compacting { account, .. } if s.compaction.exclusive(account));
    // Escape (when nothing in it, a list it opened, has it first) and its own buttons close it; a
    // click beside it only one to look at (a click there put away a rule or an automatic reply
    // half written, as Windows' dialogs never do).
    let escape = modal.is_top_modal && !modal.any_popup_open && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let beside = modal.backdrop_response.clicked() && d.closes_on_a_click_beside();
    keep && (stays || !(escape || beside || modal.response.should_close()))
}

/// A dialog in a window of its own (an item opened, [`Dialog::window_kind`]): as [`show`] lays
/// it out, filling the window as the user sizes it, its buttons at the bottom. Whether it stays
/// open; Escape puts it away, as it does a dialog.
pub(crate) fn show_in_window(
    ui: &mut Ui,
    d: &mut Dialog,
    s: &Session,
    pics: &mut crate::reading::Pictures,
    t: &Tokens,
    acts: &mut Vec<Action>,
) -> bool {
    let id = egui::Id::unique(("dialog-window", std::mem::discriminant(d)));
    let popup = egui::Popup::is_any_open(ui.ctx());
    let here = in_window_id(ui);
    ui.ctx().data_mut(|data| data.insert_temp(here, true));
    let max = ui.available_height();
    let shown = laid_out(ui, id, egui::accesskit::Role::Dialog, max, true, |ui| body(ui, d, s, pics, t, acts));
    ui.ctx().data_mut(|data| data.remove::<bool>(here));
    let keep = named_by_title(ui.ctx(), shown, false);
    let escape = !popup && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    keep && !escape
}

/// Said while a window of its own draws its form, of that window: a form there that panicked
/// can't leave the main window's dialogs as wide as the main window.
fn in_window_id(ui: &Ui) -> egui::Id {
    egui::Id::unique(("dialog-in-a-window", ui.ctx().viewport_id()))
}

/// How wide a form is: `natural` over the main window, the whole width of a window of its own,
/// which the user sizes ([`show_in_window`]).
pub(crate) fn form_width(ui: &Ui, natural: f32) -> f32 {
    if in_a_window(ui) { ui.available_width() } else { natural }
}

/// How tall a dialog's body can be before it scrolls: for one with parts that scroll on their own.
pub(crate) fn body_room(ui: &Ui) -> Option<f32> {
    let id = body_room_id(ui);
    ui.data(|d| d.get_temp(id))
}

fn body_room_id(ui: &Ui) -> egui::Id {
    egui::Id::unique(("dialog-body-room", ui.ctx().viewport_id()))
}

/// Whether a form is drawn in a window of its own ([`show_in_window`]).
pub(crate) fn in_a_window(ui: &Ui) -> bool {
    let id = in_window_id(ui);
    ui.data(|d| d.get_temp::<bool>(id).unwrap_or(false))
}

/// The dialog's node named by its title, for a screen reader (and `modal` over the window); what
/// the dialog said of staying open.
fn named_by_title(ctx: &egui::Context, (keep, node_id): (bool, egui::Id), modal: bool) -> bool {
    let named = ctx.data_mut(|data| data.remove_temp::<Option<egui::Id>>(title_id()).flatten());
    ctx.accesskit_node_builder(node_id, |node| {
        if modal {
            node.set_modal();
        }
        if let Some(title) = named {
            node.push_labelled_by(title.accesskit_id());
        }
    });
    keep
}

/// A dialog's parts in `ui`: `body` in the part that scrolls, at most `max` tall with the buttons
/// under it, in sight; `fill`, the whole of `ui` (a window of its own), its buttons at the bottom.
/// What `body` said of staying open, and the dialog's node for a screen reader.
fn laid_out(ui: &mut Ui, id: egui::Id, role: egui::accesskit::Role, max: f32, fill: bool, body: impl FnOnce(&mut Ui) -> bool) -> (bool, egui::Id) {
    // Its buttons' place, as laid out the frame before, for its row of buttons to take.
    let foot_id = id.with("footer");
    let foot_was: Option<Rect> = ui.data(|data| data.get_temp(foot_id));
    ui.data_mut(|data| data.insert_temp(footer_id(), Footer { at: foot_was, taken: false }));
    let shown = ui
        .scope_builder(egui::UiBuilder::new().accessibility_role(role), |ui| {
            // Its buttons, text boxes and drop-downs one height, as Windows' own dialogs' (they
            // were 26 points, its main button 30, a form's title 36).
            ui.spacing_mut().interact_size.y = crate::sizes::CONTROL_H;
            ui.spacing_mut().button_padding = egui::vec2(12.0, 4.0);
            // As tall as it needs, up to the window (its buttons under it): only then does it
            // scroll.
            // (egui puts its space between two things there before the gap is added).
            let between = ui.spacing().item_spacing.y;
            let room = (max - foot_was.map_or(0.0, |r| r.height() + FOOTER_GAP)).max(100.0);
            // Its scroll bar beside what scrolls, not over it (floating, it covered the edge of a
            // field or a framed part, as Add account's server settings).
            crate::theme::solid_scroll_bars(ui);
            let here = body_room_id(ui);
            ui.data_mut(|d| d.insert_temp(here, room));
            // In a window of its own, the whole of it: the form as wide as the window, its
            // buttons at the window's bottom however tall the form is.
            let scrolled =
                egui::ScrollArea::vertical().id_salt("dialog-body").auto_shrink([!fill, !fill]).max_height(room).min_scrolled_height(room).show(
                    ui,
                    |ui| {
                        let out = from_start(ui, id, body);
                        follow_focus(ui, id, foot_was);
                        out
                    },
                );
            // Its buttons' place, taken by its row: laid out again when it moves (as it opens,
            // or grows), so they're never drawn a frame out of place.
            let taken = ui.data(|data| data.get_temp::<Footer>(footer_id())).is_some_and(|f| f.taken);
            let foot = taken.then(|| {
                ui.add_space((FOOTER_GAP - between).max(0.0));
                // As wide as what's in it (the part that scrolls can be wider than its content, and the
                // buttons ended past the fields' edge); in a window of its own, as the window.
                let row: Need = ui.data(|d| d.get_temp(footer_need_id())).unwrap_or_default();
                let inner = scrolled.inner_rect.width();
                let wide = if fill { inner } else { scrolled.content_size.x.max(row.both() + 8.0).min(inner) };
                let tall = if two_lines(row, wide) { TWO_ROWS_H } else { ROW_H };
                ui.allocate_exact_size(vec2(wide, tall), Sense::hover()).0
            });
            if foot != foot_was {
                ui.data_mut(|data| {
                    if let Some(r) = foot {
                        data.insert_temp(foot_id, r);
                    } else {
                        data.remove::<Rect>(foot_id);
                    }
                });
                ui.ctx().request_discard("a dialog's buttons moved");
            }
            (scrolled.inner, ui.unique_id())
        })
        .inner;
    ui.data_mut(|data| data.remove::<Footer>(footer_id()));
    shown
}

/// The part of a dialog that scrolls, moved to the control the keyboard went to when it's out of
/// sight: Tab reached a check box below the fold of a short window, and Space changed it unseen.
/// The buttons under it (`foot`) are always in sight. A click's focus is under the pointer already.
fn follow_focus(ui: &Ui, id: egui::Id, foot: Option<Rect>) {
    let last = id.with("focus-followed");
    let focused = ui.memory(|m| m.focused());
    if ui.data(|d| d.get_temp::<Option<egui::Id>>(last)).flatten() == focused {
        return;
    }
    ui.data_mut(|d| d.insert_temp(last, focused));
    if ui.input(|i| i.pointer.any_down() || i.pointer.any_released()) {
        return;
    }
    let Some(r) = focused.and_then(|f| ui.ctx().read_response(f)).filter(|r| r.layer_id == ui.layer_id()) else { return };
    // Out of sight, its part in view is nothing, wherever it is; a button under the form is whole.
    let seen = r.interact_rect;
    if seen.is_positive() && foot.is_some_and(|f| f.expand(3.0).contains_rect(seen)) {
        return;
    }
    if !seen.is_positive() || seen.height() < r.rect.height() - 1.0 {
        ui.scroll_to_rect(r.rect.expand(8.0), None);
    }
}

/// A dialog's body from where the interface's text starts: its title, labels and rows from the
/// right in Arabic and Hebrew (egui's rows run from the side their column is against), as wide
/// as it was the frame before. A column against the right of a window that sizes itself to what's
/// in it grew it to the screen's width: `set_width` keeps a right-to-left column's right edge.
pub(crate) fn from_start<R>(ui: &mut Ui, id: egui::Id, add: impl FnOnce(&mut Ui) -> R) -> R {
    if !crate::i18n::current().rtl() {
        return add(ui);
    }
    let width_id = id.with("body-width");
    let was: Option<f32> = ui.data(|d| d.get_temp(width_id));
    let room = egui::Rect::from_min_size(ui.cursor().min, vec2(was.unwrap_or_else(|| ui.available_width()), ui.available_height()));
    let shown = ui.scope_builder(egui::UiBuilder::new().max_rect(room).layout(crate::bidi::column()), add);
    let wide = shown.response.rect.width();
    if was.is_none_or(|w| (w - wide).abs() > 0.5) {
        ui.data_mut(|d| d.insert_temp(width_id, wide));
        ui.ctx().request_discard("a right-to-left dialog was measured");
    }
    shown.inner
}

/// How every dialog looks (the main window's, and those over a message's own window).
pub(crate) fn dialog_frame(t: &Tokens) -> egui::Frame {
    let shadow = egui::epaint::Shadow { offset: [0, 8], blur: 24, spread: 0, color: egui::Color32::from_black_alpha(if t.dark { 120 } else { 45 }) };
    egui::Frame::new()
        .fill(t.surface)
        .corner_radius(crate::sizes::SURFACE_RADIUS)
        .inner_margin(Margin::same(crate::sizes::GAP_L as i8))
        .stroke(egui::Stroke::new(1.0, t.border))
        .shadow(shadow)
}
