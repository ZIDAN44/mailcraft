//! Microsoft To Do through Microsoft Graph (issue #476): which of its lists are task lists here,
//! and which is the default one.

use mailcraft_model::pim::Pim;

use super::*;

/// To Do's own Tasks list is the default one, wherever Graph lists it; its Flagged email list,
/// whose tasks are the flagged messages the To-Do Bar lists from the mail, isn't a task list
/// here, and none of its tasks comes in.
#[test]
fn the_tasks_list_is_the_default_and_flagged_mail_isnt_a_list() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    for (id, name) in [("TL-G", "Groceries"), ("TL-F", "Flagged email"), ("TL-T", "Tasks")] {
        d.task_lists.push((id.into(), name.into()));
    }
    d.well_known_lists = vec![("TL-F".into(), "flaggedEmails".into()), ("TL-T".into(), "defaultList".into())];
    for (id, list, title) in [("T1", "TL-G", "Milk"), ("T2", "TL-F", "Re: the budget"), ("T3", "TL-T", "Call the bank")] {
        d.tasks.push(json!({"id": id, "list": list, "title": title, "status": "notStarted", "importance": "normal"}));
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let sync = crate::graph_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let lists = sync.task_lists.clone().unwrap();
    assert_eq!(lists.iter().map(|l| l.name.as_str()).collect::<Vec<_>>(), ["Tasks", "Groceries"]);
    let mut titles: Vec<&str> = sync.list_tasks.iter().map(|t| t.task.title.as_str()).collect();
    titles.sort_unstable();
    assert_eq!(titles, ["Call the bank", "Milk"]);
    let pim = Pim { task_lists: lists, ..Default::default() };
    assert_eq!(pim.default_task_list().map(|l| l.name.as_str()), Some("Tasks"));
}
