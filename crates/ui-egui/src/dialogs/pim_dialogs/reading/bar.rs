//! The read view's toolbar (issue #429), what's needed less than when and where a meeting is:
//! Delete, Show as, the reminder, Private, Reply, Forward, and ⋯ for the rest. Show as, the
//! reminder and Private are the user's own and change at once, as a setting does; one line,
//! fitted to the window (labels go before buttons do).

use super::*;
use crate::calendar::show_as_label;
use mailcraft_engine::model::ical::{Privacy, ShowAs};

/// The toolbar.
pub(super) fn bar(ui: &mut Ui, s: &Session, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    let Some(uid) = f.uid.clone() else { return };
    crate::widgets::fitted_toolbar(ui, egui::Id::unique(("event-read-bar", ui.ctx().viewport_id())), |ui| {
        crate::bidi::horizontal(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            if !f.read_only {
                delete(ui, t, f, &uid, acts);
                widgets::group_sep(ui, t);
                own(ui, t, f, acts);
                widgets::group_sep(ui, t);
            }
            reply(ui, s, t, f, acts);
            if f.can_forward && widgets::tool_button(ui, Icon::Forward, "Forward", t, true).clicked() {
                let occurrence = f.occurrence.filter(|_| f.recurring || f.this_occurrence);
                acts.push(Action::Dialog(crate::Dialog::PassMeeting(PassForm::new(Passing::Forward, &uid, &f.summary, occurrence))));
            }
            more(ui, t, f, &uid, acts);
        });
    });
}

/// Delete: an occurrence of a series asks which (this one, or the series), as the form's buttons
/// do; the user's own meeting with guests asks how they're told (issue #235).
fn delete(ui: &mut Ui, t: &Tokens, f: &EventForm, uid: &str, acts: &mut Vec<Action>) {
    let gone = |occurrence: Option<i64>| {
        if f.asks_cancel {
            Action::Dialog(crate::Dialog::CancelMeeting(CancelForm::new(uid, &f.summary, occurrence)))
        } else {
            Action::Submit("event.delete", json!({"uid": uid, "occurrence": occurrence}))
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

/// Show as, the reminder and Private: the user's own, changed at once (no new version for the
/// guests: `same_for_guests`), here and in the form.
fn own(ui: &mut Ui, t: &Tokens, f: &mut EventForm, acts: &mut Vec<Action>) {
    // Its words translated already: shown as they are.
    let shown = show_as_label(f.show_as).to_string();
    let r = widgets::menu_tool_button(ui, Icon::Availability, &shown, t, true);
    let mut show_as = f.show_as;
    crate::menus::drop_down(&r).show(|ui| {
        for s in ShowAs::ALL {
            if ui.add(egui::Button::selectable(show_as == s, show_as_label(s))).clicked() {
                show_as = s;
                ui.close();
            }
        }
    });
    if show_as != f.show_as {
        f.show_as = show_as;
        change(f, acts, "showAs", json!(show_as.code()));
    }
    let label = reminder_label(f.reminder);
    let r = widgets::menu_tool_button(ui, Icon::Bell, &label, t, true);
    let mut reminder = f.reminder;
    crate::menus::drop_down(&r).show(|ui| {
        egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
            for c in std::iter::once(None).chain(REMINDER_CHOICES.iter().map(|m| Some(*m))) {
                if ui.add(egui::Button::selectable(reminder == c, reminder_label(c))).clicked() {
                    reminder = c;
                    ui.close();
                }
            }
        });
    });
    if reminder != f.reminder {
        f.reminder = reminder;
        // None is none at all: the calendar's others went with it, as the button says.
        if reminder.is_none() {
            f.more_reminders.clear();
        }
        let all: Vec<i64> = f.reminder.into_iter().chain(f.more_reminders.iter().copied()).collect();
        change(f, acts, "reminders", json!(all));
    }
    let private = f.privacy != Privacy::Public;
    if widgets::tool_toggle(ui, Icon::Lock, "Private", t, private).clicked() {
        f.privacy = if private { Privacy::Public } else { Privacy::Private };
        change(f, acts, "privacy", json!(f.privacy.code()));
    }
}

/// What's changed at once, as `key`: saved as it's chosen, to this occurrence alone when it was
/// opened alone.
fn change(f: &EventForm, acts: &mut Vec<Action>, key: &str, value: Value) {
    let Some(uid) = &f.uid else { return };
    let mut p = json!({"uid": uid});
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

/// ⋯: Print, and handing the user's place to someone else (issue #254).
fn more(ui: &mut Ui, t: &Tokens, f: &EventForm, uid: &str, acts: &mut Vec<Action>) {
    let r = widgets::more_pill(ui, "More actions", t);
    crate::menus::drop_down(&r).show(|ui| {
        // As the form has it (issue #329).
        if ui.button(tl!("Print")).clicked() {
            acts.push(Action::PrintItem(crate::PrintWhat::Event(f.params())));
            ui.close();
        }
        if f.can_delegate && ui.button(tl!("Delegate…")).clicked() {
            let occurrence = f.occurrence.filter(|_| f.recurring || f.this_occurrence);
            acts.push(Action::Dialog(crate::Dialog::PassMeeting(PassForm::new(Passing::Delegate, uid, &f.summary, occurrence))));
            ui.close();
        }
    });
}
