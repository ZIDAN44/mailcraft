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

/// A reminder set in another app comes in the zone it was set in, as To Do's requests ask for no
/// zone: it goes off at that moment, not as many hours away as the zone is from UTC. One in UTC,
/// or in a zone not known, is read as UTC.
#[test]
fn a_reminder_is_read_in_its_own_zone() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.task_lists.push(("TL".into(), "Tasks".into()));
    for (id, zone) in [("T1", "Pacific Standard Time"), ("T2", "Europe/Berlin"), ("T3", "UTC"), ("T4", "Nowhere Standard Time")] {
        d.tasks.push(json!({
            "id": id, "list": "TL", "title": id, "status": "notStarted", "importance": "normal",
            "isReminderOn": true, "reminderDateTime": {"dateTime": "2026-10-20T09:00:00.0000000", "timeZone": zone},
        }));
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let sync = crate::graph_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let reminder = |id: &str| sync.list_tasks.iter().find(|t| t.task.title == id).and_then(|t| t.task.reminder);
    let utc = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    assert_eq!(reminder("T1"), Some(utc("2026-10-20T16:00:00Z")), "09:00 in California, summer time");
    assert_eq!(reminder("T2"), Some(utc("2026-10-20T07:00:00Z")));
    assert_eq!(reminder("T3"), Some(utc("2026-10-20T09:00:00Z")));
    assert_eq!(reminder("T4"), Some(utc("2026-10-20T09:00:00Z")));
}

/// Microsoft To Do keeps a flagged email's reminder on the flaggedEmails todoTask. That reminder
/// goes back into the Graph message's flags, and MailCraft's reminder change reaches the task.
#[test]
fn a_flagged_email_reminder_syncs_both_ways() {
    use mailcraft_store::Store;

    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"));
    let message = d.deliver(&inbox, &mail("Call Ben", "flag-reminder"), false, "2026-11-18T09:00:00Z");
    d.messages[0].flagged = true;
    d.messages[0].due = Some("2026-11-20T00:00:00.0000000".into());
    d.task_lists.push(("TL-F".into(), "Flagged email".into()));
    d.well_known_lists.push(("TL-F".into(), "flaggedEmails".into()));
    d.tasks.push(json!({
        "id": "TF1", "list": "TL-F", "title": "Call Ben", "status": "notStarted", "importance": "normal",
        "isReminderOn": true,
        "reminderDateTime": {"dateTime": "2026-11-20T09:00:00.0000000", "timeZone": "UTC"},
        "linkedResources": [{"externalId": message, "applicationName": "Microsoft Outlook"}],
    }));
    let server = serve(d);
    let store = Store::open(crate::data_files::scratch::scratch("graph-todo-flag-reminder")).unwrap();
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let mut st = crate::jmap::State::default();
    crate::graph::list_folders(&c, &mut st, "a1").unwrap();
    crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    let kept = store.load_folder("a1", "INBOX").unwrap();
    assert_eq!(kept.messages[0].subject, "Call Ben", "the reminder overlay keeps the complete message listing");
    let key = kept.messages[0].key.clone();
    let utc = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let got = store.load_folder("a1", "INBOX").unwrap().messages[0].flags.reminder;
    assert_eq!(got, Some(utc("2026-11-20T09:00:00Z")), "calls: {:?}", server.data.lock().unwrap().calls);
    assert_eq!(
        store.load_folder("a1", "INBOX").unwrap().messages[0].flags.follow_up_due,
        Some(mailcraft_model::dates::days_from_civil(2026, 11, 20)),
        "the reminder overlay keeps the flagged message's due day"
    );

    {
        let mut data = server.data.lock().unwrap();
        let task = data.tasks.iter_mut().find(|task| task["id"] == "TF1").unwrap();
        task["reminderDateTime"] = json!({"dateTime": "2026-11-20T11:00:00.0000000", "timeZone": "UTC"});
    }
    crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    assert_eq!(
        store.load_folder("a1", "INBOX").unwrap().messages[0].flags.reminder,
        Some(utc("2026-11-20T11:00:00Z")),
        "a To Do-only reminder change is read with the next folder sync"
    );
    {
        let mut data = server.data.lock().unwrap();
        data.tasks.iter_mut().find(|task| task["id"] == "TF1").unwrap()["isReminderOn"] = json!(false);
    }
    crate::graph::sync_folder(&c, &mut st, &store, "a1", "INBOX", &crate::sync::SyncOptions::default()).unwrap();
    assert_eq!(
        store.load_folder("a1", "INBOX").unwrap().messages[0].flags.reminder,
        None,
        "a reminder cleared in To Do is cleared on the flagged message"
    );

    let at = utc("2026-11-25T10:30:00Z");
    crate::graph::apply_remote(&c, &st, &mailcraft_model::Op::SetReminder { keys: vec![key.clone()], at: Some(at) }).unwrap();
    let data = server.data.lock().unwrap();
    let task = data.tasks.iter().find(|task| task["id"] == "TF1").unwrap();
    assert_eq!(task["isReminderOn"], true);
    assert_eq!(task["reminderDateTime"]["dateTime"], "2026-11-25T10:30:00");
    assert_eq!(task["reminderDateTime"]["timeZone"], "UTC");
    drop(data);

    crate::graph::apply_remote(&c, &st, &mailcraft_model::Op::SetReminder { keys: vec![key], at: None }).unwrap();
    let data = server.data.lock().unwrap();
    let task = data.tasks.iter().find(|task| task["id"] == "TF1").unwrap();
    assert_eq!(task["isReminderOn"], false);
    assert!(task["reminderDateTime"].is_null());
}
