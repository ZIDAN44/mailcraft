//! Issue #476: an Exchange Online account's tasks in Microsoft To Do, through Microsoft Graph.

use mailcraft_model::pim::{DavSync, StoredTask, Task, TaskList};

use super::*;

/// An account through Microsoft Graph, its calendars read.
fn account(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@contoso.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    if let Some(a) = s.accounts.iter_mut().find(|a| a.config.id == id) {
        a.config.graph = Some(mailcraft_model::GRAPH_URL.into());
    }
    s.take_jobs();
    (s, id)
}

fn synced(s: &mut Session, id: &str, lists: Option<Vec<TaskList>>) {
    let sync = DavSync { caldav_home: Some("graph".into()), task_lists: lists, checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: id.into(), sync: Box::new(sync) });
}

/// New task list makes one in To Do once its lists were read (the sync makes it), and is
/// refused before: To Do not allowed yet, a list asked for would never be made.
#[test]
fn a_to_do_list_is_asked_for_once_its_lists_are_known() {
    let (mut s, id) = account("todo-new-list");
    synced(&mut s, &id, None);
    assert!(s.run("task.newList", &json!({"name": "Errands"})).is_err(), "To Do not allowed yet");
    let tasks = TaskList { id: "TL1".into(), name: "Tasks".into(), tasks_only: true, ..Default::default() };
    synced(&mut s, &id, Some(vec![tasks]));
    s.take_jobs();
    let r = s.run("task.newList", &json!({"name": "Errands"})).unwrap();
    assert_eq!(r["account"].as_str(), Some(id.as_str()));
    assert_eq!(s.pim[&id].new_task_lists, ["Errands"]);
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { account } if *account == id)), "a sync asked for");
}

/// "Every month" on a 31st is read from To Do as that day or the month's last. Moved to a day it
/// hasn't, the task repeats from there, as every other does (issue #534), and so it's kept when
/// the lists can't be read after it's stored; moved to one it has, or done, or in a list of
/// another kind of account, it stays the month's last. A repeat given with the day is as given.
#[test]
fn a_task_moved_off_the_months_end_repeats_from_its_new_day() {
    let last = "FREQ=MONTHLY;INTERVAL=2;BYMONTHDAY=28,29,30,31;BYSETPOS=-1;COUNT=9";
    let with_task = |name: &str| {
        let (mut s, id) = account(name);
        synced(&mut s, &id, Some(vec![TaskList { id: "TL1".into(), name: "Tasks".into(), ..Default::default() }]));
        let task = Task { uid: "rent".into(), title: "Rent".into(), due: Some(day(2026, 10, 31)), rrule: Some(last.into()), ..Default::default() };
        s.pim_mut(&id).tasks.push(StoredTask { list: "TL1".into(), href: "todo:TL1/A".into(), task, ..Default::default() });
        (s, id)
    };
    let now = |s: &Session| s.find_task("rent").map(|r| (r.task.due.unwrap(), r.task.rrule.unwrap())).unwrap();
    let (mut s, id) = with_task("todo-month-end");
    s.run("task.update", &json!({"uid": "rent", "title": "The rent"})).unwrap();
    s.run("task.update", &json!({"uid": "rent", "due": "2026-11-30"})).unwrap();
    assert_eq!(now(&s), (day(2026, 11, 30), last.to_string()));
    s.run("task.complete", &json!({"uid": "rent"})).unwrap();
    assert_eq!(now(&s), (day(2027, 1, 31), last.replace("COUNT=9", "COUNT=8")));
    // As the window sends it: the day changed, the repeat as it was.
    let repeat = now(&s).1;
    s.run("task.update", &json!({"uid": "rent", "due": "2027-02-05", "repeat": repeat})).unwrap();
    let moved = (day(2027, 2, 5), "FREQ=MONTHLY;INTERVAL=2;COUNT=8".to_string());
    assert_eq!(now(&s), moved);
    // Stored, and the lists not read.
    let stored = s.pim[&id].tasks.iter().find(|t| t.task.uid == "rent").cloned().unwrap();
    let sync = DavSync { pushed_tasks: vec![StoredTask { dirty: false, ..stored }], checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: id, sync: Box::new(sync) });
    assert_eq!(now(&s), moved);

    let (mut s, _) = with_task("todo-month-end-given");
    s.run("task.update", &json!({"uid": "rent", "due": "2026-12-05", "repeat": "FREQ=MONTHLY;BYMONTHDAY=21"})).unwrap();
    assert_eq!(now(&s), (day(2026, 12, 5), "FREQ=MONTHLY;BYMONTHDAY=21".to_string()));
    let (mut s, id) = with_task("todo-month-end-caldav");
    s.accounts.iter_mut().find(|a| a.config.id == id).unwrap().config.graph = None;
    s.run("task.update", &json!({"uid": "rent", "due": "2026-12-05"})).unwrap();
    assert_eq!(now(&s), (day(2026, 12, 5), last.to_string()));
}

/// A rule for the task's own day alone ("every Wednesday" on a Wednesday), as one not read back
/// from To Do yet has it, goes with the task too; one with more days than that keeps them.
#[test]
fn a_repeat_on_its_tasks_day_alone_goes_with_it() {
    let (mut s, id) = account("todo-own-day");
    synced(&mut s, &id, Some(vec![TaskList { id: "TL1".into(), name: "Tasks".into(), ..Default::default() }]));
    for (i, (rule, moved)) in [
        ("FREQ=WEEKLY;BYDAY=WE", "FREQ=WEEKLY"),
        ("FREQ=MONTHLY;BYMONTHDAY=21;COUNT=5", "FREQ=MONTHLY;COUNT=5"),
        ("FREQ=YEARLY;BYMONTH=10;BYMONTHDAY=21", "FREQ=YEARLY"),
        ("FREQ=WEEKLY;BYDAY=MO,WE", "FREQ=WEEKLY;BYDAY=MO,WE"),
        ("FREQ=MONTHLY;BYDAY=3WE", "FREQ=MONTHLY;BYDAY=3WE"),
    ]
    .into_iter()
    .enumerate()
    {
        let task =
            Task { uid: format!("t{i}"), title: "Plants".into(), due: Some(day(2026, 10, 21)), rrule: Some(rule.into()), ..Default::default() };
        s.pim_mut(&id).tasks.push(StoredTask { list: "TL1".into(), href: format!("todo:TL1/{i}"), task, ..Default::default() });
        s.run("task.update", &json!({"uid": format!("t{i}"), "due": "2026-10-23"})).unwrap();
        assert_eq!(s.find_task(&format!("t{i}")).unwrap().task.rrule.as_deref(), Some(moved), "{rule}");
    }
}

/// A task gone from its list there gives way, but not when it was moved to another list here
/// while that was found out: it's still to be made in the new one.
#[test]
fn a_task_moved_while_it_was_found_gone_is_still_sent() {
    let (mut s, id) = account("todo-moved-gone");
    let lists: Vec<TaskList> = ["TL1", "TL2"].map(|l| TaskList { id: l.into(), name: l.into(), ..Default::default() }).into();
    synced(&mut s, &id, Some(lists.clone()));
    for uid in ["moved", "gone"] {
        let task = Task { uid: uid.into(), title: "Plants".into(), ..Default::default() };
        s.pim_mut(&id).tasks.push(StoredTask { list: "TL1".into(), href: format!("todo:TL1/{uid}"), task, dirty: true, ..Default::default() });
    }
    s.move_task("moved", "TL2").unwrap();
    let sync = DavSync {
        caldav_home: Some("graph".into()),
        task_lists: Some(lists),
        synced_task_lists: vec!["TL1".into(), "TL2".into()],
        refused: vec!["moved".into(), "gone".into()],
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    let left: Vec<(&str, &str, bool)> = s.pim[&id].tasks.iter().map(|t| (t.task.uid.as_str(), t.list.as_str(), t.dirty)).collect();
    assert_eq!(left, [("moved", "TL2", true)]);
}

/// "Every month" from a 29th to 31st is that day or a shorter month's last in To Do: a task done
/// before it's read back from there goes on to that, not past the month; moved to one, too. On
/// another server it's as the calendar rules have it.
#[test]
fn a_month_without_the_day_isnt_skipped() {
    let (mut s, id) = account("todo-short-month");
    synced(&mut s, &id, Some(vec![TaskList { id: "TL1".into(), name: "Tasks".into(), ..Default::default() }]));
    let mut done = |uid: &str, rule: &str, due: i64, moved: Option<&str>, graph: bool| {
        s.accounts.iter_mut().find(|a| a.config.id == id).unwrap().config.graph = graph.then(|| mailcraft_model::GRAPH_URL.into());
        let task = Task { uid: uid.into(), title: "Rent".into(), due: Some(due), rrule: Some(rule.into()), ..Default::default() };
        s.pim_mut(&id).tasks.push(StoredTask { list: "TL1".into(), href: format!("todo:TL1/{uid}"), task, ..Default::default() });
        if let Some(to) = moved {
            s.run("task.update", &json!({"uid": uid, "due": to})).unwrap();
        }
        let mut dues = Vec::new();
        for _ in 0..2 {
            s.run("task.complete", &json!({"uid": uid})).unwrap();
            dues.push(s.find_task(uid).unwrap().task.due.unwrap());
        }
        dues
    };
    let jan = |d| day(2027, 1, d);
    let last = "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1";
    assert_eq!(done("a", "FREQ=MONTHLY", jan(31), None, true), [day(2027, 2, 28), day(2027, 3, 31)]);
    assert_eq!(done("b", last, jan(31), Some("2027-01-30"), true), [day(2027, 2, 28), day(2027, 3, 30)]);
    assert_eq!(done("c", "FREQ=MONTHLY;COUNT=5", jan(28), None, true), [day(2027, 2, 28), day(2027, 3, 28)]);
    assert_eq!(done("d", "FREQ=MONTHLY", jan(31), None, false), [day(2027, 3, 31), day(2027, 5, 31)]);
}
