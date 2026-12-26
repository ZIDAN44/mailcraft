//! The window, frame by frame: what comes in, the panes, the windows, what was asked.

use crate::*;

use super::ribbon::{RIBBON_H, RIBBON_H_CLASSIC, module_switch, module_switch_vertical};

mod guard;
mod pane_room;
mod reminding;
pub use guard::FramePart;
pub(crate) use guard::{FrameGuard, guarded_window};

/// The top bar's height: the ribbon's tabs and the search box, one row (issue #22).
pub(crate) const TOP_BAR_H: f32 = 40.0;
/// The top bar's margins, across and down.
pub(crate) const TOP_BAR_MARGIN: (i8, i8) = (8, 5);
/// The narrowest the message list goes beside the reading pane, and the width the reading pane
/// keeps while the folders and the list have any to give.
/// The longest pause between the two clicks of a double-click, in seconds: the half second
/// Windows and macOS accept by default.
pub(crate) const DOUBLE_CLICK_SECONDS: f64 = 0.5;
/// How far one notch of a mouse wheel scrolls, in points: three rows of a pane, as the desktop's
/// lists scroll three lines a notch (issue #392). egui's own 40 points, about a row and a half,
/// took dozens of notches through a long folder list. A touchpad gives points, not notches, and
/// isn't changed. Windows and Linux only: a Mac's wheel gives its accelerated lines of about ten
/// points each, which egui's 40 outruns already, and the browser's page reads its own units.
pub(crate) const WHEEL_NOTCH: f32 = 3.0 * crate::sizes::PANE_CONTROL_H;
const LIST_LEAST: f32 = 280.0;
const READING_LEAST: f32 = 300.0;

impl MailApp {
    /// Every frame, the window minimized or hidden too: eframe runs only `logic` then, and closes
    /// the window unless `logic` cancels, so the close is decided here, not in `ui` alone (craft-libs'
    /// quit crate found this: a close from the taskbar lost the messages being written).
    pub fn logic(&mut self, ctx: &egui::Context) {
        // In a pass that draws, `ui` then leaves it be (egui gives `logic` alone the last pass's
        // input time, so a minimized window's close is always decided).
        self.ui.close_checked = Some(ctx.input(|i| i.time));
        self.follow_minimized(ctx);
        self.decide_close(ctx);
        // What the mail servers sent is taken in and new mail announced here too: a minimized
        // window draws no frame, and mail that came meanwhile was neither shown in the title
        // nor announced until the window was opened again (issue #68).
        self.pump();
        // A folder being copied to another account goes on with each (issue #583): idle, the
        // window is drawn every 20 seconds.
        if self.session.copies_on() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
        }
        // A notification clicked (issue #273), here or as its link handed over from the
        // notification centre: MailCraft comes forward, at the message it named, minimized or in
        // the notification area too.
        if let Some(opens) = self.services.notification_clicked().or_else(|| self.ui.link_shows.take()) {
            self.show_window(ctx);
            if let Some(key) = opens {
                self.run("message.reveal", json!({"key": key.to_id()}));
            }
        }
        // An organisation's theme and language (issue #245), as accounts come and go.
        self.follow_organisation();
        // Calendar reminders, the window minimized or covered too (issue #299).
        let mut acts = Vec::new();
        self.remind(ctx, true, &mut acts);
        for a in acts {
            self.act(a);
        }
        self.announce(ctx);
        self.flush_jobs();
    }

    /// A window MailCraft minimized itself, brought back by the user (the Dock, the taskbar): egui
    /// is told it isn't minimized any more. egui notes a window minimized when it's told to
    /// minimize it, and on a Mac never asks again (asking can deadlock there, egui #3494): the
    /// window came back keeping its last frame and taking no input, as no pass drew it (issue
    /// #169). It's back when it has the focus again, having lost it as it went.
    fn follow_minimized(&mut self, ctx: &egui::Context) {
        let Some(lost) = self.ui.minimized_away else { return };
        match ctx.input(|i| i.viewport().focused) {
            Some(false) => self.ui.minimized_away = Some(true),
            Some(true) if lost => {
                self.ui.minimized_away = None;
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.request_repaint();
            }
            _ => {}
        }
    }

    /// The window back from the notification area (its icon clicked, MailCraft started again).
    pub fn show_window(&mut self, ctx: &egui::Context) {
        self.ui.in_tray = false;
        self.ui.minimized_away = None;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Exit, from the notification area's icon: MailCraft closes as it does without one, asking
    /// what it asks.
    pub fn exit(&mut self, ctx: &egui::Context) {
        self.ui.quit_wanted = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        // The close is seen in the next pass: asked for, as a hidden window draws none by itself.
        ctx.request_repaint();
    }

    /// What the notification area's icon says: its tooltip (the window's title, with the unread
    /// count), its menu's two lines in the language shown, and the unread count it shows on
    /// itself (issue #117; none when that's off).
    pub fn tray_words(&self) -> (String, String, String, u32) {
        let unread = if self.session.prefs.tray_unread { self.session.inbox_unread() } else { 0 };
        (self.ui.title_shown.clone(), tl!("Open MailCraft").to_string(), tl!("Exit").to_string(), unread)
    }

    /// How many messages came in since a window of MailCraft's was last used, and that in words,
    /// for its button on the taskbar (issue #542). One in use now has seen them.
    pub fn new_on_taskbar(&mut self, ctx: &egui::Context) -> (u32, String) {
        if ctx.input(|i| i.raw.viewports.values().any(|v| v.focused == Some(true))) {
            self.session.window_used();
        }
        let n = self.session.came_in();
        let said = match n {
            0 => String::new(),
            1 => tl!("New message").to_string(),
            n => tf!("{n} new messages", n = n),
        };
        (n, said)
    }

    /// MailCraft started with its window put away (issue #116): `hidden` in the notification
    /// area, or minimized where a hidden window couldn't be brought back.
    pub fn started_away(&mut self, hidden: bool) {
        self.ui.in_tray = hidden;
        self.ui.minimized_away = (!hidden).then_some(false);
    }

    /// Whether the window is hidden, its icon in the notification area the way back to it.
    pub fn in_tray(&self) -> bool {
        self.ui.in_tray
    }

    /// The window back where the user can reach it, minimized: hidden with no icon to bring it
    /// back (the notification area wouldn't take one), it would be out of reach.
    pub fn back_minimized(&mut self, ctx: &egui::Context) {
        self.ui.in_tray = false;
        self.ui.minimized_away = Some(false);
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
    }

    /// The window's GPU device is gone (a driver reset, after the computer slept): no frame can be
    /// drawn any more, so nobody could answer a question. Every message being written is kept as a
    /// draft, and MailCraft closes without asking (as PhotoCraft does); it opens them again from
    /// Drafts. Once only, however often it's said.
    pub fn graphics_lost(&mut self, ctx: &egui::Context) {
        if self.ui.graphics_lost {
            return;
        }
        self.ui.graphics_lost = true;
        log::error!("graphics: the window can't be drawn any more; keeping what's being written as drafts and closing");
        // Kept as MailCraft keeps them closing (on this computer at once, a server account's in
        // Drafts at the next connection): a save to a server could still be on its way as the
        // app ends, and be lost (found in review).
        let kept = self.session.keep_drafts();
        log::info!("graphics: {kept} message(s) being written kept as drafts");
        // The worker's answers taken in, as a close does: a message whose encryption is refused
        // as it's handed out is kept on this computer then (found in the eighth review: handed
        // out alone, it was kept nowhere). Nothing can be shown, so it's said in the log.
        if self.flush_jobs_closing() {
            log::error!("graphics: a message to be encrypted couldn't be kept on this computer either");
        }
        self.ui.dialog = None;
        self.ui.closing_anyway = true;
        self.ui.close_now = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Closing with messages being written, online-only accounts' unsent mail or changes held in
    /// memory, a data file being imported or to be compacted, or an update waiting: ask first.
    fn decide_close(&mut self, ctx: &egui::Context) {
        self.forget_cancelled_close();
        // Decided already (Close anyway, an update's restart or its question answered, the
        // graphics lost): closed now, nothing asked.
        if self.ui.close_now {
            self.ui.close_now = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if ctx.input(|i| i.viewport().close_requested()) {
            // Kept running (issue #67): the window is hidden, or minimized where it couldn't be
            // brought back from hiding; nothing ends and nothing is asked. Exit, an update's restart and a close already being
            // answered go on to close it.
            let ending = self.ui.quit_wanted || self.ui.closing_anyway || self.ui.restart_wanted || self.ui.graphics_lost;
            if self.session.prefs.close_to_tray
                && !ending
                && let Some(kept) = self.services.kept_on_close()
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                match kept {
                    KeptOnClose::Hidden => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                        self.ui.in_tray = true;
                    }
                    KeptOnClose::Minimized => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        self.ui.minimized_away = Some(false);
                    }
                }
                return;
            }
            // Messages being written: kept as drafts if wanted, as Outlook asks; never lost.
            let written = self.session.all_composes().filter(|c| self.session.written(c) && !c.sending).count();
            let (unsent, changes) = self.session.lost_on_close();
            let kept = self.session.pim_lost_on_close();
            // Messages still on their way: not in the Outbox yet, so closing now would lose them.
            let sending = self.session.all_composes().filter(|c| c.sending).count();
            let asked = if self.ui.closing_anyway {
                false
            } else if written > 0 {
                self.ui.dialog = Some(Dialog::SaveOnClose(written));
                self.ui.dialog_for = None;
                true
            } else if unsent + changes + sending + kept > 0 {
                self.ui.dialog = Some(Dialog::LostOnClose { unsent, changes, sending, kept });
                true
            } else if super::importing::ask_on_close(&self.session) {
                // It pauses, and goes on as MailCraft opens again: said, not asked to be undone.
                self.ask_import_on_close();
                true
            } else if self.ask_compact_on_close() {
                // Data files compacted first, when that was chosen and is short (or offered by
                // hand, when it isn't); the part that has a file to itself is waited for.
                true
            } else if self.ask_about_update() {
                // An update about to be installed, or still downloading: said first.
                self.ask_update_on_close();
                true
            } else {
                false
            };
            if asked {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.ui.close_asked = true;
                // Exit from the notification area's icon: the question needs the window.
                if self.ui.in_tray {
                    self.show_window(ctx);
                }
                // Closed from the taskbar or the Dock while minimized: the window comes back to ask.
                if ctx.input(|i| i.viewport().minimized == Some(true)) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                }
            } else {
                // Closing, however it was decided (nothing to ask, Don't save, Close anyway, the
                // graphics lost): the messages held while their drafts were on the way to the
                // server were chosen to be kept, and the save may never finish (#53). On this
                // computer now, with the pool, as a minimized window draws no frame to send them.
                // Messages waiting to be undone go now, rather than at the next start.
                let released = self.session.release_undo_holds();
                let kept = self.session.keep_held();
                // Messages to be encrypted this computer couldn't keep: still held, or open
                // again, and the window stays open to say so, shown (Exit from the notification
                // area's icon) and no update restarted (found in review: they were lost).
                let unkept = match &kept {
                    Ok(_) => self.flush_jobs_closing(),
                    Err(e) => {
                        self.session.notice(e.to_string(), true);
                        if released {
                            self.flush_jobs();
                        }
                        true
                    }
                };
                // With the graphics lost it can say nothing, nor be answered: it closes all the
                // same (found in review: it was kept running, its window dead).
                if unkept && self.ui.graphics_lost {
                    log::error!("graphics: a message to be encrypted couldn't be kept on this computer");
                } else if unkept {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    (self.ui.closing_anyway, self.ui.quit_wanted, self.ui.restart_wanted) = (false, false, false);
                    self.show_window(ctx);
                    return;
                }
                if self.ui.restart_wanted {
                    // Restart now, and nothing stopped the close: the new version opens once
                    // installed.
                    self.services.restart_to_update();
                }
            }
        }
    }

    /// The pictures (and the video thumbnails) this frame drew ask for their work, and what's
    /// done of it becomes textures.
    fn pictures_drawn(&mut self, ctx: &egui::Context) {
        let open = self.session.reading.as_ref().map(|r| (&r.key, r.parsed.as_ref().map_or(&[][..], |p| &p.attachments[..])));
        self.ui.pictures.end_frame(ctx, self.session.store.as_ref(), open, &self.ui.fonts, &mut *self.services);
        self.ui.videos.end_frame(ctx, &mut *self.services);
    }

    /// The window is told before this frame's maximize or restore by its title bar, if there is
    /// one: the command runs after the frame.
    fn tell_before_zooming(&mut self, ctx: &egui::Context) {
        if super::caption::take_zooming(ctx) && self.services.own_title_bar() {
            self.services.before_zoom();
            // A frame after Windows' zoom animation, whatever else is going on then.
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
    }

    /// The whole window: the main window's bars and panes, or a message's own page (the
    /// browser's), then what ends every frame.
    pub fn ui(&mut self, ui: &mut Ui) {
        #[cfg(not(target_arch = "wasm32"))]
        self.forget_closed_windows(ui.ctx());
        let Some(mut acts) = self.begin_frame(ui) else { return };
        if let Some(key) = self.ui.page_message.clone() {
            self.message_page(ui, &key, &mut acts);
        } else {
            self.chrome(ui, &mut acts);
            self.panes(ui, &mut acts);
            // The windows of their own the main window opens (a page shows its message alone).
            let ctx = ui.ctx().clone();
            self.message_windows(&ctx, &mut acts);
            self.source_windows(&ctx, &mut acts);
            self.compose_windows(&ctx, &mut acts);
        }
        self.end_frame(ui, acts);
    }

    /// Whether MailCraft is dark: as chosen, else as the system is.
    pub(crate) fn is_dark(&self, ctx: &egui::Context) -> bool {
        self.ui.dark.unwrap_or_else(|| match ctx.system_theme() {
            Some(theme) => theme == egui::Theme::Dark,
            None => self.services.system_dark().unwrap_or(false),
        })
    }

    /// What every frame starts with: the window kept, the fonts, the language and the theme,
    /// what came from the network and the commands' work, the keys. `None` while the fonts load
    /// (nothing is drawn); otherwise the actions so far (File's key tip, files dropped on it).
    fn begin_frame(&mut self, ui: &mut Ui) -> Option<Vec<Action>> {
        let ctx = ui.ctx().clone();
        // The window draws its own title bar (Windows): kept borderless each frame (winit puts the
        // system's frame back when the window is maximized or restored).
        if self.services.own_title_bar() {
            self.services.keep_frame();
            super::caption::clear_scroll_bars(&ctx);
            // Where a pen dragging the window is, before the title bar reads it.
            super::caption::note_os_pointer(&ctx, || self.services.pointer_on_screen());
        }
        super::windows::track_place(&mut self.ui.places, "main", ui);
        if !self.ui.fonts_ready {
            // Fonts take effect from the next frame; drawing now would miss the bold family.
            self.install_fonts(&ctx, theme::UiFont::default());
            ctx.request_repaint();
            return None;
        }
        self.apply_language(&ctx);
        motion::set_enabled(&ctx, self.session.prefs.animations);
        crate::pim_dialogs::set_today(&ctx, mailcraft_engine::model::dates::today(&self.session.clock), self.session.clock.first_day);
        // Ctrl+Q is Mark as read, as Outlook's: egui's own Ctrl+Q closed the window too. On a
        // Mac, Cmd+Q quits, as every Mac app does.
        if !cfg!(target_os = "macos") && ctx.options(|o| !o.quit_shortcuts.is_empty()) {
            ctx.options_mut(|o| o.quit_shortcuts.clear());
        }
        // A double-click as the desktop counts one: egui's 0.3 s between the clicks took a relaxed
        // one for two single clicks, and the message didn't open (as AniCraft found).
        if ctx.options(|o| o.input_options.max_double_click_delay < DOUBLE_CLICK_SECONDS) {
            ctx.options_mut(|o| o.input_options.max_double_click_delay = DOUBLE_CLICK_SECONDS);
        }
        if !cfg!(any(target_os = "macos", target_arch = "wasm32")) && ctx.options(|o| o.input_options.line_scroll_speed < WHEEL_NOTCH) {
            ctx.options_mut(|o| o.input_options.line_scroll_speed = WHEEL_NOTCH);
        }
        self.ui.keeps_running = self.services.keeps_running();
        // Done in `logic` already when the app runs it, as the close is.
        let in_logic = self.ui.close_checked == Some(ctx.input(|i| i.time));
        if !in_logic {
            self.pump();
        }
        self.show_finished_import();
        self.step_search(&ctx);
        self.follow_compaction(&ctx);
        self.take_body();
        self.settle_composes(&ctx);
        // Again after `logic`'s: the title follows what this frame opened.
        self.announce(&ctx);
        self.follow_update(&ctx);
        // Decided in `logic` already when the app runs it (the desktop app; not the tests or the browser).
        if self.ui.close_checked != Some(ctx.input(|i| i.time)) {
            self.decide_close(&ctx);
        }
        // A search started by a command or agent shows its query in the box.
        if let Some((q, _)) = &self.session.search
            && self.ui.search_text.is_empty()
            && !ctx.text_edit_focused()
            && self.session.open_search_folder_name().is_none()
        {
            self.ui.search_text = q.clone();
        }
        // A search ended some other way (a folder opened, another module, a command) takes its
        // words out of the box (issue #187): they stayed, as if it were still on. Not while
        // they're typed, nor before a search they're about to start; the recent searches keep
        // them.
        if self.session.search.is_none() && !self.ui.search_text.is_empty() && !self.ui.search_focused && self.ui.search_due.is_none() {
            self.ui.search_text.clear();
        }
        let dark = self.is_dark(&ctx);
        // The title bars the system draws follow (issue #74). As the system is, the system knows
        // best; except on Linux, where winit knows no system theme and would say dark.
        let said = if cfg!(all(unix, not(target_os = "macos"))) { Some(dark) } else { self.ui.dark };
        super::windows::title_bars_in(&ctx, said);
        self.services.title_bars(dark);
        // The text size (the comment on issue #267), as egui zooms every window: kept with the
        // preferences, its keys MailCraft's commands rather than egui's own, which kept nothing.
        if ctx.options(|o| o.zoom_with_keyboard) {
            ctx.options_mut(|o| o.zoom_with_keyboard = false);
        }
        // Over the system's own text size (issue #306), within what the window can be laid out at
        // (the system's 3 times and MailCraft's 2 would be 6).
        let zoom = (f32::from(self.session.prefs.text_size) / 100.0 * self.services.text_scale()).clamp(0.5, 4.0);
        if let Some(font) = self.services.take_ui_font() {
            self.install_fonts(&ctx, font);
            ctx.request_repaint();
        }
        if ctx.zoom_factor() != zoom {
            ctx.set_zoom_factor(zoom);
        }
        // The theme: light or dark, with the accent colour and top bar chosen (issue #8).
        let want = Tokens::themed(dark, mailcraft_engine::accent_rgb(&self.session.prefs.accent), self.session.prefs.plain_top_bar);
        if want != self.ui.tokens || ctx.global_style().visuals.panel_fill != self.ui.tokens.surface {
            self.ui.tokens = want;
            theme::apply(&ctx, &self.ui.tokens);
        }
        let file = self.keytips(&ctx);
        self.shortcuts(&ctx);

        let mut acts: Vec<Action> = Vec::new();
        self.messages_onto_windows(&ctx, &mut acts);
        if file {
            acts.push(Action::Backstage(backstage::Page::Info));
        }
        self.files_from_desktop(&ctx, &mut acts);
        Some(acts)
    }

    /// The main window's bars: the top bar and the ribbon (and the bars under them), or the File
    /// page's title bar; the bar over the panes for what needs you.
    fn chrome(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        self.note_activity(ui.ctx());
        // The File page has the window to itself, under the window's own title bar (as Outlook's).
        if self.ui.backstage.is_none() {
            let height = if self.ui.bar_two_rows { TOP_BAR_H + super::bars::BAR_ROW_H + 6.0 } else { TOP_BAR_H };
            let bar = egui::Panel::top("topbar")
                .exact_size(height)
                .frame(egui::Frame::new().fill(t.bar).inner_margin(Margin::symmetric(TOP_BAR_MARGIN.0, TOP_BAR_MARGIN.1)))
                .show(ui, |ui| {
                    self.top_bar(ui, acts);
                });
            self.ui.top_bar_rect = Some(bar.response.rect);
            // Hidden (`Prefs::ribbon_hidden`), it's drawn while a tab clicked shows it. Not hidden,
            // there's nothing to show for now: a tab clicked before it was kept doesn't keep it
            // up once it's hidden again.
            if !self.session.prefs.ribbon_hidden {
                self.ui.ribbon_peek = false;
            }
            if self.ribbon_shown() {
                egui::Panel::top("ribbon")
                    .frame(
                        // No frame of its own: the panel's line under it is its one edge (with
                        // the frame's, it had four within 47 points).
                        egui::Frame::new().fill(t.chrome).inner_margin(Margin { left: 8, right: 8, top: 4, bottom: 6 }),
                    )
                    .show(ui, |ui| {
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
                        ui.with_layout(Layout::top_down(if rtl { Align::Max } else { Align::Min }), |ui| {
                            crate::keytips::on_ribbon(ui, |ui| self.ribbon(ui, acts))
                        });
                        super::ribbon::card_under_ribbon(ui, &t, room);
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
                            crate::menus::drop_down(&back)
                                .id(menu)
                                .open_memory(None)
                                .at_position(at)
                                .show(|ui| crate::app::customize_menu(ui, &self.session, acts));
                        }
                        let fit = ui.ctx().data_mut(|d| std::mem::take(d.get_temp_mut_or_default::<widgets::RibbonFit>(id)));
                        self.ui.ribbon_rect = Some(ui.min_rect());
                        let from = fit.fit(room, rtl);
                        if from != self.ui.ribbon_icons_from.min(fit.count) {
                            self.ui.ribbon_icons_from = from;
                            ui.ctx().request_repaint();
                        }
                    });
                self.ribbon_peek_ends(ui.ctx());
            } else {
                self.ui.ribbon_rect = None;
            }
            // A newer MailCraft ready to install (or a copy left from before): a bar of its own.
            if self.update_bar_wanted() {
                egui::Panel::top("update-bar")
                    .frame(egui::Frame::new().fill(t.accent_soft).inner_margin(Margin::symmetric(12, 6)).stroke(egui::Stroke::new(1.0, t.border)))
                    .show(ui, |ui| self.update_bar(ui, acts));
            }
            // How the update installed as MailCraft last closed ended.
            if self.ui.update_outcome.is_some() {
                egui::Panel::top("update-outcome-bar")
                    .frame(egui::Frame::new().fill(t.accent_soft).inner_margin(Margin::symmetric(12, 6)).stroke(egui::Stroke::new(1.0, t.border)))
                    .show(ui, |ui| self.update_outcome_bar(ui));
            }
            // MailCraft's earlier Flatpak, whose mail came over at this start, still installed.
            if self.ui.old_flatpak.is_some() {
                egui::Panel::top("old-flatpak-bar")
                    .frame(egui::Frame::new().fill(t.accent_soft).inner_margin(Margin::symmetric(12, 6)).stroke(egui::Stroke::new(1.0, t.border)))
                    .show(ui, |ui| self.old_flatpak_bar(ui));
            }
        } else {
            self.ui.top_bar_rect = None;
            self.ui.ribbon_rect = None;
            // The File page keeps the window's title bar when it's MailCraft's: its mark, the
            // window's buttons, and the space between to drag it by.
            if self.services.own_title_bar() {
                egui::Panel::top("file-title-bar")
                    .exact_size(TOP_BAR_H)
                    .frame(egui::Frame::new().fill(t.bar).inner_margin(Margin::symmetric(TOP_BAR_MARGIN.0, TOP_BAR_MARGIN.1)))
                    .show(ui, |ui| {
                        let bar = ui.max_rect().expand2(vec2(f32::from(TOP_BAR_MARGIN.0), f32::from(TOP_BAR_MARGIN.1)));
                        let free = super::caption::title_bar(ui, &t, bar);
                        super::caption::note_bar(ui.ctx(), bar, super::caption::top_row(bar), Vec::new());
                        // The mark at the bar's start, clear of the buttons.
                        super::caption::mark_in(ui, &t, free);
                    });
            }
        }
        // What needs you now, as a bar over the panes (`activity/info_bar.rs`); work under way
        // is the Activity button's. A status bar along the bottom said the list's counts and
        // "All folders are up to date" all the time, which Windows' own apps don't.
        self.info_bar(ui);
    }

    /// The main window's panes: the File page, the welcome with no account yet, or the module's
    /// folders, list and reading pane (and the To-Do Bar beside the mail).
    fn panes(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        self.ui.panes.clear();
        if self.ui.backstage.is_some() {
            backstage::show(&self.session, &mut self.ui, ui, acts);
            self.ui.backstage_typing = ui.ctx().text_edit_focused();
        } else if self.session.accounts.is_empty() {
            egui::CentralPanel::default().frame(egui::Frame::new().fill(t.bg)).show(ui, |ui| {
                widgets::welcome(ui, &t, self.session.jmap_only, acts);
            });
        } else {
            let module = self.session.module;
            // Right-to-left languages mirror the window: folders on the right, then the list,
            // the reading pane on the left.
            let rtl = i18n::current().rtl();
            let start = |id: &'static str| if rtl { egui::Panel::right(id) } else { egui::Panel::left(id) };
            // Minimized: a narrow strip with the way back and the modules, as Outlook's. Between
            // the two, the pane slides (or changes at once, with animations off). Every module
            // alike, Notes too, so the modules' buttons stay where they are (issue #387).
            let mut expanded = !self.session.prefs.folder_pane_minimized;
            let strip =
                start("nav-min").resizable(false).exact_size(52.0).frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(4, 8)));
            // In a small window the folders and the list give way, so what's read or written
            // keeps a width it can be read in (it was a strip a word wide).
            let mail_beside = module == Module::Mail && self.session.prefs.reading_pane == ReadingPane::Right;
            let most_nav = if mail_beside { (ui.available_width() - LIST_LEAST - READING_LEAST).clamp(170.0, 380.0) } else { 380.0 };
            // At the size it was last dragged to (issue #171), else as it starts for everyone.
            let full = start("nav")
                .resizable(true)
                .default_size(self.ui.pane_sizes.folders.unwrap_or(if module == Module::Mail { 230.0 } else { 260.0 }))
                .size_range(170.0..=most_nav)
                // The folders close to the edge, as their rows are; the other modules' side panes
                // (a month, the calendars, people) 12 points in (6, against the panes' 14).
                .frame(egui::Frame::new().fill(t.chrome).inner_margin(Margin::symmetric(if module == Module::Mail { 6 } else { 12 }, 8)));
            pane_room::give(ui, "nav", self.ui.pane_sizes.folders);
            let nav = egui::Panel::show_switched(ui, &mut expanded, strip, full, |ui, wide| {
                if !wide {
                    ui.vertical_centered(|ui| {
                        let chevron = if rtl { Icon::ChevronLeft } else { Icon::ChevronRight };
                        if widgets::tiny_icon_button(ui, chevron, "Show the folder pane", &t).clicked() {
                            acts.push(Action::Run("view.folderPane", json!({"minimized": false})));
                        }
                        ui.add_space(10.0);
                        module_switch_vertical(ui, &t, module, acts);
                    });
                    return;
                }
                egui::Panel::bottom("modules").frame(egui::Frame::new().inner_margin(Margin::symmetric(0, 4))).show(ui, |ui| {
                    module_switch(ui, &t, module, acts);
                });
                // Minimize, as Outlook's ‹ at the top of its folder pane: in Mail at the end of
                // the folders' first row (issue #188: a row of its own left a strip above them),
                // elsewhere above the pane, at its end (its left in Arabic and Hebrew, as Mail's).
                if module != Module::Mail {
                    ui.with_layout(crate::bidi::row_from_end(Align::Min), |ui| {
                        let chevron = if rtl { Icon::ChevronRight } else { Icon::ChevronLeft };
                        if widgets::tiny_icon_button(ui, chevron, "Minimize the folder pane", &t).clicked() {
                            acts.push(Action::Run("view.folderPane", json!({"minimized": true})));
                        }
                    });
                }
                match module {
                    Module::Mail => nav::show(&self.session, &t, ui, true, acts),
                    Module::Calendar => calendar::nav(&self.session, &mut self.ui, ui, acts),
                    Module::People => people::nav(&self.session, &mut self.ui, ui, acts),
                    Module::Tasks => tasks::nav(&self.session, &mut self.ui, ui, acts),
                    Module::Notes => notes::nav(&self.session, &mut self.ui, ui, acts),
                }
            });
            self.ui.panes.push((Pane::Folders, nav.response.rect));
            // Its width kept while it's open (a slide to or from the strip settles on it).
            if expanded && !self.session.prefs.folder_pane_minimized && nav.response.rect.width() >= 170.0 {
                self.ui.pane_sizes.folders = pane_room::taken(ui, "nav", self.ui.pane_sizes.folders, nav.response.rect.width(), most_nav);
            }
            // Dragged narrower than it goes: minimized, as the button does.
            if expanded == self.session.prefs.folder_pane_minimized {
                acts.push(Action::Run("view.folderPane", json!({"minimized": !expanded})));
            }
            let pane = self.session.prefs.reading_pane;
            if module == Module::Mail {
                // Beside the mail, at the window's end, while what's read keeps its room.
                let least = if pane == ReadingPane::Right { LIST_LEAST + READING_LEAST } else { LIST_LEAST };
                todo_bar::panel(&mut self.session, &mut self.ui, ui, least, acts);
            }
            // No line of its own round it: the panels' lines between the panes are one each (with
            // it, each was two, 2 points beside 1).
            let list_frame = egui::Frame::new().fill(t.surface);
            // Calendar, People, Tasks and Notes: their pane fills the rest.
            let other: Option<fn(&Session, &mut UiState, &mut Ui, &mut Vec<Action>)> = match module {
                Module::Calendar => Some(calendar::show),
                Module::People => Some(people::show),
                Module::Tasks => Some(tasks::show),
                Module::Notes => Some(notes::show),
                Module::Mail => None,
            };
            match (other, pane) {
                (Some(show), _) => {
                    let main = egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
                        show(&self.session, &mut self.ui, ui, acts);
                    });
                    self.ui.panes.push((Pane::Reading, main.response.rect));
                }
                (None, pane) => match pane {
                    ReadingPane::Right => {
                        let most = (ui.available_width() - READING_LEAST).clamp(LIST_LEAST, 720.0);
                        pane_room::give(ui, "list", self.ui.pane_sizes.list);
                        let list = start("list")
                            .resizable(true)
                            .default_size(self.ui.pane_sizes.list.unwrap_or(390.0))
                            .size_range(LIST_LEAST..=most)
                            .frame(list_frame)
                            .show(ui, |ui| {
                                list::show(&self.session, &mut self.ui, ui, acts);
                            });
                        self.ui.pane_sizes.list = pane_room::taken(ui, "list", self.ui.pane_sizes.list, list.response.rect.width(), most);
                        let reading = egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
                            reading::show(&mut self.session, &mut self.ui, ui, acts);
                        });
                        self.ui.panes.extend([(Pane::List, list.response.rect), (Pane::Reading, reading.response.rect)]);
                    }
                    ReadingPane::Bottom => {
                        // A name of its own: under "list" it took the size the list beside the
                        // pane had saved, the whole height, and the pane had no room (issue #17).
                        // The pane always keeps some.
                        let most = (ui.available_height() - 160.0).max(140.0);
                        pane_room::give(ui, "list-above", self.ui.pane_sizes.list_above);
                        let above = egui::Panel::top("list-above")
                            .resizable(true)
                            .default_size(self.ui.pane_sizes.list_above.unwrap_or(300.0))
                            .size_range(140.0..=most)
                            .frame(list_frame)
                            .show(ui, |ui| {
                                list::show(&self.session, &mut self.ui, ui, acts);
                            });
                        self.ui.pane_sizes.list_above =
                            pane_room::taken(ui, "list-above", self.ui.pane_sizes.list_above, above.response.rect.height(), most);
                        let reading = egui::CentralPanel::default().frame(egui::Frame::new().fill(t.surface)).show(ui, |ui| {
                            reading::show(&mut self.session, &mut self.ui, ui, acts);
                        });
                        self.ui.panes.extend([(Pane::List, above.response.rect), (Pane::Reading, reading.response.rect)]);
                    }
                    ReadingPane::Off => {
                        // Written here, not in a window of its own: one popped out gives the list
                        // back (issue #461: the main window was held on the message it answered).
                        let writing = self.session.compose.as_ref().is_some_and(|c| compose_inline(c, ui.ctx()));
                        let main = egui::CentralPanel::default().frame(list_frame).show(ui, |ui| {
                            if writing {
                                reading::show(&mut self.session, &mut self.ui, ui, acts);
                            } else {
                                list::show(&self.session, &mut self.ui, ui, acts);
                            }
                        });
                        self.ui.panes.push((if writing { Pane::Reading } else { Pane::List }, main.response.rect));
                    }
                },
            }
        }
    }

    /// What ends every frame, the main window's and a message page's alike: the dialog over it,
    /// the notices, the pictures asked for, the actions run and the work they ask for sent. Only
    /// the main window tells of calendar reminders.
    fn end_frame(&mut self, ui: &mut Ui, mut acts: Vec<Action>) {
        let ctx = ui.ctx().clone();
        let t = self.ui.tokens;
        self.recheck_names(&mut acts);
        self.refresh_dialog(&ctx);
        self.dialog_keeps_to_its_message();
        let about = self.ui.dialog_about.as_ref().map(|a| a.id);
        // A message window's own dialogs show in that window: the message it's for, else the one
        // acted on, is written in a window of its own.
        let dialog_in_window = self
            .ui
            .dialog_for
            .or(about)
            .or(self.session.compose.as_ref().map(|c| c.id))
            .and_then(|id| self.session.all_composes().find(|c| c.id == id))
            .is_some_and(|c| !compose_inline(c, &ctx));
        // An item opened, in a window of its own beside this one (issue #370).
        let item = self.item_windows_take(&ctx);
        if let (Some(kind), Some(title)) = (item, self.ui.item.as_ref().map(Dialog::window_title)) {
            self.item_window(&ctx, kind, title, &mut acts);
        }
        if let Some(mut d) = self.ui.dialog.take() {
            if dialog_in_window && d.for_compose() {
                self.ui.dialog = Some(d);
            } else {
                // One about a message being written: shown with that one at hand, and what it
                // asks for done to that one, whatever else is done first.
                let about = about.filter(|id| d.for_compose() && self.use_compose(*id));
                let mut asked = Vec::new();
                // Its boxes of people suggest from the session, which drawing it can't change.
                d.refresh_people(&mut self.session, &mut asked);
                let keep = dialogs::show(&ctx, &mut d, &self.session, &mut self.ui.pictures, &t, &mut asked);
                // Looked at as it's answered, which closes it.
                let keep = self.answers_its_message(&d, &mut asked) && keep;
                acts.extend(Action::all_for(about, asked));
                if keep && self.ui.dialog.is_none() {
                    self.ui.dialog = Some(d);
                } else if !keep && self.ui.dialog.is_none() {
                    self.ui.dialog = d.returns_to();
                }
            }
        }
        self.item_windows_settle(&ctx, item);
        // The window's resize edges, over everything, when it has no system frame to resize by;
        // its title bar over a dialog holding the window.
        if self.services.own_title_bar() {
            super::caption::over_a_modal(&ctx, &t);
            super::caption::resize_zones(ui);
        }
        self.toasts(&ctx);
        // Cut, Copy and Paste on a right-click in the window's text boxes, its dialogs' too.
        super::text_box_menu(&ctx);
        self.activity_panel(&ctx);
        // Commands AI agents asked to run, waiting for the user (issue #255).
        self.agents_asking_window(&ctx);
        crate::a11y::said(&ctx);
        self.undo_bar(&ctx);
        self.send_receive_window(&ctx);
        // Calendar reminders: the desktop told of each as it comes, and their window, when it's
        // in MailCraft's (`logic` opens one of its own).
        self.remind(&ctx, false, &mut acts);
        self.after_drawing(&ctx, acts);
        self.tell_before_zooming(&ctx);
        let busy = self.session.accounts.iter().any(|a| matches!(a.status, SyncStatus::Connecting | SyncStatus::Syncing { .. }));
        ctx.request_repaint_after(std::time::Duration::from_secs(if busy || self.ui.toast.is_some() { 1 } else { 20 }));
        // A message shown waits to be marked read: woken at its time (issue #304), a moment
        // past it (the clock counts whole seconds).
        if let Some(secs) = self.session.read_due_in() {
            ctx.request_repaint_after(std::time::Duration::from_secs(secs).saturating_add(std::time::Duration::from_millis(50)));
        }
    }

    /// The dialogs that follow the session, brought up to date before they're drawn (in the main
    /// window, or a message's own).
    pub(crate) fn refresh_dialog(&mut self, ctx: &egui::Context) {
        self.dialog_keeps_to_listed();
        // Invitations in the Inbox: looked for in the session (issue #237).
        if let Some(Dialog::WaitingInvites(f)) = self.ui.dialog.as_mut() {
            f.refresh(&mut self.session, ctx);
        }
        // The address book reads the session's people.
        if let Some(Dialog::SelectNames(f)) = self.ui.dialog.as_mut()
            && (f.stale || f.directory_rev != self.session.directory.rev)
        {
            // Opened: with the address book chosen to open with (one gone is everyone).
            if f.source.is_empty() {
                f.books = self.session.address_books();
                f.default_source = self.session.prefs.address_book.clone();
                let known = self.session.has_address_book(&f.default_source);
                f.source = if known { f.default_source.clone() } else { "all".into() };
            }
            f.organisation = !self.session.directory_accounts().is_empty();
            f.ldap = self.session.ldap_books();
            f.directory = f.organisation || !f.ldap.is_empty();
            // The person selected stays selected when answers come in and the list moves.
            let picked = f.selected.and_then(|i| f.list.get(i)).map(|a| a.email.clone());
            f.list = self.session.address_book(&f.source, &f.query);
            f.details = f
                .list
                .iter()
                .map(|a| self.session.directory_details(&a.email).map(|(t, d)| (t.to_string(), d.to_string())).unwrap_or_default())
                .collect();
            f.selected = picked.and_then(|e| f.list.iter().position(|a| a.email.eq_ignore_ascii_case(&e)));
            (f.searching, f.directory_errors) = self.session.address_book_waits(&f.source, &f.query);
            f.more = self.session.address_book_more(&f.source, &f.query);
            f.consent = matches!(f.source.as_str(), "all" | "directory") && !self.session.directory.consent.is_empty();
            f.directory_rev = self.session.directory.rev;
            f.stale = false;
        }
    }

    /// What ends a pass of the main window or of a window of its own, after drawing: the people
    /// shown asked after, the pictures asked for, the actions run and the work they ask for sent.
    pub(crate) fn after_drawing(&mut self, ctx: &egui::Context, acts: Vec<Action>) {
        self.act_on(ctx, acts);
        // The dialog opened from a list is done with (saved, cancelled, Esc): the list again.
        // Another opened in its place: the list is done with too.
        if let Some(list) = self.ui.dialog_list.take() {
            match &self.ui.dialog {
                None => self.ui.dialog = Some(list),
                Some(d) if list.lists(d) => self.ui.dialog_list = Some(list),
                Some(_) => {}
            }
        }
    }

    fn act_on(&mut self, ctx: &egui::Context, acts: Vec<Action>) {
        // The people shown: their photos asked after (issue #223).
        if let Some(shown) = crate::photos::take_shown(ctx) {
            self.session.want_photos(&shown);
        }
        // The frame a video's preview asked for.
        for (path, (frame, _)) in self.ui.video_frames.iter_mut().filter(|(_, (f, _))| *f == VideoFrame::Pending) {
            *frame = self.services.video_frame(path);
        }
        crate::reading::bound_video_frames(&mut self.ui);
        self.pictures_drawn(ctx);
        // A search a command started here (the box's, once the typing pauses) runs after the
        // frame was drawn and takes none of its units there: the next frame steps and shows it
        // now, not at the next wake (the settings tick: on a real file the results waited 2–5 s).
        let mut searched = false;
        for a in &acts {
            searched |= matches!(a, Action::Run(id, _) if id.starts_with("search")) || matches!(a, Action::Search(_));
        }
        // Shift held with a Delete button: for good.
        let shift = ctx.input(|i| i.modifiers.shift_only());
        let acts = if shift { acts.into_iter().map(Action::with_shift).collect() } else { acts };
        self.act_all(acts);
        if searched || self.session.search_progress().is_some_and(|p| !p.done) {
            ctx.request_repaint();
        }
        self.send_body_work(ctx);
        self.flush_jobs();
        if std::mem::take(&mut self.ui.focus_main) {
            ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        }
        // A dialog answered is for no message any more: the next one opened for the main
        // window's showed in the window the last was for.
        if self.ui.dialog.is_none() {
            (self.ui.dialog_for, self.ui.dialog_about) = (None, None);
        }
    }
}
