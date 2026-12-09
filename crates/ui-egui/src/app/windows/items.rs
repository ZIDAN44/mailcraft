//! An item opened, an event, a task, a contact or a person, in a window of its own (issue #370),
//! as a message is: moved anywhere on the screen and sized as the user likes, where the last one
//! of its kind was, at the size it was.
//!
//! Its form is held apart from the main window's dialog ([`UiState::item`]), so the main window
//! stays at work beside it, as beside a message's window: a name or an address read there can be
//! copied into the form, and a dialog of its own opens over it without putting the form away. One
//! item is open at a time: another opened meanwhile brings the open one's window forward instead
//! of putting away what's being filled in there. Inside a page (the browser) and where the system
//! draws one window only, the form is a dialog.

use super::*;

impl MailApp {
    /// The kind of window of its own dialog `d` is shown in here ([`Dialog::window_kind`]), if
    /// it's one: where there are windows of their own.
    pub(crate) fn item_window_kind(ctx: &egui::Context, d: &Dialog) -> Option<&'static str> {
        d.window_kind().filter(|_| !ctx.embed_viewports())
    }

    /// An item opened as the main window's dialog, put in its window of its own: the kind of the
    /// one open then, if any. Another opened while one is open isn't: the open one's window comes
    /// forward, and what it is said, for that one to be saved or closed first (the same one opened
    /// again, [`Dialog::same_item`], just comes forward).
    pub(crate) fn item_windows_take(&mut self, ctx: &egui::Context) -> Option<&'static str> {
        if self.ui.dialog.as_ref().and_then(|d| Self::item_window_kind(ctx, d)).is_some() {
            match self.ui.item.as_ref().and_then(|open| Some((open.window_kind()?, open.window_title()))) {
                // A person's card, which has nothing typed in it, gives way.
                _ if self.ui.item.as_ref().is_some_and(Dialog::closes_on_a_click_beside) => self.item_from_dialog(),
                None => self.item_from_dialog(),
                Some((kind, open)) => {
                    let again = self.ui.dialog.take().is_some_and(|d| self.ui.item.as_ref().is_some_and(|o| o.same_item(&d)));
                    if !again {
                        self.session.notice(tf!("“{name}” is still open: save or close it first.", name = open), false);
                    }
                    ctx.send_viewport_cmd_to(item_viewport(kind), egui::ViewportCommand::Focus);
                }
            }
        }
        self.ui.item.as_ref().and_then(|d| Self::item_window_kind(ctx, d))
    }

    /// The main window's dialog, an item, put in its window of its own, as it's stored now noted.
    fn item_from_dialog(&mut self) {
        self.ui.item = self.ui.dialog.take();
        self.ui.item_was = self.ui.item.as_ref().and_then(|d| as_stored(d, &self.session)).flatten();
    }

    /// The item's form as it's stored now, noted: once it's changed from its window at once (a
    /// meeting's Show as, reminder or answer as it's read, issue #429), Save there isn't told it
    /// was changed elsewhere.
    pub(crate) fn item_stored_now(&mut self) {
        self.ui.item_was = self.ui.item.as_ref().and_then(|d| as_stored(d, &self.session)).flatten();
    }

    /// Whether the item is stored as its form was opened from (nothing changed it elsewhere).
    pub(crate) fn item_as_opened(&self) -> bool {
        self.ui.item.as_ref().and_then(|d| as_stored(d, &self.session)).flatten() == self.ui.item_was
    }

    /// Why the item's form, in its window, isn't saved now (`id` its command): the item was
    /// deleted, or changed, since it was opened there, as the main window beside it can do (a
    /// time dragged in the calendar, a contact edited): saved, the form would put back what was
    /// there before. Changed, it's said once: Save again keeps what the form has.
    pub(crate) fn item_changed_since(&mut self, id: &str) -> Option<String> {
        if !matches!(id, "event.update" | "task.update" | "contact.update") {
            return None;
        }
        let now = as_stored(self.ui.item.as_ref()?, &self.session)?;
        match now {
            None => Some(tl!("It was deleted since you opened it. Copy what you need, then close it.").to_string()),
            Some(now) if self.ui.item_was.as_ref() != Some(&now) => {
                self.ui.item_was = Some(now);
                Some(tl!("It was changed since you opened it. Save again to keep what's here instead.").to_string())
            }
            Some(_) => None,
        }
    }

    /// The window of the item being filled in, of `kind`, beside the main window.
    pub(crate) fn item_window(&mut self, ctx: &egui::Context, kind: &'static str, title: String, acts: &mut Vec<Action>) {
        let id = item_viewport(kind);
        let zoom = ctx.zoom_factor();
        let builder = crate::os_window().with_title(window_title(title)).with_min_inner_size(at_zoom(ITEM_MIN, zoom));
        let builder = placed(ctx, id, builder, item_size(kind), self.ui.places.get(kind).copied());
        let draw: Draw = std::sync::Arc::new(move |app: &mut MailApp, ui: &mut Ui, acts: &mut Vec<Action>| app.item_pass(ui, kind, acts));
        self.own_window(ctx, id, builder, draw, acts);
    }

    /// After the main window's dialog is drawn: an item's window no longer shown opens afresh next
    /// time, where the last of its kind was.
    pub(crate) fn item_windows_settle(&mut self, ctx: &egui::Context, shown: Option<&'static str>) {
        let was = ctx.data(|d| d.get_temp::<Option<&'static str>>(shown_id()).flatten());
        if was != shown {
            if let Some(gone) = was {
                forget_open(ctx, item_viewport(gone));
            }
            ctx.data_mut(|d| d.insert_temp(shown_id(), shown));
        }
    }

    /// The window of the item of `kind` being filled in: its form, drawn by itself.
    fn item_pass(&mut self, ui: &mut Ui, kind: &'static str, acts: &mut Vec<Action>) {
        let id = item_viewport(kind);
        let Some(mut d) = self.ui.item.take_if(|d| d.window_kind() == Some(kind)) else {
            // Put away since the main window last drew: it stops showing the window.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        };
        crate::app::close_on_cmd_w(ui.ctx());
        // Drawn by itself, its title follows the name as it's typed.
        let title = window_title(d.window_title());
        if ui.ctx().viewport_id() == id {
            let told = egui::Id::unique(("item-window-title", kind));
            if ui.ctx().data(|data| data.get_temp::<String>(told)).is_some_and(|was| was != title) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            }
            ui.ctx().data_mut(|data| data.insert_temp(told, title));
        }
        let t = self.ui.tokens;
        let (session, st) = (&mut self.session, &mut self.ui);
        st.compact.note_input(ui);
        track_place(&mut st.places, kind, ui);
        raise_once(ui.ctx(), id);
        // Closed by its title bar: put away, as Cancel does.
        let closing = ui.input(|i| i.viewport().close_requested());
        d.refresh_people(session, acts);
        let margin = Margin::same(crate::sizes::GAP_L as i8);
        let mut own = Vec::new();
        let shown = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.surface).inner_margin(margin))
            .show(ui, |ui| dialogs::show_in_window(ui, &mut d, session, &mut st.pictures, &t, &mut own));
        // What its form asks is done to it, not to a dialog the main window has meanwhile.
        acts.extend(own.into_iter().map(|a| Action::ForItem(Box::new(a))));
        if shown.inner && !closing && st.item.is_none() {
            st.item = Some(d);
        }
    }
}

impl UiState {
    /// The form an action from it is for: in an item's window of its own, else the dialog.
    pub(crate) fn form_mut(&mut self) -> Option<&mut Dialog> {
        if self.item.is_some() { self.item.as_mut() } else { self.dialog.as_mut() }
    }

    /// That form taken, when `is` says it's the one.
    pub(crate) fn take_form(&mut self, is: impl Fn(&Dialog) -> bool) -> Option<Dialog> {
        if self.item.as_ref().is_some_and(&is) { self.item.take() } else { self.dialog.take_if(|d| is(d)) }
    }
}

/// What the form of item `d` would save, as the item is stored now: `None` for a form of nothing
/// stored (a new one, a person's card); `Some(None)` when it's gone.
fn as_stored(d: &Dialog, s: &Session) -> Option<Option<String>> {
    use crate::pim_dialogs::{ContactForm, EventForm, TaskForm};
    let form = match d {
        Dialog::Event(f) => {
            let (uid, at) = (f.uid.as_deref()?, f.occurrence.unwrap_or(0));
            let copy = Some(f.account.as_str()).filter(|a| !a.is_empty());
            let now = if f.this_occurrence { EventForm::open_occurrence(s, copy, uid, at) } else { EventForm::open(s, copy, uid, at) };
            now.map(|f| f.params())
        }
        Dialog::Task(f) => TaskForm::open(s, f.uid.as_deref()?).map(|f| f.params()),
        Dialog::Contact(f) => s.find_person(f.uid.as_deref()?).map(|p| ContactForm::edit(p.card).params()),
        _ => return None,
    };
    Some(form.map(|v| v.to_string()))
}

/// The size an item's window first opens at: a form's width (`sizes::DIALOG_L`) and its margins,
/// and room for an event's rows.
const ITEM_SIZE: [f32; 2] = [640.0, 720.0];
/// An event's, wider: a meeting opens to read with its guests in a column beside its details
/// (issue #429), which they are once the form is `SIDE_BY_SIDE` wide (`pim_dialogs/reading.rs`).
const EVENT_SIZE: [f32; 2] = [880.0, 720.0];

/// The size the window of an item of `kind` first opens at.
fn item_size(kind: &str) -> [f32; 2] {
    if kind == "event" { EVENT_SIZE } else { ITEM_SIZE }
}
/// The least an item's window can be: as wide as its form over the main window, whose rows (a
/// date, a time and All day; a person's parts) don't wrap and were cut at the right in a narrower
/// one; a few rows tall, the rest scrolling.
const ITEM_MIN: [f32; 2] = [crate::sizes::DIALOG_L + 2.0 * crate::sizes::GAP_L, 360.0];

/// The window of the item of `kind` ([`Dialog::window_kind`]): one of each kind is open at once,
/// as one dialog is.
pub(crate) fn item_viewport(kind: &str) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("item-window", kind))
}

/// Which item's window the main window showed last.
fn shown_id() -> egui::Id {
    egui::Id::unique("item-window-shown")
}
