//! A task moved to another heading of the task list (issue #325), as Outlook's Tasks takes one
//! dragged from group to group: it takes what the heading stands for (its status, priority,
//! category, task list or due day), and nothing else of it changes.

use mailcraft_model::dates;
use mailcraft_model::pim::{Task, TaskPriority, TaskStatus};
use serde_json::{Value, json};

use super::*;

impl Session {
    /// What moving the task `uid` from the heading `from` (a task in two categories is under
    /// both) to the heading `to` changes, as `task.update`'s params; empty when it's there
    /// already. An error where the heading stands for nothing one task can take (Overdue, Later),
    /// or the task can't be changed. Keys are [`TaskLine::Heading`]'s.
    pub fn task_regrouped(&self, uid: &str, from: Option<&str>, to: &str) -> Result<Value, CmdError> {
        let r = self.find_task(uid).ok_or_else(|| CmdError::Params(format!("no task `{uid}`")))?;
        self.task_writable(&r.account, &r.list)?;
        self.task_whole(uid)?;
        let t = &r.task;
        let order = self.prefs.tasks_order;
        if from == Some(to) || matches!(order, TasksOrder::Title | TasksOrder::Modified) {
            return Ok(json!({}));
        }
        if to == "completed" {
            return Ok(if t.is_done() { json!({}) } else { json!({"status": "completed"}) });
        }
        let unknown = || CmdError::Params(format!("no heading `{to}` a task can be moved to"));
        let mut change = match order {
            TasksOrder::Priority => json!({"priority": TaskPriority::from_code(to).ok_or_else(unknown)?.code()}),
            TasksOrder::Status => json!({"status": TaskStatus::from_code(to).ok_or_else(unknown)?.code()}),
            TasksOrder::Categories => json!({"categories": self.recategorised(t, from, to).ok_or_else(unknown)?}),
            TasksOrder::List => {
                let list = to.strip_prefix("list:").ok_or_else(unknown)?;
                let list = self.list_for(&r.account, Some(list))?;
                if list == r.list { json!({}) } else { json!({"list": list}) }
            }
            TasksOrder::Due => self.due_under(t, to).ok_or_else(unknown)?,
            TasksOrder::Title | TasksOrder::Modified => json!({}),
        };
        // Out of Completed: taken up again.
        if let Some(c) = change.as_object_mut().filter(|_| t.is_done() && order != TasksOrder::Status) {
            c.insert("status".into(), json!(TaskStatus::NotStarted.code()));
        }
        Ok(change)
    }

    /// A task's categories, moved from one's heading to another's (or to No category).
    fn recategorised(&self, t: &Task, from: Option<&str>, to: &str) -> Option<Vec<String>> {
        let same = |c: &str, key: &str| key.strip_prefix("category:").is_some_and(|k| c.trim().to_lowercase() == k);
        // From a heading that's no category's (Completed) to No category: out of them all.
        let all = to == "no category" && !from.is_some_and(|f| f.starts_with("category:"));
        let mut out: Vec<String> = t.categories.iter().filter(|c| !all && from.is_some_and(|f| !same(c, f))).cloned().collect();
        if to != "no category" {
            // As it's written on the tasks under that heading.
            let every = self.pim.values().flat_map(|p| &p.tasks).flat_map(|t| &t.task.categories);
            let name = every.map(|c| c.trim()).find(|c| same(c, to))?.to_string();
            if !out.iter().any(|c| same(c, to)) {
                out.push(name);
            }
        }
        Some(out)
    }

    /// The due day the heading `to` stands for, and a start day kept before it: this week's is
    /// its last day, next week's its first (past tomorrow, which has a heading of its own).
    fn due_under(&self, t: &Task, to: &str) -> Option<Value> {
        let today = dates::today(&self.clock);
        let week_end = dates::week_start(today, self.clock.first_day).saturating_add(7);
        let is = |g: TodoGroup| g.label() == to;
        if is(TodoGroup::NoDate) {
            return Some(json!({"due": ""}));
        }
        let day = if is(TodoGroup::Today) {
            today
        } else if is(TodoGroup::Tomorrow) {
            today.saturating_add(1)
        } else if is(TodoGroup::ThisWeek) {
            week_end.saturating_sub(1)
        } else if is(TodoGroup::NextWeek) {
            week_end.max(today.saturating_add(2))
        } else {
            return None;
        };
        if t.due_day() == Some(day) {
            return Some(json!({}));
        }
        let written = |day: i64| {
            let (y, m, d) = dates::civil_from_days(day);
            format!("{y:04}-{m:02}-{d:02}")
        };
        let mut change = json!({"due": written(day)});
        if let Some(start) = t.start.map(|s| s.div_euclid(86_400)).filter(|s| *s > day) {
            // It starts as long before as it did.
            let before = t.due.map_or(0, |d| d.div_euclid(86_400).saturating_sub(start).max(0));
            if let Some(c) = change.as_object_mut() {
                c.insert("start".into(), json!(written(day.saturating_sub(before))));
            }
        }
        Some(change)
    }
}
