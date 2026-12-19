//! Dialogs: which calendar an opened calendar file goes into (issue #506), and which of an
//! account's calendars are listed (issue #496).

use crate::menus::Choices as _;
use mailcraft_engine::AlreadyThere;
use mailcraft_engine::model::pim::{CalendarInfo, LOCAL, is_web_calendar};
use mailcraft_engine::model::{dates, ical};

use crate::dialogs::frame::close_row;
use crate::dialogs::*;

/// The height of an event's row: its title, and when it is under it.
const ROW_H: f32 = 44.0;
/// The most rows seen at once; the rest scroll.
const ROWS: f32 = 5.5;

/// An event of a calendar file: a series once, with its changed occurrences.
#[derive(Clone, Debug)]
struct FileEvent {
    title: String,
    when: String,
    uid: String,
    /// Its number in the file ([`mailcraft_engine::event_numbers`]).
    number: usize,
    /// Ticked: it's added.
    on: bool,
}

/// A calendar file opened, its events not in a calendar yet.
#[derive(Clone, Debug)]
pub struct CalendarFileForm {
    pub path: String,
    events: Vec<FileEvent>,
    tasks: usize,
    /// Each calendar they can go to: its account, its id, its name with the account's address.
    pub(crate) calendars: Vec<(String, String, String)>,
    /// The one picked.
    pub at: usize,
    there: Vec<AlreadyThere>,
}

impl CalendarFileForm {
    /// The question for the calendar file at `path`; `None` when there's nothing to ask: not a
    /// calendar file, no events in it, or a single calendar for them to go to. `account`: whose
    /// message it came with, when it did.
    pub fn of(s: &Session, path: &str, account: Option<&str>) -> Option<CalendarFileForm> {
        if s.calendars_to_add_to().len() < 2 {
            return None;
        }
        CalendarFileForm::holding(s, path, account, &mailcraft_engine::cmd::calendar_file(s, path)?)
    }

    /// [`CalendarFileForm::of`] a file at `path` that holds `cal`.
    pub(crate) fn holding(s: &Session, path: &str, account: Option<&str>, cal: &ical::ICalendar) -> Option<CalendarFileForm> {
        // One that isn't of events to add is refused as it's opened, saying why.
        if !mailcraft_engine::brings_events(cal) {
            return None;
        }
        let there = s.already_in_calendars(cal);
        // One left out of the list (issue #496) only when an event is there.
        let offered = |a: &str, c: &str| s.calendar_listed(a, c) || there.iter().any(|t| t.account == a && t.calendar == c);
        let calendars: Vec<(String, String, String)> = s
            .calendars_to_add_to()
            .into_iter()
            .filter(|(account, id)| offered(account, id))
            .map(|(account, id)| {
                let name = calendar_label(s, &account, &id);
                (account, id, name)
            })
            .collect();
        if calendars.len() < 2 {
            return None;
        }
        // A series once, not each occurrence of it that was changed (one may come alone). One with
        // no title isn't added, ticked or not (it's counted as left out): not offered.
        let numbered: Vec<(&ical::CalEvent, usize)> = cal.events.iter().zip(mailcraft_engine::event_numbers(cal)).collect();
        let named = |whole: bool| numbered.iter().filter(move |(e, _)| e.recurrence_id.is_none() == whole && !e.summary.trim().is_empty());
        let mut seen = std::collections::HashSet::new();
        let mut events: Vec<FileEvent> = named(true)
            .chain(named(false))
            .filter(|(_, n)| seen.insert(*n))
            .map(|(e, n)| FileEvent { title: e.summary.trim().to_string(), when: when(s, e), uid: e.uid.clone(), number: *n, on: true })
            .collect();
        events.sort_by_key(|e| e.number);
        if events.is_empty() {
            return None;
        }
        // Where it would have gone unasked: its message's account's default calendar, or the
        // account's on screen; where the first event is already, when one is.
        let its = account.and_then(|a| s.account(a)).or_else(|| s.current_account());
        let default = its.and_then(|a| Some((a.config.id.clone(), s.pim.get(&a.config.id)?.default_calendar()?.id.clone())));
        let here = there.first().map(|t| (t.account.clone(), t.calendar.clone()));
        let at = here.or(default).and_then(|(a, c)| calendars.iter().position(|x| x.0 == a && x.1 == c)).unwrap_or(0);
        Some(CalendarFileForm { path: path.to_string(), events, tasks: cal.tasks.len(), calendars, at, there })
    }

    /// What becomes of the events that are in a calendar already, with the one picked.
    fn notes(&self) -> Vec<String> {
        let Some((account, calendar, _)) = self.calendars.get(self.at) else { return Vec::new() };
        let mut out = Vec::new();
        let added: std::collections::HashSet<&str> = self.events.iter().filter(|e| e.on).map(|e| e.uid.as_str()).collect();
        let count = |f: &dyn Fn(&AlreadyThere) -> bool| self.there.iter().filter(|t| added.contains(t.uid.as_str()) && f(t)).count();
        let is_here = |uid: &str| self.there.iter().any(|t| t.uid == uid && t.account == *account && t.calendar == *calendar);
        let here = count(&|t| t.account == *account && t.calendar == *calendar);
        if here > 0 {
            out.push(tf!("In this calendar already, changed to what the file says: {n}", n = here));
        }
        let moved = count(&|t| t.account == *account && t.calendar != *calendar && !is_here(&t.uid));
        if moved > 0 {
            out.push(tf!("In another calendar of this account, moved to this one: {n}", n = moved));
        }
        for (a, c, name) in self.calendars.iter().filter(|x| x.0 != *account) {
            let n = count(&|t| t.account == *a && t.calendar == *c);
            if n > 0 {
                out.push(tf!("Also in {calendar}, where they stay: {n}", calendar = name, n = n));
            }
        }
        out
    }
}

/// When an event is, as the lists write it: its day alone when it lasts all of it.
fn when(s: &Session, e: &ical::CalEvent) -> String {
    if e.all_day { dates::day_short(e.start.div_euclid(86_400), &s.clock) } else { dates::when_text(e.start, &s.clock) }
}

fn calendar_name(c: &CalendarInfo) -> String {
    if c.id == LOCAL { tl!("Calendar").to_string() } else { crate::i18n::calendar(&c.name).to_string() }
}

/// A calendar's name, with its account's address.
fn calendar_label(s: &Session, account: &str, id: &str) -> String {
    let name = s.pim.get(account).and_then(|p| p.calendars.iter().find(|c| c.id == id)).map(calendar_name).unwrap_or_default();
    format!("{name} · {}", s.account(account).map(|a| a.config.email.as_str()).unwrap_or_default())
}

pub(in crate::dialogs) fn draw(ui: &mut Ui, d: &mut Dialog, s: &Session, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    match d {
        Dialog::CalendarFile(f) => calendar_file(ui, f, t, acts),
        Dialog::ChooseCalendars { account } => choose(ui, s, t, account, acts),
        // Every other kind is shown by its own group (`body`).
        _ => true,
    }
}

fn calendar_file(ui: &mut Ui, f: &mut CalendarFileForm, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    title(ui, t, "Add to calendar");
    ui.scope(|ui| file_events(ui, t, &mut f.events));
    if f.tasks > 0 {
        ui.label(RichText::new(tf!("Tasks in it, added to the account's: {n}", n = f.tasks)).color(t.dim).small());
    }
    ui.add_space(8.0);
    label_over(ui, t, "Calendar");
    let shown = f.calendars.get(f.at).map(|c| c.2.clone()).unwrap_or_default();
    let r = egui::ComboBox::from_id_salt("calendar-file-calendar")
        .width(ui.available_width())
        .selected_text(shown)
        .show_choices(ui, |ui| {
            for (i, c) in f.calendars.iter().enumerate() {
                ui.selectable_value(&mut f.at, i, &c.2);
            }
        })
        .response
        .accessible_name(tl!("Calendar"));
    let all: Vec<usize> = (0..f.calendars.len()).collect();
    crate::drop_down::keys(ui, &r, &mut f.at, &all);
    for note in f.notes() {
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(note).color(t.dim).small()).wrap());
    }
    let picked: Vec<usize> = f.events.iter().filter(|e| e.on).map(|e| e.number).collect();
    let (ok, cancel) = buttons(ui, t, "Add", !picked.is_empty() || f.tasks > 0);
    if ok && let Some((account, calendar, _)) = f.calendars.get(f.at) {
        acts.push(Action::OpenCalendarFile {
            path: f.path.clone(),
            account: account.clone(),
            calendar: calendar.clone(),
            only: (picked.len() < f.events.len()).then_some(picked),
        });
        return false;
    }
    !cancel
}

/// A file's events, each with when it is; several, ticked to be added.
fn file_events(ui: &mut Ui, t: &Tokens, events: &mut [FileEvent]) {
    let several = events.len() > 1;
    if several {
        let all = events.iter().all(|e| e.on);
        let mut on = all;
        if crate::widgets::checkbox_wrapped(ui, &mut on, tl!("Select all")).changed() {
            events.iter_mut().for_each(|e| e.on = on);
        }
        ui.add_space(4.0);
    }
    let rows = events.len();
    ui.spacing_mut().item_spacing.y = 0.0;
    egui::ScrollArea::vertical().id_salt("calendar-file-events").max_height(ROW_H * ROWS).show_rows(ui, ROW_H, rows, |ui, range| {
        for e in events.get_mut(range).into_iter().flatten() {
            let row = |ui: &mut Ui| {
                ui.set_width(ui.available_width());
                ui.set_min_height(ROW_H);
                if several {
                    crate::widgets::checkbox_truncated(ui, &mut e.on, &e.title);
                } else {
                    ui.add(egui::Label::new(RichText::new(&e.title).color(t.text)).truncate());
                }
                ui.spacing_mut().interact_size.y = 0.0;
                ui.horizontal(|ui| {
                    // Under the title, past its tick box.
                    if several {
                        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing + ui.spacing().item_spacing.x);
                    }
                    ui.label(RichText::new(crate::i18n::date(&e.when)).color(t.dim).small());
                });
            };
            ui.allocate_ui(vec2(ui.available_width(), ROW_H), row);
        }
    });
}

/// The calendars an account has of its own or is subscribed to: those of people opened beside
/// them, and shared mailboxes', come and go with those.
fn choosable<'a>(s: &'a Session, account: &str) -> Vec<&'a CalendarInfo> {
    s.pim.get(account).map(|p| p.calendars.iter().filter(|c| !c.id.starts_with("shared:")).collect()).unwrap_or_default()
}

/// Whether there's a choice of calendars to list in this account.
pub(crate) fn can_choose(s: &Session, account: &str) -> bool {
    choosable(s, account).len() > 1
}

fn choose(ui: &mut Ui, s: &Session, t: &Tokens, account: &str, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    title(ui, t, "Choose calendars");
    let email = s.account(account).map(|a| a.config.email.clone()).unwrap_or_default();
    ui.add(egui::Label::new(RichText::new(email).color(t.text)).truncate());
    ui.add_space(4.0);
    let about = tl!("The calendars ticked are listed in Calendar. The others stay as they are on the server, and aren't shown.");
    ui.add(egui::Label::new(RichText::new(about).color(t.dim)).wrap());
    ui.add_space(8.0);
    let default = s.pim.get(account).and_then(|p| p.default_calendar()).map(|c| c.id.clone());
    egui::ScrollArea::vertical().id_salt("choose-calendars").max_height(320.0).show(ui, |ui| {
        for c in choosable(s, account) {
            let mut on = s.calendar_listed(account, &c.id);
            let name = calendar_name(c);
            // The one new events go to: left out, what's made here would be nowhere to be seen.
            let is_default = default.as_deref() == Some(c.id.as_str());
            let r = ui.add_enabled_ui(!(is_default && on), |ui| crate::widgets::checkbox_wrapped(ui, &mut on, &name)).inner;
            if is_default {
                r.on_disabled_hover_text(tl!("New events and invitations go to this calendar"));
            } else if r.changed() {
                acts.push(Action::Run("calendar.list", json!({"account": account, "calendar": c.id, "listed": on})));
            }
            if is_web_calendar(&c.id) {
                ui.label(RichText::new(tl!("read-only")).color(t.faint).small());
            }
        }
    });
    close_row(ui)
}
