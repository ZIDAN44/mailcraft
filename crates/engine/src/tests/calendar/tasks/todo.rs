//! Issue #476: an Exchange Online account's tasks in Microsoft To Do, through Microsoft Graph.

use mailcraft_model::pim::{DavSync, TaskList};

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
