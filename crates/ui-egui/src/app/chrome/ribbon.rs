//! The ribbon: its tabs and their buttons.

use crate::*;

mod mail_tabs;
mod modules;
mod toolbar;

pub(crate) use toolbar::{customize_menu, icon as toolbar_icon};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RibbonTab {
    #[default]
    Home,
    SendReceive,
    View,
    /// While searching, as Outlook's Search tab: the scope, terms to narrow it, Close Search.
    Search,
}

impl MailApp {
    /// The ribbon's tabs: File, Home, Send / Receive, View, and Search while searching. They sit
    /// on the top bar beside the search box (issue #22), one row where there were two, the
    /// bar's and the tabs'.
    pub(crate) fn ribbon_tabs(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let s = &self.session;
        // The Search tab goes when the search does (and the box isn't being typed in, nor the
        // pointer on its way from the box to the tab's buttons).
        let pointer = ui.ctx().pointer_latest_pos();
        let under = |r: Option<egui::Rect>| r.zip(pointer).is_some_and(|(r, p)| r.contains(p));
        let near = under(self.ui.ribbon_rect) || under(self.ui.top_bar_rect);
        if self.ui.tab == RibbonTab::Search && s.search.is_none() && !self.ui.search_focused && !near {
            self.ui.tab = RibbonTab::Home;
        }
        let searching = self.ui.tab == RibbonTab::Search || s.search.is_some();
        ui.spacing_mut().item_spacing.x = 0.0;
        // Alt pressed: each tab's key tip under it (`keytips`).
        let tips = self.ui.keytips.prefix() == Some("");
        // The ribbon hidden: no tab is the one shown until one is clicked, which shows its
        // buttons until a click elsewhere (or on it again); a double click hides or keeps it.
        let hidden = s.prefs.ribbon_hidden;
        let shown = self.ribbon_shown();
        let file = tab_button(ui, &t, tl!("File"), None);
        if let Some(letters) = crate::keytips::table::letters(crate::keytips::table::Top::File).filter(|_| tips) {
            crate::keytips::badge(ui.ctx(), file.rect, letters, true, &t);
        }
        if file.clicked() {
            acts.push(Action::Backstage(backstage::Page::Info));
        }
        let tabs = [(RibbonTab::Home, "Home"), (RibbonTab::SendReceive, "Send / Receive"), (RibbonTab::View, "View"), (RibbonTab::Search, "Search")];
        for (tab, label) in tabs.into_iter().filter(|(tab, _)| *tab != RibbonTab::Search || searching) {
            let on = shown && self.ui.tab == tab;
            let r = tab_button(ui, &t, tl!(label), Some(on));
            if let Some(letters) = crate::keytips::table::tab_letters(tab).filter(|_| tips) {
                crate::keytips::badge(ui.ctx(), r.rect, letters, true, &t);
            }
            if on {
                // The underline glides from the tab left to the one chosen.
                let rect = r.rect;
                let ctx = ui.ctx().clone();
                let left = motion::glide(&ctx, egui::Id::unique("ribbon-tab-left"), rect.left() + 8.0, motion::NORMAL);
                let right = motion::glide(&ctx, egui::Id::unique("ribbon-tab-right"), rect.right() - 8.0, motion::NORMAL);
                let y = rect.bottom() - 2.0;
                ui.painter().line_segment([egui::pos2(left, y), egui::pos2(right, y)], egui::Stroke::new(2.0, tab_colors(&t).0));
            }
            if r.clicked() {
                self.ui.tab = tab;
                self.ui.ribbon_peek = hidden && !on;
            }
            if r.double_clicked() {
                acts.push(Action::Run("view.hideRibbon", json!({})));
            }
        }
        // The Search tab's room kept while it isn't shown (in Mail, where it comes and goes): the
        // search box after the tabs moved under the pointer as it came.
        if !searching && s.module == Module::Mail {
            ui.scope_builder(egui::UiBuilder::new().invisible(), |ui| tab_button(ui, &t, tl!("Search"), Some(false)));
        }
    }

    /// Whether the ribbon's buttons are drawn: always, unless it's hidden and no tab was clicked.
    pub(crate) fn ribbon_shown(&self) -> bool {
        !self.session.prefs.ribbon_hidden || self.ui.ribbon_peek
    }

    /// The ribbon in the room it has, the main window's or a module's own: its last buttons lose
    /// their labels when it's too wide, and a right-click customizes it.
    pub(crate) fn ribbon_bar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        // Too wide for the window: its last buttons lose their labels, as few as it
        // takes (worked out from this frame for the next).
        // One height on every tab: switching tabs doesn't nudge the window below.
        let classic = self.session.prefs.classic_ribbon;
        ui.set_min_height(if classic { RIBBON_H_CLASSIC } else { RIBBON_H });
        let id = widgets::ribbon_fit_id();
        let start = widgets::RibbonFit {
            active: true,
            classic,
            icons_from: self.ui.ribbon_icons_from,
            right: ui.max_rect().left(),
            left: ui.max_rect().right(),
            ..Default::default()
        };
        ui.ctx().data_mut(|d| d.insert_temp(id, start));
        // Under its buttons: where its right-click menu hangs (issue #380), never a
        // place for the keyboard.
        let back = ui.interact(ui.max_rect(), egui::Id::unique("ribbon-back"), Sense::hover());
        // Right to left: its rows from the right (egui runs a row in a layout aligned
        // right from the right), File first.
        let rtl = i18n::current().rtl();
        let room = ui.max_rect();
        ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| crate::keytips::on_ribbon(ui, |ui| self.ribbon(ui, acts)));
        card_under_ribbon(ui, &t, room);
        // A right-click anywhere on it, on a button too (theirs is a click alone):
        // Customize toolbar, as Outlook's, where it was clicked.
        let drawn = ui.min_rect();
        let layer = ui.layer_id();
        let ctx = ui.ctx().clone();
        let menu = egui::Id::unique("ribbon-menu");
        // Where it was, read first: the context can't be asked within its input.
        let at = ctx.input(|i| i.pointer.secondary_clicked().then(|| i.pointer.interact_pos()).flatten());
        if let Some(at) = at.filter(|p| drawn.contains(*p) && ctx.layer_id_at(*p) == Some(layer)) {
            ctx.data_mut(|d| d.insert_temp(menu, at));
            egui::Popup::open_id(&ctx, menu);
        }
        if let Some(at) = ctx.data(|d| d.get_temp::<egui::Pos2>(menu)) {
            crate::menus::drop_down(&back).id(menu).open_memory(None).at_position(at).show(|ui| crate::app::customize_menu(ui, &self.session, acts));
        }
        let fit = ui.ctx().data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<widgets::RibbonFit>(id)));
        self.ui.ribbon_rect = Some(ui.min_rect());
        let from = fit.fit(room, rtl);
        if from != self.ui.ribbon_icons_from.min(fit.count) {
            self.ui.ribbon_icons_from = from;
            ui.ctx().request_repaint();
        }
    }

    /// The hidden ribbon, shown by a click on a tab, goes again with a press anywhere but on it,
    /// the top bar or a menu (its own menus are over it).
    pub(crate) fn ribbon_peek_ends(&mut self, ctx: &egui::Context) {
        if !self.ui.ribbon_peek {
            return;
        }
        let Some(at) = ctx.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten()) else { return };
        let on_bars = [self.ui.ribbon_rect, self.ui.top_bar_rect].into_iter().flatten().any(|r| r.contains(at));
        let in_menu = ctx.layer_id_at(at).is_some_and(|l| l.order != egui::Order::Background);
        if !on_bars && !in_menu {
            self.ui.ribbon_peek = false;
        }
    }

    /// The ribbon's buttons: the tab chosen's, Mail's (`ribbon/mail_tabs.rs`) or the module's
    /// shown (`ribbon/modules.rs`). Send / Receive is the same in every module; Home and View
    /// are each module's own, as Outlook's (issue #142: in Calendar, People, Tasks and Notes the
    /// tabs changed nothing, Home's buttons always shown).
    pub(crate) fn ribbon(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        // The buttons sit on a card with an edge, as Outlook's (issue #8): its place is kept here
        // and drawn under them once they're laid out (`card_under_ribbon`).
        let slot = ui.painter().add(egui::Shape::Noop);
        let top = ui.cursor().top();
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique(RIBBON_CARD), Some((slot, top))));
        ui.add_space(3.0);
        if self.session.module != Module::Mail && self.ui.tab != RibbonTab::SendReceive {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                match (self.session.module, self.ui.tab == RibbonTab::View) {
                    (_, true) => self.ribbon_module_view(ui, acts),
                    (Module::Calendar, _) => self.ribbon_calendar(ui, acts),
                    (Module::Tasks, _) => self.ribbon_tasks(ui, acts),
                    (Module::Notes, _) => self.ribbon_notes(ui, acts),
                    _ => self.ribbon_people(ui, acts),
                }
            });
            return;
        }
        let s = &self.session;
        let ust = &mut self.ui;
        // A narrow window scrolls the ribbon sideways rather than cutting buttons off; each tab
        // keeps its own place (one shared place opened View scrolled as far as Home was, which
        // gridcraft's ribbon found).
        // Right to left it starts scrolled to the right, where the row starts.
        let rtl = i18n::current().rtl();
        // Its bar's line over the buttons' lower edge, as before: room for it made the ribbon taller
        // in a narrow window than in a wide one.
        ui.spacing_mut().scroll.floating_allocated_width = 0.0;
        egui::ScrollArea::horizontal().id_salt(("ribbon", ust.tab)).stick_to_right(rtl).show(ui, |ui| {
            widgets::scrolled_row(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                widgets::start_group(ui);
                match ust.tab {
                    RibbonTab::Home => mail_tabs::ribbon_home(ui, s, t, acts),
                    RibbonTab::SendReceive => mail_tabs::ribbon_send_receive(ui, s, t, ust.has_files, &mut ust.send_receive.open, acts),
                    RibbonTab::Search => mail_tabs::ribbon_search(ui, s, ust, t, acts),
                    RibbonTab::View => mail_tabs::ribbon_view(ui, s, t, ust.dark, acts),
                }
            });
        });
    }
}

/// A tab's colours on the top bar, the one shown and the others: white on the coloured bar
/// (the one shown told by its weight and underline), the accent and grey on a plain one.
pub(crate) fn tab_colors(t: &Tokens) -> (egui::Color32, egui::Color32) {
    if t.bar == t.chrome { (t.accent, t.dim) } else { (t.on_bar, t.on_bar) }
}

/// A ribbon tab on the top bar (`on`: whether it's the one shown; `None` for File, which opens
/// a page instead): its name, bold when shown, on a wash under the pointer that reads on the
/// coloured bar as on a plain one.
fn tab_button(ui: &mut Ui, t: &Tokens, label: &str, on: Option<bool>) -> egui::Response {
    let shown = on == Some(true);
    let (on_color, off_color) = tab_colors(t);
    let color = if shown { on_color } else { off_color };
    let font = if shown { theme::semibold(crate::sizes::BODY) } else { theme::regular(crate::sizes::BODY) };
    let galley = ui.painter().layout_no_wrap(label.to_string(), font, color);
    let height = ui.available_height().clamp(22.0, 30.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 18.0, height), Sense::click());
    widgets::named(ui, &resp, label, true, on);
    if resp.hovered() {
        ui.painter().rect_filled(rect.shrink2(vec2(1.0, 1.0)), f32::from(crate::sizes::CONTROL_RADIUS), widgets::bar_wash(t));
    }
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            f32::from(crate::sizes::CONTROL_RADIUS),
            egui::Stroke::new(1.5, on_color),
            egui::StrokeKind::Inside,
        );
    }
    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, color);
    resp
}

/// Where the ribbon's card is drawn: its shape's place and its top (see `card_under_ribbon`).
const RIBBON_CARD: &str = "ribbon-card";

/// Draw the card under the ribbon's buttons, from where the tabs end to the bottom of what was
/// laid out, across the ribbon.
pub(crate) fn card_under_ribbon(ui: &Ui, t: &Tokens, room: egui::Rect) {
    let kept = ui.ctx().data_mut(|d| d.remove_temp::<Option<(egui::layers::ShapeIdx, f32)>>(egui::Id::unique(RIBBON_CARD)));
    let Some((slot, top)) = kept.flatten() else { return };
    let bottom = ui.min_rect().bottom() + 3.0;
    if bottom <= top {
        return;
    }
    let rect = egui::Rect::from_min_max(egui::pos2(room.left() - 5.0, top), egui::pos2(room.right() + 5.0, bottom));
    let fill = if t.dark { t.surface } else { egui::Color32::WHITE };
    // Its fill alone, no outline: the line under the ribbon is its one edge (the card's outline
    // and the panel's made four edges within 47 points).
    ui.painter()
        .set(slot, egui::epaint::RectShape::new(rect, f32::from(crate::sizes::SURFACE_RADIUS), fill, egui::Stroke::NONE, egui::StrokeKind::Inside));
}

/// The ribbon's height (its row of buttons), the same whichever tab is shown.
pub(crate) const RIBBON_H: f32 = 30.0;
/// The classic ribbon's: its tabs, then big buttons with the groups' names under them.
pub(crate) const RIBBON_H_CLASSIC: f32 = widgets::CLASSIC_BUTTON_H + widgets::CLASSIC_CAPTION_H;

/// The modules (Mail, Calendar, People, Tasks, Notes), as Outlook orders them.
const MODULES: [(Module, Icon, &str, &str); 5] = [
    (Module::Mail, Icon::Unread, "Mail", "mail"),
    (Module::Calendar, Icon::Calendar, "Calendar", "calendar"),
    (Module::People, Icon::People, "People", "people"),
    (Module::Tasks, Icon::Task, "Tasks", "tasks"),
    (Module::Notes, Icon::Note, "Notes", "notes"),
];

/// Mail, Calendar, People, Tasks and Notes, at the bottom of the side pane: narrower buttons
/// when the pane is.
pub(crate) fn module_switch(ui: &mut Ui, t: &Tokens, module: Module, acts: &mut Vec<Action>) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let n = MODULES.len() as f32;
        let w = ((ui.available_width() - 4.0 * (n - 1.0)) / n).clamp(26.0, 40.0);
        for each in MODULES {
            module_button(ui, t, module, each, w, acts);
        }
    });
}

/// The modules one above another (the minimized folder pane).
pub(crate) fn module_switch_vertical(ui: &mut Ui, t: &Tokens, module: Module, acts: &mut Vec<Action>) {
    for each in MODULES {
        module_button(ui, t, module, each, 40.0, acts);
    }
}

/// One module's button, `width` wide (of [`MODULES`]; `module`: the one shown): its icon, named
/// and on hover; a click shows the module.
fn module_button(ui: &mut Ui, t: &Tokens, module: Module, (m, icon, label, code): (Module, Icon, &str, &str), width: f32, acts: &mut Vec<Action>) {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let on = m == module;
    widgets::named(ui, &resp, tl!(label), true, Some(on));
    if on || resp.hovered() {
        ui.painter().rect_filled(r, f32::from(crate::sizes::CONTROL_RADIUS), if on { t.accent_soft } else { t.hover });
    }
    icons::paint(ui.painter(), icons::centered(r, 19.0), icon, if on { t.accent } else { t.dim });
    let resp = resp.on_hover_text(tl!(label));
    if resp.clicked() {
        acts.push(Action::Run("view.module", json!({"name": code})));
    }
    if crate::app::windows::has_module_window(ui.ctx(), m) {
        crate::menus::right_click(&resp, |ui| {
            if ui.button(tl!("Open in new window")).clicked() {
                acts.push(Action::Run("view.moduleWindow", json!({"name": code})));
                ui.close();
            }
        });
    }
}

/// The Quick Steps menu: each step (done to the selection), then making and changing them.
pub(crate) fn quick_steps_menu(ui: &mut egui::Ui, s: &Session, acts: &mut Vec<Action>) {
    let has = !s.selection.is_empty();
    if s.prefs.quick_steps.is_empty() {
        ui.label(RichText::new(tl!("No Quick Steps yet.")).weak());
    }
    for (i, q) in s.prefs.quick_steps.iter().enumerate() {
        let mut b = egui::Button::new(q.name.as_str());
        if i < 9 {
            b = b.shortcut_text(tf!("Ctrl+Shift+{n}", n = i + 1));
        }
        if ui.add_enabled(has && feeds::quick_step(s, q), b).clicked() {
            acts.push(Action::Run("quickStep.run", json!({"index": i})));
            ui.close();
        }
    }
    ui.separator();
    if ui.button(tl!("New Quick Step…")).clicked() {
        acts.push(Action::Dialog(Dialog::QuickStep(Box::new(crate::dialogs::QuickStepForm::new(s)))));
        ui.close();
    }
    if !s.prefs.quick_steps.is_empty() {
        crate::menus::submenu(ui, tl!("Edit a Quick Step"), |ui| {
            for q in &s.prefs.quick_steps {
                if ui.button(q.name.as_str()).clicked() {
                    acts.push(Action::Dialog(Dialog::QuickStep(Box::new(crate::dialogs::QuickStepForm::edit(s, q)))));
                    ui.close();
                }
            }
        });
    }
}

/// The Junk menu: block the selection's senders, or never block them (or their domain), and
/// the lists themselves (File › Options).
pub(crate) fn junk_menu(ui: &mut egui::Ui, s: &Session, acts: &mut Vec<Action>) {
    let has = !s.selection.is_empty() && !feeds::any_selected(s);
    for (id, label, tip) in [
        ("junk.blockSender", "Block sender", "Their mail goes to Junk Email from now on"),
        ("junk.neverBlockSender", "Never block sender", "Their mail is never treated as junk"),
        ("junk.neverBlockDomain", "Never block sender's domain", "Mail from anyone at their domain is never treated as junk"),
    ] {
        if ui.add_enabled(has, egui::Button::new(tl!(label))).on_hover_text(tl!(tip)).clicked() {
            acts.push(Action::Run(id, json!({})));
            ui.close();
        }
    }
    ui.separator();
    if ui.button(tl!("Junk Email options…")).clicked() {
        acts.push(Action::Backstage(backstage::Page::Options));
        ui.close();
    }
}
