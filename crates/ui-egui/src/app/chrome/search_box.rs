//! The mail search box (issue #4, as Outlook's): where to look on its left, the recent searches
//! dropping down from it, and advanced search under the chevron on its right.

use mailcraft_engine::model::search::Advanced;

use crate::*;

/// How long the search box waits after the last key before searching, in seconds.
const SEARCH_PAUSE: f64 = 0.25;
/// Most of a frame a search's work takes (the rest draws it): a unit of it is begun only while one
/// as long as the frame's longest so far still fits (`Session::search_step_within`).
const SEARCH_BUDGET: web_time::Duration = web_time::Duration::from_millis(6);
/// Units of a search's work at most a frame (each bounded: a page of a list, 512 summaries, a
/// few index pages), however quick they are.
const SEARCH_UNITS: u32 = 4096;
/// A part of a search's step that takes longer is logged with its kind: a unit is meant to take
/// well under a frame, and one once held the window for 2.9 s.
const SLOW_SEARCH_WORK: web_time::Duration = web_time::Duration::from_millis(50);
/// What a date field of advanced search takes: a day, year first.
const DAY_HINT: &str = "2025-03-15";

/// The time a search has spent on each kind of its work, over the frames it ran in: logged when
/// it ends (or another takes its place), so what a slow search spends its time on is known
/// (each part on its own was well under a frame), with the time from its first frame to its last.
#[derive(Default)]
pub(crate) struct SearchTimes {
    /// The search timed (its query and where it looks).
    of: Option<(String, SearchScope)>,
    /// When its first frame of work began.
    began: Option<web_time::Instant>,
    frames: u32,
    kinds: Vec<(mailcraft_engine::SearchWork, web_time::Duration)>,
}

impl SearchTimes {
    /// `took` more of `work` for the search `of`: another search starts again, the last one
    /// logged.
    fn add(&mut self, of: Option<&(String, SearchScope)>, work: mailcraft_engine::SearchWork, took: web_time::Duration) {
        if self.of.as_ref() != of {
            self.end(false);
            self.of = of.cloned();
            self.began = Some(web_time::Instant::now().checked_sub(took).unwrap_or_else(web_time::Instant::now));
        }
        match self.kinds.iter_mut().find(|(w, _)| *w == work) {
            Some((_, t)) => *t = t.saturating_add(took),
            None => self.kinds.push((work, took)),
        }
    }

    /// The search ran another frame.
    fn frame(&mut self) {
        self.frames = self.frames.saturating_add(1);
    }

    /// The search is over (`done`; stopped for another otherwise): what it spent, logged.
    fn end(&mut self, done: bool) {
        if self.of.take().is_none() {
            return;
        }
        let mut kinds = std::mem::take(&mut self.kinds);
        kinds.sort_by_key(|k| std::cmp::Reverse(k.1));
        let all: web_time::Duration = kinds.iter().map(|(_, t)| *t).sum();
        let each: Vec<String> = kinds.iter().map(|(w, t)| format!("{} {:.1} ms", w.name(), t.as_secs_f64() * 1000.0)).collect();
        let how = if done { "done" } else { "stopped" };
        let wall = self.began.take().map_or(0.0, |b| b.elapsed().as_secs_f64() * 1000.0);
        log::info!(
            "search {how}: {:.1} ms over {} frames, {wall:.1} ms from its first ({})",
            all.as_secs_f64() * 1000.0,
            self.frames,
            each.join(", ")
        );
        self.frames = 0;
    }
}

/// The search box's menu's name for where it looks.
pub(crate) fn scope_label(scope: SearchScope) -> &'static str {
    match scope {
        SearchScope::Current => tl!("Current folder"),
        SearchScope::Subfolders => tl!("Subfolders"),
        SearchScope::Mailbox => tl!("Current mailbox"),
        SearchScope::All => tl!("All mailboxes"),
    }
}

/// The search box's dropdowns: the recent searches, or advanced search.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) enum SearchDrop {
    #[default]
    None,
    Recent,
    Advanced(Advanced),
}

impl MailApp {
    /// Run the search's work for a part of the frame ([`SEARCH_BUDGET`]): what it finds shows
    /// as it's found, and the window keeps drawing until it's done. Typing on meanwhile keeps
    /// what's shown until the next search starts (it takes this one's place).
    pub(crate) fn step_search(&mut self, ctx: &egui::Context) {
        self.ui.search_spent = web_time::Duration::ZERO;
        // Summaries' texts are made ahead of the first search (aside, or a slice a tick): the
        // frames go on until they're made and taken in.
        if self.session.texts_ahead_due() {
            ctx.request_repaint();
        }
        if !self.session.search_progress().is_some_and(|p| !p.done) {
            return;
        }
        let began = web_time::Instant::now();
        let mut last = began;
        let (times, of) = (&mut self.ui.search_times, self.session.search.clone());
        let mut timed = |work: mailcraft_engine::SearchWork| {
            let now = web_time::Instant::now();
            let took = now.saturating_duration_since(last);
            last = now;
            if took >= SLOW_SEARCH_WORK {
                log::warn!("search: {} took {} ms", work.name(), took.as_millis());
            }
            times.add(of.as_ref(), work, took);
        };
        #[cfg(not(test))]
        let mut elapsed = || began.elapsed();
        #[cfg(test)]
        let (tick, mut looks) = (self.ui.search_tick, 0u32);
        #[cfg(test)]
        let mut elapsed = || match tick {
            Some(tick) => {
                looks = looks.saturating_add(1);
                tick.saturating_mul(looks - 1)
            }
            None => began.elapsed(),
        };
        let p = self.session.search_step_within(SEARCH_UNITS, SEARCH_BUDGET, &mut elapsed, &mut timed);
        self.ui.search_spent = began.elapsed();
        self.ui.search_times.frame();
        if p.done {
            self.ui.search_times.end(true);
        } else {
            ctx.request_repaint();
        }
    }

    /// The mail search box itself, `width` wide.
    pub(crate) fn search_box(&mut self, ui: &mut Ui, width: f32, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let scope = self.session.search.as_ref().map_or(self.session.prefs.search_scope, |(_, s)| *s);
        // Where to look, as Outlook's menu at the box's left: its words and the app's chevron, a
        // line after it (a framed button inside the box was a frame in a frame).
        let menu = widgets::dropdown_label(ui, scope_label(scope), &t).on_hover_text(tl!("Look in"));
        egui::Popup::menu(&menu).show(|ui| {
            for s in SearchScope::ALL {
                if ui.selectable_label(s == scope, scope_label(s)).clicked() {
                    acts.push(Action::Run("search.run", json!({"query": self.ui.search_text, "scope": s.code()})));
                    ui.close();
                }
            }
        });
        let (line, _) = ui.allocate_exact_size(egui::vec2(1.0, 16.0), egui::Sense::hover());
        ui.painter().rect_filled(line, 0.0, t.border);
        // The words get what's left: the box keeps one width whatever the menu says, and room for
        // its two buttons (Clear's kept when it isn't shown).
        let button = 22.0 + ui.spacing().item_spacing.x;
        // An id of its own: one counted from its place on the bar changed as the Search tab came
        // before it, and the box lost the focus it had just been given, the tab going as the
        // pointer left (issue #158).
        let te = crate::widgets::line_edit(&mut self.ui.search_text)
            .id(egui::Id::unique("mailcraft-mail-search"))
            .hint_text(tl!("Search mail"))
            .frame(egui::Frame::NONE)
            .align(if i18n::current().rtl() { egui::Align2::RIGHT_CENTER } else { egui::Align2::LEFT_CENTER })
            .desired_width((width - ui.min_rect().width() - 2.0 * button - ui.spacing().item_spacing.x).max(80.0))
            .text_color(t.text);
        // What it understands, on hover (it was the box's hint, over what was typed).
        let resp = ui.add(te).on_hover_text(tl!("Search mail (from:, subject:, has:attachment…)"));
        #[cfg(test)]
        ui.ctx().data_mut(|d| d.insert_temp(egui::Id::unique("mailcraft-top-search-input-rect"), resp.rect));
        if let Some(letters) = crate::keytips::table::letters(crate::keytips::table::Top::Search).filter(|_| self.ui.keytips.prefix() == Some("")) {
            crate::keytips::badge(ui.ctx(), resp.rect, letters, true, &t);
        }
        // Into the search box: the Search tab, as Outlook switches to it, and the recent searches.
        if resp.gained_focus() {
            self.ui.tab = RibbonTab::Search;
        }
        if (resp.gained_focus() || resp.clicked()) && !self.session.recent_searches().is_empty() && self.ui.search_drop == SearchDrop::None {
            self.ui.search_drop = SearchDrop::Recent;
        }
        self.ui.search_focused = resp.has_focus();
        let at_end = std::mem::take(&mut self.ui.search_cursor_end);
        if at_end {
            if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), resp.id) {
                let end = egui::text::CCursor::new(self.ui.search_text.chars().count());
                state.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                state.store(ui.ctx(), resp.id);
            }
            if std::mem::take(&mut self.ui.focus_search) {
                resp.request_focus();
            }
        }
        // Asked for again (Ctrl+E, its key tip): the query selected, so what's typed replaces it.
        // After a term put in the box (From, Subject), the caret at its end, for the name.
        crate::look::fields::focus_selecting_all(ui, &resp, &self.ui.search_text, &mut self.ui.focus_search);
        // Searched a moment after the last key (Enter: at once), not on every key.
        let now = ui.input(|i| i.time);
        if resp.changed() {
            self.ui.search_due = Some(now + SEARCH_PAUSE);
        }
        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        match self.ui.search_due {
            Some(due) if enter || now >= due || self.ui.search_text.is_empty() => {
                self.ui.search_due = None;
                let q = self.ui.search_text.clone();
                acts.push(Action::Run("search.run", json!({"query": q, "remember": enter})));
            }
            Some(due) => ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64((due - now).max(0.01))),
            None if enter => acts.push(Action::Run("search.remember", json!({"query": self.ui.search_text}))),
            None => {}
        }
        // Leaving the box with a search in it (to a result, say): one of the recent searches.
        if resp.lost_focus() && !enter && !self.ui.search_text.trim().is_empty() {
            acts.push(Action::Run("search.remember", json!({"query": self.ui.search_text})));
        }
        if self.ui.search_text.is_empty() {
            ui.add_space(button);
        } else if widgets::tiny_icon_button(ui, Icon::Close, "Clear search", &t).clicked() {
            acts.push(Action::Run("search.clear", json!({})));
            self.ui.search_drop = SearchDrop::None;
        }
        let open = matches!(self.ui.search_drop, SearchDrop::Advanced(_));
        if widgets::tiny_icon_button(ui, Icon::ChevronDown, "Advanced search", &t).clicked() {
            self.ui.search_drop = if open { SearchDrop::None } else { SearchDrop::Advanced(Advanced::from_query(&self.ui.search_text)) };
        }
        // Under the box (its menu to its chevron, and the frame round them), as wide as it.
        let row = ui.min_rect();
        let below = egui::Rect::from_min_size(row.left_bottom() + vec2(-8.0, 6.0), vec2(row.width() + 16.0, 0.0));
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.ui.search_drop = SearchDrop::None;
        }
        let area = match std::mem::take(&mut self.ui.search_drop) {
            SearchDrop::None => None,
            SearchDrop::Recent => self.recent_searches(ui.ctx(), below, acts),
            SearchDrop::Advanced(mut form) => self.advanced_search(ui.ctx(), below, &mut form, acts),
        };
        // A click anywhere else (not the box or its buttons) closes it.
        if let Some(rect) = area {
            let pressed_outside =
                ui.input(|i| i.pointer.any_pressed() && i.pointer.interact_pos().is_some_and(|p| !rect.contains(p) && !row.contains(p)));
            if pressed_outside {
                self.ui.search_drop = SearchDrop::None;
            }
        }
    }

    /// The recent searches, the ones with what's typed so far; picking one searches it. Where it
    /// was drawn (`None`: nothing to show, closed).
    fn recent_searches(&mut self, ctx: &egui::Context, at: egui::Rect, acts: &mut Vec<Action>) -> Option<egui::Rect> {
        let t = self.ui.tokens;
        let typed = self.ui.search_text.trim().to_lowercase();
        let shown: Vec<String> = self
            .session
            .recent_searches()
            .iter()
            .filter(|r| r.to_lowercase().contains(&typed) && r.trim() != self.ui.search_text.trim())
            .cloned()
            .collect();
        if shown.is_empty() {
            return None;
        }
        self.ui.search_drop = SearchDrop::Recent;
        let area = egui::Area::new(egui::Id::unique("search-recent")).order(egui::Order::Foreground).fixed_pos(at.min).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(Margin::same(6)).show(ui, |ui| {
                ui.set_width(at.width() - 12.0);
                ui.label(RichText::new(tl!("Recent searches")).small().color(t.dim));
                for r in shown {
                    let item = ui.add(egui::Button::selectable(false, RichText::new(&r).color(t.text)).min_size(vec2(ui.available_width(), 0.0)));
                    if item.clicked() {
                        self.ui.search_text = r.clone();
                        self.ui.search_due = None;
                        self.ui.search_drop = SearchDrop::None;
                        acts.push(Action::Run("search.run", json!({"query": r, "remember": true})));
                    }
                }
                ui.separator();
                if ui.link(RichText::new(tl!("Clear recent searches")).small().color(t.accent)).clicked() {
                    acts.push(Action::Run("search.forgetRecent", json!({})));
                    self.ui.search_drop = SearchDrop::None;
                }
            });
        });
        Some(area.response.rect)
    }

    /// Advanced search: a field for each part of the query, filled from what's in the box.
    fn advanced_search(&mut self, ctx: &egui::Context, at: egui::Rect, form: &mut Advanced, acts: &mut Vec<Action>) -> Option<egui::Rect> {
        let t = self.ui.tokens;
        let mut close = false;
        let area = egui::Area::new(egui::Id::unique("search-advanced")).order(egui::Order::Foreground).fixed_pos(at.min).show(ctx, |ui| {
            egui::Frame::popup(ui.style()).inner_margin(Margin::same(12)).show(ui, |ui| {
                ui.set_width((at.width() - 24.0).max(320.0));
                ui.label(RichText::new(tl!("Advanced search")).strong().color(t.text));
                ui.add_space(4.0);
                let mut enter = false;
                crate::widgets::Grid::new("search-advanced-fields").num_columns(2).spacing(vec2(10.0, 6.0)).show(ui, |g| {
                    for (label, value) in [
                        (tl!("Words"), &mut form.words),
                        (tl!("From"), &mut form.from),
                        (tl!("To"), &mut form.to),
                        (tl!("Subject"), &mut form.subject),
                        (tl!("Message text"), &mut form.body),
                        (tl!("Other terms"), &mut form.rest),
                    ] {
                        g.cell(|ui| ui.label(RichText::new(label).color(t.dim)));
                        let r = g.cell(|ui| ui.add(crate::widgets::line_edit(value).desired_width(f32::INFINITY)));
                        enter |= r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
                        g.end_row();
                    }
                    // Days as `2024-03-15`: written to the query as `after:` and `before:`.
                    for (label, value) in [(tl!("Received after"), &mut form.received_after), (tl!("Received before"), &mut form.received_before)] {
                        g.cell(|ui| ui.label(RichText::new(label).color(t.dim)));
                        let r = g.cell(|ui| ui.add(crate::widgets::line_edit(value).hint_text(DAY_HINT).desired_width(120.0)));
                        enter |= r.lost_focus() && r.ctx.input(|i| i.key_pressed(egui::Key::Enter));
                        g.end_row();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.checkbox(&mut form.attachments, tl!("Has attachments"));
                    ui.checkbox(&mut form.unread, tl!("Unread"));
                    ui.checkbox(&mut form.flagged, tl!("Flagged"));
                    ui.checkbox(&mut form.important, tl!("High importance"));
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tl!("Search")).clicked() || enter {
                        let q = form.to_query();
                        self.ui.search_text = q.clone();
                        self.ui.search_due = None;
                        acts.push(Action::Run("search.run", json!({"query": q, "remember": true})));
                        close = true;
                    }
                    if ui.button(tl!("Clear")).clicked() {
                        *form = Advanced::default();
                    }
                });
            });
        });
        if close {
            return None;
        }
        self.ui.search_drop = SearchDrop::Advanced(form.clone());
        Some(area.response.rect)
    }
}
