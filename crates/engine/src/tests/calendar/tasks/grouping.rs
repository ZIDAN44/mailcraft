//! Issue #325: the task list under headings as Arrange by puts them, folded away or not; the
//! views of Tasks; subtasks under their task; a task's link to the message it was made from.

use super::*;
use crate::{TaskHeading, TaskLine};

/// The list's lines as text: a heading as `# Overdue (1)` (`+` when folded), a task as its title
/// after two spaces per level of subtask, and its subtasks done of how many.
fn lines(s: &Session) -> Vec<String> {
    s.task_lines("")
        .into_iter()
        .map(|l| match l {
            TaskLine::Heading { heading, count, folded, .. } => {
                let text = match heading {
                    TaskHeading::Fixed(w) => w.to_string(),
                    TaskHeading::Category(n) | TaskHeading::Name(n) => n,
                };
                format!("{}{text} ({count})", if folded { "+ " } else { "# " })
            }
            TaskLine::Task { account, at, depth, subtasks } => {
                let title = s.pim[&account].tasks[at].task.title.clone();
                let of = subtasks.map(|(d, n)| format!(" [{d}/{n}]")).unwrap_or_default();
                format!("{}{title}{of}", "  ".repeat(usize::from(depth)))
            }
        })
        .collect()
}

fn under<'a>(lines: &'a [String], heading: &str) -> Vec<&'a str> {
    let Some(at) = lines.iter().position(|l| l.starts_with(&format!("# {heading} ("))) else { return Vec::new() };
    lines[at + 1..].iter().take_while(|l| !l.starts_with("# ") && !l.starts_with("+ ")).map(String::as_str).collect()
}

fn headings(lines: &[String]) -> Vec<String> {
    lines.iter().filter(|l| l.starts_with("# ") || l.starts_with("+ ")).cloned().collect()
}

/// Arranged by due date, priority, status, category or task list, tasks go under headings in
/// their order, done ones last under Completed; A to Z and Last changed have none.
#[test]
fn tasks_go_under_headings() {
    let mut s = sample_session("task-groups");
    let l = lines(&s);
    assert_eq!(headings(&l).first().map(String::as_str), Some("# Overdue (1)"), "{l:?}");
    assert_eq!(under(&l, "Overdue"), ["Order the festival posters"]);
    assert_eq!(under(&l, "Today"), ["Send the grading notes to the client"]);
    assert_eq!(under(&l, "No date"), ["Renew the font licences"]);
    assert_eq!(headings(&l).last().map(String::as_str), Some("# Completed (1)"));
    assert_eq!(under(&l, "Completed"), ["Return the camera kit"]);
    assert_eq!(l.len(), 6 + headings(&l).len(), "each task once: {l:?}");

    s.run("task.arrange", &json!({"by": "priority"})).unwrap();
    let l = lines(&s);
    assert_eq!(headings(&l), ["# High (1)", "# Normal (3)", "# Low (1)", "# Completed (1)"]);
    s.run("task.arrange", &json!({"by": "status"})).unwrap();
    let l = lines(&s);
    assert_eq!(headings(&l), ["# Not started (3)", "# In progress (1)", "# Waiting on someone else (1)", "# Completed (1)"]);

    // A task in two categories is under both; one in none under No category.
    let uid =
        s.run("task.create", &json!({"title": "Call the print shop", "categories": "Print, Work"})).unwrap()["uid"].as_str().unwrap().to_string();
    s.run("task.arrange", &json!({"by": "categories"})).unwrap();
    let l = lines(&s);
    assert_eq!(headings(&l), ["# Print (1)", "# Work (2)", "# No category (4)", "# Completed (1)"]);
    assert_eq!(under(&l, "Work"), ["Send the grading notes to the client", "Call the print shop"]);
    s.run("task.delete", &json!({"uid": uid})).unwrap();

    // Tasks in no task list are under their account's address.
    s.run("task.arrange", &json!({"by": "list"})).unwrap();
    let l = lines(&s);
    assert_eq!(headings(&l).len(), 2, "the sample account's, and Completed: {l:?}");
    for by in ["title", "modified"] {
        s.run("task.arrange", &json!({"by": by})).unwrap();
        assert!(headings(&lines(&s)).is_empty(), "{by}");
    }
    assert!(s.run("task.arrange", &json!({"by": "colour"})).is_err());
}

/// A heading clicked folds its tasks away, saying how many; clicked again, they're back. What's
/// folded is kept by arrangement, between runs too; Collapse all groups folds every one.
#[test]
fn headings_fold_away() {
    let mut s = sample_session("task-folds");
    let r = s.run("task.foldGroup", &json!({"group": "Overdue"})).unwrap();
    assert_eq!(r["folded"], true);
    let l = lines(&s);
    assert!(l.contains(&"+ Overdue (1)".to_string()) && !l.iter().any(|x| x.contains("festival posters")), "{l:?}");
    // Another arrangement has its own headings, none folded.
    s.run("task.arrange", &json!({"by": "priority"})).unwrap();
    assert!(lines(&s).iter().all(|x| !x.starts_with("+ ")));
    assert!(s.run("task.foldGroup", &json!({"group": "Overdue"})).is_err(), "not a heading here");
    s.run("task.arrange", &json!({"by": "due"})).unwrap();
    assert!(lines(&s).contains(&"+ Overdue (1)".to_string()), "kept for its arrangement");
    // Kept between runs, as the settings are.
    let saved = serde_json::to_string(&s.prefs).unwrap();
    let back: crate::Prefs = serde_json::from_str(&saved).unwrap();
    assert_eq!(back.tasks_folded, s.prefs.tasks_folded);
    // Shown again; all folded, all shown.
    s.run("task.foldGroup", &json!({"group": "Overdue"})).unwrap();
    assert!(lines(&s).iter().any(|x| x.contains("festival posters")));
    s.run("task.foldAll", &json!({})).unwrap();
    let l = lines(&s);
    assert!(l.iter().all(|x| x.starts_with("+ ")), "{l:?}");
    s.run("task.foldAll", &json!({"folded": false})).unwrap();
    assert_eq!(lines(&s).len(), 6 + headings(&lines(&s)).len());
    assert!(s.run("task.foldGroup", &json!({"group": "nothing"})).is_err());
}

/// Outlook's views of Tasks: every task, the active ones, those due in the next seven days, the
/// overdue ones, the done ones. Hide completed tasks (Active tasks) is kept as it was saved.
#[test]
fn the_views_of_tasks() {
    let mut s = sample_session("task-views");
    let titles = |s: &Session| s.tasks("").iter().map(|t| t.task.title.clone()).collect::<Vec<_>>();
    s.run("task.view", &json!({"view": "overdue"})).unwrap();
    assert_eq!(titles(&s), ["Order the festival posters"]);
    s.run("task.view", &json!({"view": "next7Days"})).unwrap();
    assert_eq!(titles(&s), ["Send the grading notes to the client", "Back up the edit drives", "Book the sound stage"]);
    s.run("task.view", &json!({"view": "completed"})).unwrap();
    assert_eq!(titles(&s), ["Return the camera kit"]);
    assert_eq!(s.task_counts("", 0).0, 1, "the side pane counts the view");
    s.run("task.view", &json!({"view": "active"})).unwrap();
    assert_eq!((titles(&s).len(), s.prefs.tasks_hide_done, s.tasks_view_code()), (5, true, "active"));
    s.run("task.view", &json!({"view": "all"})).unwrap();
    assert_eq!(titles(&s).len(), 6);
    assert!(s.run("task.view", &json!({"view": "someday"})).is_err());
    // Hide completed tasks is Active tasks, on or off, whatever view was shown.
    s.run("task.view", &json!({"view": "overdue"})).unwrap();
    s.run("task.hideDone", &json!({})).unwrap();
    assert_eq!(s.tasks_view_code(), "active");
    s.run("task.hideDone", &json!({})).unwrap();
    assert_eq!(s.tasks_view_code(), "all");
    // Settings saved before the views: Active tasks.
    let old: crate::Prefs = serde_json::from_str(r#"{"tasksHideDone": true}"#).unwrap();
    s.prefs = old;
    assert_eq!((s.tasks_view_code(), titles(&s).len()), ("active", 5));
}

/// Subtasks (`RELATED-TO`, as Nextcloud's Tasks writes them) are right under their task, which
/// says how many are done; one whose task is in another group, or not shown, is where it goes;
/// tasks each other's subtasks are each shown once. Changed here, a subtask keeps its parent.
#[test]
fn subtasks_are_under_their_task() {
    let mut s = sample_session("task-subtasks");
    let parent = "task-stage@sample.mailcraft";
    let make = |s: &mut Session, title: &str, due: &str| -> String {
        let uid = s.run("task.create", &json!({"title": title, "due": due})).unwrap()["uid"].as_str().unwrap().to_string();
        let at = s.find_task(&uid).unwrap().account;
        let t = s.pim_mut(&at).tasks.iter_mut().find(|t| t.task.uid == uid).unwrap();
        t.task.extra.push(format!("RELATED-TO;RELTYPE=PARENT:{parent}"));
        uid
    };
    let stage_due = s.find_task(parent).unwrap().task.due.unwrap() / 86_400;
    let day = |d: i64| {
        let (y, m, dd) = mailcraft_model::dates::civil_from_days(d);
        format!("{y:04}-{m:02}-{dd:02}")
    };
    let lights = make(&mut s, "Ask about the lights", &day(stage_due));
    let deposit = make(&mut s, "Pay the deposit", &day(stage_due));
    s.run("task.arrange", &json!({"by": "priority"})).unwrap();
    let l = lines(&s);
    let at = l.iter().position(|x| x.starts_with("Book the sound stage")).unwrap();
    assert_eq!(l[at..at + 3], ["Book the sound stage [0/2]", "  Ask about the lights", "  Pay the deposit"], "{l:?}");
    // Done: counted, and under Completed.
    s.run("task.complete", &json!({"uid": deposit})).unwrap();
    let l = lines(&s);
    assert!(l.contains(&"Book the sound stage [1/2]".to_string()), "{l:?}");
    assert!(under(&l, "Completed").contains(&"Pay the deposit"), "{l:?}");
    // Changed here: its parent stays.
    s.run("task.update", &json!({"uid": lights, "title": "Ask about the stage lights", "priority": "high"})).unwrap();
    assert_eq!(s.find_task(&lights).unwrap().task.parent().as_deref(), Some(parent));
    let l = lines(&s);
    assert_eq!(under(&l, "High"), ["Send the grading notes to the client", "Ask about the stage lights"], "another group: on its own");
    // Each other's subtasks: each shown once.
    let at = s.find_task(parent).unwrap().account;
    let p = s.pim_mut(&at).tasks.iter_mut().find(|t| t.task.uid == parent).unwrap();
    p.task.extra.push(format!("RELATED-TO:{lights}"));
    s.run("task.update", &json!({"uid": lights, "priority": "normal"})).unwrap();
    let l = lines(&s);
    assert_eq!(l.iter().filter(|x| x.contains("Book the sound stage")).count(), 1, "{l:?}");
    assert_eq!(l.iter().filter(|x| x.contains("stage lights")).count(), 1, "{l:?}");
    assert_eq!(s.task_lines("").iter().filter(|x| matches!(x, TaskLine::Task { .. })).count(), 8);
}

/// A task made from a message links to it (kept as its `URL`, a `mid:` address) and opens it in
/// a window of its own, wherever it's filed; an Exchange account's task keeps no link (Exchange
/// would drop it); a message not on this computer is said so.
#[test]
fn a_task_opens_the_message_it_came_from() {
    let mut s = sample_session("task-message");
    let m = s.list.iter().find(|m| !m.message_id.is_empty()).map(|m| (m.key.clone(), m.message_id.clone())).expect("a message with an id");
    let uid = s.run("task.create", &json!({"title": "Answer it", "message": m.1})).unwrap()["uid"].as_str().unwrap().to_string();
    let t = s.find_task(&uid).unwrap().task;
    assert_eq!(t.message_id().as_deref(), Some(mailcraft_model::thread::norm_id(&m.1).as_str()));
    assert!(t.extra.iter().any(|l| l.starts_with("URL:mid:")), "{:?}", t.extra);
    let listed = s.run("task.list", &json!({})).unwrap();
    assert!(listed["tasks"].as_array().unwrap().iter().any(|x| x["uid"] == uid.as_str() && x["message"].is_string()));
    s.run("task.openMessage", &json!({"uid": uid})).unwrap();
    assert!(s.windows.iter().any(|w| w.key == m.0), "opened in its own window");
    // Its message gone from this computer: said, nothing opened.
    let none = s.run("task.create", &json!({"title": "Answer the other", "message": "<gone@nowhere.example>"})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(s.run("task.openMessage", &json!({"uid": none})).is_err());
    let plain = s.run("task.create", &json!({"title": "No message"})).unwrap()["uid"].as_str().unwrap().to_string();
    assert!(s.run("task.openMessage", &json!({"uid": plain})).is_err());

    // Exchange keeps the message in the task as a file, which MailCraft doesn't write: no link.
    let mut x = Session::open(Some(temp("task-message-ews")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = x
        .run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let uid = x.run("task.create", &json!({"title": "Answer it", "message": "<a@contoso.example>", "account": id})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(x.find_task(&uid).unwrap().task.message_id(), None);
}

/// A task dragged to another heading takes what it stands for, and nothing else of it changes.
#[test]
fn a_task_moved_to_another_heading_takes_what_it_stands_for() {
    let mut s = sample_session("tasks-regroup");
    let made = |s: &mut Session, v: Value| s.run("task.create", &v).unwrap()["uid"].as_str().unwrap().to_string();
    let by = |s: &mut Session, by: &str| drop(s.run("task.arrange", &json!({"by": by})).unwrap());
    let go = |s: &mut Session, uid: &str, from: Option<&str>, to: &str| s.run("task.regroup", &json!({"uid": uid, "from": from, "group": to}));
    let task = |s: &Session, uid: &str| s.find_task(uid).unwrap().task;
    let today = mailcraft_model::dates::today(&s.clock);
    let day = |d: i64| {
        let (y, m, d) = mailcraft_model::dates::civil_from_days(d);
        format!("{y:04}-{m:02}-{d:02}")
    };
    let uid =
        made(&mut s, json!({"title": "Lights", "notes": "n", "start": day(today + 18), "due": day(today + 20), "categories": ["Work", "Important"]}));
    by(&mut s, "status");
    go(&mut s, &uid, Some("notStarted"), "inProgress").unwrap();
    assert_eq!(task(&s, &uid).status, mailcraft_model::pim::TaskStatus::InProgress);
    go(&mut s, &uid, None, "completed").unwrap();
    assert!(task(&s, &uid).is_done());
    go(&mut s, &uid, Some("completed"), "waiting").unwrap();
    let t = task(&s, &uid);
    assert!(t.status == mailcraft_model::pim::TaskStatus::Waiting && t.percent == 0 && t.completed.is_none(), "{t:?}");

    by(&mut s, "priority");
    go(&mut s, &uid, Some("normal"), "high").unwrap();
    assert_eq!(task(&s, &uid).priority, mailcraft_model::pim::TaskPriority::High);

    // From one category's heading to another's: the third stays.
    by(&mut s, "categories");
    made(&mut s, json!({"title": "Other", "categories": ["Personal"]}));
    go(&mut s, &uid, Some("category:work"), "category:personal").unwrap();
    assert_eq!(task(&s, &uid).categories, ["Important", "Personal"]);
    go(&mut s, &uid, Some("category:important"), "category:personal").unwrap();
    assert_eq!(task(&s, &uid).categories, ["Personal"], "once");
    go(&mut s, &uid, Some("category:personal"), "no category").unwrap();
    assert!(task(&s, &uid).categories.is_empty());
    assert!(go(&mut s, &uid, None, "category:nobody's").is_err());
    // From Completed to No category: out of every one.
    s.run("task.update", &json!({"uid": uid, "categories": ["Work", "Important"], "status": "completed"})).unwrap();
    go(&mut s, &uid, Some("completed"), "no category").unwrap();
    let t = task(&s, &uid);
    assert!(t.categories.is_empty() && !t.is_done(), "{t:?}");

    // Its due day, the start still before it, as long as it was.
    by(&mut s, "due");
    for (to, want) in [("Today", today), ("Tomorrow", today + 1)] {
        go(&mut s, &uid, Some("Later"), to).unwrap();
        let t = task(&s, &uid);
        assert_eq!((t.due_day(), t.start.map(|x| x / 86_400)), (Some(want), Some(today - 2)), "{to}");
        assert!(under(&lines(&s), to).contains(&"Lights"), "{to}");
    }
    go(&mut s, &uid, Some("Tomorrow"), "Next week").unwrap();
    assert!(under(&lines(&s), "Next week").contains(&"Lights"), "{:?}", lines(&s));
    // An agent's question says what goes: the day it had, and nothing where nothing does.
    let said = s.text_replaced("task.regroup", &json!({"uid": uid, "from": "Next week", "group": "No date"}));
    assert_eq!(said.iter().map(|r| (r.field.as_str(), r.now.as_str())).collect::<Vec<_>>(), [("due", "")], "{said:?}");
    assert!(s.text_replaced("task.regroup", &json!({"uid": uid, "group": "nonsense"})).is_empty());
    for no in ["Overdue", "Later", "nonsense", ""] {
        assert!(go(&mut s, &uid, None, no).is_err(), "{no}: no one day");
    }
    go(&mut s, &uid, None, "completed").unwrap();
    go(&mut s, &uid, Some("completed"), "No date").unwrap();
    let t = task(&s, &uid);
    assert!(!t.is_done() && t.due.is_none() && t.notes == "n" && t.title == "Lights", "{t:?}");

    // A repeating one done goes on to its next time.
    let daily = made(&mut s, json!({"title": "Daily", "due": day(today), "repeat": "FREQ=DAILY"}));
    go(&mut s, &daily, Some("Today"), "completed").unwrap();
    assert_eq!(task(&s, &daily).due_day(), Some(today + 1));
    // Its own heading, and an arrangement with none, change nothing.
    assert_eq!(go(&mut s, &daily, Some("Tomorrow"), "Tomorrow").unwrap()["changed"], json!(false));
    by(&mut s, "title");
    assert_eq!(go(&mut s, &daily, None, "Today").unwrap()["changed"], json!(false));
}
