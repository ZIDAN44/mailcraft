use super::*;

/// Issue #325: subtasks and a task's message, on a real CalDAV server, run by hand with
/// `MAILCRAFT_REAL_TASKS` as `real_caldav_tasks` is (Nextcloud, SOGo). A task with two subtasks
/// stored as Nextcloud's Tasks writes them (`RELATED-TO;RELTYPE=PARENT` and a bare `RELATED-TO`,
/// its `X-APPLE-SORT-ORDER`): listed under it here; the task and a subtask changed here, each
/// keeps on the server what MailCraft doesn't read, the subtask its parent. A task made from a
/// message links to it by its `URL` (`mid:`), which the server keeps and another MailCraft reads.
#[test]
#[ignore = "needs a real CalDAV server with task lists in MAILCRAFT_REAL_TASKS"]
fn real_caldav_subtasks() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_TASKS") else {
        eprintln!("MAILCRAFT_REAL_TASKS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_TASKS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let open = |tag: &str| {
        let mut app = App::open(tag, password);
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        (app, id)
    };
    let settle = |app: &mut App, id: &str, done: &dyn Fn(&mailcraft_engine::Session) -> bool| {
        for _ in 0..5 {
            app.sync_dav(id);
            if done(&app.s) {
                return;
            }
        }
        panic!("not after five syncs");
    };
    let clean = |s: &mailcraft_engine::Session| s.pim.values().flat_map(|p| &p.tasks).all(|t| !t.dirty);
    let (mut a, aid) = open("subtasks-a");
    a.sync_dav(&aid);
    if a.s.pim[&aid].task_lists.is_empty() {
        a.s.run("task.newList", &json!({"name": "Tasks", "account": aid})).unwrap();
        a.sync_dav(&aid);
    }
    let list = a.s.pim[&aid].default_task_list().map(|l| l.id.clone()).expect("a task list");
    let n = std::process::id();
    let (plan, flights, pack) = (format!("plan-{n}"), format!("flights-{n}"), format!("pack-{n}"));
    // As Nextcloud's Tasks writes a task and its subtasks.
    let todo = |uid: &str, summary: &str, related: Option<&str>| {
        let mut lines = vec![
            "BEGIN:VCALENDAR".to_string(),
            "VERSION:2.0".into(),
            "PRODID:-//Nextcloud Tasks v0.16.1".into(),
            "BEGIN:VTODO".into(),
            format!("UID:{uid}"),
            "CREATED:20261120T080000Z".into(),
            "LAST-MODIFIED:20261120T080000Z".into(),
            "DTSTAMP:20261120T080000Z".into(),
            format!("SUMMARY:{summary}"),
            "X-APPLE-SORT-ORDER:2".into(),
        ];
        lines.extend(related.map(str::to_string));
        lines.extend(["END:VTODO".into(), "END:VCALENDAR".into(), String::new()]);
        lines.join("\r\n")
    };
    let href = |uid: &str| format!("{}/{uid}.ics", list.trim_end_matches('/'));
    for (uid, body) in [
        (&plan, todo(&plan, "Plan the trip", None)),
        (&flights, todo(&flights, "Book flights", Some(&format!("RELATED-TO;RELTYPE=PARENT:{plan}")))),
        (&pack, todo(&pack, "Pack", Some(&format!("RELATED-TO:{plan}")))),
    ] {
        let put = http("PUT", &href(uid), &[("Authorization", &basic(&auth)), ("Content-Type", "text/calendar; charset=utf-8")], body.as_bytes());
        assert!((200..300).contains(&put.status), "PUT {uid} {}: {}", put.status, put.text());
    }
    settle(&mut a, &aid, &|s| s.find_task(&flights).is_some() && s.find_task(&pack).is_some());
    for uid in [&flights, &pack] {
        assert_eq!(a.s.find_task(uid).unwrap().task.parent().as_deref(), Some(plan.as_str()), "{uid}");
    }
    // Listed under it (with no due day, under No date), which says none of the two is done.
    let lines = a.s.run("task.lines", &json!({})).unwrap();
    let rows: Vec<(String, u64)> = lines["lines"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|l| l["uid"].is_string())
        .map(|l| (l["uid"].as_str().unwrap().to_string(), l["depth"].as_u64().unwrap()))
        .collect();
    let at = rows.iter().position(|(u, _)| *u == plan).expect("the task listed");
    assert_eq!(rows[at..at + 3], [(plan.clone(), 0), (flights.clone(), 1), (pack.clone(), 1)], "{lines}");
    let parent_line = lines["lines"].as_array().unwrap().iter().find(|l| l["uid"] == plan.as_str()).unwrap();
    assert_eq!(parent_line["subtasks"], json!({"done": 0, "of": 2}));

    // The task renamed, a subtask done and given a due day, here: on the server, each as it was
    // besides, the subtask with its parent.
    a.s.run("task.update", &json!({"uid": plan, "title": "Plan the trip to Lisbon"})).unwrap();
    a.s.run("task.update", &json!({"uid": flights, "due": "2027-04-01"})).unwrap();
    a.s.run("task.complete", &json!({"uid": flights})).unwrap();
    settle(&mut a, &aid, &clean);
    let stored = |uid: &str| http("GET", &href(uid), &[("Authorization", &basic(&auth))], b"").text().replace("\r\n ", "").replace("\n ", "");
    let f = stored(&flights);
    eprintln!("the subtask as stored: {f}");
    assert!(f.contains(&format!("RELATED-TO;RELTYPE=PARENT:{plan}")), "its parent: {f}");
    assert!(f.contains("STATUS:COMPLETED") && f.contains("20270401") && f.contains("X-APPLE-SORT-ORDER:2"), "{f}");
    let pl = stored(&plan);
    assert!(pl.contains("Plan the trip to Lisbon") && pl.contains("X-APPLE-SORT-ORDER:2") && !pl.contains("RELATED-TO"), "{pl}");
    assert!(stored(&pack).contains(&format!("RELATED-TO:{plan}")), "unchanged");

    // A task made from a message: its link kept on the server, read by another MailCraft.
    let mid = format!("<subtasks-{n}@mail.example>");
    let made = a.s.run("task.create", &json!({"title": "Answer Sam", "message": mid, "account": aid})).unwrap()["uid"].as_str().unwrap().to_string();
    settle(&mut a, &aid, &clean);
    let made_href = a.s.pim[&aid].tasks.iter().find(|t| t.task.uid == made).map(|t| t.href.clone()).unwrap();
    let m = http("GET", &made_href, &[("Authorization", &basic(&auth))], b"").text().replace("\r\n ", "").replace("\n ", "");
    eprintln!("the task made from a message, as stored: {m}");
    assert!(m.contains(&format!("URL:mid:subtasks-{n}@mail.example")), "{m}");
    let (mut b, bid) = open("subtasks-b");
    settle(&mut b, &bid, &|s| s.find_task(&made).is_some() && s.find_task(&flights).is_some());
    assert_eq!(b.s.find_task(&made).unwrap().task.message_id(), Some(format!("subtasks-{n}@mail.example")));
    assert_eq!(b.s.find_task(&flights).unwrap().task.parent().as_deref(), Some(plan.as_str()));

    for uid in [&plan, &flights, &pack, &made] {
        a.s.run("task.delete", &json!({"uid": uid})).unwrap();
    }
    settle(&mut a, &aid, &|s| s.pim.values().all(|p| p.deleted.is_empty()));
}
