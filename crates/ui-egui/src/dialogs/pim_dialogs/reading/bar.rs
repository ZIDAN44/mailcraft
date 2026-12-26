//! The read view's toolbar (issue #429), what's needed less than when and where a meeting is:
//! Edit, Delete, Show as, the reminder, Private, Reply, Forward, and ⋯ for the rest. Show as, the
//! reminder and Private are the user's own and change at once, as a setting does; one line,
//! fitted to the window (labels go before buttons do).

use super::*;
use crate::calendar::show_as_label;
use mailcraft_engine::model::ical::{Privacy, ShowAs};

/// The toolbar, Edit first, as Outlook's (issue #517: it was at the window's far corner). Whether
/// that was clicked.
pub(super) fn bar(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) -> bool {
    let Some(uid) = f.uid.clone() else { return false };
    let mut edit = false;
    crate::widgets::fitted_toolbar(ui, egui::Id::unique(("event-read-bar", ui.ctx().viewport_id())), |ui| {
        crate::bidi::horizontal(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if !f.read_only {
                edit = widgets::tool_button(ui, Icon::Edit, "Edit", t, true).clicked();
                delete(ui, t, f, &uid, acts);
                widgets::group_sep(ui, t);
                own(ui, t, f, acts);
                widgets::group_sep(ui, t);
            }
            reply(ui, s, t, f, acts);
            if f.can_forward && widgets::tool_button(ui, Icon::Forward, "Forward", t, true).clicked() {
                let occurrence = f.occurrence.filter(|_| f.recurring || f.this_occurrence);
                acts.push(Action::Dialog(crate::Dialog::PassMeeting(PassForm::new(
                    Passing::Forward,
                    Some(&f.account),
                    &uid,
                    &f.summary,
                    occurrence,
                ))));
            }
            more(ui, s, t, f, &uid, acts);
        });
    });
    edit
}

/// Delete: an occurrence of a series asks which (this one, or the series); the user's own meeting with guests asks how they're told (issue #235).
fn delete(ui: &mut Ui, t: &Tokens, f: &EventForm, uid: &str, acts: &mut Vec<Action>) {
    let gone = |occurrence: Option<i64>| {
        if f.asks_cancel {
            Action::Dialog(crate::Dialog::CancelMeeting(CancelForm::new(&f.account, f.calendar_was.as_deref(), uid, &f.summary, occurrence)))
        } else {
            Action::Submit("event.delete", json!({"account": f.account, "uid": uid, "occurrence": occurrence, "shownIn": f.calendar_was}))
        }
    };
    if !(f.recurring || f.this_occurrence) {
        if widgets::tool_button(ui, Icon::Delete, "Delete", t, true).clicked() {
            acts.push(gone(None));
        }
        return;
    }
    let r = widgets::menu_tool_button(ui, Icon::Delete, "Delete", t, true);
    crate::menus::drop_down(&r).show(|ui| {
        if ui.button(tl!("Delete this occurrence")).clicked() {
            acts.push(gone(f.occurrence));
            ui.close();
        }
        if !f.this_occurrence && ui.button(tl!("Delete the series")).clicked() {
            acts.push(gone(None));
            ui.close();
        }
    });
}

/// Show as, the reminder and Private: the user's own, changed at once, with no new version for
/// the guests (`same_for_guests`; a guest's copy keeps its organizer's). Private on the user's
/// own meeting is its guests' to know: in its form alone, where Save tells them.
fn own(ui: &mut Ui, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    for (key, value) in choices(ui, t, f, false) {
        change(f, acts, key, value);
    }
}

/// The form's toolbar (issue #429): Delete where the read view has it (issue #517); Show as, the
/// reminder and Private, saved with the rest; Show time only beside Private once it's on, and Add
/// reminder in the reminder's list where the calendar keeps more than one; Print.
pub(in super::super) fn form_bar(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    crate::widgets::fitted_toolbar(ui, egui::Id::unique(("event-form-bar", ui.ctx().viewport_id())), |ui| {
        crate::bidi::horizontal(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if !f.read_only {
                if let Some(uid) = f.uid.clone() {
                    delete(ui, t, f, &uid, acts);
                    widgets::group_sep(ui, t);
                }
                choices(ui, t, f, true);
                widgets::group_sep(ui, t);
            }
            // As the form has it, saved or not, as Outlook prints an open form (issue #329).
            if widgets::tool_button(ui, Icon::Print, "Print", t, true).clicked() {
                acts.push(Action::PrintItem(crate::PrintWhat::Event(f.params())));
            }
            if f.uid.is_some() {
                let r = widgets::more_pill(ui, "More actions", t);
                crate::menus::drop_down(&r).show(|ui| super::super::meeting::copying::item(ui, s, f));
            }
        });
    });
    ui.add_space(crate::sizes::GAP_S);
}

/// Show as, the reminder and Private as toolbar buttons, `f` changed as they're chosen: what
/// changed, as the commands' keys and values. `form`: the form's, with its more ([`form_bar`]).
fn choices(ui: &mut Ui, t: &Tokens, f: &mut EventForm, form: bool) -> Vec<(&'static str, Value)> {
    let mut changed = Vec::new();
    // Its words translated already: shown as they are.
    let shown = show_as_label(f.show_as).to_string();
    let r = widgets::menu_tool_button(ui, Icon::Availability, &shown, t, true).on_hover_text(tl!("Show as"));
    said_as(ui, &r, "Show as", &shown);
    let mut show_as = f.show_as;
    crate::menus::drop_down(&r).show(|ui| {
        for s in ShowAs::ALL {
            let label = RichText::new(show_as_label(s));
            let label = if s == ShowAs::OutOfOffice { label.color(crate::panes::calendar::AWAY) } else { label };
            if ui.add(egui::Button::selectable(show_as == s, label)).clicked() {
                show_as = s;
                ui.close();
            }
        }
    });
    if show_as != f.show_as {
        f.show_as = show_as;
        changed.push(("showAs", json!(show_as.code())));
    }
    let label = reminder_label(f.reminder);
    let r = widgets::menu_tool_button(ui, Icon::Bell, &label, t, true).on_hover_text(tl!("Reminder"));
    said_as(ui, &r, "Reminder", &label);
    let mut reminder = f.reminder;
    // One set elsewhere (another app, a server) stays offered as it is.
    let mut offered: Vec<Option<i64>> = std::iter::once(None).chain(REMINDER_CHOICES.iter().map(|m| Some(*m))).collect();
    if !offered.contains(&f.reminder) {
        offered.push(f.reminder);
    }
    let another = if form { reminders::another(f) } else { None };
    let mut add = false;
    crate::menus::drop_down(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for c in offered.iter().copied() {
                if ui.add(egui::Button::selectable(reminder == c, reminder_label(c))).clicked() {
                    reminder = c;
                    ui.close();
                }
            }
        });
        if another.is_some() {
            ui.separator();
            if ui.button(tl!("Add reminder")).clicked() {
                add = true;
                ui.close();
            }
        }
    });
    if let (true, Some(m)) = (add, another) {
        f.more_reminders.push(m);
    }
    if reminder != f.reminder {
        f.reminder = reminder;
        // None is none at all: the calendar's others went with it, as the button says.
        if reminder.is_none() {
            f.more_reminders.clear();
        }
        let all: Vec<i64> = f.reminder.into_iter().chain(f.more_reminders.iter().copied()).collect();
        changed.push(("reminders", json!(all)));
    }
    let private = f.privacy != Privacy::Public;
    let tells = !form && !f.is_guest() && !f.attendees.is_empty();
    if !tells && widgets::tool_toggle(ui, Icon::Lock, "Private", t, private).clicked() {
        f.privacy = if private { Privacy::Public } else { Privacy::Private };
        changed.push(("privacy", json!(f.privacy.code())));
    }
    // "Show time only" (SOGo's and Thunderbird's third choice): the form's, once it's private.
    if form && f.privacy != Privacy::Public {
        let time_only = f.privacy == Privacy::Confidential;
        if widgets::tool_toggle(ui, Icon::Clock, "Show time only", t, time_only).clicked() {
            f.privacy = if time_only { Privacy::Private } else { Privacy::Confidential };
        }
    }
    changed
}

/// A toolbar button showing its choice (`Busy`, `15 minutes`) named for a screen reader by what
/// it's the choice of too: "Reminder: 15 minutes".
fn said_as(ui: &Ui, r: &egui::Response, what: &str, shown: &str) {
    let said = format!("{}: {shown}", tl!(what));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), &said));
}

/// What's changed at once, as `key`: saved as it's chosen, to this occurrence alone when it was
/// opened alone.
fn change(f: &EventForm, acts: &mut Vec<Action>, key: &str, value: Value) {
    let Some(uid) = &f.uid else { return };
    let mut p = json!({"account": f.account, "uid": uid, "shownIn": f.calendar_was});
    p[key] = value;
    if f.this_occurrence {
        p["occurrence"] = json!(f.occurrence);
    }
    acts.push(Action::Run("event.update", p));
}

/// Reply: a message to the organizer (someone else's meeting), or Reply all to the guests (the
/// user's own), its subject the meeting's.
fn reply(ui: &mut Ui, s: &Session, t: &Tokens, f: &EventForm, acts: &mut Vec<Action>) {
    let (to, icon, label): (Vec<String>, Icon, &str) = if f.is_guest() {
        let host = f.organizer.as_deref().and_then(|o| mailcraft_engine::model::addr::parse_list(o).ok()).unwrap_or_default();
        (host.into_iter().map(|a| a.email).collect(), Icon::Reply, "Reply")
    } else {
        let mine = super::super::my_addresses(s);
        let guests = f.attendees.iter().filter(|g| g.cutype.is_empty() && !mine.contains(&g.email.to_ascii_lowercase()));
        (guests.map(|g| g.email.clone()).collect(), Icon::ReplyAll, "Reply all")
    };
    if to.is_empty() {
        return;
    }
    if widgets::tool_button(ui, icon, label, t, true).clicked() {
        let pct = mailcraft_engine::model::mailto::percent_encode;
        let to: Vec<String> = to.iter().map(|a| pct(a)).collect();
        let url = format!("mailto:{}?subject={}", to.join(","), pct(&f.summary));
        acts.push(Action::Run("mail.mailto", json!({"url": url})));
        acts.push(Action::FocusMain);
    }
}

/// ⋯: Print, a copy of it as a new event (issue #539), and handing the user's place to someone else (issue #254).
fn more(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, uid: &str, acts: &mut Vec<Action>) {
    let r = widgets::more_pill(ui, "More actions", t);
    crate::menus::drop_down(&r).show(|ui| {
        // As the form has it (issue #329).
        if ui.button(tl!("Print")).clicked() {
            acts.push(Action::PrintItem(crate::PrintWhat::Event(f.params())));
            ui.close();
        }
        if f.can_delegate && ui.button(tl!("Delegate…")).clicked() {
            let occurrence = f.occurrence.filter(|_| f.recurring || f.this_occurrence);
            acts.push(Action::Dialog(crate::Dialog::PassMeeting(PassForm::new(Passing::Delegate, Some(&f.account), uid, &f.summary, occurrence))));
            ui.close();
        }
        super::super::meeting::copying::item(ui, s, f);
    });
}
