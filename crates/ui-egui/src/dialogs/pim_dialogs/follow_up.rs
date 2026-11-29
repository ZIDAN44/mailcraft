//! Follow Up › Custom… and Add Reminder…: the day a flagged message is due, typed or picked from
//! a month, and when it reminds (gap 9); for a flagged message of the To-Do Bar (issue #160),
//! the messages selected, or the message being written (issue #297).

use mailcraft_engine::model::{MessageKey, Summary};

use super::pattern::form_day;
use super::*;

/// What the form flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FollowUpTarget {
    /// A flagged message of the To-Do Bar, as commands name it.
    Todo(String),
    /// The messages selected, this many.
    Selection(usize),
    /// The message being written: its copy in Sent, once it's sent (issue #297).
    Compose,
}

/// Messages being given a day of their own, and a reminder.
#[derive(Clone, Debug)]
pub struct FollowUpForm {
    pub target: FollowUpTarget,
    pub subject: String,
    /// Local `YYYY-MM-DD`, as the date box keeps it.
    pub due: String,
    /// Its reminder: on, and when (local `YYYY-MM-DD`, and its time as typed).
    pub remind: bool,
    pub reminder_date: String,
    pub reminder_time: String,
    pub hours12: bool,
    /// The order dates are shown and typed in (File › Options › Dates).
    pub dates: dates::DateOrder,
}

impl FollowUpForm {
    /// The form for a flagged message of the To-Do Bar, on the day it's due (today, when none).
    pub fn new(s: &Session, key: &MessageKey) -> Option<FollowUpForm> {
        let m = s.todo_message(key)?;
        Some(FollowUpForm::of(s, m, FollowUpTarget::Todo(key.to_id()), false))
    }

    /// The form for the messages selected, as the first is flagged: Custom…, or (`remind`) Add
    /// Reminder…, its reminder on.
    pub fn for_selection(s: &Session, remind: bool) -> Option<FollowUpForm> {
        let n = s.selected_iter().count();
        let first = s.selected_iter().next()?;
        let mut f = FollowUpForm::of(s, first, FollowUpTarget::Selection(n), remind);
        if n > 1 {
            f.subject = tf!("{n} messages selected", n = n);
        }
        Some(f)
    }

    /// The form for the message being written, as it's flagged: Custom…, or (`remind`) Add
    /// Reminder…, its reminder on.
    pub fn for_compose(c: &mailcraft_engine::Compose, clock: &dates::Clock, remind: bool) -> FollowUpForm {
        let f = c.follow_up.unwrap_or_default();
        FollowUpForm::with(clock, c.subject.clone(), f.due, f.reminder, FollowUpTarget::Compose, remind)
    }

    fn of(s: &Session, m: &Summary, target: FollowUpTarget, remind: bool) -> FollowUpForm {
        FollowUpForm::with(&s.clock, m.subject.clone(), s.follow_up_due(m), s.message_reminder(m), target, remind)
    }

    /// The form for something due on `due` (`None`: none yet), reminding at `reminder`.
    fn with(clock: &dates::Clock, subject: String, due: Option<i64>, reminder: Option<i64>, target: FollowUpTarget, remind: bool) -> FollowUpForm {
        let today = dates::today(clock);
        // None yet: nine in the morning of its day (today, when it has none), or the next full
        // hour once that's passed.
        let at = reminder.unwrap_or_else(|| {
            let nine = clock.utc(due.unwrap_or(today).saturating_mul(86_400).saturating_add(9 * 3600));
            if nine > clock.now { nine } else { (clock.now.div_euclid(3600) + 1) * 3600 }
        });
        let c = dates::civil(at, clock);
        FollowUpForm {
            target,
            subject,
            due: dates::day_string(due.unwrap_or(today)),
            remind: remind || reminder.is_some(),
            reminder_date: dates::day_string(clock.local_day(at)),
            reminder_time: crate::i18n::time_box(c.hour, c.minute, clock.style),
            hours12: clock.style.hours12,
            dates: clock.style.order,
        }
    }

    /// The command that flags them so, and its params, when what's typed reads.
    fn command(&self) -> Option<(&'static str, Value)> {
        let day = form_day(&self.due)?;
        let reminder = if self.remind {
            let date = form_day(&self.reminder_date)?;
            crate::i18n::read_time(&self.reminder_time)?;
            json!(format!("{}T{}", dates::day_string(date), time_param(&self.reminder_time)))
        } else {
            json!("none")
        };
        let mut p = json!({"due": dates::day_string(day), "reminder": reminder});
        Some(match &self.target {
            FollowUpTarget::Todo(key) => {
                p["key"] = json!(key);
                ("todo.flag", p)
            }
            FollowUpTarget::Selection(_) => ("mail.flag", p),
            FollowUpTarget::Compose => ("compose.update", json!({"followUp": p})),
        })
    }
}

pub fn follow_up(ui: &mut Ui, f: &mut FollowUpForm, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::sizes::DIALOG_M);
    form_header(ui, t, Ok(Icon::Flag), "Custom");
    let subject = if f.subject.trim().is_empty() { tl!("(no subject)") } else { f.subject.as_str() };
    ui.add(egui::Label::new(RichText::new(subject).color(t.dim)).truncate());
    ui.add_space(6.0);
    form_row(ui, t, true, Some(Icon::Flag), "Due date", |ui| {
        date_pick::date_field(ui, t, "follow-up-due", &mut f.due, f.dates, None);
    });
    form_row(ui, t, true, Some(Icon::Bell), "Reminder", |ui| {
        ui.allocate_ui_with_layout(vec2(90.0, FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.checkbox(&mut f.remind, tl!("Remind me"));
        });
        if f.remind {
            date_pick::date_field(ui, t, "follow-up-reminder", &mut f.reminder_date, f.dates, None);
            time_field(ui, &mut f.reminder_time, 9, f.hours12);
        }
    });
    let run = f.command();
    footer_rule(ui, t);
    let mut keep = true;
    // A row of its own height (issue #220): laid out from the end in all that's left, the
    // buttons were centred in the screen's height, and the window grew to hold it.
    crate::dialogs::button_row(ui, |ui| {
        if widgets::secondary(ui, "Cancel").clicked() {
            keep = false;
        }
        if widgets::primary_button(ui, "OK", t, run.is_some()).clicked()
            && let Some((id, p)) = run
        {
            acts.push(Action::Run(id, p));
            keep = false;
        }
    });
    keep
}
