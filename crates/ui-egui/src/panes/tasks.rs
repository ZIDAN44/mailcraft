//! Tasks, as Outlook's Tasks module: a list of what's to do, each with its done box, title,
//! due day, status and priority, the late ones in red and the done ones struck through, last.
//! A click on its box marks it done; a click on the row picks it, a double click opens it. The
//! columns' headings sort the list (Arrange by). Laid out from the left, mirrored for a
//! right-to-left interface. Tasks live on this computer, or on the account's server (Exchange's
//! Tasks folder; a CalDAV server's task lists, listed in the side pane, issue #201).

mod dropping;

use egui::{Align2, Margin, Rect, RichText, Sense, Ui, pos2, vec2};
use mailcraft_engine::model::dates;
use mailcraft_engine::model::pim::{TaskPriority, TaskStatus};
use mailcraft_engine::{ListedTask, Session, TaskHeading, TaskLine, TasksOrder};
use serde_json::json;

use crate::icons::Icon;
use crate::shown;
use crate::theme::{self, Tokens};
use crate::{Action, Dialog, UiState, widgets};

/// A row's height, and a heading's (as the message list's).
const ROW: f32 = 44.0;
const HEADING_H: f32 = 30.0;
/// How much further in a subtask starts than its task (issue #325).
const SUBTASK_INDENT: f32 = 20.0;
/// The views of Tasks, as `task.view` names them (issue #325: Outlook's).
const VIEWS: [(&str, &str); 5] =
    [("all", "All tasks"), ("active", "Active tasks"), ("next7Days", "Next 7 days"), ("overdue", "Overdue"), ("completed", "Completed")];
/// The columns after the title: due, status, priority (their widths).
const DUE_W: f32 = 120.0;
const STATUS_W: f32 = 150.0;
const PRIORITY_W: f32 = 70.0;

/// The side pane: a new task, the view (every task, or those not done), how many there are.
pub fn nav(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    // New task is the ribbon's (a second, here, was 75 points from it).
    ui.with_layout(crate::bidi::column(), |ui| {
        // The views as the folder pane's rows, across the pane: the one place to hide what's
        // done (the ribbon's Hide completed did the same; these were pills as wide as their words),
        // and Outlook's other views of Tasks (issue #325).
        let shown = s.tasks_view_code();
        for (view, label) in VIEWS {
            let on = shown == view;
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::click());
            widgets::named(ui, &resp, tl!(label), true, Some(on));
            if on || resp.hovered() {
                ui.painter().rect_filled(rect, crate::sizes::CONTROL_RADIUS, if on { t.accent_soft } else { t.hover_row });
            }
            let m = crate::bidi::Mirror::new(rect);
            let g = widgets::one_line(ui, tl!(label), theme::regular(crate::sizes::BODY), if on { t.accent } else { t.text }, rect.width() - 20.0);
            ui.painter().galley(pos2(m.start(rect.left() + 10.0, g.size().x), rect.center().y - g.size().y / 2.0), g, t.text);
            if resp.clicked() && !on {
                acts.push(Action::Run("task.view", json!({"view": view})));
            }
        }
        ui.add_space(8.0);
        let (n, late) = s.task_counts(&st.tasks_query, dates::today(&s.clock));
        let count = if n == 1 { tl!("1 task").to_string() } else { tf!("{n} tasks", n = n) };
        ui.label(RichText::new(count).color(t.faint).small());
        if late > 0 {
            let late = if late == 1 { tl!("1 overdue").to_string() } else { tf!("{n} overdue", n = late) };
            ui.label(RichText::new(late).color(t.danger).small());
        }
        task_lists(s, ui, acts);
    });
}

/// The servers' task lists (CalDAV, issue #201, and Microsoft To Do), as Outlook lists its task
/// folders: every task, or one list's alone; and a new one made (issue #294: a server with none
/// kept MailCraft's tasks on this computer).
fn task_lists(s: &Session, ui: &mut Ui, acts: &mut Vec<Action>) {
    let lists = s.task_lists();
    let can_make = !s.task_list_accounts().is_empty();
    if lists.is_empty() && !can_make {
        return;
    }
    let several_accounts = lists.iter().any(|(a, _)| Some(*a) != lists.first().map(|f| f.0));
    ui.add_space(12.0);
    ui.label(RichText::new(tl!("Task lists")).strong().small());
    let shown = s.shown_task_list();
    if !lists.is_empty() && ui.selectable_label(shown.is_none(), tl!("All task lists")).clicked() && shown.is_some() {
        acts.push(Action::Run("task.showList", json!({})));
    }
    for (account, l) in lists {
        let r = ui.selectable_label(shown == Some(l.id.as_str()), &l.name);
        let r = if several_accounts { r.on_hover_text(s.account(account).map(|a| a.config.email.clone()).unwrap_or_default()) } else { r };
        if r.clicked() && shown != Some(l.id.as_str()) {
            acts.push(Action::Run("task.showList", json!({"list": l.id})));
        }
    }
    if can_make {
        ui.add_space(4.0);
        if ui.button(tl!("New task list…")).clicked() {
            acts.push(Action::Dialog(Dialog::NewTaskList { name: String::new(), account: None, error: None }));
        }
    }
}

/// The name of a task's list, when it's worth saying: there are several, and they're all shown.
fn list_name<'a>(s: &'a Session, account: &str, list: &str) -> Option<&'a str> {
    if list.is_empty() || s.shown_task_list().is_some() {
        return None;
    }
    let p = s.pim.get(account)?;
    let several = s.pim.values().map(|p| p.task_lists.len()).sum::<usize>() > 1;
    p.task_lists.iter().find(|l| l.id == list).filter(|_| several).map(|l| l.name.as_str())
}

/// A local day (days since the epoch) as the task list and the To-Do Bar name it: Today,
/// Tomorrow, Yesterday, else its date as the Dates option writes it ([`dates::day_short`]).
pub(crate) fn relative_day(day: i64, s: &Session) -> String {
    near_day(day, dates::today(&s.clock)).map_or_else(|| crate::i18n::date(&dates::day_short(day, &s.clock)), str::to_string)
}

/// Today, Tomorrow or Yesterday, when the local day `day` is one of them from `today`.
pub(crate) fn near_day(day: i64, today: i64) -> Option<&'static str> {
    match day.saturating_sub(today) {
        0 => Some(tl!("Today")),
        1 => Some(tl!("Tomorrow")),
        -1 => Some(tl!("Yesterday")),
        _ => None,
    }
}

/// The main pane: the columns' headings, then the tasks.
pub fn show(s: &Session, st: &mut UiState, ui: &mut Ui, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let list = shown::tasks(s, &mut st.shown, &st.tasks_query);
    if list.is_empty() {
        let empty = st.tasks_query.trim().is_empty() && s.tasks_view_code() == "all";
        widgets::empty_state(ui, &t, Icon::Task, tl!(if empty { "No tasks yet: New task adds one." } else { "No task matches." }));
        return;
    }
    egui::Frame::new().inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
        headings(s, &t, ui, acts);
    });
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("tasks").show_viewport(ui, |ui, viewport| {
        egui::Frame::new().inner_margin(Margin::symmetric(14, 0)).show(ui, |ui| {
            // Only the rows in view are laid out, each where it would be with all of them: a
            // heading's shorter than a task's.
            let gap = ui.spacing().item_spacing.y;
            let mut tops = Vec::with_capacity(list.len());
            let mut y = 0.0;
            for l in list.iter() {
                tops.push(y);
                y += gap + if matches!(l, TaskLine::Heading { .. }) { HEADING_H } else { ROW };
            }
            let lines = dropping::Lines { list: &list, tops: &tops, end: y };
            let top = ui.cursor().top();
            shown::rows(
                ui,
                viewport,
                list.len(),
                |k| tops.get(k).copied().unwrap_or(y),
                None,
                |ui, k| match list.get(k) {
                    Some(TaskLine::Heading { heading, key, count, folded }) => group(ui, &t, heading, key, *count, *folded, acts),
                    Some(TaskLine::Task { account, at, depth, subtasks }) => match shown::task(s, &(account.clone(), *at)) {
                        // By its line: a task in two categories is listed twice, each its own.
                        Some(r) => {
                            ui.push_id(k, |ui| row(s, &t, st, ui, &r, (*depth, *subtasks), || lines.key_over(k), acts));
                        }
                        None => {
                            ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
                        }
                    },
                    None => {}
                },
            );
            dropping::drop_on(s, &t, ui, top, &lines, acts);
            ui.add_space(10.0);
        });
    });
}

/// A heading of the list (issue #325), as the message list's: how many tasks are under it; a
/// click folds them away, or shows them again.
fn group(ui: &mut Ui, t: &Tokens, heading: &TaskHeading, key: &str, count: usize, folded: bool, acts: &mut Vec<Action>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADING_H), Sense::hover());
    let shown = match heading {
        TaskHeading::Fixed(w) => crate::i18n::heading(tl!(w)),
        TaskHeading::Category(name) => crate::i18n::category(name).to_string(),
        TaskHeading::Name(name) => name.clone(),
    };
    let tips = ("Collapse this group", "Expand this group");
    let h = crate::list::Heading { shown: &shown, heading: key, folded, count: Some((count, 0)), current: false, tips };
    let fold = |f: crate::list::Fold| match f {
        crate::list::Fold::This(to) => Action::Run("task.foldGroup", json!({"group": key, "folded": to})),
        crate::list::Fold::All(to) => Action::Run("task.foldAll", json!({"folded": to})),
    };
    let _ = crate::list::group_heading(t, ui, r, h, fold, acts);
}

/// Where the columns start, from the row's left (as laid out left to right).
fn columns(width: f32) -> (f32, f32, f32, f32) {
    let title = 34.0;
    let priority = width - PRIORITY_W;
    let status = priority - STATUS_W;
    let due = status - DUE_W;
    (title, due.max(title + 80.0), status.max(title + 80.0), priority.max(title + 80.0))
}

/// The columns' headings: a click sorts by that column.
fn headings(s: &Session, t: &Tokens, ui: &mut Ui, acts: &mut Vec<Action>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::hover());
    let mr = crate::bidi::Mirror::new(rect);
    let (title, due, status, priority) = columns(rect.width());
    for (x, w, label, order) in [
        (title, due - title, "Task subject", Some(TasksOrder::Title)),
        (due, DUE_W, "Due date", Some(TasksOrder::Due)),
        (status, STATUS_W, "Status", None),
        (priority, PRIORITY_W, "Priority", Some(TasksOrder::Priority)),
    ] {
        let r = mr.rect(Rect::from_min_size(pos2(rect.min.x + x, rect.min.y), vec2(w - 6.0, rect.height())));
        let resp = ui.interact(r, ui.scope_id().with(("task-heading", label)), Sense::click());
        let on = order == Some(s.prefs.tasks_order);
        let color = if on {
            t.accent
        } else if resp.hovered() {
            t.text
        } else {
            t.dim
        };
        let text = if on { format!("{} ▾", tl!(label)) } else { tl!(label).to_string() };
        ui.painter().with_clip_rect(r).text(
            mr.pos(pos2(rect.min.x + x, r.center().y)),
            mr.align(Align2::LEFT_CENTER),
            text,
            theme::semibold(crate::sizes::CAPTION),
            color,
        );
        if let Some(o) = order
            && resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
        {
            acts.push(Action::Run("task.arrange", json!({"by": o.code()})));
        }
    }
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, t.border));
}

/// One task: its done box, title (and its notes' first line or categories under it), due day,
/// status and priority; a subtask further in, `sub` saying how deep and, for a task with
/// subtasks, how many are done of how many (issue #325). `under_heading`: the heading it's under, for
/// dragging it to another.
#[allow(clippy::too_many_arguments)]
fn row(
    s: &Session,
    t: &Tokens,
    st: &mut UiState,
    ui: &mut Ui,
    r: &ListedTask<'_>,
    sub: (u8, Option<(usize, usize)>),
    under_heading: impl Fn() -> Option<String>,
    acts: &mut Vec<Action>,
) {
    let task = r.task;
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::click_and_drag());
    let picked = st.task.as_deref() == Some(task.uid.as_str());
    if picked {
        ui.painter().rect_filled(rect, 4.0, t.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 4.0, t.hover_row);
    }
    let mr = crate::bidi::Mirror::new(rect);
    let start = mr.align(Align2::LEFT_CENTER);
    let done = task.is_done();
    let late = task.overdue(dates::today(&s.clock));
    let indent = f32::from(sub.0.min(mailcraft_engine::SUBTASK_DEPTH_MAX)) * SUBTASK_INDENT;
    // The done box: a circle, ticked when done.
    let boxr = mr.rect(Rect::from_center_size(pos2(rect.min.x + indent + 14.0, rect.center().y), vec2(18.0, 18.0)));
    let tick = ui.interact(boxr.expand(4.0), ui.scope_id().with(("task-done", &task.uid)), Sense::click());
    let ring = if tick.hovered() || done { t.accent } else { t.dim };
    if done {
        ui.painter().circle_filled(boxr.center(), 9.0, t.accent);
    } else {
        ui.painter().circle_stroke(boxr.center(), 9.0, egui::Stroke::new(1.5, ring));
    }
    if done || tick.hovered() {
        let c = boxr.center();
        let ink = if done { t.on_accent } else { t.accent };
        let pts = [c + vec2(-4.0, 0.0), c + vec2(-1.0, 3.0), c + vec2(4.5, -3.0)];
        ui.painter().line(pts.to_vec(), egui::Stroke::new(1.6, ink));
    }
    let label = if done { tl!("Mark not complete") } else { tl!("Mark complete") };
    widgets::named(ui, &tick, &format!("{label}: {}", task.title), true, Some(done));
    if tick.on_hover_text(label).clicked() {
        acts.push(Action::Run("task.complete", json!({"uid": task.uid, "done": !done})));
    }
    let (x_title, x_due, x_status, x_priority) = columns(rect.width());
    // A subtask's title further in, as its box is (as far as the due day leaves room for).
    let x_title = (x_title + indent).min(x_due - 80.0).max(x_title);
    let p = ui.painter().with_clip_rect(rect);
    // The title, struck through when done.
    let title = if task.title.trim().is_empty() { tl!("(no title)").to_string() } else { task.title.clone() };
    let title_rtl = crate::bidi::reads_rtl(&title);
    let title_color = if done { t.faint } else { t.text };
    // Cut with "…" where it doesn't fit, as the list's subjects are (it stopped mid-letter at
    // the next column).
    let room = (x_due - x_title - 10.0).max(10.0);
    // Regular, as the message list's read rows are (every title was Semibold).
    let galley = widgets::one_line(ui, &title, theme::regular(crate::sizes::BODY), title_color, room);
    let title_w = galley.size().x.min(room);
    let title_x = if title_rtl && !mr.on() { rect.min.x + x_title + room - title_w } else { rect.min.x + x_title };
    // Under it: its task list (when there are several), that it repeats, its categories, its
    // notes' first line.
    let mut under: Vec<String> = Vec::new();
    if let Some(name) = list_name(s, r.account, r.list) {
        under.push(name.to_string());
    }
    if task.rrule.is_some() {
        under.push(tl!("Repeats").to_string());
    }
    // How many of its subtasks are done (issue #325).
    if let Some((done, total)) = sub.1 {
        under.push(if total == 1 {
            tf!("{done} of 1 subtask done", done = done)
        } else {
            tf!("{done} of {total} subtasks done", done = done, total = total)
        });
    }
    // Its categories go first, each a dot in its colour by its name (they were words alone).
    let dots: Vec<(egui::Color32, String)> =
        task.categories.iter().map(|c| (s.category(c).map_or(t.dim, |cat| theme::category_color(cat.color, t.dark)), c.clone())).collect();
    if let Some(line) = task.notes.lines().map(str::trim).find(|l| !l.is_empty()) {
        under.push(line.to_string());
    }
    // Alone, the title is in the middle of the row, in line with the columns.
    let top = if under.is_empty() { rect.center().y - galley.size().y / 2.0 } else { rect.min.y + 6.0 };
    let title_rect = mr.rect(Rect::from_min_size(pos2(title_x, top), vec2(title_w, galley.size().y)));
    let clip = mr.rect(Rect::from_min_size(pos2(rect.min.x + x_title, rect.min.y), vec2(room, ROW)));
    p.with_clip_rect(clip).galley(title_rect.min, galley, title_color);
    if done {
        let y = title_rect.center().y;
        p.with_clip_rect(clip).line_segment([pos2(title_rect.min.x, y), pos2(title_rect.max.x, y)], egui::Stroke::new(1.0, t.faint));
    }
    let mut job = egui::text::LayoutJob::default();
    let caption = theme::regular(crate::sizes::CAPTION);
    for (i, (colour, name)) in dots.iter().enumerate() {
        let gap = if i == 0 { 0.0 } else { 8.0 };
        job.append("●", gap, egui::TextFormat { font_id: caption.clone(), color: *colour, ..Default::default() });
        job.append(crate::i18n::category(name), 3.0, egui::TextFormat { font_id: caption.clone(), color: t.dim, ..Default::default() });
    }
    if !under.is_empty() {
        let lead = if dots.is_empty() { "" } else { "  ·  " };
        job.append(&format!("{lead}{}", under.join(" · ")), 0.0, egui::TextFormat { font_id: caption, color: t.dim, ..Default::default() });
    }
    job.wrap = egui::text::TextWrapping::truncate_at_width(room);
    let under = ui.fonts_mut(|f| f.layout_job(job));
    let under_at = start.anchor_size(mr.pos(pos2(rect.min.x + x_title, rect.min.y + 31.0)), under.size());
    p.with_clip_rect(clip).galley(under_at.min, under, t.dim);
    // With the time of day it came with from elsewhere, when it has one (issue #294).
    let due_text = match (task.due_day(), task.due_at()) {
        (Some(d), Some(at)) => format!("{} {}", relative_day(d, s), dates::hm(at, &s.clock)),
        (Some(d), None) => relative_day(d, s),
        (None, _) => tl!("None").to_string(),
    };
    let due_color = if late {
        t.danger
    } else if task.due.is_none() {
        t.faint
    } else {
        t.text
    };
    p.text(mr.pos(pos2(rect.min.x + x_due, rect.center().y)), start, due_text, theme::regular(crate::sizes::CAPTION), due_color);
    let status = match task.status {
        TaskStatus::InProgress | TaskStatus::Waiting | TaskStatus::Deferred if task.percent > 0 => {
            format!("{} · {}%", tl!(crate::pim_dialogs::status_label(task.status)), task.percent)
        }
        other => tl!(crate::pim_dialogs::status_label(other)).to_string(),
    };
    let status_clip = mr.rect(Rect::from_min_size(pos2(rect.min.x + x_status, rect.min.y), vec2(STATUS_W - 8.0, ROW)));
    let status = widgets::one_line(ui, &status, theme::regular(crate::sizes::CAPTION), t.dim, STATUS_W - 8.0);
    let status_at = start.anchor_size(mr.pos(pos2(rect.min.x + x_status, rect.center().y)), status.size());
    p.with_clip_rect(status_clip).galley(status_at.min, status, t.dim);
    // Drawn, as the app's other marks are (a "!" and a "↓" in the text's font).
    if task.priority != TaskPriority::Normal {
        let high = task.priority == TaskPriority::High;
        let (icon, color) = if high { (Icon::Priority, t.danger) } else { (Icon::LowPriority, t.dim) };
        let at = mr.rect(Rect::from_min_size(pos2(rect.min.x + x_priority + 6.0, rect.center().y - 8.0), vec2(16.0, 16.0)));
        crate::icons::paint(&p, at, icon, color);
    }
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, t.border));
    widgets::named(ui, &resp, &title, true, Some(picked));
    if resp.drag_started() {
        dropping::picked_up(&resp, st, &task.uid, &title, under_heading());
    }
    if resp.clicked() {
        st.task = Some(task.uid.clone());
    }
    if resp.double_clicked()
        && let Some(d) = Dialog::open_task(s, &task.uid)
    {
        acts.push(Action::Dialog(d));
    }
    crate::menus::right_click(&resp, |ui| {
        if ui.button(tl!("Open")).clicked() {
            if let Some(d) = Dialog::open_task(s, &task.uid) {
                acts.push(Action::Dialog(d));
            }
            ui.close();
        }
        if ui.button(tl!(if done { "Mark not complete" } else { "Mark complete" })).clicked() {
            acts.push(Action::Run("task.complete", json!({"uid": task.uid, "done": !done})));
            ui.close();
        }
        // Its status, one no other task has too (there's no heading to drag it to, issue #325).
        crate::menus::submenu(ui, tl!("Status"), |ui| {
            for status in TaskStatus::ALL {
                if ui.radio(task.status == status, tl!(crate::pim_dialogs::status_label(status))).clicked() {
                    if status == TaskStatus::Completed {
                        acts.push(Action::Run("task.complete", json!({"uid": task.uid})));
                    } else if task.status != status {
                        acts.push(Action::Run("task.update", json!({"uid": task.uid, "status": status.code()})));
                    }
                    ui.close();
                }
            }
        });
        // The message it was made from (issue #325).
        if task.message_id().is_some() && ui.button(tl!("Open the message")).clicked() {
            acts.push(Action::Run("task.openMessage", json!({"uid": task.uid})));
            ui.close();
        }
        ui.separator();
        if ui.button(RichText::new(tl!("Delete")).color(t.danger)).clicked() {
            acts.push(Action::Run("task.delete", json!({"uid": task.uid})));
            ui.close();
        }
    });
}
