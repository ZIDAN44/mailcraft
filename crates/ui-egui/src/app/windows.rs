//! The windows of their own: messages being written, and messages popped out.

use crate::*;

mod items;
mod modules;
mod passes;
mod place;

#[cfg(test)]
pub(crate) use items::item_viewport;
pub(crate) use modules::has_module_window;
#[cfg(test)]
pub(crate) use modules::module_viewport;
pub(crate) use modules::{MainWindow, ModuleView};
pub(crate) use passes::Draw;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use passes::Passes;
#[cfg(not(target_arch = "wasm32"))]
pub use passes::SharedApp;
#[cfg(test)]
pub(crate) use place::work_area;
pub use place::{Monitors, WindowPlace, after_open, set_monitors};
pub(crate) use place::{at_zoom, forget_open, opening, placed, title_bars_in, track_place};

impl MailApp {
    /// Make message `id` the one acted on, with its editor (selection, undo) at hand.
    pub(crate) fn use_compose(&mut self, id: u64) -> bool {
        if !self.session.activate_compose(id) {
            return false;
        }
        use_editor(&mut self.ui, id);
        true
    }

    /// The message written in the main window, if any, made the one acted on (another's window
    /// may have taken over last frame); editors of messages gone are dropped.
    pub(crate) fn settle_composes(&mut self, ctx: &egui::Context) {
        let live: std::collections::HashSet<u64> = self.session.all_composes().map(|c| c.id).collect();
        self.ui.editors.retain(|id, _| live.contains(id));
        self.ui.compose_shown.retain(|id| live.contains(id));
        if self.ui.dialog_for.is_some_and(|id| !live.contains(&id)) {
            self.ui.dialog_for = None;
        }
        let inline = self.session.all_composes().find(|c| compose_inline(c, ctx)).map(|c| c.id);
        if let Some(id) = inline {
            self.use_compose(id);
        }
    }

    /// Each message being written in a window of its own (new mail, popped out, or set aside
    /// when another was started), as Outlook keeps every one open. Closing one keeps it in Drafts.
    pub(crate) fn compose_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        let ids: Vec<u64> = self.session.all_composes().filter(|c| !compose_inline(c, ctx)).map(|c| c.id).collect();
        // A window opening goes a step down and right of those already open.
        let open = ids.len().saturating_sub(1);
        for id in ids {
            self.compose_window(ctx, id, open, acts);
        }
    }
    /// Messages dragged from the list over a message being written in a window of its own (issue
    /// #270): the drag says it attaches them, and let go there they're attached and that window
    /// comes forward. Taken before the panes are drawn, so a folder under that window (the main
    /// window's) doesn't take them too.
    pub(crate) fn messages_onto_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if !reading::dragged::dragging(ctx) {
            return;
        }
        let windows: Vec<(u64, egui::ViewportId)> =
            self.session.all_composes().filter(|c| !compose_inline(c, ctx)).map(|c| (c.id, compose_viewport(c.id))).collect();
        if windows.is_empty() {
            return;
        }
        let now = reading::dragged::pointer_on_screen(ctx, self.services.pointer_on_screen());
        let at = reading::dragged::last_place(ctx, now);
        let Some((id, viewport)) = at.and_then(|at| reading::dragged::window_under(ctx, &windows, at)) else { return };
        reading::dragged::note_over(ctx);
        if ctx.input(|i| i.pointer.any_released()) {
            egui::DragAndDrop::clear_payload(ctx);
            acts.push(Action::ForCompose(id, Box::new(Action::Run("compose.attachMessages", json!({})))));
            ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Focus);
        }
    }

    /// The window of message `mine`, opening `n` steps down and right of the last place (as many
    /// as are open already).
    pub(crate) fn compose_window(&mut self, ctx: &egui::Context, mine: u64, n: usize, acts: &mut Vec<Action>) {
        let Some(builder) = self.compose_builder(ctx, mine, n) else { return };
        let draw: Draw = std::sync::Arc::new(move |app: &mut MailApp, ui: &mut Ui, acts: &mut Vec<Action>| app.compose_pass(ui, mine, acts));
        self.own_window(ctx, compose_viewport(mine), builder, draw, acts);
    }

    /// How the window of message `mine` opens.
    pub(crate) fn compose_builder(&self, ctx: &egui::Context, mine: u64, n: usize) -> Option<egui::ViewportBuilder> {
        let c = self.session.all_composes().find(|c| c.id == mine)?;
        let id = compose_viewport(mine);
        let zoom = ctx.zoom_factor();
        let builder = crate::os_window().with_title(compose_title(c)).with_min_inner_size(at_zoom([520.0, 420.0], zoom));
        // Where the last one was, and its size; each further one a step down and right.
        let step = 28.0 * (n % 8) as f32;
        let place = self.ui.places.get("compose").map(|p| WindowPlace { x: p.x + step, y: p.y + step, ..*p });
        // An AI agent's opens without taking the keyboard from what the user is typing in.
        let builder = if opening(ctx, id) && self.session.agents_began(mine) { builder.with_active(false) } else { builder };
        Some(placed(ctx, id, builder, [900.0, 720.0], place))
    }

    /// The window of message `mine`: drawn with it made the one acted on, its actions done to it.
    fn compose_pass(&mut self, ui: &mut Ui, mine: u64, acts: &mut Vec<Action>) {
        let id = compose_viewport(mine);
        if !self.use_compose(mine) {
            // Gone since the main window last drew (sent, closed): it stops showing the window.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        let Some(c) = self.session.compose.as_ref() else { return };
        super::close_on_cmd_w(ui.ctx());
        // Drawn by itself, its title follows the subject as it's typed (the main window's pass,
        // which titles it as it opens, isn't run for a key typed here).
        let title = compose_title(c);
        if ui.ctx().viewport_id() == id {
            let shown = egui::Id::unique(("compose-window-title", mine));
            if ui.ctx().data(|d| d.get_temp::<String>(shown)).is_some_and(|was| was != title) {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            }
            ui.ctx().data_mut(|d| d.insert_temp(shown, title));
        }
        let t = self.ui.tokens;
        let (session, st, services) = (&mut self.session, &mut self.ui, &mut self.services);
        track_place(&mut st.places, "compose", ui);
        // Started from another app: in front. One set aside when another was started stays
        // behind the one being written.
        if st.compose_to_front == Some(mine) {
            raise_once(ui.ctx(), id);
        }
        let mut mine_acts: Vec<Action> = Vec::new();
        let requested = ui.input(|i| i.viewport().close_requested());
        for p in super::dropped::pasted_files(ui.ctx(), services.as_mut(), session) {
            mine_acts.push(Action::Run("compose.attach", json!({"path": p.to_string_lossy()})));
        }
        // Esc there closes it as its title bar's close does (issue #377).
        let escaped = egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t.surface))
            .show(ui, |ui| reading::compose_window(session, st, ui, &mut mine_acts))
            .inner;
        reading::dragged::label_in_window(ui.ctx());
        let mut closing = requested || escaped;
        let mut ask_to_save = false;
        // Something written: ask first, as Outlook does.
        if closing && session.compose_written() {
            if requested {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            (closing, ask_to_save) = (false, true);
        }
        if ask_to_save {
            self.open_over(Dialog::SaveChanges, mine);
        }
        self.dialog_in_window_of(ui.ctx(), mine, &mut mine_acts);
        if closing {
            forget_open(ui.ctx(), id);
            mine_acts.push(Action::Run("compose.close", json!({"save": false})));
        }
        acts.extend(mine_acts.into_iter().map(|a| Action::ForCompose(mine, Box::new(a))));
    }
    /// Show only one message, as its own window does (`key` from [`MessageKey::to_id`]).
    pub fn show_message_page(&mut self, key: &str) {
        let Some(k) = MessageKey::from_id(key) else { return };
        if self.session.run("message.popOut", &json!({"key": key})).is_ok() {
            self.ui.page_message = Some(k);
        }
    }

    /// A message's own window: its toolbar and the message; a reply written here; closed when done.
    pub(crate) fn message_page(&mut self, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        if self.session.compose.is_some() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
                reading::show(&mut self.session, &mut self.ui, ui, acts);
            });
            return;
        }
        let Some(w) = self.session.windows.iter().find(|w| &w.key == key).cloned() else {
            // Done with: the window goes (a browser may refuse; then this says so).
            self.services.close_page();
            egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
                ui.centered_and_justified(|ui| ui.label(RichText::new(tl!("You can close this window.")).color(t.dim)));
            });
            return;
        };
        let subject =
            w.parsed.as_ref().map(|p| p.subject.clone()).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| tl!("(no subject)").to_string());
        let title = window_title(tf!("{subject} – Message", subject = subject));
        if title != self.ui.title_shown {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.ui.title_shown = title;
        }
        window_keys(ui, &self.session, key, acts);
        egui::Panel::top("message-page-bar")
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(8, 6)).stroke(egui::Stroke::new(1.0, t.border)))
            .show(ui, |ui| window_toolbar(ui, &self.session, &self.ui, key, acts));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
            reading::window(&mut self.session, &mut self.ui, ui, w, acts);
        });
    }

    /// Messages opened in windows of their own (double-click), each a native window with the
    /// message's own toolbar; in the browser, each in a browser window of its own.
    pub(crate) fn message_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if self.ui.page_message.is_none() {
            // An opened file isn't handed to a page of its own, which couldn't find it again.
            let handed: Vec<MessageKey> =
                self.session.windows.iter().map(|w| w.key.clone()).filter(|k| self.session.opened_file_name(k).is_none()).collect();
            for key in handed {
                if self.services.open_message_window(&key.to_id()) {
                    self.session.close_window(&key);
                }
            }
        }
        self.follow_rekeyed();
        self.session.list_windows_folders();
        let shown: Vec<(MessageKey, String)> = self.session.windows.iter().map(|w| (w.key.clone(), message_title(w))).collect();
        // Windows gone on to another message ([`MailApp::step_window`]) and closed since.
        self.ui.window_of.retain(|k, _| shown.iter().any(|(s, _)| s.to_id() == *k));
        // A message opened again whose own window went on to another: a window of its own, not
        // that one drawn twice.
        for (k, _) in &shown {
            let own = egui::ViewportId::from_hash_of(("message-window", k.to_id()));
            if !self.ui.window_of.contains_key(&k.to_id()) && self.ui.window_of.values().any(|v| *v == own) {
                // As many tries as there can be windows (eight), and more: one is always free.
                let free = (1..=16u32)
                    .map(|n| egui::ViewportId::from_hash_of(("message-window", k.to_id(), n)))
                    .find(|id| !self.ui.window_of.values().any(|v| v == id));
                if let Some(id) = free {
                    self.ui.window_of.insert(k.to_id(), id);
                }
            }
        }
        // A window closed from its toolbar (Reply, Delete), or by going on to a message open in
        // it, opens afresh: where the last was, and as big. Only its title bar's close forgot it.
        let now: Vec<egui::ViewportId> = shown.iter().map(|(k, _)| message_viewport(&self.ui.window_of, k)).collect();
        for gone in self.ui.message_windows_shown.iter().filter(|v| !now.contains(v)) {
            forget_open(ctx, *gone);
        }
        self.ui.message_windows_shown = now;
        for (key, title) in shown {
            let id = message_viewport(&self.ui.window_of, &key);
            let zoom = ctx.zoom_factor();
            let builder = crate::os_window().with_title(title).with_min_inner_size(at_zoom([480.0, 360.0], zoom));
            // Where the last one was, and its size.
            let builder = placed(ctx, id, builder, [940.0, 740.0], self.ui.places.get("message").copied());
            let draw: Draw = std::sync::Arc::new(move |app: &mut MailApp, ui: &mut Ui, acts: &mut Vec<Action>| app.message_pass(ui, &key, acts));
            self.own_window(ctx, id, builder, draw, acts);
        }
    }

    /// The window of message `key`, opened in a window of its own.
    fn message_pass(&mut self, ui: &mut Ui, key: &MessageKey, acts: &mut Vec<Action>) {
        let Some(w) = self.session.windows.iter().find(|w| &w.key == key).cloned() else {
            // Closed since the main window last drew: it stops showing the window.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        };
        let id = message_viewport(&self.ui.window_of, key);
        let t = self.ui.tokens;
        super::close_on_cmd_w(ui.ctx());
        let (session, st) = (&mut self.session, &mut self.ui);
        window_keys(ui, session, key, acts);
        // Reading here is the user being back, as much as in the main window.
        st.compact.note_input(ui);
        raise_once(ui.ctx(), id);
        track_place(&mut st.places, "message", ui);
        let shown = acts.len();
        // Escape in the subject being changed leaves the subject as it was, not the window.
        let typing = crate::reading::subject_box_holds(ui.ctx(), true, key);
        let closing = ui.input(|i| i.viewport().close_requested() || (i.key_pressed(Key::Escape) && !typing));
        egui::Panel::top(egui::Id::unique(("message-window-bar", key.to_id())))
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(8, 6)).stroke(egui::Stroke::new(1.0, t.border)))
            .show(ui, |ui| window_toolbar(ui, session, st, key, acts));
        // An opened file is in no cache: its pictures come out of what was read of it.
        if let Some(raw) = session.opened_file_source(key) {
            st.pictures.keep_source(key, raw);
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
            reading::window(session, st, ui, w, acts);
        });
        let leave = acts.iter().skip(shown).any(|a| matches!(a, Action::Run("message.closeWindow", _)));
        if closing && !leave {
            forget_open(ui.ctx(), id);
            acts.push(Action::Run("message.closeWindow", json!({"key": key.to_id()})));
        }
    }
}

/// The window of message `id`, being written in a window of its own.
pub(crate) fn compose_viewport(id: u64) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("compose-window", id))
}

/// The window of message `key`, opened in a window of its own.
pub(crate) fn message_viewport(window_of: &HashMap<String, egui::ViewportId>, key: &MessageKey) -> egui::ViewportId {
    let id = key.to_id();
    window_of.get(&id).copied().unwrap_or_else(|| egui::ViewportId::from_hash_of(("message-window", id)))
}

impl MailApp {
    /// Do `a` to the message of window `key`, wherever the main window is, which stays there
    /// ([`Session::stand_in`]).
    ///
    /// [`Session::stand_in`]: mailcraft_engine::Session::stand_in
    pub(crate) fn act_in_window(&mut self, key: &MessageKey, a: Action) {
        let open = self.session.reading.iter().chain(&self.session.windows).any(|r| r.key == *key);
        // A dialog the window opened can outlast it, and still has its message to move or delete.
        if open || matches!(a, Action::Run(..)) {
            self.session.stand_in(key);
            self.act(a);
            self.session.stand_back();
        }
    }

    /// Command `id` from the dialog opened on the invitation in message `key`: on that message,
    /// whatever the main window has gone on to since (found in GHSA-j6hp-9m89-5m2c's thirtieth
    /// review: there was "no meeting", or the calendar's older version of it was passed on).
    pub(crate) fn submit_for_invitation(&mut self, key: &MessageKey, id: &'static str, p: Value) {
        if self.session.reading.as_ref().is_some_and(|r| r.key == *key) {
            return self.act(Action::Submit(id, p));
        }
        self.session.stand_in(key);
        self.session.read_stood_in();
        self.act(Action::Submit(id, p));
        self.session.stand_back();
    }

    /// What's kept by message, where a message's key changed (the server replaced it by a copy,
    /// as its subject changed, issue #392; a row of the Outbox went): its window stays the same
    /// window, as a window gone on to another message does, and the dialog open on it stays on
    /// it. Before either is drawn, whichever is first.
    pub(crate) fn follow_rekeyed(&mut self) {
        for moved in self.session.take_replaced() {
            let windows: Vec<(String, egui::ViewportId)> = moved
                .iter()
                .filter_map(|(from, to)| {
                    let id = self.ui.window_of.remove(&from.to_id()).or_else(|| {
                        let own = egui::ViewportId::from_hash_of(("message-window", from.to_id()));
                        self.ui.message_windows_shown.contains(&own).then_some(own)
                    })?;
                    Some((to.as_ref()?.to_id(), id))
                })
                .collect();
            self.ui.window_of.extend(windows);
            let moved: HashMap<MessageKey, Option<MessageKey>> = moved.into_iter().collect();
            if let Some(d) = self.ui.dialog.as_mut()
                && !d.follows(&moved)
            {
                self.ui.dialog = None;
                self.session.notice(tl!("The messages you chose aren't in the list any more."), true);
            }
        }
    }

    /// The window of message `key` goes on `by` messages in the list (issue #391), staying the
    /// same window: where it is, as big, its title the new message's.
    pub(crate) fn step_window(&mut self, key: &MessageKey, by: i64) {
        let id = message_viewport(&self.ui.window_of, key);
        let Some(to) = self.answer(if by < 0 { "message.windowPrevious" } else { "message.windowNext" }, json!({"key": key.to_id()})) else { return };
        let Some(to) = to["key"].as_str().and_then(MessageKey::from_id) else { return };
        self.ui.window_of.remove(&key.to_id());
        self.ui.window_of.insert(to.to_id(), id);
        if self.ui.page_message.as_ref() == Some(key) {
            self.ui.page_message = Some(to);
        }
    }
}

/// The keys of a message's window. Ctrl+. and Ctrl+,: the next message in the list, or the one
/// before (issue #391), as Outlook's message window has them; with none there (the list's end, an
/// opened file's window), nothing happens, as its arrow is dimmed. Ctrl+Z: Undo.
fn window_keys(ui: &Ui, s: &Session, key: &MessageKey, acts: &mut Vec<Action>) {
    let command = egui::Modifiers::COMMAND;
    // Ctrl+Z (Cmd+Z) undoes here as in the main window (a subject changed here, issue #392); in
    // a text box it's the box's.
    if !ui.ctx().text_edit_focused() && !s.undo.is_empty() && ui.input_mut(|i| i.consume_key(command, Key::Z)) {
        acts.push(Action::Run("edit.undo", json!({})));
    }
    // In a text box (the subject being changed) they're the box's: the window stayed on the
    // message, the box left behind.
    if ui.ctx().text_edit_focused() {
        return;
    }
    let (next, previous) = ui.input_mut(|i| (i.consume_key(command, Key::Period), i.consume_key(command, Key::Comma)));
    let by = if next {
        1
    } else if previous {
        -1
    } else {
        return;
    };
    if s.window_neighbour(key, by).is_some() {
        acts.push(Action::StepWindow(key.clone(), by));
    }
}

/// The title of a message being written in a window of its own: its subject, or Untitled.
fn compose_title(c: &mailcraft_engine::Compose) -> String {
    let subject = if c.subject.trim().is_empty() { tl!("Untitled").to_string() } else { c.subject.trim().to_string() };
    window_title(tf!("{subject} – Message", subject = subject))
}

/// A window's title as every system takes it: without NUL, which winit's X11 window passes on as
/// a C string and panicked on (as WordCraft found, eb7d54c5). A subject can hold one: a message's
/// `=?utf-8?q?a=00b?=`, or one pasted.
pub(crate) fn window_title(text: impl AsRef<str>) -> String {
    text.as_ref().replace('\0', "")
}

/// The title of a message opened in a window of its own: its subject, or that it has none.
fn message_title(w: &mailcraft_engine::Reading) -> String {
    let subject = w.parsed.as_ref().map(|p| p.subject.clone()).filter(|s| !s.trim().is_empty()).unwrap_or_else(|| tl!("(no subject)").to_string());
    window_title(tf!("{subject} – Message", subject = subject))
}
/// How far a window just opened has come to the front ([`raise_once`]).
#[derive(Clone, Copy)]
struct Raised {
    /// Its frames so far, counted to two.
    frames: u8,
    /// When it opened (egui's input time).
    opened: f64,
    /// Done with: brought forward again, or something done in the main window.
    settled: bool,
}

/// How long after a window opens the main window taking the focus from it is the system's doing,
/// not the user's.
const RAISE_FOR: f64 = 2.0;

/// A message window just opened comes to the front when it's on screen (its second frame), and
/// once more if the main window takes the focus from it in its first [`RAISE_FOR`] seconds with
/// nothing clicked or typed there. The window of a mail file handed to a running MailCraft opened
/// behind the main window, which that launch had just brought forward; so did one for a file
/// MailCraft was started with: on X11 (Openbox), the main window, shown once it has drawn, took
/// the focus 40 ms after the message window had it.
fn raise_once(ctx: &egui::Context, viewport: egui::ViewportId) {
    let id = egui::Id::unique(("raised", viewport));
    let now = ctx.input(|i| i.time);
    let mut r = ctx.data(|d| d.get_temp::<Raised>(id)).unwrap_or(Raised { frames: 0, opened: now, settled: false });
    if r.frames == 1 {
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    } else if r.frames > 1 && !r.settled {
        let acted = ctx.input_for(egui::ViewportId::ROOT, |i| {
            i.events.iter().any(|e| matches!(e, egui::Event::Key { .. } | egui::Event::PointerButton { .. } | egui::Event::Text(_)))
        });
        let taken =
            ctx.input_for(egui::ViewportId::ROOT, |i| i.viewport().focused == Some(true)) && ctx.input(|i| i.viewport().focused != Some(true));
        if acted || now - r.opened > RAISE_FOR {
            r.settled = true;
        } else if taken {
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            r.settled = true;
        }
    }
    r.frames = r.frames.saturating_add(1).min(2);
    ctx.data_mut(|d| d.insert_temp(id, r));
}

/// The toolbar of a message window. Replying and forwarding open a window of their own, this one
/// staying unless it's chosen to close; Delete and Archive close it.
pub(crate) fn window_toolbar(ui: &mut Ui, s: &Session, st: &UiState, key: &MessageKey, acts: &mut Vec<Action>) {
    if s.opened_file_name(key).is_some() {
        opened_file_toolbar(ui, s, st, key, acts);
        return;
    }
    widgets::fitted_toolbar(ui, egui::Id::unique(("message-toolbar-fit", ui.ctx().viewport_id())), |ui| toolbar_row(ui, s, st, key, acts));
}

/// The row of a message window's toolbar (what [`window_toolbar`] fits to the window).
fn toolbar_row(ui: &mut Ui, s: &Session, st: &UiState, key: &MessageKey, acts: &mut Vec<Action>) {
    let t = &st.tokens;
    let close = || Action::Run("message.closeWindow", json!({"key": key.to_id()}));
    // Each is done to this window's message, and the main window stays as it is: opened there
    // first, one it couldn't open left the command to the message selected there.
    let here = |a: Action| Action::InWindow(key.clone(), Box::new(a));
    let (flagged, unread) = s.known_summary(key).map_or((false, false), |m| (m.flags.flagged, !m.flags.seen));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        // Issue #461: the answer is written in a window of its own, as Outlook's message window
        // does, the main window left as it was (it opened the message, and wrote the answer in
        // the list's place with the reading pane off). This one stays, to read while answering,
        // unless chosen otherwise in the options, as Outlook's.
        // An item of a news feed (issue #543) has nobody to answer: its page on the web instead.
        if s.is_feed_item(key) && feeds::has_page(ui.ctx(), s, key) && widgets::tool_button(ui, Icon::Globe, "Open web page", t, true).clicked() {
            acts.push(here(feeds::open_page()));
        }
        for (id, icon, label) in [
            ("message.reply", Icon::Reply, "Reply"),
            ("message.replyAll", Icon::ReplyAll, "Reply all"),
            ("message.forward", Icon::Forward, "Forward"),
        ] {
            if !feeds::for_message(s, id, key) {
                continue;
            }
            if widgets::tool_button(ui, icon, label, t, true).clicked() {
                let answer = Action::Run(id, json!({"key": key.to_id()}));
                acts.push(if s.prefs.reply_closes_window { Action::InTurn(vec![answer, close()]) } else { answer });
            }
        }
        widgets::group_sep(ui, t);
        for (id, icon, label) in [("mail.delete", Icon::Delete, "Delete"), ("mail.archive", Icon::Archive, "Archive")] {
            if !feeds::for_message(s, id, key) {
                continue;
            }
            if widgets::tool_button(ui, icon, label, t, true).clicked() {
                // The window closes once the message is gone.
                // (The keys held are this window's, not the main one's.)
                let a = Action::Run(id, json!({}));
                acts.push(here(if ui.input(|i| i.modifiers.shift_only()) { a.with_shift() } else { a }));
            }
        }
        if widgets::tool_button(ui, Icon::Move, "Move to", t, true).clicked() {
            acts.push(here(Action::Dialog(Dialog::move_to())));
            acts.push(Action::FocusMain);
        }
        widgets::group_sep(ui, t);
        let (ricon, rlabel) = if unread { (Icon::Read, "Mark read") } else { (Icon::Unread, "Mark unread") };
        if widgets::tool_button(ui, ricon, rlabel, t, true).clicked() {
            acts.push(here(Action::Run(if unread { "mail.markRead" } else { "mail.markUnread" }, json!({}))));
        }
        if widgets::tool_button(ui, Icon::Flag, if flagged { "Unflag" } else { "Flag" }, t, true).clicked() {
            acts.push(here(Action::Run("mail.flag", json!({"on": !flagged}))));
        }
        widgets::group_sep(ui, t);
        if widgets::tool_button(ui, Icon::Print, "Print", t, true).clicked() {
            acts.push(here(Action::Print));
        }
        widgets::group_sep(ui, t);
        // The message before or after this one in the list (issue #391).
        for (by, icon, label) in [(-1, Icon::ChevronUp, "Previous message"), (1, Icon::ChevronDown, "Next message")] {
            if widgets::tool_button(ui, icon, label, t, s.window_neighbour(key, by).is_some()).clicked() {
                acts.push(Action::StepWindow(key.clone(), by));
            }
        }
        more_and_close(ui, s, st, key, acts);
    });
}

/// The end of a message window's toolbar: More, as the reading pane's ⋯ (what's done to this
/// message alone, staying open), and Close where the window has no title bar to close it from
/// (drawn inside the page, the browser's).
fn more_and_close(ui: &mut Ui, s: &Session, st: &UiState, key: &MessageKey, acts: &mut Vec<Action>) {
    let t = &st.tokens;
    let here = |a: Action| Action::InWindow(key.clone(), Box::new(a));
    let more = widgets::more_pill(ui, "More actions", t);
    crate::menus::drop_down(&more).show(|ui| {
        // Issue #323: as the reading pane's ⋯ has it, the message as it prints (this window's,
        // an opened file's too: [`Action::InWindow`]).
        if ui.button(tl!("Print preview")).clicked() {
            acts.push(here(Action::PrintPreview));
            ui.close();
        }
        if ui.button(tl!("View message source")).clicked() {
            acts.push(Action::Run("message.source", json!({"key": key.to_id()})));
            ui.close();
        }
        if let Some(p) = s.windows.iter().find(|w| &w.key == key).and_then(|w| w.parsed.as_ref()) {
            reading::plain_text_check(s, st, ui, key, p, acts);
        }
    });
    if ui.ctx().embed_viewports() {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if widgets::tool_button(ui, Icon::Close, "Close", t, true).clicked() {
                acts.push(Action::Run("message.closeWindow", json!({"key": key.to_id()})));
            }
        });
    }
}

/// The toolbar of an opened message file's window (issue #56): what looks at it or keeps a copy
/// of it. It's in no folder and no account, so nothing answers, files or marks it.
fn opened_file_toolbar(ui: &mut Ui, s: &Session, st: &UiState, key: &MessageKey, acts: &mut Vec<Action>) {
    let t = &st.tokens;
    let here = |a: Action| Action::InWindow(key.clone(), Box::new(a));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if widgets::tool_button(ui, Icon::Print, "Print", t, true).on_hover_text(tl!("Print, or open as a PDF to print from the viewer")).clicked() {
            acts.push(here(Action::Print));
        }
        let save = widgets::tool_button(ui, Icon::File, "Save", t, true);
        crate::menus::drop_down(&save).show(|ui| {
            if ui.button(tl!("Save as PDF…")).clicked() {
                acts.push(here(Action::ExportPdf));
                ui.close();
            }
            if ui.button(tl!("Save as email (.eml)…")).clicked() {
                acts.push(here(Action::SaveMessage));
                ui.close();
            }
        });
        more_and_close(ui, s, st, key, acts);
    });
}
