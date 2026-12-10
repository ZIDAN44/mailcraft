//! The task list's lines (issue #325): its tasks under headings, as Outlook's Arrange by puts
//! them (when they're due, their priority, category, status or task list), each heading folded
//! away or not with a click, as the message list's are (issue #189), and kept so between runs;
//! a subtask (`RELATED-TO`, as Nextcloud's Tasks and Thunderbird write it) under its task,
//! which says how many of its subtasks are done. Done tasks are last, under Completed.

use std::collections::{BTreeMap, HashMap, HashSet};

use mailcraft_model::pim::{TaskPriority, TaskStatus};

use super::*;

/// The most headings kept folded.
const FOLDED_MAX: usize = 500;
/// The deepest a subtask is drawn in, under its task's task's… (deeper ones as deep as that).
pub const SUBTASK_DEPTH_MAX: u8 = 4;

/// What a heading of the task list says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskHeading {
    /// One of the window's own words, in English (translated where it's drawn): Overdue, Today,
    /// High, Not started, No category, Completed…
    Fixed(&'static str),
    /// A category's name.
    Category(String),
    /// A task list's name, or for an account's tasks in none, its address.
    Name(String),
}

/// A line of the task list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TaskLine {
    /// A heading: what it says, the key it's folded by (`task.foldGroup`), how many tasks are
    /// under it, and whether they're folded away.
    Heading { heading: TaskHeading, key: String, count: usize, folded: bool },
    /// A task: its account and place among the account's tasks (`Pim::tasks`), how deep a
    /// subtask it is (0: none), and for a task with subtasks, how many are done of how many.
    Task { account: String, at: usize, depth: u8, subtasks: Option<(usize, usize)> },
}

/// A group of the list, in the order they're shown.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Group {
    When(TodoGroup),
    Priority(std::cmp::Reverse<TaskPriority>),
    /// Its place in Status's order (Completed last).
    Status(u8),
    /// A category's name, as compared (lower case), and as written.
    Category(String, String),
    NoCategory,
    /// A task list, by where the side pane lists it; then an account's tasks in none.
    List(usize, String),
    Account(String),
    Completed,
}

/// Statuses in the order their headings come: Completed last, as done tasks are.
const STATUS_ORDER: [TaskStatus; 5] =
    [TaskStatus::NotStarted, TaskStatus::InProgress, TaskStatus::Waiting, TaskStatus::Deferred, TaskStatus::Completed];

fn status_word(s: TaskStatus) -> &'static str {
    match s {
        TaskStatus::NotStarted => "Not started",
        TaskStatus::InProgress => "In progress",
        TaskStatus::Completed => "Completed",
        TaskStatus::Waiting => "Waiting on someone else",
        TaskStatus::Deferred => "Deferred",
    }
}

impl Session {
    /// The groups a task goes under in the arrangement chosen: none for A to Z and Last changed
    /// (no headings); one, or one per category.
    fn task_groups(&self, r: &ListedTask<'_>, today: i64, lists: &HashMap<&str, usize>) -> Vec<Group> {
        let t = r.task;
        let order = self.prefs.tasks_order;
        if matches!(order, TasksOrder::Title | TasksOrder::Modified) {
            return Vec::new();
        }
        if t.is_done() && order != TasksOrder::Status {
            return vec![Group::Completed];
        }
        match order {
            TasksOrder::Due => vec![Group::When(TodoGroup::of(t.due_day(), today, self.clock.first_day))],
            TasksOrder::Priority => vec![Group::Priority(std::cmp::Reverse(t.priority))],
            TasksOrder::Status => {
                let at = STATUS_ORDER.iter().position(|s| *s == t.status).unwrap_or(0);
                vec![Group::Status(u8::try_from(at).unwrap_or(0))]
            }
            TasksOrder::Categories => {
                let mut out: Vec<Group> = Vec::new();
                for c in t.categories.iter().map(|c| c.trim()).filter(|c| !c.is_empty()) {
                    let g = Group::Category(c.to_lowercase(), c.to_string());
                    if !out.iter().any(|x| matches!((x, &g), (Group::Category(a, _), Group::Category(b, _)) if a == b)) {
                        out.push(g);
                    }
                }
                if out.is_empty() {
                    out.push(Group::NoCategory);
                }
                out
            }
            TasksOrder::List => match lists.get(r.list) {
                Some(at) if !r.list.is_empty() => vec![Group::List(*at, r.list.to_string())],
                _ => vec![Group::Account(r.account.to_string())],
            },
            TasksOrder::Title | TasksOrder::Modified => Vec::new(),
        }
    }

    /// A group's heading, and the key it's folded by.
    fn task_heading(&self, g: &Group) -> (TaskHeading, String) {
        let fixed = |w: &'static str, key: &str| (TaskHeading::Fixed(w), key.to_string());
        match g {
            Group::When(w) => fixed(w.label(), w.label()),
            Group::Priority(std::cmp::Reverse(p)) => {
                let word = match p {
                    TaskPriority::High => "High",
                    TaskPriority::Normal => "Normal",
                    TaskPriority::Low => "Low",
                };
                fixed(word, p.code())
            }
            Group::Status(at) => {
                let s = STATUS_ORDER.get(usize::from(*at)).copied().unwrap_or_default();
                fixed(status_word(s), s.code())
            }
            Group::Category(lower, name) => (TaskHeading::Category(name.clone()), format!("category:{lower}")),
            Group::NoCategory => fixed("No category", "no category"),
            Group::List(_, id) => {
                let name = self.task_lists().into_iter().find(|(_, l)| l.id == *id).map(|(_, l)| l.name.clone()).unwrap_or_else(|| id.clone());
                (TaskHeading::Name(name), format!("list:{id}"))
            }
            Group::Account(a) => {
                let name = self.account(a).map_or_else(|| a.clone(), |x| x.config.email.clone());
                (TaskHeading::Name(name), format!("account:{a}"))
            }
            Group::Completed => fixed("Completed", "completed"),
        }
    }

    /// What a heading is kept as when folded: the arrangement and its key.
    fn task_fold_key(&self, key: &str) -> String {
        format!("{}\u{1}{key}", self.prefs.tasks_order.code())
    }

    /// The task list's lines for a search, as [`Session::tasks`] lists them: under headings in
    /// every arrangement but A to Z and Last changed, those folded away left out; a subtask
    /// right under its task where that's in the same group.
    pub fn task_lines(&self, query: &str) -> Vec<TaskLine> {
        let listed = self.tasks(query);
        let today = mailcraft_model::dates::today(&self.clock);
        let lists: HashMap<&str, usize> = self.task_lists().into_iter().enumerate().map(|(i, (_, l))| (l.id.as_str(), i)).collect();
        // The groups in their order, each with its tasks in the list's order.
        let mut groups: BTreeMap<Group, Vec<usize>> = BTreeMap::new();
        let mut plain: Vec<usize> = Vec::new();
        for (i, r) in listed.iter().enumerate() {
            let gs = self.task_groups(r, today, &lists);
            if gs.is_empty() {
                plain.push(i);
            }
            for g in gs {
                groups.entry(g).or_default().push(i);
            }
        }
        // Each task's parent, and each parent's subtasks (done, of how many), of every task, by
        // account: a subtask not shown is counted too.
        let parents: Vec<Option<String>> = listed.iter().map(|r| r.task.parent()).collect();
        let mut counts: HashMap<(&str, String), (usize, usize)> = HashMap::new();
        for (a, p) in &self.pim {
            for t in &p.tasks {
                if let Some(parent) = t.task.parent() {
                    let c = counts.entry((a.as_str(), parent)).or_default();
                    c.0 += usize::from(t.task.is_done());
                    c.1 += 1;
                }
            }
        }
        let line = |i: usize, depth: u8| {
            let r = listed.get(i)?;
            Some(TaskLine::Task { account: r.account.to_string(), at: r.at, depth, subtasks: counts.get(&(r.account, r.task.uid.clone())).copied() })
        };
        let mut out = Vec::new();
        let place = |members: &[usize], out: &mut Vec<TaskLine>| {
            for (i, depth) in nested(&listed, &parents, members) {
                out.extend(line(i, depth));
            }
        };
        if !plain.is_empty() {
            place(&plain, &mut out);
        }
        let folded = &self.prefs.tasks_folded;
        for (g, members) in &groups {
            let (heading, key) = self.task_heading(g);
            let is_folded = folded.contains(&self.task_fold_key(&key));
            out.push(TaskLine::Heading { heading, key, count: members.len(), folded: is_folded });
            if !is_folded {
                place(members, &mut out);
            }
        }
        out
    }

    /// Fold a heading of the task list away (`folded`), or show its tasks again; the other way
    /// when not said. `key` is the heading's ([`TaskLine::Heading`]).
    pub fn fold_task_group(&mut self, key: &str, folded: Option<bool>) -> CmdResult {
        let kept = self.task_fold_key(key);
        // One folded away is one to show again, whatever's listed now.
        let known =
            self.prefs.tasks_folded.contains(&kept) || self.task_lines("").iter().any(|l| matches!(l, TaskLine::Heading { key: k, .. } if k == key));
        if !known {
            return Err(CmdError::Params(format!("no heading `{key}` in the task list")));
        }
        let fold = folded.unwrap_or(!self.prefs.tasks_folded.contains(&kept));
        if fold && !self.prefs.tasks_folded.contains(&kept) && self.prefs.tasks_folded.len() >= FOLDED_MAX {
            return Err(CmdError::Disabled("too many headings are folded: show some again first".into()));
        }
        if fold {
            self.prefs.tasks_folded.insert(kept);
        } else {
            self.prefs.tasks_folded.remove(&kept);
        }
        Ok(serde_json::json!({"group": key, "folded": fold}))
    }

    /// Fold every heading of the task list away (Collapse all groups), or show them all.
    pub fn fold_task_groups(&mut self, folded: bool) -> CmdResult {
        let keys: Vec<String> = self
            .task_lines("")
            .into_iter()
            .filter_map(|l| match l {
                TaskLine::Heading { key, .. } => Some(self.task_fold_key(&key)),
                TaskLine::Task { .. } => None,
            })
            .collect();
        let n = keys.len();
        let order = format!("{}\u{1}", self.prefs.tasks_order.code());
        if folded {
            for k in keys {
                if self.prefs.tasks_folded.len() >= FOLDED_MAX {
                    break;
                }
                self.prefs.tasks_folded.insert(k);
            }
        } else {
            // Those of this arrangement, shown or not now.
            self.prefs.tasks_folded.retain(|k| !k.starts_with(&order));
        }
        Ok(serde_json::json!({"groups": n, "folded": folded}))
    }
}

/// A group's tasks (`members`, places in `listed`, in the list's order) with how deep each is:
/// a subtask right after its task when that's in the group too (in the list's order among its
/// task's subtasks), at its depth; one whose task isn't there, where it is. Each task once,
/// whatever its `RELATED-TO`s say (a task its own subtask's subtask is drawn once).
fn nested(listed: &[ListedTask<'_>], parents: &[Option<String>], members: &[usize]) -> Vec<(usize, u8)> {
    // The group's tasks by account and uid, and each one's subtasks in the group.
    let here: HashMap<(&str, &str), usize> = members.iter().filter_map(|&i| listed.get(i).map(|r| ((r.account, r.task.uid.as_str()), i))).collect();
    let mut kids: HashMap<usize, Vec<usize>> = HashMap::new();
    let mut top: Vec<usize> = Vec::new();
    for &i in members {
        let Some(r) = listed.get(i) else { continue };
        let parent = parents.get(i).and_then(Option::as_deref).and_then(|p| here.get(&(r.account, p)));
        match parent {
            Some(&p) if p != i => kids.entry(p).or_default().push(i),
            _ => top.push(i),
        }
    }
    let mut out = Vec::with_capacity(members.len());
    let mut seen: HashSet<usize> = HashSet::new();
    // Depth first, without recursion: a stack of (task, depth), each task's subtasks pushed in
    // reverse so they come out in order.
    let walk = |start: usize, out: &mut Vec<(usize, u8)>, seen: &mut HashSet<usize>| {
        let mut stack = vec![(start, 0u8)];
        while let Some((i, depth)) = stack.pop() {
            if !seen.insert(i) {
                continue;
            }
            out.push((i, depth));
            if let Some(ks) = kids.get(&i) {
                let next = depth.saturating_add(1).min(SUBTASK_DEPTH_MAX);
                stack.extend(ks.iter().rev().map(|&k| (k, next)));
            }
        }
    };
    for &i in &top {
        walk(i, &mut out, &mut seen);
    }
    // Those in a ring of subtasks (each another's), not reached from the top: from the first.
    for &i in members {
        if !seen.contains(&i) {
            walk(i, &mut out, &mut seen);
        }
    }
    out
}
