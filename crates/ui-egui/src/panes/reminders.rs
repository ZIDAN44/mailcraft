//! The Reminders window: calendar, task and flagged mail reminders that have come due (Outlook's
//! own window lists them the same way), each to dismiss, snooze or open; and a desktop
//! notification when one comes.

use crate::menus::Choices as _;
use egui::{RichText, Ui, vec2};
use mailcraft_engine::model::dates;
use mailcraft_engine::{DueReminder, Session};
use serde_json::json;

use crate::theme::Tokens;
use crate::{Action, Dialog, widgets};

/// How often the due list is worked out again.
const EVERY_SECS: i64 = 15;
/// A snooze: minutes from now, or until the event starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Snooze {
    Minutes(u32),
    AtStart,
}

/// The snoozes offered (Outlook's list).
const SNOOZES: [Snooze; 10] = [
    Snooze::Minutes(5),
    Snooze::Minutes(10),
    Snooze::Minutes(15),
    Snooze::Minutes(30),
    Snooze::Minutes(60),
    Snooze::Minutes(120),
    Snooze::Minutes(240),
    Snooze::Minutes(480),
    Snooze::Minutes(1440),
    Snooze::AtStart,
];

/// The snooze offered until another is picked.
const FIRST_SNOOZE: Snooze = Snooze::Minutes(5);

/// What the window keeps between frames.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The reminders due, as last worked out, and when.
    pub due: Vec<DueReminder>,
    pub checked: i64,
    /// The one picked in the list.
    pub selected: Option<String>,
    /// The snooze picked; none yet: [`FIRST_SNOOZE`].
    pub snooze: Option<Snooze>,
    /// Closed with these due: shown again only when another comes.
    pub closed: std::collections::BTreeSet<String>,
    /// Told on the desktop already.
    pub notified: std::collections::BTreeSet<String>,
    /// The calendars' revision the list was worked out at ([`Session::pim_revision`], which every
    /// change to an event or a task, and every reminder dismissed or snoozed, moves on): when it
    /// moves, the list is worked out again on that frame; `None` until it first is.
    pub revision: Option<u64>,
}

/// Work out what's due when it's time; the reminders newly come, to tell on the desktop.
pub fn refresh(st: &mut State, s: &Session, force: bool) -> Vec<DueReminder> {
    let now = s.clock.now;
    if !force && st.revision == Some(s.pim_revision) && now - st.checked < EVERY_SECS && now >= st.checked {
        return Vec::new();
    }
    st.checked = now;
    st.revision = Some(s.pim_revision);
    st.due = s.due_reminders(now);
    let keys: std::collections::BTreeSet<String> = st.due.iter().map(|r| r.key.clone()).collect();
    st.closed.retain(|k| keys.contains(k));
    st.notified.retain(|k| keys.contains(k));
    if st.selected.as_ref().is_none_or(|k| !keys.contains(k)) {
        st.selected = st.due.first().map(|r| r.key.clone());
    }
    let fresh: Vec<DueReminder> = st.due.iter().filter(|r| !st.notified.contains(&r.key)).cloned().collect();
    st.notified.extend(fresh.iter().map(|r| r.key.clone()));
    fresh
}

/// Whether the window is up: something due that wasn't closed away.
pub fn showing(st: &State) -> bool {
    st.due.iter().any(|r| !st.closed.contains(&r.key))
}

/// When an occurrence is, for the list: `Today 09:00`, `Tomorrow`, `Mon 2026-10-26 14:00`.
fn when(r: &DueReminder, s: &Session) -> String {
    let day = s.clock.local_day(r.start);
    let date =
        crate::tasks::near_day(day, dates::today(&s.clock)).map_or_else(|| crate::i18n::date(&dates::day_short(day, &s.clock)), str::to_string);
    if r.all_day { date } else { format!("{date} {}", crate::calendar::hm(r.start, s)) }
}

/// How far off it is: `Now`, `In 15 minutes`, `In 1 minute`, `Overdue`. One of each has words
/// of its own (issue #239: German said "In 1 Minuten").
pub(crate) fn due_in(r: &DueReminder, now: i64) -> String {
    let minutes = (r.start - now).div_euclid(60);
    if r.start <= now {
        if r.end.max(r.start) < now { tl!("Overdue").to_string() } else { tl!("Now").to_string() }
    } else if minutes < 60 {
        if minutes <= 1 { tl!("In 1 minute").to_string() } else { tf!("In {n} minutes", n = minutes) }
    } else if minutes < 1440 {
        if minutes / 60 == 1 { tl!("In 1 hour").to_string() } else { tf!("In {n} hours", n = minutes / 60) }
    } else if minutes / 1440 == 1 {
        tl!("In 1 day").to_string()
    } else {
        tf!("In {n} days", n = minutes / 1440)
    }
}

fn snooze_label(snooze: Snooze) -> String {
    match snooze {
        Snooze::AtStart => tl!("0 minutes before start").to_string(),
        Snooze::Minutes(m) => crate::pim_dialogs::reminder_label(Some(i64::from(m))),
    }
}

/// The Reminders window as a window of its own (issue #299): over other apps' windows, as
/// Outlook's can be, and shown without taking the keyboard from the app being worked in. Opened
/// about as tall as one reminder takes, then made as tall as its reminders ([`fit_height`]).
pub(crate) fn own_window(title: &str, zoom: f32) -> egui::ViewportBuilder {
    crate::os_window()
        .with_title(crate::app::window_title(title))
        .with_inner_size(crate::app::at_zoom([WIDTH, 150.0], zoom))
        .with_min_inner_size(crate::app::at_zoom([WIDTH, LEAST_HEIGHT], zoom))
        .with_resizable(false)
        .with_maximize_button(false)
        .with_window_level(egui::WindowLevel::AlwaysOnTop)
        .with_active(false)
}

/// The window's width, in the monitor's points: a form's, as a dialog is (it was 460, what it
/// holds ending well short of its right, a strip there empty).
const WIDTH: f32 = crate::sizes::DIALOG_M;
/// The least it's made as tall as, in the monitor's points: under what one reminder takes, so
/// the system never holds it taller than its reminders.
const LEAST_HEIGHT: f32 = 100.0;
/// Room round what it holds: a dialog's margin.
pub(crate) const MARGIN: i8 = crate::sizes::GAP_L as i8;
/// The kind its place is kept under (`UiState::places`).
const PLACE: &str = "reminders";
/// The list of reminders at its tallest: past it, it scrolls.
const LIST_MOST: f32 = 220.0;

/// Where the window of its own of `kind` (this one, an AI agent's question) was last left, in egui's points at text size `zoom`, when that's
/// somewhere sensible ([`crate::WindowPlace::usable`]; its size isn't kept: it's its reminders').
pub(crate) fn left_at(places: &std::collections::BTreeMap<String, crate::WindowPlace>, kind: &str, zoom: f32) -> Option<egui::Pos2> {
    let p = places.get(kind)?.at_zoom(zoom);
    let sized = crate::WindowPlace { w: WIDTH, h: 2.0 * LEAST_HEIGHT, maximized: false, ..p };
    sized.usable().map(|p| egui::pos2(p.x, p.y))
}

/// The window of its own made as tall as what it holds, `wanted` (issue #299: it was as tall as
/// a dozen reminders with one, empty below its buttons). Not while maximized or full screen.
pub(crate) fn fit_height(ui: &Ui, wanted: f32) {
    let v = ui.input(|i| i.viewport().clone());
    if v.maximized == Some(true) || v.fullscreen == Some(true) || v.minimized == Some(true) {
        return;
    }
    let Some(inner) = v.inner_rect.filter(|r| r.is_finite() && r.is_positive()) else { return };
    let least = crate::app::at_zoom([WIDTH, LEAST_HEIGHT], ui.ctx().zoom_factor())[1];
    let wanted = wanted.max(least).ceil();
    if wanted.is_finite() && (inner.height() - wanted).abs() >= 1.0 {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::InnerSize(vec2(inner.width(), wanted)));
    }
}

/// Whether the Reminders window is a window of its own over other apps' (the setting, where the
/// system has windows), drawn from `logic`; else it's in MailCraft's.
pub(crate) fn in_own_window(ctx: &egui::Context, s: &Session) -> bool {
    s.prefs.reminders_on_top && !ctx.embed_viewports()
}

/// The window, when something is due: a window of its own over other apps' ([`in_own_window`]),
/// else in MailCraft's. The window of its own opens where it was last left (`places`), its title
/// bar in MailCraft's light or dark, as MailCraft's other windows are (issue #299: it opened in
/// the middle of the screen, in the system's light).
pub fn show(
    ctx: &egui::Context,
    st: &mut State,
    s: &Session,
    t: &Tokens,
    places: &mut std::collections::BTreeMap<String, crate::WindowPlace>,
    acts: &mut Vec<Action>,
) {
    let own = in_own_window(ctx, s);
    let id = egui::ViewportId::from_hash_of("reminders-window");
    if !showing(st) {
        // Gone with nothing left due, as closed: it opens afresh next time.
        if own {
            crate::app::forget_open(ctx, id);
        }
        return;
    }
    let title = if st.due.len() == 1 { tl!("1 reminder").to_string() } else { tf!("{n} reminders", n = st.due.len()) };
    let mut open = true;
    if own {
        let zoom = ctx.zoom_factor();
        let mut builder = own_window(&title, zoom);
        // Where it was left; its size is its own.
        if crate::app::opening(ctx, id)
            && let Some(at) = left_at(places, PLACE, zoom)
        {
            builder = builder.with_position(at);
        }
        let close = ctx.show_viewport_immediate(id, builder, |ui, _| {
            crate::app::close_on_cmd_w(ui.ctx());
            crate::app::track_place(places, PLACE, ui);
            let margin = f32::from(MARGIN);
            let frame = egui::Frame::new().fill(t.surface).inner_margin(MARGIN);
            let tall = egui::CentralPanel::default().frame(frame).show(ui, |ui| body(ui, st, s, t, acts)).inner;
            fit_height(ui, tall + 2.0 * margin);
            ui.input(|i| i.viewport().close_requested())
        });
        if close {
            crate::app::forget_open(ctx, id);
        }
        open = !close;
    } else {
        // As wide as the window of its own (egui counts its margin in), what it holds filling it.
        egui::Window::new(title)
            .id(egui::Id::unique("reminders-window"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .frame(egui::Frame::window(&ctx.global_style()).inner_margin(MARGIN))
            .min_width(WIDTH)
            .max_width(WIDTH)
            .anchor(egui::Align2::RIGHT_BOTTOM, vec2(-24.0, -48.0))
            .show(ctx, |ui: &mut Ui| body(ui, st, s, t, acts));
    }
    if !open {
        st.closed.extend(st.due.iter().map(|r| r.key.clone()));
    }
}

/// What the window holds: the reminders due, Join, Dismiss, Open and Snooze. Returns how tall
/// that is with the list as tall as its reminders (to [`LIST_MOST`]), however tall the window
/// is now.
fn body(ui: &mut Ui, st: &mut State, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> f32 {
    use crate::sizes::{GAP_M, GAP_S};
    use crate::widgets::{ButtonKind, dialog_button, dialog_button_w};
    // Its buttons and drop-down a dialog's (they were 26 tall, Snooze 64 wide), on the grid.
    ui.spacing_mut().interact_size.y = crate::sizes::CONTROL_H;
    ui.spacing_mut().button_padding = vec2(12.0, 4.0);
    ui.spacing_mut().item_spacing = vec2(GAP_S, GAP_S);
    let snooze = *st.snooze.get_or_insert(FIRST_SNOOZE);
    let now = s.clock.now;
    let top = ui.cursor().top();
    // The list, its height as shown and as all of it.
    let list = ui.vertical(|ui| {
        // Each reminder a row from the window's start to its end (it was as wide as its words).
        let out = egui::ScrollArea::vertical().max_height(LIST_MOST).auto_shrink([false, true]).show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::LEFT), |ui| {
                for r in &st.due {
                    let picked = st.selected.as_deref() == Some(r.key.as_str());
                    let text = format!("{}  ·  {}  ·  {}", r.summary, when(r, s), due_in(r, now));
                    let label = RichText::new(text).color(if r.start <= now { t.danger } else { t.text });
                    if ui.selectable_label(picked, label).on_hover_text(&r.location).clicked() {
                        st.selected = Some(r.key.clone());
                    }
                }
            });
        });
        out.content_size.y
    });
    let picked = st.selected.clone().and_then(|k| st.due.iter().find(|r| r.key == k).cloned());
    // An online meeting (Teams, Zoom, the user's own rooms…): joined from here (issue
    // #239), as the event's form does, not opened first; on a line of its own, above the
    // others, as Outlook has it (beside them, it was drawn over Dismiss All in German).
    let join = picked.as_ref().filter(|r| !r.task && r.message.is_none()).and_then(|r| s.find_event(&r.uid).and_then(|(_, e)| s.join_link(&e.event)));
    if let Some(url) = join
        && widgets::accent_button(ui, crate::icons::Icon::Calendar, "Join meeting", t, true).on_hover_text(&url).clicked()
    {
        acts.push(Action::OpenUrl(url));
    }
    // Dismiss all at the row's start, the reminder's own buttons at its end, in the system's
    // order (Dismiss, the main one, first on Windows); those on a line of their own where a
    // language's longer words leave no room for all three (#239: they were drawn over each other).
    let ends = |ui: &mut Ui, r: &DueReminder, acts: &mut Vec<Action>| {
        let open = |ui: &mut Ui, acts: &mut Vec<Action>| {
            if dialog_button(ui, ButtonKind::Secondary, "Open item", t, true).clicked() {
                if let Some(key) = &r.message {
                    // A flagged message, in a window of its own.
                    acts.push(Action::Run("todo.open", json!({ "key": key.to_id() })));
                } else if let Some(d) = if r.task { Dialog::open_task(s, &r.uid) } else { Dialog::open_item(s, &r.account, &r.uid, r.occurrence) } {
                    acts.push(Action::Dialog(d));
                }
            }
        };
        let dismiss = |ui: &mut Ui, acts: &mut Vec<Action>| {
            if dialog_button(ui, ButtonKind::Primary, "Dismiss", t, true).clicked() {
                acts.push(Action::Run("reminders.dismiss", json!({ "key": r.key })));
            }
        };
        // Laid out from the row's end: the first added is at the end.
        if crate::dialogs::MAIN_FIRST {
            open(ui, acts);
            dismiss(ui, acts);
        } else {
            dismiss(ui, acts);
            open(ui, acts);
        }
    };
    let row_h = crate::sizes::CONTROL_H;
    let gap = ui.spacing().item_spacing.x;
    let all_w = dialog_button_w(ui, ButtonKind::Secondary, "Dismiss all");
    let end_w = dialog_button_w(ui, ButtonKind::Secondary, "Open item") + gap + dialog_button_w(ui, ButtonKind::Primary, "Dismiss");
    let one_line = picked.is_none() || all_w + gap + end_w <= ui.available_width();
    ui.allocate_ui_with_layout(vec2(ui.available_width(), row_h), crate::bidi::row_from_start(egui::Align::Center), |ui| {
        if dialog_button(ui, ButtonKind::Secondary, "Dismiss all", t, true).clicked() {
            acts.push(Action::Run("reminders.dismiss", json!({})));
        }
        if one_line && let Some(r) = &picked {
            ui.with_layout(crate::bidi::row_from_end(egui::Align::Center), |ui| ends(ui, r, acts));
        }
    });
    if !one_line && let Some(r) = &picked {
        ui.allocate_ui_with_layout(vec2(ui.available_width(), row_h), crate::bidi::row_from_end(egui::Align::Center), |ui| ends(ui, r, acts));
    }
    ui.add_space(GAP_M - GAP_S);
    let again = ui.label(RichText::new(tl!("Click Snooze to be reminded again in:")).color(t.dim).small());
    // The time filling the room Snooze leaves, Snooze at the row's end.
    let snooze_w = if picked.is_some() { dialog_button_w(ui, ButtonKind::Secondary, "Snooze") + gap } else { 0.0 };
    let time_w = (ui.available_width() - snooze_w).max(crate::sizes::BUTTON_MIN_W);
    let last = ui.horizontal(|ui| {
        let r = egui::ComboBox::from_id_salt("reminder-snooze")
            .width(time_w)
            .selected_text(snooze_label(snooze))
            .show_choices(ui, |ui| {
                for m in SNOOZES {
                    ui.selectable_value(&mut st.snooze, Some(m), snooze_label(m));
                }
            })
            .response
            .labelled_by(again.id);
        crate::drop_down::keys(ui, &r, &mut st.snooze, &SNOOZES.map(Some));
        if let Some(r) = &picked
            && dialog_button(ui, ButtonKind::Secondary, "Snooze", t, true).clicked()
        {
            let p = match snooze {
                Snooze::AtStart => json!({ "key": r.key, "beforeStart": 0 }),
                Snooze::Minutes(m) => json!({ "key": r.key, "minutes": m }),
            };
            acts.push(Action::Run("reminders.snooze", p));
        }
    });
    // The list as tall as all of it, where the window holds it shorter.
    let used = last.response.rect.bottom() - top;
    used - list.response.rect.height() + list.inner.min(LIST_MOST)
}
