//! Calendar, People, Tasks or Notes in a window of its own beside the mail (issue #577), as
//! Outlook's Open in New Window.
//!
//! The module is drawn as the main window draws it, by the same code: the session and the
//! window's state stand on it for its window's pass ([`MailApp::on_module`]), and are put back as
//! the main window has them after. Each is open once, in its window or in the main one: chosen in
//! the main window while its own is open, that one comes forward (`Session::show_module`). What
//! it asks is done standing on it too ([`Action::InModule`]), and a dialog it opens shows there.

use super::*;
use crate::app::Pane;
use crate::app::ribbon::{RIBBON_H, RIBBON_H_CLASSIC};

/// What a window showing a module has of its own, the main one's or a module's: which of its
/// toolbar's buttons lose their labels first, where its bars and panes were drawn, and the dialog
/// open in it (with the list that one was opened from).
#[derive(Default)]
pub(crate) struct ModuleView {
    icons_from: Option<usize>,
    ribbon_rect: Option<egui::Rect>,
    top_bar_rect: Option<egui::Rect>,
    panes: Vec<(Pane, egui::Rect)>,
    dialog: Option<Dialog>,
    dialog_list: Option<Dialog>,
    dialog_listed: Option<u64>,
}

impl ModuleView {
    /// This view put in place of the one on `st`, which is given back.
    fn put_on(self, st: &mut UiState) -> ModuleView {
        ModuleView {
            icons_from: Some(std::mem::replace(&mut st.ribbon_icons_from, self.icons_from.unwrap_or(usize::MAX))),
            ribbon_rect: std::mem::replace(&mut st.ribbon_rect, self.ribbon_rect),
            top_bar_rect: std::mem::replace(&mut st.top_bar_rect, self.top_bar_rect),
            panes: std::mem::replace(&mut st.panes, self.panes),
            dialog: std::mem::replace(&mut st.dialog, self.dialog),
            dialog_list: std::mem::replace(&mut st.dialog_list, self.dialog_list),
            dialog_listed: std::mem::replace(&mut st.dialog_listed, self.dialog_listed),
        }
    }
}

/// What the main window has that module `on`'s window stands in for.
pub(crate) struct MainWindow {
    on: Module,
    module: Module,
    tab: RibbonTab,
    view: ModuleView,
    dialog_for: Option<u64>,
    dialog_about: Option<mailcraft_engine::WrittenAs>,
    backstage: Option<backstage::Backstage>,
    text_keys: bool,
    text_scrolls: Option<bool>,
}

/// The size a module's window first opens at, and the least it can be.
const MODULE_SIZE: [f32; 2] = [1100.0, 760.0];
const MODULE_MIN: [f32; 2] = [720.0, 420.0];
/// The search box beside its toolbar.
const SEARCH_W: f32 = 240.0;

impl MailApp {
    /// The modules open in windows of their own. Where there are none (inside a page), the main
    /// window shows the last asked for instead.
    pub(crate) fn module_windows(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        if ctx.embed_viewports() || self.session.accounts.is_empty() {
            if let Some(m) = self.session.module_windows.pop() {
                self.session.module_windows.clear();
                self.session.module = m;
                ctx.request_repaint();
            }
            self.module_windows_gone(ctx);
            return;
        }
        let zoom = ctx.zoom_factor();
        for m in self.session.module_windows.clone() {
            let id = module_viewport(m);
            let builder = crate::os_window().with_title(module_title(m)).with_min_inner_size(at_zoom(MODULE_MIN, zoom));
            let builder = placed(ctx, id, builder, MODULE_SIZE, self.ui.places.get(place_of(m)).copied());
            let draw: Draw = std::sync::Arc::new(move |app: &mut MailApp, ui: &mut Ui, acts: &mut Vec<Action>| app.module_pass(ui, m, acts));
            self.own_window(ctx, id, builder, draw, acts);
        }
        self.module_windows_gone(ctx);
        if let Some(m) = self.session.module_raised.take().filter(|m| self.session.module_windows.contains(m)) {
            ctx.send_viewport_cmd_to(module_viewport(m), egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(module_viewport(m), egui::ViewportCommand::Focus);
        }
    }

    /// The windows of modules shown last and closed since: opened again, each is raised afresh.
    fn module_windows_gone(&mut self, ctx: &egui::Context) {
        for m in std::mem::replace(&mut self.ui.modules_shown, self.session.module_windows.clone()) {
            if !self.session.module_windows.contains(&m) {
                forget_open(ctx, module_viewport(m));
            }
        }
        self.dialogs_left();
    }

    /// Module `m`'s window, drawn by itself: its toolbar and search, its side pane and its pane.
    fn module_pass(&mut self, ui: &mut Ui, m: Module, acts: &mut Vec<Action>) {
        if !self.session.module_windows.contains(&m) {
            // Closed since the main window last drew: it stops showing the window.
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            return;
        }
        let closing = ui.input(|i| i.viewport().close_requested());
        self.ui.compact.note_input(ui);
        track_place(&mut self.ui.places, place_of(m), ui);
        raise_once(ui.ctx(), module_viewport(m));
        // A key that runs a command may change what the main window shows (the list, another
        // module, a notice), which isn't drawn for this window's pass.
        let commands = |e: &egui::Event| matches!(e, egui::Event::Key { pressed: true, .. });
        if !ui.ctx().text_edit_focused() && ui.input(|i| i.events.iter().any(commands)) || ui.input(|i| i.modifiers.command) {
            ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
        }
        let mut mine = Vec::new();
        self.on_module(m, |app| {
            app.shortcuts(ui.ctx());
            // A key that shows another part of MailCraft (Ctrl+1) is the main window's to follow.
            if app.session.module == m {
                app.module_panes(ui, m, &mut mine);
                app.module_dialog(ui.ctx(), &mut mine);
            }
        });
        acts.extend(mine.into_iter().map(|a| Action::InModule(m, Box::new(a))));
        if closing {
            acts.push(Action::Run("view.moduleWindow", json!({"name": m, "on": false})));
        }
    }

    /// `f` done standing on module `m`, the main window put back after. Another module shown
    /// meanwhile is shown in the main window, which comes forward.
    pub(crate) fn on_module(&mut self, m: Module, f: impl FnOnce(&mut MailApp)) {
        let st = &mut self.ui;
        let view = st.module_views.remove(&m).unwrap_or_default().put_on(st);
        st.main_window = Some(Box::new(MainWindow {
            on: m,
            module: std::mem::replace(&mut self.session.module, m),
            tab: std::mem::replace(&mut st.tab, RibbonTab::Home),
            view,
            dialog_for: st.dialog_for.take(),
            dialog_about: st.dialog_about.take(),
            backstage: st.backstage.take(),
            text_keys: std::mem::take(&mut st.text_selection.keys),
            text_scrolls: st.text_selection.scrolls.take(),
        }));
        f(self);
        self.main_window_back();
    }

    /// The main window has its own again, after a module's window stood in for it (or panicked
    /// while it did). A dialog opened there stays that window's, each having its own: one didn't
    /// put the other's away, nor Esc in one close it. But a message's, an item's (in a window of
    /// its own), and one that waits for an answer to show are the main window's to open.
    pub(crate) fn main_window_back(&mut self) {
        let Some(main) = self.ui.main_window.take() else { return };
        let MainWindow { on, module, tab, view, dialog_for, dialog_about, backstage, text_keys, text_scrolls } = *main;
        let st = &mut self.ui;
        let mut its = view.put_on(st);
        let (its_for, its_about) = (std::mem::replace(&mut st.dialog_for, dialog_for), std::mem::replace(&mut st.dialog_about, dialog_about));
        st.tab = tab;
        (st.text_selection.keys, st.text_selection.scrolls) = (text_keys, text_scrolls);
        if self.session.module == on {
            self.session.module = module;
            // (A page of File asked for there opens in the main window.)
            if st.backstage.is_some() {
                st.focus_main = true;
            } else {
                st.backstage = backstage;
            }
        } else {
            st.focus_main = true;
        }
        let mains = |d: &Dialog| d.for_compose() || d.about_closing() || d.window_kind().is_some() || matches!(d, Dialog::Directory(_));
        if let Some(d) = its.dialog.take_if(|d| mains(d)) {
            if st.dialog.is_none() {
                st.focus_main |= d.window_kind().is_none();
                (st.dialog, st.dialog_for, st.dialog_about) = (Some(d), its_for, its_about);
            } else {
                self.session.notice(tl!("Finish or close the dialog open in the main window first."), false);
            }
        }
        self.ui.module_views.insert(on, its);
    }

    /// The dialogs of modules' windows closed since: the main window's, once it has none.
    fn dialogs_left(&mut self) {
        let open = &self.session.module_windows;
        if self.ui.dialog.is_none()
            && let Some(v) = self.ui.module_views.iter_mut().find(|(m, v)| !open.contains(m) && v.dialog.is_some()).map(|(_, v)| v)
        {
            (self.ui.dialog, self.ui.dialog_list) = (v.dialog.take(), v.dialog_list.take());
        }
    }

    /// What the window of module `m` asked, done there ([`Action::InModule`]): a dialog it opened
    /// shows in that window.
    pub(crate) fn act_in_module(&mut self, m: Module, a: Action) {
        // Closing it, and opening or raising another, are said of the windows, not done in one.
        if matches!(a, Action::Run("view.moduleWindow", _)) {
            return self.act(a);
        }
        self.on_module(m, |app| {
            app.act(a);
            app.list_again();
        });
    }

    fn module_dialog(&mut self, ctx: &egui::Context, acts: &mut Vec<Action>) {
        self.refresh_dialog(ctx);
        let Some(mut d) = self.ui.dialog.take() else { return };
        let t = self.ui.tokens;
        d.refresh_people(&mut self.session, acts);
        let keep = dialogs::show(ctx, &mut d, &self.session, &mut self.ui.pictures, &t, acts);
        if self.ui.dialog.is_none() {
            self.ui.dialog = if keep { Some(d) } else { d.returns_to() };
        }
    }

    fn module_panes(&mut self, ui: &mut Ui, m: Module, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let bar = egui::Panel::top(egui::Id::unique(("module-bar", m as u8)))
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin { left: 8, right: 8, top: 4, bottom: 6 }))
            .show(ui, |ui| {
                // Its toolbar, then the search box at the end, each in a place of its own.
                let height = if self.session.prefs.classic_ribbon { RIBBON_H_CLASSIC } else { RIBBON_H };
                let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), height + 6.0), Sense::hover());
                let at = crate::bidi::Mirror::new(row);
                let split = row.right() - SEARCH_W - 16.0;
                let tools = at.rect(egui::Rect::from_min_max(row.min, egui::pos2(split - crate::sizes::GAP_S, row.bottom())));
                let search = at.rect(egui::Rect::from_min_max(egui::pos2(split, row.top()), row.max));
                ui.scope_builder(egui::UiBuilder::new().max_rect(tools), |ui| self.ribbon_bar(ui, acts));
                let middle = egui::UiBuilder::new().max_rect(search).layout(crate::bidi::row_from_end(Align::Center));
                ui.scope_builder(middle, |ui| self.top_search(ui, SEARCH_W, acts));
            });
        let rtl = i18n::current().rtl();
        let id = egui::Id::unique(("module-nav", m as u8));
        let side = if rtl { egui::Panel::right(id) } else { egui::Panel::left(id) };
        let nav = side
            .resizable(true)
            .default_size(260.0)
            .size_range(170.0..=380.0)
            .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(12, 8)))
            .show(ui, |ui| crate::app::frame::module_nav(&self.session, &mut self.ui, ui, m, acts));
        let main = egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
            if let Some(show) = crate::app::frame::module_pane(m) {
                show(&self.session, &mut self.ui, ui, acts);
            }
        });
        self.ui.top_bar_rect = Some(bar.response.rect);
        self.ui.panes = vec![(Pane::Folders, nav.response.rect), (Pane::Reading, main.response.rect)];
    }
}

/// Whether module `m` can be opened in a window of its own here.
pub(crate) fn has_module_window(ctx: &egui::Context, m: Module) -> bool {
    m != Module::Mail && !ctx.embed_viewports()
}

fn module_title(m: Module) -> String {
    window_title(tl!(match m {
        Module::Mail => "Mail",
        Module::Calendar => "Calendar",
        Module::People => "People",
        Module::Tasks => "Tasks",
        Module::Notes => "Notes",
    }))
}

/// Where the window of module `m` was is kept under this name.
fn place_of(m: Module) -> &'static str {
    match m {
        Module::Mail => "mail-window",
        Module::Calendar => "calendar-window",
        Module::People => "people-window",
        Module::Tasks => "tasks-window",
        Module::Notes => "notes-window",
    }
}

pub(crate) fn module_viewport(m: Module) -> egui::ViewportId {
    egui::ViewportId::from_hash_of(("module-window", m as u8))
}
