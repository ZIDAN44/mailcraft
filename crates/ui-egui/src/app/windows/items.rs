//! An item opened, an event, a task, a contact or a person, in a window of its own (issue #370),
//! as a message is: moved anywhere on the screen and sized as the user likes, where the last one
//! of its kind was, at the size it was.
//!
//! Its form is the dialog the window state holds ([`UiState::dialog`]), so the main window waits
//! behind it, as it does behind a dialog: what's done there (another form, a dialog of its own)
//! would put away the form half filled in. A click there brings the form's window forward. Inside
//! a page (the browser) and where the system draws one window only, the form is a dialog.

use super::*;

impl MailApp {
    /// The kind of window of its own dialog `d` is shown in here ([`Dialog::window_kind`]), if
    /// it's one: where there are windows of their own.
    pub(crate) fn item_window_kind(ctx: &egui::Context, d: &Dialog) -> Option<&'static str> {
        d.window_kind().filter(|_| !ctx.embed_viewports())
    }

    /// The window of the item being filled in, of `kind`, and the main window waiting behind it.
    pub(crate) fn item_window(&mut self, ctx: &egui::Context, kind: &'static str, title: String, acts: &mut Vec<Action>) {
        let id = item_viewport(kind);
        let zoom = ctx.zoom_factor();
        let builder =
            crate::os_window().with_title(window_title(title)).with_inner_size(at_zoom(ITEM_SIZE, zoom)).with_min_inner_size(at_zoom(ITEM_MIN, zoom));
        let builder = match self.ui.places.get(kind) {
            Some(p) if opening(ctx, id) => p.apply(builder, zoom),
            _ => builder,
        };
        let draw: Draw = std::sync::Arc::new(move |app: &mut MailApp, ui: &mut Ui, acts: &mut Vec<Action>| app.item_pass(ui, kind, acts));
        self.own_window(ctx, id, builder, draw, acts);
        // The main window waits, dimmed as behind a dialog; a click on it brings the form forward
        // (a person's card, which a click beside puts away, goes).
        let waiting = egui::Modal::new(egui::Id::unique(("item-window-waits", kind))).frame(egui::Frame::NONE).show(ctx, |_| {});
        if waiting.backdrop_response.clicked() {
            if self.ui.dialog.as_ref().is_some_and(Dialog::closes_on_a_click_beside) {
                self.ui.dialog = None;
            } else {
                ctx.send_viewport_cmd_to(id, egui::ViewportCommand::Focus);
            }
        }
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
        let Some(mut d) = self.ui.dialog.take_if(|d| d.window_kind() == Some(kind)) else {
            // Put away since the main window last drew: it stops showing the window.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        };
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
        let shown = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.surface).inner_margin(margin))
            .show(ui, |ui| dialogs::show_in_window(ui, &mut d, session, &mut st.pictures, &t, acts));
        if shown.inner && !closing {
            if st.dialog.is_none() {
                st.dialog = Some(d);
            }
        } else if st.dialog.is_none() {
            st.dialog = d.returns_to();
        }
    }
}

/// The size an item's window first opens at: a form's width (`sizes::DIALOG_L`) and its margins,
/// and room for an event's rows.
const ITEM_SIZE: [f32; 2] = [640.0, 720.0];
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
