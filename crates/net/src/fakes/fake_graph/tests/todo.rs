//! Microsoft To Do through Microsoft Graph (issue #476): which of its lists are task lists here,
//! and which is the default one.

use mailcraft_model::pim::{DavSync, Pim, StoredTask, Task};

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
    let sync = crate::graph_pim::sync(&c, &Pim::default(), 1_792_000_000, Zone::UTC).unwrap();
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
    let sync = crate::graph_pim::sync(&c, &Pim::default(), 1_792_000_000, Zone::UTC).unwrap();
    let reminder = |id: &str| sync.list_tasks.iter().find(|t| t.task.title == id).and_then(|t| t.task.reminder);
    let utc = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    assert_eq!(reminder("T1"), Some(utc("2026-10-20T16:00:00Z")), "09:00 in California, summer time");
    assert_eq!(reminder("T2"), Some(utc("2026-10-20T07:00:00Z")));
    assert_eq!(reminder("T3"), Some(utc("2026-10-20T09:00:00Z")));
    assert_eq!(reminder("T4"), Some(utc("2026-10-20T09:00:00Z")));
}

const DAY: i64 = 86_400;

fn day(s: &str) -> i64 {
    mailcraft_jmap::utc_date(&format!("{s}T00:00:00Z")).unwrap()
}

fn zones() -> Vec<Zone> {
    let named = ["Europe/Berlin", "America/New_York", "Pacific/Auckland", "Asia/Kolkata", "America/Los_Angeles", "Pacific/Honolulu"];
    named.iter().map(|z| Zone::named(z).unwrap()).chain([Zone::UTC]).collect()
}

fn todo_server() -> Server {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.task_lists.push(("TL".into(), "Tasks".into()));
    serve(d)
}

/// The tasks stored and read back, one sync, with nothing refused.
fn stored(server: &Server, tasks: Vec<StoredTask>, zone: Zone) -> DavSync {
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let sync = crate::graph_pim::sync(&c, &Pim { tasks, ..Default::default() }, 1_792_000_000, zone).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    sync
}

fn new(task: Task) -> Vec<StoredTask> {
    let task = Task { uid: "here".into(), title: "Water the plants".into(), modified: 1_792_000_000, ..task };
    vec![StoredTask { list: "TL".into(), task, dirty: true, ..Default::default() }]
}

/// The one task the server has, changed here.
fn change(sync: &DavSync, with: impl FnOnce(&mut Task)) -> Vec<StoredTask> {
    let [one] = sync.list_tasks.as_slice() else { panic!("one task: {:?}", sync.list_tasks) };
    let mut one = StoredTask { dirty: true, ..one.clone() };
    with(&mut one.task);
    vec![one]
}

/// Its start and due days, and its repeat, as they are on the server for the one task there.
fn only(sync: &DavSync) -> (Option<i64>, Option<i64>, Option<&str>) {
    let [one] = sync.list_tasks.as_slice() else { panic!("one task: {:?}", sync.list_tasks) };
    (one.task.start, one.task.due, one.task.rrule.as_deref())
}

/// A task's days are the same days in To Do as here, wherever the computer is, summer or winter:
/// there, midnight in its zone (issue #534).
#[test]
fn days_are_the_same_on_both_sides() {
    for zone in zones() {
        for (start, due) in [("2026-01-14", "2026-01-15"), ("2026-07-14", "2026-07-15"), ("2026-10-25", "2026-10-25")] {
            let (start, due) = (day(start), day(due));
            let server = todo_server();
            let sync = stored(&server, new(Task { start: Some(start), due: Some(due), ..Default::default() }), zone);
            assert_eq!(only(&sync), (Some(start), Some(due), None), "{zone:?}");
            let there = server.data.lock().unwrap().tasks[0]["dueDateTime"]["dateTime"].as_str().and_then(mailcraft_jmap::utc_date);
            assert_eq!(there, Some(zone.to_utc(due)), "{zone:?}");
        }
    }
}

/// A day set elsewhere is read as that day: midnight in the computer's zone, midnight in UTC (as
/// To Do writes a repeating task's), or midnight in someone else's zone.
#[test]
fn days_set_elsewhere_are_read_as_those_days() {
    let the_20th = day("2026-01-20");
    for (here, at) in [
        ("Pacific/Auckland", "2026-01-19T11:00:00"),
        ("Pacific/Auckland", "2026-01-20T00:00:00"),
        ("Pacific/Kiritimati", "2026-01-19T10:00:00"),
        ("Pacific/Kiritimati", "2026-01-20T00:00:00"),
        ("America/Los_Angeles", "2026-01-20T08:00:00"),
        ("America/Los_Angeles", "2026-01-20T00:00:00"),
        ("Pacific/Pago_Pago", "2026-01-20T11:00:00"),
        ("Europe/Berlin", "2026-01-20T05:00:00"),
        ("America/New_York", "2026-01-19T23:00:00"),
        ("America/New_York", "2026-01-19T18:30:00"),
        ("UTC", "2026-01-19T23:00:00"),
        // Set in New Zealand in its summer, and in Honolulu. Set 11 hours behind UTC, on the 19th,
        // it's the same moment as New Zealand's 20th: read as that, but there (`docs/gaps.md`).
        ("Pacific/Niue", "2026-01-20T11:00:00"),
        ("UTC", "2026-01-19T11:00:00"),
        ("Europe/Berlin", "2026-01-19T11:00:00"),
        ("America/Los_Angeles", "2026-01-19T11:00:00"),
        ("Europe/Berlin", "2026-01-20T10:00:00"),
    ] {
        let server = todo_server();
        let date = json!({"dateTime": format!("{at}.0000000"), "timeZone": "UTC"});
        server.data.lock().unwrap().tasks.push(json!({
            "id": "T1", "list": "TL", "title": "x", "status": "notStarted", "importance": "normal", "startDateTime": date, "dueDateTime": date,
        }));
        let sync = stored(&server, Vec::new(), Zone::named(here).unwrap());
        assert_eq!(only(&sync), (Some(the_20th), Some(the_20th), None), "{at} read in {here}");
    }
}

/// A task made on one computer is due the same day on another, in another zone.
#[test]
fn a_day_is_the_same_on_a_computer_elsewhere() {
    for due in ["2026-01-20", "2026-07-20"].map(day) {
        for made in zones() {
            let server = todo_server();
            stored(&server, new(Task { due: Some(due), ..Default::default() }), made);
            for read in zones() {
                assert_eq!(only(&stored(&server, Vec::new(), read)), (None, Some(due), None), "made in {made:?}, read in {read:?}");
            }
        }
    }
}

/// A new repeating task is due on the day it's given, wherever the computer is; its start day is
/// its due day, as To Do counts the repeat from the start and moved the due day on by the days
/// between.
#[test]
fn a_repeating_task_keeps_its_day() {
    let wednesday = day("2026-10-21");
    for zone in zones() {
        for rule in ["FREQ=DAILY", "FREQ=DAILY;INTERVAL=2", "FREQ=WEEKLY", "FREQ=WEEKLY;BYDAY=WE,FR", "FREQ=MONTHLY", "FREQ=DAILY;COUNT=3"] {
            for start in [None, Some(wednesday), Some(wednesday - 5 * DAY)] {
                let server = todo_server();
                let sync = stored(&server, new(Task { start, due: Some(wednesday), rrule: Some(rule.into()), ..Default::default() }), zone);
                assert_eq!(only(&sync), (start.map(|_| wednesday), Some(wednesday), Some(rule)), "{zone:?}");
            }
        }
        // With no day, it's from the day it was made on where the computer is.
        let server = todo_server();
        let sync = stored(&server, new(Task { rrule: Some("FREQ=DAILY".into()), ..Default::default() }), zone);
        assert_eq!(only(&sync).1, Some(zone.local(1_792_000_000).div_euclid(DAY) * DAY), "{zone:?}");
    }
}

/// A repeating task changed here stays one task there: To Do makes a second one when a due day
/// is sent to a repeating task, and every change sent it.
#[test]
fn a_repeating_task_changed_stays_one() {
    // A Wednesday, and the Friday of the week after.
    let (first, next) = (day("2026-10-21"), day("2026-10-30"));
    for zone in zones() {
        let server = todo_server();
        let new = new(Task { due: Some(first), rrule: Some("FREQ=WEEKLY".into()), ..Default::default() });
        let mut sync = stored(&server, new, zone);
        sync = stored(&server, change(&sync, |t| t.title = "Water the ferns".into()), zone);
        assert_eq!(only(&sync), (None, Some(first), Some("FREQ=WEEKLY")), "renamed, {zone:?}");
        assert_eq!(sync.list_tasks[0].task.title, "Water the ferns");
        sync = stored(&server, change(&sync, |t| t.due = Some(next)), zone);
        assert_eq!(only(&sync), (None, Some(next), Some("FREQ=WEEKLY")), "moved on, {zone:?}");
        sync = stored(&server, change(&sync, |t| t.due = Some(first)), zone);
        assert_eq!(only(&sync), (None, Some(first), Some("FREQ=WEEKLY")), "moved back, {zone:?}");
        sync = stored(&server, change(&sync, |t| t.rrule = Some("FREQ=DAILY;INTERVAL=3".into())), zone);
        assert_eq!(only(&sync), (None, Some(first), Some("FREQ=DAILY;INTERVAL=3")), "another repeat, {zone:?}");
        sync = stored(&server, change(&sync, |t| t.rrule = None), zone);
        assert_eq!(only(&sync), (None, Some(first), None), "no longer repeating, {zone:?}");
        sync = stored(&server, change(&sync, |t| t.rrule = Some("FREQ=DAILY".into())), zone);
        assert_eq!(only(&sync), (None, Some(first), Some("FREQ=DAILY")), "repeating again, {zone:?}");
    }
}

/// A repeating task that starts before it's due, as Outlook makes one, keeps both days when
/// something else of it changes here.
#[test]
fn a_repeating_tasks_days_arent_sent_unchanged() {
    let server = todo_server();
    let at = |t: &str| json!({"dateTime": format!("{t}T00:00:00.0000000"), "timeZone": "UTC"});
    let range = json!({"type": "noEnd", "startDate": "2026-10-19", "endDate": "0001-01-01", "recurrenceTimeZone": "UTC", "numberOfOccurrences": 0});
    let pattern =
        json!({"type": "weekly", "interval": 1, "month": 0, "dayOfMonth": 0, "daysOfWeek": ["monday"], "firstDayOfWeek": "sunday", "index": "first"});
    server.data.lock().unwrap().tasks.push(json!({
        "id": "T1", "list": "TL", "title": "x", "status": "notStarted", "importance": "normal",
        "startDateTime": at("2026-10-19"), "dueDateTime": at("2026-10-21"), "recurrence": {"pattern": pattern, "range": range},
    }));
    let before = server.data.lock().unwrap().tasks[0].clone();
    let sync = stored(&server, Vec::new(), Zone::UTC);
    let sync = stored(&server, change(&sync, |t| t.title = "y".into()), Zone::UTC);
    assert_eq!(only(&sync), (Some(day("2026-10-19")), Some(day("2026-10-21")), Some("FREQ=WEEKLY;BYDAY=MO")));
    let after = server.data.lock().unwrap().tasks[0].clone();
    for kept in ["startDateTime", "dueDateTime", "recurrence"] {
        assert_eq!(after[kept], before[kept], "{kept}");
    }
    assert_eq!(after["title"], "y");
}

/// A start day alone goes with the due day To Do gives it, the same; cleared days are cleared.
#[test]
fn a_start_day_alone_is_the_due_day_too() {
    let (a, b) = (day("2026-10-21"), day("2026-10-23"));
    for zone in zones() {
        let server = todo_server();
        let mut sync = stored(&server, new(Task { start: Some(a), ..Default::default() }), zone);
        assert_eq!(only(&sync), (Some(a), Some(a), None));
        sync = stored(&server, change(&sync, |t| t.due = Some(b)), zone);
        assert_eq!(only(&sync), (Some(a), Some(b), None));
        sync = stored(&server, change(&sync, |t| t.due = None), zone);
        assert_eq!(only(&sync), (Some(a), Some(a), None));
        sync = stored(&server, change(&sync, |t| t.start = None), zone);
        assert_eq!(only(&sync), (None, Some(a), None));
        sync = stored(&server, change(&sync, |t| t.due = None), zone);
        assert_eq!(only(&sync), (None, None, None));
    }
}

/// "Every week" and "every month" go with the task to its new day, though To Do has them as "on
/// Wednesday" and "on the 21st"; a repeat on days of its own keeps them, the task on the next.
/// With its day taken off, a repeating task stays on the one it had.
#[test]
fn a_repeat_goes_with_the_task_to_its_new_day() {
    for (rule, read, from, to, lands) in [
        ("FREQ=WEEKLY", "FREQ=WEEKLY", "2026-10-21", "2026-10-23", "2026-10-23"),
        ("FREQ=WEEKLY;BYDAY=WE;INTERVAL=2", "FREQ=WEEKLY;INTERVAL=2", "2026-10-21", "2026-10-23", "2026-10-23"),
        ("FREQ=MONTHLY;BYMONTHDAY=21", "FREQ=MONTHLY", "2026-10-21", "2026-10-23", "2026-10-23"),
        ("FREQ=WEEKLY;BYDAY=MO,WE", "FREQ=WEEKLY;BYDAY=MO,WE", "2026-10-21", "2026-10-23", "2026-10-26"),
    ] {
        let server = todo_server();
        let zone = Zone::named("America/New_York").unwrap();
        let sync = stored(&server, new(Task { due: Some(day(from)), rrule: Some(rule.into()), ..Default::default() }), zone);
        assert_eq!(only(&sync), (None, Some(day(from)), Some(read)));
        let sync = stored(&server, change(&sync, |t| t.due = Some(day(to))), zone);
        assert_eq!(only(&sync), (None, Some(day(lands)), Some(read)), "{rule}");
        let sync = stored(&server, change(&sync, |t| t.due = None), zone);
        assert_eq!(only(&sync), (None, Some(day(lands)), Some(read)), "{rule}, no day");
    }
    // Every month on the 31st, the last day of a shorter one: on to the next, then to the 5th,
    // every month from there, as the engine has it once moved.
    let server = todo_server();
    let sync = stored(&server, new(Task { due: Some(day("2026-10-31")), rrule: Some("FREQ=MONTHLY".into()), ..Default::default() }), Zone::UTC);
    let last = "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1";
    assert_eq!(only(&sync), (None, Some(day("2026-10-31")), Some(last)));
    let sync = stored(&server, change(&sync, |t| t.due = Some(day("2026-11-30"))), Zone::UTC);
    assert_eq!(only(&sync), (None, Some(day("2026-11-30")), Some(last)));
    let sync = stored(&server, change(&sync, |t| (t.due, t.rrule) = (Some(day("2026-12-05")), Some("FREQ=MONTHLY".into()))), Zone::UTC);
    assert_eq!(only(&sync), (None, Some(day("2026-12-05")), Some("FREQ=MONTHLY")));
}

/// A repeating task done here is sent as its done copy and the task on its next day: those two
/// there, and no third.
#[test]
fn a_repeating_task_done_is_its_copy_and_the_next() {
    let (first, next) = (day("2026-10-21"), day("2026-10-28"));
    for zone in zones() {
        let server = todo_server();
        let sync = stored(&server, new(Task { due: Some(first), rrule: Some("FREQ=WEEKLY".into()), ..Default::default() }), zone);
        let mut tasks = change(&sync, |t| t.due = Some(next));
        let mut done = Task { uid: "done".into(), due: Some(first), ..Default::default() };
        done.set_done(true, 1_792_000_000);
        tasks.push(StoredTask { list: "TL".into(), task: done, dirty: true, ..Default::default() });
        let sync = stored(&server, tasks, zone);
        let mut there: Vec<_> = sync.list_tasks.iter().map(|t| (t.task.due, t.task.is_done(), t.task.rrule.is_some())).collect();
        there.sort_unstable();
        assert_eq!(there, [(Some(first), true, false), (Some(next), false, true)], "{zone:?}");
    }
}

/// A repeat that fails to go after its task's day goes with the next sync, the same as if it
/// hadn't failed: one just given to a task, and that of a task moved.
#[test]
fn a_repeat_that_failed_goes_next_time() {
    let last = "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1";
    for (had, given, lands, read) in [
        (Some("FREQ=MONTHLY"), "FREQ=MONTHLY", "2026-12-05", "FREQ=MONTHLY"),
        (None, "FREQ=MONTHLY;BYMONTHDAY=21", "2026-12-21", "FREQ=MONTHLY"),
        (None, last, "2026-12-31", last),
    ] {
        let server = todo_server();
        let sync = stored(&server, new(Task { due: Some(day("2026-10-31")), rrule: had.map(Into::into), ..Default::default() }), Zone::UTC);
        let tasks = change(&sync, |t| (t.due, t.rrule) = (Some(day("2026-12-05")), Some(given.into())));
        server.data.lock().unwrap().todo_repeats_down = true;
        let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
        let sync = crate::graph_pim::sync(&c, &Pim { tasks: tasks.clone(), ..Default::default() }, 1_792_000_000, Zone::UTC).unwrap();
        assert!(sync.pushed_tasks.is_empty() && sync.errors.len() == 1, "{:?}", sync.errors);
        assert_eq!(only(&sync), (None, Some(day("2026-12-05")), None));
        server.data.lock().unwrap().todo_repeats_down = false;
        let sync = stored(&server, tasks, Zone::UTC);
        assert_eq!(only(&sync), (None, Some(day(lands)), Some(read)), "{given}");
    }
}

/// A task changed here and deleted in To Do, or moved to another list there (another item), gives
/// way to what's there, said once: its change was tried, and refused, at every sync.
#[test]
fn a_task_deleted_there_gives_way() {
    let server = todo_server();
    let sync = stored(&server, new(Task::default()), Zone::UTC);
    let tasks = change(&sync, |t| t.title = "Water the ferns".into());
    server.data.lock().unwrap().tasks.clear();
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let sync = crate::graph_pim::sync(&c, &Pim { tasks, ..Default::default() }, 1_792_000_000, Zone::UTC).unwrap();
    assert_eq!((sync.refused.as_slice(), sync.errors.len()), (["here".to_string()].as_slice(), 1), "{:?}", sync.errors);
    assert!(sync.pushed_tasks.is_empty() && sync.list_tasks.is_empty());
}

/// A weekly task from before 1970 is one all the same.
#[test]
fn a_weekly_task_from_before_1970() {
    let wednesday = day("1969-12-31");
    let sync = stored(&todo_server(), new(Task { due: Some(wednesday), rrule: Some("FREQ=WEEKLY".into()), ..Default::default() }), Zone::UTC);
    assert_eq!(only(&sync), (None, Some(wednesday), Some("FREQ=WEEKLY")));
}

/// A repeat given to a task that had none is that repeat, on its own days; one To Do can't keep is
/// refused before anything is sent.
#[test]
fn a_repeat_given_to_a_task_keeps_its_days() {
    let last = "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1";
    for (rule, lands, read) in [("FREQ=MONTHLY;BYMONTHDAY=21", "2026-12-21", "FREQ=MONTHLY"), (last, "2026-12-31", last)] {
        let server = todo_server();
        let sync = stored(&server, new(Task { due: Some(day("2026-12-05")), ..Default::default() }), Zone::UTC);
        let sync = stored(&server, change(&sync, |t| t.rrule = Some(rule.into())), Zone::UTC);
        assert_eq!(only(&sync), (None, Some(day(lands)), Some(read)), "{rule}");
    }
    let server = todo_server();
    let sync = stored(&server, new(Task { due: Some(day("2026-10-21")), ..Default::default() }), Zone::UTC);
    let tasks = change(&sync, |t| t.rrule = Some("FREQ=MONTHLY;BYMONTHDAY=1,15".into()));
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let sync = crate::graph_pim::sync(&c, &Pim { tasks, ..Default::default() }, 1_792_000_000, Zone::UTC).unwrap();
    assert!(sync.pushed_tasks.is_empty() && sync.errors.len() == 1, "{:?}", sync.errors);
    assert_eq!(only(&sync), (None, Some(day("2026-10-21")), None));
}
