//! Commands: tasks (Outlook's Tasks).

use mailcraft_model::pim::{Task, TaskPriority, TaskStatus};

use super::*;
use crate::session::pim::{TaskHeading, TaskLine, TasksOrder};

/// What a task's params look like (create and update; update also takes its `uid`).
const TASK_PARAMS: &str = r#"{"title": string, "notes"?: string, "start"?: "YYYY-MM-DD" | "" (none), "due"?: "YYYY-MM-DD" | "" (none), "status"?: "notStarted"|"inProgress"|"completed"|"waiting"|"deferred", "percent"?: 0-100, "priority"?: "low"|"normal"|"high", "categories"?: [string] | "Work, Clients", "reminder"?: "YYYY-MM-DDTHH:MM" | "none", "repeat"?: "daily"|"weekly"|"monthly"|"yearly"|RRULE|"none", "account"?: string, "list"?: string (a task list's id, from task.lists; else the account's default), "message"?: string (task.create: the Message-ID of the message it's made from, kept as its link but in an Exchange account)}"#;

fn has_task(s: &Session) -> Option<&'static str> {
    if s.pim.values().any(|p| !p.tasks.is_empty()) { None } else { Some("there are no tasks") }
}

/// A task as commands answer it.
fn task_json(account: &str, list: &str, t: &Task) -> Value {
    json!({
        "uid": t.uid, "account": account, "list": list, "title": t.title, "notes": t.notes, "start": t.start, "due": t.due,
        "completed": t.completed, "status": t.status.code(), "percent": t.percent, "priority": t.priority.code(),
        "categories": t.categories, "reminder": t.reminder, "repeat": t.rrule, "modified": t.modified,
        "parent": t.parent(), "message": t.message_id(),
    })
}

pub(super) fn commands() -> Vec<CommandSpec> {
    vec![
        // Outlook's key for Tasks.
        CommandSpec::new("view.tasks", "Tasks", "Navigation", |s, _| set_module(s, crate::Module::Tasks)).agents_free(MOVES).key("Mod+4"),
        CommandSpec::new("task.list", "Tasks", "Tasks", |s, v| {
            let list: Vec<Value> = s.tasks(p::str(v, "query").unwrap_or("")).iter().map(|r| task_json(r.account, r.list, r.task)).collect();
            Ok(json!({"tasks": list}))
        }).agents_free(READS)
        .params(r#"{"query"?: string (words of its title, notes or categories)}"#),
        // The server's task lists (issue #201).
        CommandSpec::new("task.lists", "Task lists", "Tasks", |s, _| {
            let lists: Vec<Value> = s
                .task_lists()
                .into_iter()
                .map(|(account, l)| {
                    let default = s.pim.get(account).and_then(|p| p.default_task_list()).is_some_and(|d| d.id == l.id);
                    json!({"account": account, "id": l.id, "name": l.name, "readOnly": l.read_only, "default": default})
                })
                .collect();
            Ok(json!({"lists": lists}))
        }).agents_free(READS),
        CommandSpec::new("task.create", "New task", "Tasks", |s, v| {
            let mut t = task_from(s, v, Task::default())?;
            // Made from a message (issue #325): linked to it where the link is kept.
            if let Some(id) = p::str(v, "message").filter(|_| s.task_keeps_link(p::str(v, "account"))) {
                t.set_message(id);
            }
            s.create_task_in(p::str(v, "account"), p::str(v, "list"), t)
        }).on_shown_account()
        .params(TASK_PARAMS)
        .when(has_mail_account),
        CommandSpec::new("task.update", "Edit task", "Tasks", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let before = s.find_task(&uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?.task;
            let t = task_from(s, v, before)?;
            // Into another task list first (issue #201): stored there, deleted from the one it was
            // in. A list it can't go to refuses the whole change, nothing of it saved.
            if let Some(list) = p::str(v, "list").map(str::trim).filter(|l| !l.is_empty()) {
                s.move_task(&uid, list)?;
            }
            s.update_task(&uid, |x| *x = t)
        })
        .params(r#"{"uid": string, … as task.create (what's not given stays; "list" moves it)}"#)
        .when(has_task)
        // What the user wrote replaced or cleared, with no Undo (found in the twenty-second review).
        .asks(),
        // Dragged to another heading, as Outlook's groups take it (issue #325).
        CommandSpec::new("task.regroup", "Move to another heading", "Tasks (a task dragged)", |s, v| {
            let uid = p::req_str(v, "uid")?.to_string();
            let change = s.task_regrouped(&uid, p::str(v, "from"), p::req_str(v, "group")?)?;
            if change.as_object().is_none_or(serde_json::Map::is_empty) {
                return Ok(json!({"uid": uid, "changed": false}));
            }
            // Done: a repeating one goes on to its next time.
            if p::str(&change, "status") == Some("completed") {
                return s.complete_task(&uid, true);
            }
            if let Some(list) = p::str(&change, "list") {
                s.move_task(&uid, list)?;
            }
            let before = s.find_task(&uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?.task;
            let t = task_from(s, &change, before)?;
            s.update_task(&uid, |x| *x = t)
        })
        .params(r#"{"uid": string, "group": string (a heading's key, from task.lines), "from"?: string (the heading it's under now: the category it leaves; else every one)} (it takes the heading's status, priority, category, task list or due day)"#)
        .when(has_task)
        // As task.update.
        .asks(),
        CommandSpec::new("task.complete", "Mark complete", "Tasks", |s, v| {
            s.complete_task(p::req_str(v, "uid")?, p::bool(v, "done").unwrap_or(true))
        })
        .params(r#"{"uid": string, "done"?: bool (default true; false takes it back up)}"#)
        .when(has_task),
        CommandSpec::new("task.delete", "Delete task", "Tasks", |s, v| s.delete_task(p::req_str(v, "uid")?))
            .params(r#"{"uid": string}"#)
            .when(has_task)
            // Gone for good, from the server too: no Undo (found in the eighteenth review: unasked).
            .asks(),
        CommandSpec::new("task.arrange", "Arrange tasks", "Tasks › Arrange by", |s, v| {
            let by = p::req_str(v, "by")?;
            let codes: Vec<&str> = TasksOrder::ALL.iter().map(|o| o.code()).collect();
            s.prefs.tasks_order =
                TasksOrder::from_code(by).ok_or_else(|| CmdError::Params(format!("`by` is {}, not `{by}`", codes.join(", "))))?;
            Ok(json!({"by": s.prefs.tasks_order.code()}))
        }).agents_free(LOOKS)
        .setting("tasks_order")
        .params(r#"{"by": "due"|"priority"|"title"|"modified"|"categories"|"status"|"list" (all but title and modified under headings)}"#),
        // Outlook's views of Tasks (issue #325).
        CommandSpec::new("task.view", "Change view", "Tasks", |s, v| s.set_tasks_view(p::req_str(v, "view")?)).agents_free(LOOKS)
            .setting("tasks_view,tasks_hide_done")
            .params(r#"{"view": "all"|"active"|"next7Days"|"overdue"|"completed"}"#),
        CommandSpec::new("task.hideDone", "Hide completed tasks", "Tasks › View", |s, v| {
            let on = p::bool(v, "on").unwrap_or(s.tasks_view_code() != "active");
            s.set_tasks_view(if on { "active" } else { "all" })?;
            Ok(json!({"on": on}))
        }).agents_free(LOOKS)
        .setting("tasks_view,tasks_hide_done")
        .params(r#"{"on"?: bool (default: the other way)} (Active tasks, or All tasks)"#),
        // The task list's headings folded (issue #325), as the message list's.
        CommandSpec::new("task.foldGroup", "Collapse this group", "Tasks (a heading)", |s, v| {
            s.fold_task_group(p::req_str(v, "group")?, p::bool(v, "folded"))
        }).agents_free(MOVES)
        .params(r#"{"group": string (a heading's key, from task.lines), "folded"?: bool (default: the other way)}"#),
        CommandSpec::new("task.foldAll", "Collapse all groups", "Tasks (a heading)", |s, v| s.fold_task_groups(p::bool(v, "folded").unwrap_or(true))).agents_free(MOVES)
            .params(r#"{"folded"?: bool (default true; false expands them all)}"#),
        CommandSpec::new("task.lines", "Task list", "Tasks", |s, v| {
            let lines: Vec<Value> = s
                .task_lines(p::str(v, "query").unwrap_or(""))
                .into_iter()
                .map(|l| match l {
                    TaskLine::Heading { heading, key, count, folded } => {
                        let text = match heading {
                            TaskHeading::Fixed(w) => w.to_string(),
                            TaskHeading::Category(n) | TaskHeading::Name(n) => n,
                        };
                        json!({"heading": text, "group": key, "count": count, "folded": folded})
                    }
                    TaskLine::Task { account, at, depth, subtasks } => {
                        let t = s.pim.get(&account).and_then(|p| p.tasks.get(at));
                        json!({"uid": t.map(|t| t.task.uid.clone()), "title": t.map(|t| t.task.title.clone()), "depth": depth,
                            "subtasks": subtasks.map(|(done, of)| json!({"done": done, "of": of}))})
                    }
                })
                .collect();
            Ok(json!({"by": s.prefs.tasks_order.code(), "view": s.tasks_view_code(), "lines": lines}))
        }).agents_free(READS)
        .params(r#"{"query"?: string} (the list as Tasks shows it: its headings, and its tasks with how deep a subtask each is)"#),
        // The message a task was made from (issue #325), in a window of its own.
        CommandSpec::new("task.openMessage", "Open the message", "Tasks", |s, v| {
            let uid = p::req_str(v, "uid")?;
            let t = s.find_task(uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?;
            let id = t.task.message_id().ok_or_else(|| CmdError::Params("this task wasn't made from a message".into()))?;
            let key = s.message_by_id(&id, Some(&t.account)).ok_or_else(|| CmdError::Disabled("the message isn't on this computer".into()))?;
            s.pop_out(&key)
        })
        .params(r#"{"uid": string (a task made from a message)}"#)
        .when(has_task),
        // One task list alone, or all of them (issue #201).
        // A task list made on the server (issue #294).
        CommandSpec::new("task.newList", "New task list", "Tasks", |s, v| s.new_task_list(p::str(v, "account"), p::req_str(v, "name")?))
            .on_shown_account()
            .params(r#"{"name": string, "account"?: string (an account with server task lists, CalDAV or Microsoft To Do; else the one on screen's)} (made at its next sync)"#),
        CommandSpec::new("task.showList", "Show a task list", "Tasks › View", |s, v| {
            let list = p::str(v, "list").map(str::trim).filter(|l| !l.is_empty());
            if let Some(l) = list
                && !s.task_lists().iter().any(|(_, x)| x.id == l)
            {
                return Err(CmdError::Params(format!("no task list `{l}`")));
            }
            s.prefs.tasks_list = list.map(str::to_string);
            Ok(json!({"list": s.prefs.tasks_list}))
        }).agents_free(MOVES)
        .params(r#"{"list"?: string (a task list's id, from task.lists; none or "": every task)}"#),
    ]
}

/// A day from params: `YYYY-MM-DD` (or a date and time: its local day), `""` or null for none;
/// `Err` for anything else. `None` when not given.
fn day_param(s: &Session, v: &Value, k: &str) -> Result<Option<Option<i64>>, CmdError> {
    match v.get(k) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(x)) if x.trim().is_empty() || x.trim() == "none" => Ok(Some(None)),
        Some(Value::String(x)) => match parse_local(x, &s.clock) {
            Some((t, true)) => Ok(Some(Some(t))),
            Some((t, false)) => Ok(Some(Some(s.clock.local(t).div_euclid(86_400).saturating_mul(86_400)))),
            None => Err(CmdError::Params(format!("`{x}` is not a date (YYYY-MM-DD)"))),
        },
        Some(_) => Err(CmdError::Params(format!("`{k}` is a date (YYYY-MM-DD)"))),
    }
}

/// A task from command params, starting from `t` (what's not given stays).
pub(super) fn task_from(s: &Session, v: &Value, mut t: Task) -> Result<Task, CmdError> {
    if let Some(x) = p::str(v, "title") {
        t.title = x.chars().take(1_000).collect();
    }
    if let Some(x) = p::str(v, "notes") {
        t.notes = x.chars().take(100_000).collect();
    }
    if let Some(d) = day_param(s, v, "start")? {
        t.start = d;
    }
    if let Some(d) = day_param(s, v, "due")? {
        t.due = d;
    }
    if let Some(x) = p::str(v, "priority") {
        t.priority = TaskPriority::from_code(x).ok_or_else(|| CmdError::Params(format!("`{x}` is not low, normal or high")))?;
    }
    if let Some(n) = v.get("percent") {
        let n = n.as_u64().filter(|n| *n <= 100).ok_or_else(|| CmdError::Params("`percent` is 0 to 100".into()))?;
        t.percent = u8::try_from(n).unwrap_or(100);
        // Less than all of it: not done, whatever it was.
        if t.percent < 100 && t.is_done() {
            t.status = if t.percent > 0 { TaskStatus::InProgress } else { TaskStatus::NotStarted };
        }
    }
    if let Some(x) = p::str(v, "status") {
        let status = TaskStatus::from_code(x).ok_or_else(|| CmdError::Params(format!("`{x}` is not a task status")))?;
        // Taken out of done without a percent of its own: it starts again.
        if t.is_done() && status != TaskStatus::Completed && v.get("percent").is_none() {
            t.percent = 0;
        }
        t.status = status;
    }
    if let Some(list) = categories_param(v) {
        t.categories = list;
    }
    match v.get("reminder") {
        None => {}
        Some(Value::Null) => t.reminder = None,
        Some(Value::String(x)) if matches!(x.trim(), "" | "none") => t.reminder = None,
        Some(Value::String(x)) => match parse_local(x, &s.clock) {
            // A day alone reminds at nine in its morning, as Outlook's task reminders do by default.
            Some((day, true)) => t.reminder = Some(s.clock.utc(day.saturating_add(9 * 3600))),
            Some((at, false)) => t.reminder = Some(at),
            None => return Err(CmdError::Params(format!("`{x}` is not a date and time (YYYY-MM-DDTHH:MM)"))),
        },
        Some(_) => return Err(CmdError::Params("`reminder` is a date and time (YYYY-MM-DDTHH:MM) or none".into())),
    }
    if let Some(rule) = repeat_param(v)? {
        t.rrule = rule;
    }
    Ok(t)
}
