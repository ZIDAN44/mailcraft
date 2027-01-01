//! `list_tasks`: the user's tasks, whatever the Tasks window shows of them.

use super::*;

/// The tasks an agent is given, by title, in the order given.
fn listed(s: &mut Session, args: serde_json::Value) -> Vec<String> {
    let tasks = s.agent_read("list_tasks", &args).unwrap();
    let (from, given) = (args["offset"].as_u64().unwrap_or(0), tasks["tasks"].as_array().unwrap().len() as u64);
    assert!(!tasks["nextOffset"].is_null() || tasks["total"] == from + given, "{tasks}");
    tasks["tasks"].as_array().unwrap().iter().map(|t| t["title"].as_str().unwrap().to_string()).collect()
}

/// Found reviewing #595: with the Tasks window on Completed, an agent was told there are no tasks
/// though several were open. The view, the task list shown alone and the order chosen are the
/// window's; `query` and `done` alone say which an agent gets, in one order.
#[test]
fn an_agent_gets_every_task_whatever_the_window_shows() {
    let mut s = sample_session("agents-tasks-view");
    for (title, due) in [("Zither strings", "2020-01-02"), ("Amp repair", "2099-01-02"), ("Mix notes", "")] {
        s.run("task.create", &json!({"title": title, "due": due, "account": "sample"})).unwrap();
    }
    let finished = s.run("task.create", &json!({"title": "Old invoice", "account": "sample"})).unwrap();
    s.run("task.complete", &json!({"uid": finished["uid"]})).unwrap();
    // One of them alone in a server's task list.
    let p = s.pim.get_mut("sample").unwrap();
    p.task_lists.push(mailcraft_model::pim::TaskList { id: "errands".into(), name: "Errands".into(), ..Default::default() });
    p.tasks.iter_mut().find(|t| t.task.title == "Amp repair").unwrap().list = "errands".into();

    let asked = [json!({}), json!({"done": true}), json!({"query": "amp"}), json!({"query": "invoice", "done": true})];
    let whole = asked.clone().map(|a| listed(&mut s, a));
    let (open, all) = (&whole[0], &whole[1]);
    assert!(["Zither strings", "Amp repair", "Mix notes"].iter().all(|t| open.iter().any(|o| o == t)), "{open:?}");
    assert!(!open.contains(&"Old invoice".to_string()) && all.contains(&"Old invoice".to_string()), "{open:?} {all:?}");
    assert_eq!((&whole[2][..], &whole[3][..]), (&["Amp repair".to_string()][..], &["Old invoice".to_string()][..]));

    let mut windows = Vec::new();
    for list in ["", "errands"] {
        windows.extend(crate::TasksView::CODES.map(|view| (list, view, "due")));
        windows.extend(crate::TasksOrder::ALL.map(|by| (list, "all", by.code())));
    }
    for (list, view, by) in windows {
        s.run("task.showList", &json!({"list": list})).unwrap();
        s.run("task.view", &json!({"view": view})).unwrap();
        s.run("task.arrange", &json!({"by": by})).unwrap();
        let window = s.run("task.list", &json!({})).unwrap();
        for (args, tasks) in asked.iter().zip(&whole) {
            assert_eq!(&listed(&mut s, args.clone()), tasks, "{list} {view} {by} {args}");
        }
        // Asking changed nothing of the window's, which still goes by its own view.
        assert_eq!(s.run("task.list", &json!({})).unwrap(), window, "{list} {view} {by}");
        assert_eq!((s.tasks_view_code(), s.prefs.tasks_order.code(), s.shown_task_list().unwrap_or("")), (view, by, list));
    }
    // Read a part at a time, the window arranged anew between two parts.
    let mut parts = Vec::new();
    for by in crate::TasksOrder::ALL.iter().cycle().take(all.len()) {
        s.run("task.arrange", &json!({"by": by.code()})).unwrap();
        parts.extend(listed(&mut s, json!({"done": true, "limit": 1, "offset": parts.len()})));
    }
    assert_eq!(&parts, all);
    // The last window: the one list alone, as the user has it.
    let shown: Vec<String> = s.tasks("").iter().map(|t| t.task.title.clone()).collect();
    assert_eq!(shown, ["Amp repair"]);
}
