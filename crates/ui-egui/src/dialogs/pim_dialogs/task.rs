//! The task form: a task's title, its start and due days, status, how far along, priority,
//! reminder, how it repeats, categories and notes, as Outlook's task window has them.

use mailcraft_engine::model::pim::{Task, TaskPriority, TaskStatus};

use super::*;

/// A task being added or edited.
#[derive(Clone, Debug, Default)]
pub struct TaskForm {
    /// `None`: a new task.
    pub uid: Option<String>,
    /// The accounts that can take it: (account id, its address); the one chosen.
    pub accounts: Vec<(String, String)>,
    pub account: usize,
    /// The CalDAV task lists it can go in (issue #201): (account id, list id, name, whether it's
    /// the account's default), those the user may write to; the one chosen, and the one it was in.
    pub lists: Vec<(String, String, String, bool)>,
    pub list: String,
    pub was_in: String,
    /// It's in a task list the user may only read: shown, not changed.
    pub read_only: bool,
    /// Its item on the server holds occurrences changed on their own: shown, not changed.
    pub partial: bool,
    pub title: String,
    pub notes: String,
    /// Local `YYYY-MM-DD`, or empty for none.
    pub start: String,
    pub due: String,
    /// The times of day those days came with from elsewhere (Nextcloud's Tasks), shown beside
    /// them and kept when they're changed here (issue #294); empty for none.
    pub start_time: String,
    pub due_time: String,
    pub status: TaskStatus,
    pub percent: u8,
    pub priority: TaskPriority,
    /// Its reminder: on, and when (local `YYYY-MM-DD`, and its time as typed, shown on the
    /// clock File › Options sets).
    pub remind: bool,
    pub reminder_date: String,
    pub reminder_time: String,
    /// Times are shown on a 12-hour clock (File › Options).
    pub hours12: bool,
    /// Days are shown and typed in this order (File › Options › Dates, issue #162).
    pub dates: dates::DateOrder,
    pub repeat: Repeat,
    pub categories: Vec<String>,
    pub all_categories: Vec<(String, u8)>,
    pub done: bool,
    /// A new task made from a message: its `Message-ID`, which the task links to (issue #325).
    pub message: String,
    /// An existing task links to the message it was made from: it can be opened from here.
    pub linked: bool,
    pub error: Option<String>,
}

/// A task's day (UTC midnight) as the form shows it.
fn day_text(day: Option<i64>) -> String {
    day.map(|d| dates::day_string(d.div_euclid(86_400))).unwrap_or_default()
}

/// What Status is called.
pub fn status_label(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::NotStarted => "Not started",
        TaskStatus::InProgress => "In progress",
        TaskStatus::Completed => "Completed",
        TaskStatus::Waiting => "Waiting on someone else",
        TaskStatus::Deferred => "Deferred",
    }
}

/// What Priority is called.
fn priority_label(p: TaskPriority) -> &'static str {
    match p {
        TaskPriority::Low => "Low",
        TaskPriority::Normal => "Normal",
        TaskPriority::High => "High",
    }
}

impl TaskForm {
    /// A new task, due on `due` (a day) when given; in the account on screen, or in the task list
    /// shown alone (issue #201), as Outlook puts a new item in the folder it shows.
    pub fn new(s: &Session, due: Option<i64>) -> TaskForm {
        let accounts: Vec<(String, String)> = s.accounts.iter().map(|a| (a.config.id.clone(), a.config.email.clone())).collect();
        let lists = writable_lists(s);
        let shown = s.shown_task_list().and_then(|l| lists.iter().find(|x| x.1 == l));
        let current = match shown {
            Some(l) => l.0.clone(),
            None => s.current_account().map(|a| a.config.id.clone()).unwrap_or_default(),
        };
        TaskForm {
            account: accounts.iter().position(|a| a.0 == current).unwrap_or(0),
            accounts,
            list: shown.map(|l| l.1.clone()).unwrap_or_default(),
            lists,
            due: day_text(due),
            hours12: s.clock.style.hours12,
            dates: s.clock.style.order,
            all_categories: all_categories(s, &[]),
            ..Default::default()
        }
    }

    /// An existing task.
    pub fn open(s: &Session, uid: &str) -> Option<TaskForm> {
        let r = s.find_task(uid)?;
        let t: &Task = &r.task;
        let (reminder_date, reminder_time) = match t.reminder {
            Some(at) => (local_date(at, s), local_time(at, s)),
            None => (String::new(), crate::i18n::time_box(9, 0, s.clock.style)),
        };
        let partial = s.task_partial(uid);
        let read_only = partial || s.pim.get(&r.account).is_some_and(|p| !p.task_list_writable(&r.list));
        Some(TaskForm {
            uid: Some(uid.to_string()),
            accounts: vec![(r.account.clone(), String::new())],
            lists: writable_lists(s),
            list: r.list.clone(),
            was_in: r.list.clone(),
            read_only,
            partial,
            title: t.title.clone(),
            notes: t.notes.clone(),
            start: day_text(t.start),
            due: day_text(t.due),
            start_time: t.start_at().map(|at| local_time(at, s)).unwrap_or_default(),
            due_time: t.due_at().map(|at| local_time(at, s)).unwrap_or_default(),
            status: t.status,
            percent: t.percent,
            priority: t.priority,
            remind: t.reminder.is_some(),
            reminder_date,
            reminder_time,
            hours12: s.clock.style.hours12,
            dates: s.clock.style.order,
            repeat: Repeat::from_rrule(t.rrule.as_deref()),
            categories: t.categories.clone(),
            all_categories: all_categories(s, &t.categories),
            done: t.is_done(),
            linked: t.message_id().is_some(),
            ..Default::default()
        })
    }

    pub(crate) fn params(&self) -> Value {
        let reminder = if self.remind {
            let date = if self.reminder_date.trim().is_empty() { self.due.trim() } else { self.reminder_date.trim() };
            json!(format!("{date}T{}", time_param(&self.reminder_time)))
        } else {
            json!("none")
        };
        let mut p = json!({
            "title": self.title.trim(),
            "notes": self.notes,
            "start": self.start.trim(),
            "due": self.due.trim(),
            "status": self.status.code(),
            "percent": self.percent.min(100),
            "priority": self.priority.code(),
            "reminder": reminder,
            "repeat": self.repeat.param(),
            "categories": self.categories,
        });
        match &self.uid {
            Some(u) => p["uid"] = json!(u),
            None => {
                if let Some((a, _)) = self.accounts.get(self.account) {
                    p["account"] = json!(a);
                }
                if !self.message.is_empty() {
                    p["message"] = json!(self.message);
                }
            }
        }
        // The list chosen, when one was (a new task goes to the account's default otherwise).
        if !self.list.is_empty() && self.list != self.was_in {
            p["list"] = json!(self.list);
        }
        p
    }

    /// The task lists of the account chosen that it can go in: (id, name, the default).
    fn account_lists(&self) -> Vec<(String, String, bool)> {
        let Some((account, _)) = self.accounts.get(self.account) else { return Vec::new() };
        self.lists.iter().filter(|l| &l.0 == account).map(|l| (l.1.clone(), l.2.clone(), l.3)).collect()
    }
}

/// Every account's task lists the user may write to: (account, list, name, its default).
fn writable_lists(s: &Session) -> Vec<(String, String, String, bool)> {
    s.task_lists()
        .into_iter()
        .filter(|(_, l)| !l.read_only && !l.foreign)
        .map(|(a, l)| {
            let default = s.pim.get(a).and_then(|p| p.default_task_list()).is_some_and(|d| d.id == l.id);
            (a.to_string(), l.id.clone(), l.name.clone(), default)
        })
        .collect()
}

/// The categories chosen, each a small chip in a tint of its colour with the text's colour (a
/// click takes it off), then Categorize, a drop-down of them all with their colours. Every one
/// was an outlined pill in its colour, the loudest thing in the form, and a chosen one white on
/// its colour (on yellow, unreadable).
pub(super) fn category_chips(ui: &mut Ui, t: &Tokens, all: &[(String, u8)], chosen: &mut Vec<String>) {
    let colour = |name: &str| all.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)).map_or(t.dim, |(_, c)| theme::category_color(*c, t.dark));
    let dot_and = |name: &str, colour: Color32, tail: &str| {
        let mut job = egui::text::LayoutJob::default();
        let font = theme::regular(crate::sizes::CAPTION);
        job.append("●", 0.0, egui::TextFormat { font_id: font.clone(), color: colour, ..Default::default() });
        job.append(crate::i18n::category(name), 4.0, egui::TextFormat { font_id: font.clone(), color: t.text, ..Default::default() });
        if !tail.is_empty() {
            job.append(tail, 6.0, egui::TextFormat { font_id: font, color: t.dim, ..Default::default() });
        }
        job
    };
    ui.horizontal_wrapped(|ui| {
        for name in chosen.clone() {
            let c = colour(&name);
            let chip = egui::Button::new(dot_and(&name, c, "×")).fill(c.gamma_multiply(0.18)).stroke(egui::Stroke::NONE).corner_radius(10);
            if ui.add(chip).on_hover_text(tl!("Take it off")).clicked() {
                chosen.retain(|x| !x.eq_ignore_ascii_case(&name));
            }
        }
        let r = widgets::dropdown_label(ui, tl!("Categorize"), t);
        crate::menus::drop_down(&r).close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside).show(|ui| {
            for (name, c) in all {
                let mut on = chosen.iter().any(|x| x.eq_ignore_ascii_case(name));
                if ui.checkbox(&mut on, dot_and(name, theme::category_color(*c, t.dark), "")).changed() {
                    if on {
                        chosen.push(name.clone());
                    } else {
                        chosen.retain(|x| !x.eq_ignore_ascii_case(name));
                    }
                }
            }
        });
    });
}

/// A drop-down of a form, `width` wide, `name`d for a screen reader (its row's name is painted).
fn choice<T: PartialEq + Copy>(ui: &mut Ui, id: &str, name: &str, width: f32, value: &mut T, options: &[T], label: impl Fn(T) -> &'static str) {
    ui.allocate_ui_with_layout(vec2(width, FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
        let r = egui::ComboBox::from_id_salt(id)
            .width(width - 6.0)
            .selected_text(tl!(label(*value)))
            .show_choices(ui, |ui| {
                for o in options {
                    ui.selectable_value(value, *o, tl!(label(*o)));
                }
            })
            .response
            .accessible_name(name);
        crate::drop_down::keys(ui, &r, value, options);
    });
}

/// The time of day a day came with from elsewhere, beside it while it has a day (issue #294).
fn time_kept(ui: &mut Ui, t: &Tokens, day: &str, time: &str) {
    if !day.trim().is_empty() && !time.is_empty() {
        ui.add_space(6.0);
        // On the line the date box is on.
        ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.label(RichText::new(time).color(t.dim));
        });
    }
}

pub fn task(ui: &mut Ui, f: &mut TaskForm, t: &Tokens, acts: &mut Vec<Action>) -> bool {
    ui.set_width(crate::dialogs::form_width(ui, crate::sizes::DIALOG_L));
    form_header(ui, t, Ok(Icon::Task), if f.uid.is_some() { "Task" } else { "New task" });
    title_field(ui, &mut f.title);
    form_row(ui, t, true, Some(Icon::Calendar), "Start date", |ui| {
        date_pick::date_field(ui, t, "task-start", &mut f.start, f.dates, Some(tl!("None")));
        time_kept(ui, t, &f.start, &f.start_time);
    });
    form_row(ui, t, true, Some(Icon::Flag), "Due date", |ui| {
        date_pick::date_field(ui, t, "task-due", &mut f.due, f.dates, Some(tl!("None")));
        time_kept(ui, t, &f.due, &f.due_time);
    });
    let before = f.status;
    form_row(ui, t, true, Some(Icon::Task), "Status", |ui| {
        choice(ui, "task-status", tl!("Status"), CHOICE_W, &mut f.status, &TaskStatus::ALL, status_label);
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.add(egui::DragValue::new(&mut f.percent).range(0..=100).suffix("%"));
            ui.label(RichText::new(tl!("complete")).color(t.dim));
        });
    });
    // Status and percent go together, as Outlook keeps them.
    if f.status != before {
        f.percent = match f.status {
            TaskStatus::Completed => 100,
            TaskStatus::NotStarted => 0,
            _ if before == TaskStatus::Completed => 0,
            _ => f.percent,
        };
    }
    form_row(ui, t, true, Some(Icon::Priority), "Priority", |ui| {
        choice(
            ui,
            "task-priority",
            tl!("Priority"),
            CHOICE_W,
            &mut f.priority,
            &[TaskPriority::Low, TaskPriority::Normal, TaskPriority::High],
            priority_label,
        );
    });
    form_row(ui, t, true, Some(Icon::Bell), "Reminder", |ui| {
        ui.allocate_ui_with_layout(vec2(90.0, FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
            ui.checkbox(&mut f.remind, tl!("Remind me"));
        });
        if f.remind {
            if f.reminder_date.trim().is_empty() {
                f.reminder_date = f.due.trim().to_string();
            }
            date_pick::date_field(ui, t, "task-reminder", &mut f.reminder_date, f.dates, None);
            time_field(ui, &mut f.reminder_time, 9, f.hours12);
        }
    });
    repeat_row(ui, t, "task-repeat", &mut f.repeat);
    if !f.all_categories.is_empty() {
        form_row(ui, t, true, Some(Icon::Tag), "Categories", |ui| {
            category_chips(ui, t, &f.all_categories, &mut f.categories);
        });
    }
    // Its task list, where the account has several (issue #201); a new one in the account's
    // default until another is picked. Picking one for a task moves it there.
    let lists = f.account_lists();
    // Another account chosen: its own default list.
    if !lists.iter().any(|l| l.0 == f.list) && f.uid.is_none() {
        f.list = lists.iter().find(|l| l.2).map(|l| l.0.clone()).unwrap_or_default();
    }
    if lists.len() > 1 && !f.read_only {
        let shown = lists.iter().find(|l| l.0 == f.list).map(|l| l.1.clone()).unwrap_or_default();
        form_row(ui, t, true, Some(Icon::Task), "Task list", |ui| {
            ui.allocate_ui_with_layout(vec2(260.0, FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
                let r = egui::ComboBox::from_id_salt("task-list")
                    .width(254.0)
                    .selected_text(shown)
                    .show_choices(ui, |ui| {
                        for (id, name, _) in &lists {
                            ui.selectable_value(&mut f.list, id.clone(), name);
                        }
                    })
                    .response
                    .accessible_name(tl!("Task list"));
                let ids: Vec<String> = lists.iter().map(|l| l.0.clone()).collect();
                crate::drop_down::keys(ui, &r, &mut f.list, &ids);
            });
        });
    }
    if f.read_only {
        ui.add_space(4.0);
        let why = if f.partial {
            tl!("Occurrences of this task were changed on their own elsewhere: change it there.")
        } else {
            tl!("This task is in a task list that can't be changed here.")
        };
        ui.label(RichText::new(why).color(t.dim).small());
    }
    if f.uid.is_none() && f.accounts.len() > 1 {
        let name = f.accounts.get(f.account).map(|a| a.1.clone()).unwrap_or_default();
        form_row(ui, t, true, Some(Icon::Person), "Account", |ui| {
            ui.allocate_ui_with_layout(vec2(260.0, FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
                let r = egui::ComboBox::from_id_salt("task-account")
                    .width(254.0)
                    .selected_text(name)
                    .show_choices(ui, |ui| {
                        for (i, a) in f.accounts.iter().enumerate() {
                            ui.selectable_value(&mut f.account, i, &a.1);
                        }
                    })
                    .response
                    .accessible_name(tl!("Account"));
                let all: Vec<usize> = (0..f.accounts.len()).collect();
                crate::drop_down::keys(ui, &r, &mut f.account, &all);
            });
        });
    }
    // The message it was made from (issue #325), in a window of its own.
    if let Some(uid) = f.uid.as_ref().filter(|_| f.linked) {
        form_row(ui, t, true, Some(Icon::Read), "Message", |ui| {
            ui.allocate_ui_with_layout(vec2(ui.available_width(), FIELD_H), crate::bidi::row_from_start(egui::Align::Center), |ui| {
                if ui.link(RichText::new(tl!("Open the message")).color(t.accent)).clicked() {
                    acts.push(Action::Run("task.openMessage", json!({"uid": uid})));
                }
            });
        });
    }
    egui::ScrollArea::vertical().id_salt("task-notes").max_height(NOTES_MAX_H).show(ui, |ui| {
        area(ui, &mut f.notes, tl!("Notes"), 4);
    });
    if f.repeat != Repeat::Never {
        ui.add_space(4.0);
        ui.label(RichText::new(tl!("Marked complete, it comes back on its next due date.")).color(t.faint).small());
    }
    if let Some(e) = &f.error {
        ui.add_space(6.0);
        crate::dialogs::field_error(ui, t, e);
    }
    footer_rule(ui, t);
    let mut keep = true;
    let ready = !f.title.trim().is_empty() && !f.read_only;
    let (mut saved, mut cancel) = (false, false);
    crate::dialogs::button_row_from(
        ui,
        |ui| {
            // As the form has it, saved or not, as Outlook prints an open form (issue #329).
            if widgets::secondary(ui, "Print").clicked() {
                acts.push(Action::PrintItem(crate::PrintWhat::Task(f.params())));
            }
            if let Some(uid) = f.uid.clone().filter(|_| !f.read_only) {
                if widgets::secondary(ui, "Delete").clicked() {
                    acts.push(Action::Submit("task.delete", json!({"uid": uid})));
                }
                let mark = if f.done { "Mark not complete" } else { "Mark complete" };
                if widgets::secondary(ui, mark).clicked() {
                    acts.push(Action::Submit("task.complete", json!({"uid": uid, "done": !f.done})));
                }
            }
        },
        |ui| {
            cancel = widgets::secondary(ui, "Cancel").clicked();
            saved = widgets::primary_button(ui, "Save", t, ready).clicked();
        },
    );
    if saved {
        f.error = None;
        acts.push(Action::Submit(if f.uid.is_some() { "task.update" } else { "task.create" }, f.params()));
    }
    if cancel {
        keep = false;
    }
    keep
}
