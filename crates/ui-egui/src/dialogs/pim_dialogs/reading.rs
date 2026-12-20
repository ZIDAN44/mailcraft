//! A meeting as it's read (issue #429): what a guest can't change, shown as words rather than
//! fields (its title, when it is, how it repeats, its place), and what's said of the user's own
//! answer.

use super::*;

mod bar;
mod column;
pub(super) use bar::form_bar;

/// Wide enough for the guests in a column at the details' side; narrower, they go under them.
const SIDE_BY_SIDE: f32 = 640.0;

/// A meeting as it opens (issue #429), as Outlook opens one: its toolbar, then the title, when
/// it is, the user's answer, the place and the notes, its guests in a column beside them (under
/// them in a narrow window); Close, and Edit (or a double-click on the details) for the form.
/// The notes and the guests scroll each on their own, what's over them staying (issue #516).
/// Whether it stays open.
pub(super) fn view(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::dialogs::form_width(ui, crate::sizes::DIALOG_L));
    let top = ui.cursor().top();
    let mut edit = bar::bar(ui, s, t, f, acts);
    ui.add_space(crate::sizes::GAP_M);
    // The room to the buttons, less what was under the details the frame before (an error, the
    // rule over the buttons).
    let under = ui.scope_id().with("event-under-details");
    let was_under: f32 = ui.data(|d| d.get_temp(under)).unwrap_or(0.0);
    let bottom = crate::dialogs::body_room(ui).map_or(f32::INFINITY, |room| top + room - was_under - 1.0);
    let w = ui.available_width();
    if w >= SIDE_BY_SIDE {
        let gap = crate::sizes::GAP_L;
        let details_w = w - column::COLUMN_W - gap;
        ui.allocate_ui_with_layout(vec2(w, 0.0), crate::bidi::row_from_start(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            ui.allocate_ui_with_layout(vec2(details_w, 0.0), crate::bidi::column(), |ui| {
                ui.set_width(details_w);
                edit |= details(ui, s, t, f, bottom, false, acts);
            });
            ui.allocate_ui_with_layout(vec2(column::COLUMN_W, 0.0), crate::bidi::column(), |ui| {
                ui.set_width(column::COLUMN_W);
                scrolls(ui, "event-guests", bottom, |ui| column::column(ui, s, t, f));
            });
        });
    } else {
        edit |= details(ui, s, t, f, bottom, true, acts);
    }
    let from = ui.cursor().top();
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        crate::dialogs::field_error(ui, t, e);
    }
    footer_rule(ui, t);
    let tall = ui.cursor().top() - from;
    if (tall - was_under).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(under, tall));
        ui.ctx().request_discard("what's under a meeting's details was measured");
    }
    let mut keep = true;
    crate::dialogs::button_row(ui, |ui| keep = !widgets::secondary(ui, "Close").clicked());
    // Enter: Edit, when nothing has the keys (Join is the main button of an online meeting).
    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter)) && ui.memory(|m| m.focused().is_none());
    if (edit || (enter && f.join.is_none())) && !f.read_only {
        f.reading = false;
    }
    keep
}

/// The least of the notes, or the guests, shown before the whole page scrolls instead (a short
/// window, a long title).
const LEAST_SHOWN: f32 = 120.0;

/// A part of the page that scrolls on its own, down to `bottom` at most.
fn scrolls(ui: &mut Ui, id: &str, bottom: f32, add: impl FnOnce(&mut Ui)) {
    let room = (bottom - ui.cursor().top()).max(LEAST_SHOWN);
    egui::ScrollArea::vertical().id_salt(id).auto_shrink([false, true]).max_height(room).min_scrolled_height(room).show(ui, add);
}

/// The details: the title, when it is, the answer, the place and the categories, then the notes,
/// which scroll under them down to `bottom`; with the guests under the notes, scrolling with them,
/// in a window too narrow for a column (`guests_under`).
/// Whether they were double-clicked (for the form, as Outlook's): between their words, or on
/// one (a word's own double-click would only select it).
fn details(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, bottom: f32, guests_under: bool, acts: &mut Vec<Action>) -> bool {
    let id = ui.scope_id().with("event-details");
    // Where they were the frame before, under what's in them (a link, a button) which takes its
    // own clicks.
    let was: Option<egui::Rect> = ui.data(|d| d.get_temp(id));
    // Not a stop for the keys (it has no name: Enter, or Edit, opens the form from them).
    let twice = std::cell::Cell::new(was.is_some_and(|r| ui.interact(r, id, Sense::click() - Sense::FOCUSABLE).double_clicked()));
    let words = |ui: &mut Ui, text: RichText| {
        let r = ui.add(egui::Label::new(text).wrap());
        twice.set(twice.get() || r.double_clicked());
    };
    let shown = ui.scope(|ui| {
        let title = if f.summary.trim().is_empty() { tl!("(no title)") } else { f.summary.as_str() };
        let r = crate::dialogs::title_as_is(ui, t, title);
        twice.set(twice.get() || r.double_clicked());
        ui.add_space(4.0);
        detail_row(ui, t, Icon::Clock, |ui| {
            words(ui, RichText::new(when_text(f, s)).color(t.text));
            // An occurrence opened alone: the whole series, to read or change.
            if f.this_occurrence
                && let (Some(uid), Some(at)) = (f.uid.as_deref(), f.occurrence)
                && ui.button(tl!("View series")).clicked()
                && let Some(d) = crate::Dialog::open_event(s, uid, at)
            {
                acts.push(Action::Dialog(d));
            }
        });
        if f.recurring {
            detail_row(ui, t, Icon::Sync, |ui| words(ui, RichText::new(f.repeat.label()).color(t.dim)));
        }
        if f.is_guest() && (f.needs_reply || !f.my_answer.is_empty()) {
            detail_row(ui, t, Icon::Calendar, |ui| answer(ui, s, t, f, acts));
        }
        if !f.location.trim().is_empty() || f.join.is_some() {
            detail_row(ui, t, Icon::Location, |ui| {
                if !f.location.trim().is_empty() {
                    words(ui, RichText::new(f.location.trim()).color(t.text));
                }
                if let Some(url) = f.join.clone() {
                    let join = egui::Button::new(RichText::new(tl!("Join meeting")).color(t.on_accent).strong()).fill(t.accent);
                    if ui.add(join).on_hover_text(&url).clicked() {
                        acts.push(Action::OpenUrl(url));
                    }
                }
            });
        }
        if !f.categories.is_empty() {
            let names: Vec<String> = f.categories.iter().map(|c| crate::i18n::category(c).to_string()).collect();
            detail_row(ui, t, Icon::Tag, |ui| words(ui, RichText::new(names.join(", ")).color(t.text)));
        }
        if !f.description.trim().is_empty() {
            ui.add_space(8.0);
            let r = ui.available_rect_before_wrap();
            ui.painter().hline(r.x_range(), r.top(), egui::Stroke::new(1.0, t.border));
            ui.add_space(12.0);
            if !guests_under {
                scrolls(ui, "event-notes-shown", bottom, |ui| note_lines(ui, t, &f.description, acts));
            }
        }
        if guests_under {
            scrolls(ui, "event-notes-shown", bottom, |ui| {
                if !f.description.trim().is_empty() {
                    ui.scope(|ui| note_lines(ui, t, &f.description, acts));
                }
                ui.add_space(crate::sizes::GAP_L);
                column::column(ui, s, t, f);
            });
        }
    });
    let rect = shown.response.rect;
    if was != Some(rect) {
        ui.data_mut(|d| d.insert_temp(id, rect));
    }
    twice.get()
}

/// A row of the details, from where the interface's text starts: its icon, then what's in it,
/// wrapping when it doesn't fit.
fn detail_row(ui: &mut Ui, t: &Tokens, icon: Icon, add: impl FnOnce(&mut Ui)) {
    let w = ui.available_width();
    ui.allocate_ui_with_layout(vec2(w, crate::sizes::CONTROL_H), crate::bidi::row_from_start(egui::Align::Center).with_main_wrap(true), |ui| {
        ui.set_min_height(crate::sizes::CONTROL_H);
        ui.spacing_mut().item_spacing.x = crate::sizes::GAP_S;
        let (r, _) = ui.allocate_exact_size(vec2(ICON_W - crate::sizes::GAP_S, 16.0), Sense::hover());
        let m = crate::bidi::Mirror::new(r);
        icons::paint(ui.painter(), m.rect(egui::Rect::from_min_size(r.left_top(), vec2(16.0, 16.0))), icon, t.dim);
        add(ui);
    });
    ui.add_space(4.0);
}

/// The user's answer, and Change response (Respond while there's none) to give another, or propose
/// a new time (issue #519: offered in the invitation alone, which answering moves away).
fn answer(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    ui.label(RichText::new(answer_text(if f.needs_reply { "" } else { &f.my_answer })).color(t.text));
    // A colleague's copy, in a calendar the user may only read, isn't theirs to answer in.
    let Some(uid) = f.uid.clone().filter(|_| !f.read_only) else { return };
    let r = ui.button(if f.needs_reply { tl!("Respond") } else { tl!("Change response") });
    let (mut chosen, mut propose) = (None, false);
    crate::menus::drop_down(&r).show(|ui| {
        for (label, code) in [("Accept", "accepted"), ("Tentative", "tentative"), ("Decline", "declined")] {
            if ui.button(tl!(label)).clicked() {
                chosen = Some(code);
                ui.close();
            }
        }
        if f.can_propose {
            ui.separator();
            if ui.button(tl!("Propose new time")).clicked() {
                propose = true;
                ui.close();
            }
        }
    });
    if propose && let Some(form) = ProposeForm::from_event(s, f) {
        acts.push(Action::Dialog(crate::Dialog::Propose(Box::new(form))));
    }
    if let Some(code) = chosen {
        let mut p = json!({"account": f.account, "uid": uid, "answer": code});
        if f.this_occurrence {
            p["occurrence"] = json!(f.occurrence);
        }
        acts.push(Action::Run("event.respond", p));
        f.my_answer = code.to_ascii_uppercase();
        f.needs_reply = false;
        // The guests' column says it at once, at the user's place.
        let (place, now) = (&f.my_place, &f.my_answer);
        if let Some(g) = f.attendees.iter_mut().find(|g| !place.is_empty() && place.eq_ignore_ascii_case(&g.email)) {
            g.answer.clone_from(now);
        }
    }
}

impl EventForm {
    /// Someone else's meeting the user is a guest of: only what's theirs can be changed (their
    /// answer, reminder, Show as, Private, categories and notes); its time, place and guests are
    /// its organizer's.
    pub fn is_guest(&self) -> bool {
        self.uid.is_some() && self.guest
    }
}

/// When it is, on one line, as the calendar writes a time: `Wed Dec 9 14:00 – 15:00`, the end's
/// day too when it ends on another (`Wed Dec 9 22:00 – Thu Dec 10 01:00`), `All day` for one that
/// takes whole days; its days in the interface's language. A series opened whole says the
/// occurrence it was opened at.
pub(super) fn when_text(f: &EventForm, s: &Session) -> String {
    let (Some(first), Some(last)) = (pattern::form_day(&f.date), pattern::form_day(&f.end_date)) else {
        return String::new();
    };
    // An all-day one's occurrence is named by its day's midnight as written, in no zone.
    let day = match f.occurrence {
        Some(at) if f.recurring && f.all_day => at.div_euclid(86_400),
        Some(at) if f.recurring => s.clock.local_day(at),
        _ => first,
    };
    let end_day = day.saturating_add(last.saturating_sub(first));
    let short = |d: i64| crate::i18n::date(&dates::day_short(d, &s.clock));
    if f.all_day {
        let days = if end_day > day { format!("{} – {}", short(day), short(end_day)) } else { short(day) };
        return format!("{days} · {}", tl!("All day"));
    }
    if end_day > day {
        format!("{} {} – {} {}", short(day), f.start.trim(), short(end_day), f.end.trim())
    } else {
        format!("{} {} – {}", short(day), f.start.trim(), f.end.trim())
    }
}

/// What's said of the user's answer to a meeting (`partstat`, their place's).
pub(super) fn answer_text(partstat: &str) -> &'static str {
    match partstat {
        "ACCEPTED" => tl!("You accepted"),
        "TENTATIVE" => tl!("You accepted tentatively"),
        "DECLINED" => tl!("You declined"),
        "DELEGATED" => tl!("You delegated it"),
        _ => tl!("You haven't answered"),
    }
}

/// The user's own answer among a meeting's guests (`""`: they aren't one), `mine` their
/// addresses in lower case.
pub(super) fn my_answer(mine: &[String], e: &mailcraft_engine::model::ical::CalEvent) -> String {
    e.attendees.iter().find(|a| mine.contains(&a.email.to_ascii_lowercase())).map(|a| a.partstat.to_ascii_uppercase()).unwrap_or_default()
}

/// The user's own place among a meeting's guests (their address there; `""`: they aren't one),
/// `mine` their addresses in lower case.
pub(super) fn my_place(mine: &[String], e: &mailcraft_engine::model::ical::CalEvent) -> String {
    e.attendees.iter().find(|a| mine.contains(&a.email.to_ascii_lowercase())).map(|a| a.email.clone()).unwrap_or_default()
}

/// A guest's form's head (issue #429): the title, when it is, how it repeats and the place, read,
/// in the form's rows (they were fields a guest could change, and what became of such a change
/// wasn't said).
pub(super) fn fixed_rows(ui: &mut Ui, s: &Session, t: &Tokens, f: &EventForm) {
    ui.add(egui::Label::new(RichText::new(f.summary.as_str()).font(theme::semibold(crate::sizes::SUBTITLE)).color(t.text)).wrap());
    ui.add_space(12.0);
    fixed_row(ui, t, Some(Icon::Clock), "When", &when_text(f, s));
    if f.recurring {
        fixed_row(ui, t, None, "Repeat", f.repeat.label());
    }
    if !f.location.trim().is_empty() {
        fixed_row(ui, t, Some(Icon::Location), "Location", f.location.trim());
    }
}

/// A row of a form whose value is read, not changed: its words wrap in the field's room.
fn fixed_row(ui: &mut Ui, t: &Tokens, icon: Option<Icon>, label: &str, value: &str) {
    form_row(ui, t, true, icon, label, |ui| {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.add(egui::Label::new(RichText::new(value).color(t.text)).wrap());
        });
    });
}
