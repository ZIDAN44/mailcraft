//! The ribbon of Calendar, Tasks, Notes and People: one row of their buttons, Home's and View's
//! (how the module shows what it holds, which Home has too, as Outlook's).

use mailcraft_engine::toolbar::ToolbarItem;

use crate::*;

impl MailApp {
    /// Calendar's toolbar (issue #380: the user's own, or its own): New event, a time free for
    /// everyone, its calendars side by side, Print; the views can be added.
    pub(super) fn ribbon_calendar(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let s = &self.session;
        // Side by side with more than one calendar (with one it changes nothing).
        let shows = |i: &ToolbarItem| i.id != "calendar.sideBySide" || calendars(s) > 1;
        super::toolbar::row(ui, s, &t, Module::Calendar, false, shows, |ui, item, acts| calendar_item(ui, s, t, item.id, acts), acts);
    }

    /// The View tab of the module shown: how it shows what it holds, and the folder pane.
    pub(super) fn ribbon_module_view(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let s = &self.session;
        match s.module {
            Module::Calendar => calendar_views(ui, s, t, acts),
            Module::Tasks => tasks_arrangement(ui, s, t, acts),
            Module::Notes => notes_arrangement(ui, s, t, acts),
            _ => people_views(ui, &mut self.ui, t),
        }
        widgets::group_sep(ui, &t);
        if widgets::tool_toggle(ui, Icon::Folder, "Folder pane", &t, !s.prefs.folder_pane_minimized).clicked() {
            acts.push(Action::Run("view.folderPane", json!({})));
        }
        // Beside the mail (issue #577).
        if crate::app::windows::has_module_window(ui.ctx(), s.module)
            && widgets::tool_button(ui, Icon::PopOut, "Open in new window", &t, true).clicked()
        {
            acts.push(Action::Run("view.moduleWindow", json!({"name": s.module})));
        }
    }

    /// Tasks' toolbar (issue #380): New task, the one picked opened, marked or deleted, Print,
    /// and how they're listed.
    pub(super) fn ribbon_tasks(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let s = &self.session;
        // The task picked in the list.
        let picked = self.ui.task.as_deref().and_then(|u| s.find_task(u));
        let query = &self.ui.tasks_query;
        super::toolbar::row(
            ui,
            s,
            &t,
            Module::Tasks,
            false,
            |_| true,
            |ui, item, acts| {
                let done = picked.as_ref().is_some_and(|r| r.task.is_done());
                match item.id {
                    "task.create" => {
                        if widgets::accent_button(ui, Icon::Task, "New task", &t, s.has_mail_account()).clicked() {
                            acts.push(Action::Dialog(Dialog::new_task(s, None)));
                        }
                    }
                    "task.update" => {
                        if widgets::tool_button(ui, Icon::PopOut, "Open", &t, picked.is_some()).clicked()
                            && let Some(d) = picked.as_ref().and_then(|r| Dialog::open_task(s, &r.task.uid))
                        {
                            acts.push(Action::Dialog(d));
                        }
                    }
                    "task.complete" => {
                        let mark = if done { "Mark not complete" } else { "Mark complete" };
                        if widgets::tool_button(ui, Icon::Task, mark, &t, picked.is_some()).clicked()
                            && let Some(r) = &picked
                        {
                            acts.push(Action::Run("task.complete", json!({"uid": r.task.uid, "done": !done})));
                        }
                    }
                    "task.delete" => {
                        if widgets::tool_button(ui, Icon::Delete, "Delete", &t, picked.is_some()).clicked()
                            && let Some(r) = &picked
                        {
                            acts.push(Action::Run("task.delete", json!({"uid": r.task.uid})));
                        }
                    }
                    // The tasks as they're listed, on paper (issue #329); one alone from its form.
                    "tasks.exportPdf" => {
                        if widgets::tool_button(ui, Icon::Print, "Print", &t, true).clicked() {
                            acts.push(Action::PrintItem(PrintWhat::Tasks(query.clone())));
                        }
                    }
                    "task.arrange" => tasks_arrangement(ui, s, t, acts),
                    id => {
                        super::toolbar::shared_item(ui, s, &t, id, acts);
                    }
                }
            },
            acts,
        );
    }

    /// Notes' toolbar (issue #380): New note, the one being written deleted or coloured, and how
    /// they're listed.
    pub(super) fn ribbon_notes(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        // The note written on, else the one picked.
        let editing = self.ui.note_edit.as_ref().map(|(u, _)| u.clone()).or_else(|| self.ui.note_picked.clone());
        let mut new_note = false;
        let mut deleted = false;
        let s = &self.session;
        super::toolbar::row(
            ui,
            s,
            &t,
            Module::Notes,
            false,
            |_| true,
            |ui, item, acts| match item.id {
                "note.create" => {
                    new_note |= widgets::accent_button(ui, Icon::Note, "New note", &t, s.has_mail_account()).clicked();
                }
                "note.delete" => {
                    if widgets::tool_button(ui, Icon::Delete, "Delete", &t, editing.is_some()).clicked()
                        && let Some(uid) = editing.clone()
                    {
                        deleted = true;
                        acts.push(Action::Run("note.delete", json!({"uid": uid})));
                    }
                }
                // The note's colour, as Outlook's Categorize on a note.
                "note.update" => {
                    let r = widgets::menu_tool_button(ui, Icon::Tag, "Color", &t, editing.is_some());
                    crate::menus::drop_down(&r).show(|ui| {
                        for (i, name) in notes::NAMES.iter().enumerate() {
                            if ui.button(tl!(name)).clicked()
                                && let Some(uid) = &editing
                            {
                                acts.push(Action::Run("note.update", json!({"uid": uid, "color": i})));
                                ui.close();
                            }
                        }
                    });
                }
                "note.arrange" => notes_arrangement(ui, s, t, acts),
                id => {
                    super::toolbar::shared_item(ui, s, &t, id, acts);
                }
            },
            acts,
        );
        if deleted {
            self.ui.note_edit = None;
        }
        if new_note {
            notes::new_note(&mut self.ui, acts);
        }
    }

    /// People's toolbar (issue #380): New contact, the one picked edited or deleted, Print, and
    /// how they're shown.
    pub(super) fn ribbon_people(&mut self, ui: &mut Ui, acts: &mut Vec<Action>) {
        let t = self.ui.tokens;
        let s = &self.session;
        let picked = self.ui.person.as_deref().and_then(|u| s.find_person(u));
        // Someone in a shared (read-only) address book can't be changed here.
        let picked = picked.filter(|p| !s.person_read_only(&p.card.uid));
        let mut print = false;
        let st = &mut self.ui;
        super::toolbar::row(
            ui,
            s,
            &t,
            Module::People,
            false,
            |_| true,
            |ui, item, acts| match item.id {
                "contact.create" => {
                    if widgets::accent_button(ui, Icon::PersonAdd, "New contact", &t, s.has_mail_account()).clicked() {
                        acts.push(Action::Dialog(Dialog::new_contact()));
                    }
                }
                "contact.update" => {
                    if widgets::tool_button(ui, Icon::Edit, "Edit", &t, picked.is_some()).clicked()
                        && let Some(p) = &picked
                    {
                        acts.push(Action::Dialog(Dialog::edit_contact(p.card)));
                    }
                }
                "contact.delete" => {
                    if widgets::tool_button(ui, Icon::Delete, "Delete", &t, picked.is_some()).clicked()
                        && let Some(p) = &picked
                    {
                        acts.push(Action::Dialog(Dialog::ConfirmDeleteContact { uid: p.card.uid.clone(), name: p.card.display() }));
                    }
                }
                // Everyone listed, on paper (issue #329); one alone from their details.
                "people.exportPdf" => print |= widgets::tool_button(ui, Icon::Print, "Print", &t, true).clicked(),
                "view.people" => people_views(ui, st, t),
                id => {
                    super::toolbar::shared_item(ui, s, &t, id, acts);
                }
            },
            acts,
        );
        if print {
            let list = people::shown(s, &mut self.ui);
            let uids = list.at.iter().filter_map(|(a, i)| s.pim.get(a).and_then(|p| p.cards.get(*i)).map(|c| c.card.uid.clone())).collect();
            acts.push(Action::PrintItem(PrintWhat::People(uids)));
        }
    }
}

/// A time when everyone shown is free (issue #186), as Outlook's AutoPick finds one: how long,
/// and the one before or next.
fn free_time(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    let label = |m: u16| crate::pim_dialogs::reminder_label(Some(i64::from(m)));
    let length = label(s.prefs.free_time_minutes);
    let r = widgets::menu_tool_button(ui, Icon::Timer, widgets::Label::shown("Meeting length", &length), &t, true)
        .on_hover_text(tl!("How long a time free for everyone is looked for"));
    crate::menus::drop_down(&r).show(|ui| {
        for m in mailcraft_engine::FREE_LENGTHS {
            if ui.selectable_label(s.prefs.free_time_minutes == m, label(m)).clicked() {
                acts.push(Action::Run("calendar.freeLength", json!({"minutes": m})));
                ui.close();
            }
        }
    });
    let any = !s.shown_calendars().is_empty();
    let r = widgets::tool_button(ui, crate::bidi::earlier(), "Previous free time", &t, any);
    if r.on_hover_text(tl!("The time before when everyone shown is free, within work hours")).clicked() {
        acts.push(Action::Run("calendar.findFree", json!({"back": true})));
    }
    let r = widgets::tool_button(ui, crate::bidi::later(), "Next free time", &t, any);
    if r.on_hover_text(tl!("The next time when everyone shown is free, within work hours")).clicked() {
        acts.push(Action::Run("calendar.findFree", json!({})));
    }
}

/// One of Calendar's buttons on its toolbar, drawn (issue #380).
fn calendar_item(ui: &mut Ui, s: &Session, t: Tokens, id: &'static str, acts: &mut Vec<Action>) {
    match id {
        "event.create" => {
            if widgets::accent_button(ui, Icon::Calendar, "New event", &t, s.has_mail_account()).clicked() {
                acts.push(Action::Dialog(Dialog::new_event(s, None)));
            }
        }
        "calendar.findFree" => free_time(ui, s, t, acts),
        "calendar.sideBySide" => {
            if widgets::tool_toggle(ui, Icon::Calendar, "Side by side", &t, s.prefs.calendars_side_by_side).clicked() {
                acts.push(Action::Run("calendar.sideBySide", json!({})));
            }
        }
        // The days on screen on paper (issue #329), as the view shows them or as a list.
        "calendar.exportPdf" => {
            let r = widgets::menu_tool_button(ui, Icon::Print, "Print", &t, true);
            crate::menus::drop_down(&r).show(|ui| {
                for (label, shown) in [("As shown", true), ("As a list", false)] {
                    if ui.button(tl!(label)).clicked() {
                        acts.push(Action::PrintItem(PrintWhat::Calendar { shown }));
                        ui.close();
                    }
                }
            });
        }
        "calendar.view" => views(ui, s, t, acts),
        id => {
            super::toolbar::shared_item(ui, s, &t, id, acts);
        }
    }
}

/// How many calendars there are (side by side takes two).
fn calendars(s: &Session) -> usize {
    s.pim.values().map(|p| p.calendars.len()).sum()
}

/// The calendar's views (Day, Work week, Week, Month, Schedule), the one shown lit (it was drawn
/// off, as if it couldn't be used), each with its own icon; and its calendars side by side.
fn calendar_views(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    views(ui, s, t, acts);
    side_by_side(ui, s, t, acts);
}

/// The calendar's views, each a button, the one shown lit.
fn views(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    for (mode, icon, label, code) in [
        (CalMode::Day, Icon::ViewDay, "Day", "day"),
        (CalMode::WorkWeek, Icon::ViewWorkWeek, "Work week", "workWeek"),
        (CalMode::Week, Icon::ViewWeek, "Week", "week"),
        (CalMode::Month, Icon::ViewMonth, "Month", "month"),
        (CalMode::Schedule, Icon::ViewSchedule, "Schedule", "schedule"),
    ] {
        if widgets::tool_toggle(ui, icon, label, &t, s.cal_mode == mode).clicked() && s.cal_mode != mode {
            acts.push(Action::Run("calendar.view", json!({"mode": code})));
        }
    }
}

/// Each calendar in a column of its own (Outlook's side by side), or together.
fn side_by_side(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    if calendars(s) > 1 {
        widgets::group_sep(ui, &t);
        if widgets::tool_toggle(ui, Icon::Calendar, "Side by side", &t, s.prefs.calendars_side_by_side).clicked() {
            acts.push(Action::Run("calendar.sideBySide", json!({})));
        }
    }
}

/// How tasks are listed, and whether the done ones are.
fn tasks_arrangement(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    let r = widgets::menu_tool_button(ui, Icon::Sort, "Arrange by", &t, true);
    crate::menus::drop_down(&r).show(|ui| {
        use mailcraft_engine::TasksOrder as O;
        // Under headings, as Outlook's (issue #325), but A to Z and Last changed.
        for (order, label) in [
            (O::Due, "Due date"),
            (O::Priority, "Priority"),
            (O::Status, "Status"),
            (O::Categories, "Categories"),
            (O::List, "Task list"),
            (O::Title, "Title (A to Z)"),
            (O::Modified, "Last changed"),
        ] {
            if ui.radio(s.prefs.tasks_order == order, tl!(label)).clicked() {
                acts.push(Action::Run("task.arrange", json!({"by": order.code()})));
                ui.close();
            }
        }
    });
    // Hiding what's done is the side pane's Active tasks (this did the same).
}

/// How notes are listed: the last changed first, A to Z, or by colour.
fn notes_arrangement(ui: &mut Ui, s: &Session, t: Tokens, acts: &mut Vec<Action>) {
    let r = widgets::menu_tool_button(ui, Icon::Sort, "Arrange by", &t, true);
    crate::menus::drop_down(&r).show(|ui| {
        use mailcraft_engine::NotesOrder as O;
        for (order, label, code) in [(O::Modified, "Last changed", "modified"), (O::Title, "Title (A to Z)", "title"), (O::Color, "Color", "color")] {
            if ui.radio(s.prefs.notes_order == order, tl!(label)).clicked() {
                acts.push(Action::Run("note.arrange", json!({"by": code})));
                ui.close();
            }
        }
    });
}

/// Outlook's Change View for people: the list with a card, business cards, a phone list; and the
/// phone list's columns (also from its header's right-click).
fn people_views(ui: &mut Ui, st: &mut UiState, t: Tokens) {
    for v in people::PeopleView::ALL {
        if widgets::tool_toggle(ui, v.icon(), v.label(), &t, st.people_view == v).clicked() {
            st.people_view = v;
        }
    }
    // Outlook's Sort by: first name or last name (issue #244).
    let r = widgets::menu_tool_button(ui, Icon::Sort, "Sort by", &t, true);
    crate::menus::drop_down(&r).show(|ui| people::sort_menu(ui, &mut st.people_list));
    if st.people_view == people::PeopleView::Phone {
        let r = widgets::menu_tool_button(ui, Icon::Layout, "Columns", &t, true);
        crate::menus::drop_down(&r)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| people::column_menu(ui, &mut st.people_list));
    }
}
