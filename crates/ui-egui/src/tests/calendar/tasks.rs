//! Tasks: the module (Ctrl+4), a task made from its form and picked, marked done from the
//! ribbon, a due one drawn in the calendar on its day (and opened from there as a task), and the
//! list mirrored right to left.

use super::*;

#[test]
fn tasks_are_made_listed_and_shown_in_the_calendar() {
    let (mut a, _) = app("tasks-ui");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    // Ctrl+4, as Outlook's key for Tasks.
    frame(&ctx, &mut a, vec![key(Key::Num4, Modifiers::COMMAND)]);
    assert_eq!(a.session.module, mailcraft_engine::Module::Tasks);
    let size = egui::vec2(1280.0, 800.0);
    let texts = drawn_text(&ctx, &mut a, size);
    for title in ["Send the grading notes to the client", "Renew the font licences", "Return the camera kit"] {
        assert!(texts.iter().any(|d| d.text == title), "{title} listed: {texts:?}");
    }
    // A new task from its form, with no due day: made, and picked.
    let mut d = Dialog::new_task(&a.session, None);
    if let Dialog::Task(f) = &mut d {
        f.title = "Pack the lenses".into();
        f.priority = mailcraft_engine::model::pim::TaskPriority::High;
    }
    a.ui.dialog = Some(d.clone());
    frame(&ctx, &mut a, vec![]);
    if let Dialog::Task(f) = &d {
        a.act(crate::Action::Submit("task.create", f.params()));
    }
    assert!(a.ui.dialog.is_none(), "saved");
    let uid = a.ui.task.clone().expect("the new task is picked");
    let t = a.session.find_task(&uid).unwrap().task;
    assert_eq!((t.title.as_str(), t.due, t.priority), ("Pack the lenses", None, mailcraft_engine::model::pim::TaskPriority::High));
    // A form without a title says why, and stays.
    a.ui.dialog = Some(Dialog::new_task(&a.session, None));
    a.act(crate::Action::Submit("task.create", json!({"title": " "})));
    assert!(matches!(&a.ui.dialog, Some(Dialog::Task(f)) if f.error.is_some()));
    a.ui.dialog = None;
    // Marked done, as the ribbon's Mark complete does; then it's last in the list.
    a.act(crate::Action::Run("task.complete", json!({"uid": uid, "done": true})));
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.find_task(&uid).unwrap().task.is_done());
    assert!(a.session.tasks("").iter().rev().take(2).any(|t| t.task.uid == uid));
    // The calendar's day: the task due today drawn on it, opened as a task.
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "day"}));
    a.run("calendar.goto", json!({"date": "today"}));
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_text(&ctx, &mut a, size);
    assert!(texts.iter().any(|d| d.text == "Send the grading notes to the client"), "the task's chip: {texts:?}");
    let today = a.session.local_midnight(mailcraft_engine::model::dates::today(&a.session.clock));
    let item = a.session.task_items(today, today + 86_400).into_iter().next().unwrap();
    let d = Dialog::open_task(&a.session, &item.uid);
    assert!(matches!(&d, Some(Dialog::Task(f)) if f.title == "Send the grading notes to the client" && f.uid.is_some()));
    for mode in ["week", "month"] {
        a.run("calendar.view", json!({"mode": mode}));
        frame(&ctx, &mut a, vec![]);
    }
}

/// In Arabic the task list is mirrored: a task's due day is left of its title, and the Due date
/// heading left of the subject's; in English the other way round.
#[test]
fn the_task_list_is_mirrored() {
    for (lang, subject, due) in [("ar", "الموضوع", "تاريخ الاستحقاق"), ("en", "Task subject", "Due date")] {
        let (mut a, _) = app(&format!("tasks-rtl-{lang}"));
        a.ui.language = lang.into();
        let ctx = egui::Context::default();
        a.run("view.module", json!({"name": "tasks"}));
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let at =
            |name: &str| texts.iter().find(|d| d.text.starts_with(name)).map(|d| d.ink).unwrap_or_else(|| panic!("{lang}: no {name:?} in {texts:?}"));
        let rtl = lang == "ar";
        assert_eq!(at(due).center().x < at(subject).center().x, rtl, "{lang}: the headings");
        // On its row: the title on its first line, the due day centred on the row.
        let title = at("Book the sound stage");
        let date = texts
            .iter()
            .filter(|d| !d.text.is_empty() && d.text != "Book the sound stage" && (d.ink.center().y - title.center().y).abs() < 12.0)
            .map(|d| d.ink)
            .next()
            .unwrap_or_else(|| panic!("{lang}: nothing beside the task in {texts:?}"));
        assert_eq!(date.center().x < title.center().x, rtl, "{lang}: the due day's side");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// A day as the task list, the To-Do Bar and the Reminders window name it: Today, Tomorrow,
/// Yesterday from the viewer's own today, whatever their time zone; else the day this year
/// (`Mon Oct 26`, `Mon 26 Oct` with the day first) or the whole date in another year, as the
/// Dates option writes it.
#[test]
fn days_are_named_from_the_viewers_today_as_the_dates_option_writes_them() {
    use mailcraft_engine::model::dates::{Clock, DateOrder, DateStyle, days_from_civil, zone::Zone};
    let name = |clock: Clock, (y, m, d): (i64, u32, u32)| {
        let s = Session::open(None, clock);
        crate::panes::tasks::relative_day(days_from_civil(y, m, d), &s)
    };
    let styled = |order| Clock::new(NOW, 0).styled(DateStyle { order, ..DateStyle::default() });
    // NOW is Wednesday 2026-10-14 12:00 UTC.
    let utc = Clock::new(NOW, 0);
    assert_eq!(name(utc, (2026, 10, 14)), "Today");
    assert_eq!(name(utc, (2026, 10, 15)), "Tomorrow");
    // Overdue: yesterday, earlier this year, a year before.
    assert_eq!(name(utc, (2026, 10, 13)), "Yesterday");
    assert_eq!(name(utc, (2026, 1, 5)), "Mon Jan 5");
    assert_eq!(name(utc, (2025, 10, 27)), "Mon 2025-10-27");
    assert_eq!(name(utc, (2026, 10, 26)), "Mon Oct 26");
    // As the Dates option writes them.
    let dmy = styled(DateOrder::DayMonthYear);
    assert_eq!(name(dmy, (2026, 10, 26)), "Mon 26 Oct");
    assert_eq!(name(dmy, (2025, 10, 27)), "Mon 27/10/2025");
    assert_eq!(name(styled(DateOrder::MonthDayYear), (2027, 3, 1)), "Mon 03/01/2027");
    assert_eq!(name(styled(DateOrder::DayMonthYearDots), (2026, 10, 16)), "Fri 16 Oct");
    // Far east of UTC it's already Thursday the 15th; far west, still Tuesday the 13th.
    let east = Clock::new(NOW, 14 * 3600);
    assert_eq!((name(east, (2026, 10, 14)), name(east, (2026, 10, 15))), ("Yesterday".into(), "Today".into()));
    let west = Clock::new(NOW, -13 * 3600);
    assert_eq!((name(west, (2026, 10, 13)), name(west, (2026, 10, 14))), ("Today".into(), "Tomorrow".into()));
    // In a named zone, at 23:30 on New Year's Eve in New York it's still 2026 there.
    let ny = Zone::named("America/New_York");
    let eve = days_from_civil(2027, 1, 1) * 86_400 + 4 * 3600 + 1800;
    let ny = Clock::new(eve, -5 * 3600).in_zone(ny);
    assert_eq!(name(ny, (2026, 12, 31)), "Today");
    assert_eq!(name(ny, (2027, 1, 5)), "Tue 2027-01-05");
    assert_eq!(name(ny, (2026, 12, 20)), "Sun Dec 20");
    // An hour later in Lisbon (UTC), it's 2027.
    let lisbon = Clock::new(eve + 3600, 0);
    assert_eq!((name(lisbon, (2027, 1, 5)), name(lisbon, (2026, 12, 20))), ("Tue Jan 5".into(), "Sun 2026-12-20".into()));
    // An all-day event, as the To-Do Bar's appointments are: its start is the local midnight of
    // its day, and the bar names the day that midnight falls on.
    let s = Session::open(None, ny);
    let day = days_from_civil(2027, 1, 1);
    assert_eq!(crate::panes::tasks::relative_day(s.clock.local_day(s.local_midnight(day)), &s), "Tomorrow");
    // A task's due day is kept as UTC midnight: the same day, whatever the zone.
    let task = mailcraft_engine::model::pim::Task { due: Some(day * 86_400), ..Default::default() };
    assert_eq!(task.due_day().map(|d| crate::panes::tasks::relative_day(d, &s)), Some("Tomorrow".into()));
    // Days from a damaged file, far off either way: a name all the same.
    for far in [i64::MIN, i64::MAX, i64::MIN / 86_400, i64::MAX / 86_400] {
        assert!(!crate::panes::tasks::relative_day(far, &s).is_empty());
    }
}

/// Issue #162: the task form's days are shown and typed in the order File › Options › Dates
/// writes dates in, each with the month to pick a day from beside it, as the event form's;
/// `YYYY-MM-DD` is still read, and the task is given the same days either way.
#[test]
fn a_tasks_days_are_written_as_options_says_and_picked() {
    let (mut a, _) = app("task-days");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    a.run("view.dateFormat", json!({"order": "dmy."}));
    let due = mailcraft_engine::model::dates::days_from_civil(2026, 11, 18);
    a.ui.dialog = Some(Dialog::new_task(&a.session, Some(due * 86_400)));
    drawn_text(&ctx, &mut a, size);
    drawn_text(&ctx, &mut a, size);
    let drawn = drawn_text(&ctx, &mut a, size);
    let strings: Vec<&str> = drawn.iter().map(|d| d.text.as_str()).collect();
    assert!(strings.contains(&"18.11.2026") && !strings.contains(&"2026-11-18"), "{strings:?}");
    let pickers = named(&ctx, &mut a, size).iter().filter(|n| n.name() == Some("Pick a date")).count();
    assert_eq!(pickers, 2, "Start date and Due date");

    // Typed as Options writes it, into the empty Start date.
    let start = drawn.iter().find(|d| d.text == "None" && d.seen()).map(|d| d.rect.center()).expect("the empty Start date");
    click(&ctx, &mut a, start);
    frame(&ctx, &mut a, vec![Event::Text("20.11.2026".into())]);
    let Some(Dialog::Task(f)) = &a.ui.dialog else { panic!("the form") };
    assert_eq!(f.start, "2026-11-20");
    // And as MailCraft's own, into Due date.
    let due_box = drawn.iter().find(|d| d.text == "18.11.2026" && d.seen()).map(|d| d.rect.center()).unwrap();
    click(&ctx, &mut a, due_box);
    frame(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![Event::Text("2026-12-01".into())]);
    let Some(Dialog::Task(f)) = &a.ui.dialog else { panic!("the form") };
    assert_eq!((f.start.as_str(), f.due.as_str()), ("2026-11-20", "2026-12-01"));
    let p = f.params();
    assert_eq!((p["start"].as_str(), p["due"].as_str()), (Some("2026-11-20"), Some("2026-12-01")));
    // Something that isn't a day is kept as typed, and refused on saving as before.
    frame(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![Event::Text("31.02.2026".into())]);
    let Some(Dialog::Task(f)) = &a.ui.dialog else { panic!("the form") };
    assert_eq!(f.due, "31.02.2026");
}

/// Issue #201: a CalDAV server's task lists in the side pane (every task, or one list's alone),
/// a task's list under its title, the form's Task list where the account has several, and a
/// task in a list the user may only read shown as such, not saved.
#[test]
fn caldav_task_lists_are_shown_and_picked() {
    use mailcraft_engine::model::pim::{DavSync, StoredTask, Task, TaskList};
    let (mut a, _) = app("task-lists-ui");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("account.add", json!({"email": "zoe@example.org", "username": "zoe", "password": "pw", "dav": "https://dav.example.org/"}));
    let id = a.session.accounts.iter().find(|x| x.config.is_calendar_only()).map(|x| x.config.id.clone()).expect("the account");
    let (cal, tasks, team) =
        ("https://dav.example.org/cal/zoe/personal/", "https://dav.example.org/cal/zoe/tasks/", "https://dav.example.org/cal/ana/team/");
    let list = |id: &str, name: &str, tasks_only: bool, read_only: bool| TaskList {
        id: id.into(),
        name: name.into(),
        tasks_only,
        read_only,
        ..Default::default()
    };
    let task = |uid: &str, title: &str, list: &str| StoredTask {
        task: Task { uid: uid.into(), title: title.into(), ..Default::default() },
        list: list.into(),
        href: format!("{list}{uid}.ics"),
        etag: "\"1\"".into(),
        dirty: false,
        partial: false,
    };
    let sync = DavSync {
        caldav_home: Some("https://dav.example.org/cal/zoe/".into()),
        task_lists: Some(vec![list(cal, "Personal", false, false), list(tasks, "Errands", true, false), list(team, "Team", true, true)]),
        list_tasks: vec![task("t1", "Buy milk", tasks), task("t3", "Their task", team)],
        synced_task_lists: vec![cal.into(), tasks.into(), team.into()],
        checked: a.session.clock.now,
        ..Default::default()
    };
    a.session.apply(mailcraft_engine::model::Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    a.run("view.tasks", json!({}));
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    drawn_text(&ctx, &mut a, size);
    let drawn = drawn_text(&ctx, &mut a, size);
    let seen = |d: &Vec<Drawn>, s: &str| d.iter().any(|x| x.text == s && x.seen());
    for s in ["Task lists", "All task lists", "Personal", "Errands", "Team", "Buy milk", "Their task", "Send the grading notes to the client"] {
        assert!(seen(&drawn, s), "{s}: {:?}", drawn.iter().map(|d| d.text.as_str()).collect::<Vec<_>>());
    }
    assert!(drawn.iter().any(|d| d.text.starts_with("Errands") && d.seen()), "the list under its task");

    // One list alone, then every task again.
    click_named(&ctx, &mut a, "Errands");
    assert_eq!(a.session.shown_task_list(), Some(tasks));
    drawn_text(&ctx, &mut a, size);
    let one = drawn_text(&ctx, &mut a, size);
    assert!(seen(&one, "Buy milk") && !seen(&one, "Their task") && !seen(&one, "Send the grading notes to the client"));
    click_named(&ctx, &mut a, "All task lists");
    assert_eq!(a.session.shown_task_list(), None);

    // With a list shown alone, a new task goes in it, as Outlook's go in the folder it shows.
    a.run("task.showList", json!({"list": cal}));
    let Some(Dialog::Task(f)) = Some(Dialog::new_task(&a.session, None)) else { panic!("the form") };
    assert_eq!((f.accounts.get(f.account).map(|x| x.0.as_str()), f.list.as_str()), (Some(id.as_str()), cal));
    a.run("task.showList", json!({}));

    // A new task in that account: its default list, another to pick.
    let mut d = Dialog::new_task(&a.session, None);
    if let Dialog::Task(f) = &mut d {
        f.account = f.accounts.iter().position(|x| x.0 == id).unwrap();
        f.title = "Post the parcel".into();
    }
    a.ui.dialog = Some(d);
    drawn_text(&ctx, &mut a, size);
    let form = drawn_text(&ctx, &mut a, size);
    assert!(seen(&form, "Task list") && seen(&form, "Errands"), "{:?}", form.iter().map(|d| d.text.as_str()).collect::<Vec<_>>());
    let Some(Dialog::Task(f)) = &mut a.ui.dialog else { panic!("the form") };
    assert_eq!(f.list, tasks, "the account's default");
    f.list = cal.into();
    let p = f.params();
    assert_eq!(p["list"], cal);
    a.act(crate::Action::Submit("task.create", p));
    let made = a.session.tasks("Post the parcel");
    assert_eq!(made.first().map(|t| t.list), Some(cal));

    // Their task: shown, said to be read-only, not saved or deleted from the form.
    a.ui.dialog = Dialog::open_task(&a.session, "t3");
    drawn_text(&ctx, &mut a, size);
    let theirs = drawn_text(&ctx, &mut a, size);
    assert!(seen(&theirs, "This task is in a task list that can't be changed here."));
    assert!(!seen(&theirs, "Task list"));
    assert!(matches!(&a.ui.dialog, Some(Dialog::Task(f)) if f.read_only));
}

/// Issue #294: a task whose due and start days came with a time of day from elsewhere (Nextcloud's
/// Tasks) shows the time: beside its due day in the list, beside both days in its form; and
/// keeps it on the day it's moved to here.
#[test]
fn a_tasks_time_of_day_from_elsewhere_is_shown() {
    let (mut a, _) = app("tasks-time");
    let ctx = egui::Context::default();
    a.run("view.module", json!({"name": "tasks"}));
    let uid = a.session.tasks("").iter().find(|t| t.task.title == "Send the grading notes to the client").map(|t| t.task.uid.clone()).unwrap();
    let due = a.session.find_task(&uid).unwrap().task.due.expect("a due day");
    // As read from a server: its due day at 14:30 there, its start at 09:15 (UTC: the sample's
    // clock is UTC).
    for p in a.session.pim.values_mut() {
        for t in p.tasks.iter_mut().filter(|t| t.task.uid == uid) {
            t.task.start = Some(due - 86_400);
            t.task.source = Some(Box::new(mailcraft_engine::model::pim::TaskSource {
                due: Some((due, due + 14 * 3600 + 1800)),
                start: Some((due - 86_400, due - 86_400 + 9 * 3600 + 900)),
                ..Default::default()
            }));
        }
    }
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    assert!(texts.iter().any(|d| d.text.ends_with(" 14:30")), "the due time in the list: {texts:?}");
    let Some(Dialog::Task(f)) = Dialog::open_task(&a.session, &uid) else { panic!("its form") };
    assert_eq!((f.start_time.as_str(), f.due_time.as_str()), ("09:15", "14:30"));
    // Moved a day on here: the same time, on that day.
    let mut moved = a.session.find_task(&uid).unwrap().task;
    moved.due = Some(due + 86_400);
    assert_eq!(moved.due_at(), Some(due + 86_400 + 14 * 3600 + 1800));
}

/// Issue #297: a message made into a task of the user's own: its subject the title, its text the
/// notes, due on the day its follow-up flag is; and into an event that invites no one (Reply with
/// meeting invites the people on it), its subject and text.
#[test]
fn a_message_makes_a_task_or_an_event() {
    let (mut a, _) = app("message-to-task");
    let k = a.session.list.iter().find(|m| m.subject.contains("winter group show")).map(|m| m.key.clone()).unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    let due = mailcraft_engine::model::dates::today(&a.session.clock) + 3;
    a.session.follow_up_selection(Some(due), false).unwrap();
    let parsed = a.session.reading.as_ref().and_then(|r| r.parsed.clone()).expect("read");
    let summary = a.session.summary(&k);
    let Dialog::Task(f) = Dialog::task_from(&a.session, &parsed, summary) else { panic!("a task's form") };
    assert_eq!(f.title, "Open call: winter group show");
    assert!(f.notes.contains("Dear artists"), "{}", f.notes);
    assert_eq!(f.due, mailcraft_engine::model::dates::day_string(due), "the flag's day");
    a.ui.dialog = Some(Dialog::Task(f.clone()));
    a.act(crate::Action::Submit("task.create", f.params()));
    let uid = a.ui.task.clone().expect("made");
    assert_eq!(a.session.find_task(&uid).unwrap().task.title, "Open call: winter group show");
    let Dialog::Event(e) = Dialog::event_from(&a.session, &parsed) else { panic!("an event's form") };
    assert_eq!((e.summary.as_str(), e.guests.as_str()), ("Open call: winter group show", ""), "no one invited");
    assert!(e.description.contains("Dear artists"));
}

/// Issue #294: an account whose calendars are on a CalDAV server with no task list (a new
/// Nextcloud account's) gets New task list… in the Tasks pane; its dialog asks for one by name,
/// to be made at the next sync.
#[test]
fn a_task_list_is_made_from_the_tasks_pane() {
    let (mut a, _) = app("tasks-new-list");
    let id = a
        .session
        .run("account.add", &json!({"email": "zoe@example.org", "username": "zoe", "password": "pw", "dav": "https://dav.example.org/"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let size = egui::vec2(1280.0, 800.0);
    let ctx = egui::Context::default();
    a.run("view.module", json!({"name": "tasks"}));
    frame(&ctx, &mut a, vec![]);
    assert!(!drawn_text(&ctx, &mut a, size).iter().any(|d| d.text == "New task list…"), "its calendars not found yet");
    let sync = mailcraft_engine::model::pim::DavSync {
        caldav_home: Some("https://dav.example.org/calendars/zoe/".into()),
        calendars: Some(vec![mailcraft_engine::model::pim::CalendarInfo {
            id: "https://dav.example.org/calendars/zoe/personal/".into(),
            name: "Personal".into(),
            ..Default::default()
        }]),
        task_lists: Some(Vec::new()),
        checked: NOW,
        ..Default::default()
    };
    a.session.apply(MailEvent::DavSynced { account: id.clone(), sync: Box::new(sync) });
    frame(&ctx, &mut a, vec![]);
    let at = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text == "New task list…").map(|d| d.rect).expect("the button");
    click(&ctx, &mut a, at.center());
    let Some(Dialog::NewTaskList { name, account, .. }) = a.ui.dialog.as_mut() else { panic!("its dialog: {:?}", a.ui.dialog.is_some()) };
    assert_eq!(account.as_deref(), Some(id.as_str()), "the account it's made in, whichever is shown by then");
    *name = "Errands".into();
    a.act(crate::Action::Submit("task.newList", json!({"name": "Errands"})));
    assert!(a.ui.dialog.is_none(), "closed");
    assert_eq!(a.session.pim[&id].new_task_lists, ["Errands"]);
}

/// In Hebrew a date's month runs from the right, as the calendar's: Previous month at the right
/// of Next month, Monday's letter right of Tuesday's, the 2nd left of the 1st; a day clicked where
/// it's drawn is the one picked.
#[test]
fn a_dates_month_runs_from_the_right_in_hebrew() {
    let (mut a, _) = app("task-days-rtl");
    a.ui.language = "he".into();
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    // A Wednesday: the 1st and 2nd side by side.
    let due = mailcraft_engine::model::dates::days_from_civil(2026, 7, 15);
    a.ui.dialog = Some(Dialog::new_task(&a.session, Some(due * 86_400)));
    for _ in 0..3 {
        drawn_text(&ctx, &mut a, size);
    }
    // The Due date's, the lower of the two (Start date's row is above it): by place, as the
    // nodes' order follows their ids' hashes, which a new ahash changes.
    let pick = named(&ctx, &mut a, size)
        .into_iter()
        .filter(|n| n.name() == Some(tl!("Pick a date")))
        .filter_map(|n| n.centre())
        .max_by(|p, q| p.y.total_cmp(&q.y));
    click(&ctx, &mut a, pick.expect("the Due date's month"));
    for _ in 0..3 {
        drawn_text(&ctx, &mut a, size);
    }
    let all = named(&ctx, &mut a, size);
    let button = |name: &str| all.iter().find(|n| n.name() == Some(tl!(name))).and_then(|n| n.rect).unwrap_or_else(|| panic!("{name}"));
    let (previous, next) = (button("Previous month"), button("Next month"));
    assert!(previous.min.x > next.max.x, "Previous month at the right: {previous:?} {next:?}");
    let drawn = drawn_text(&ctx, &mut a, size);
    // The month's own, under its arrows (not the form's).
    let exact = |text: &str| {
        let found = drawn.iter().find(|d| d.text == text && d.seen() && d.rect.min.y > next.max.y);
        found.map(|d| d.rect).unwrap_or_else(|| panic!("{text} drawn"))
    };
    let letter = |d: &str| tl!(d).chars().next().map(String::from).unwrap_or_default();
    let (mon, tue) = (exact(&letter("Mon")), exact(&letter("Tue")));
    assert!(mon.min.x > tue.max.x, "Monday right of Tuesday: {mon:?} {tue:?}");
    let (first, second) = (exact("1"), exact("2"));
    assert!(first.min.x > second.max.x, "the 2nd left of the 1st: {first:?} {second:?}");
    click(&ctx, &mut a, second.center());
    drawn_text(&ctx, &mut a, size);
    let Some(Dialog::Task(f)) = &a.ui.dialog else { panic!("the form") };
    assert_eq!(f.due, "2026-07-02", "the 2nd picked");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #394: a date with none in its box opens on today's month (it opened on January of a
/// fixed year, far from today), and stays open as months go by with Next month (any click in it
/// closed it, so going a month on meant opening it again).
#[test]
fn a_dates_month_opens_on_today_and_stays_open_going_on() {
    let (mut a, _) = app("task-days-today");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    a.ui.dialog = Some(Dialog::new_task(&a.session, None));
    for _ in 0..3 {
        drawn_text(&ctx, &mut a, size);
    }
    // The Due date's, the lower of the two.
    let pick = named(&ctx, &mut a, size)
        .into_iter()
        .filter(|n| n.name() == Some(tl!("Pick a date")))
        .filter_map(|n| n.centre())
        .max_by(|p, q| p.y.total_cmp(&q.y));
    click(&ctx, &mut a, pick.expect("the Due date's month"));
    let (y, m, _) = mailcraft_engine::model::dates::civil_from_days(mailcraft_engine::model::dates::today(&a.session.clock));
    let heading = |y: i64, m: u32| format!("{} {y}", crate::calendar::month_name(m));
    let shown = |a: &mut crate::MailApp, text: &str| {
        (0..3).for_each(|_| drop(drawn_text(&ctx, a, size)));
        drawn_text(&ctx, a, size).iter().any(|d| d.text == text && d.seen())
    };
    assert!(shown(&mut a, &heading(y, m)), "today's month: {}", heading(y, m));
    let next = named(&ctx, &mut a, size).into_iter().find(|n| n.name() == Some(tl!("Next month"))).and_then(|n| n.centre());
    click(&ctx, &mut a, next.expect("Next month"));
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    assert!(shown(&mut a, &heading(ny, nm)), "still open, on the next month: {}", heading(ny, nm));
}

/// Issue #325: the task list under headings, each saying how many tasks it holds, folded away
/// with a click and back with another; a subtask further in than its task (further left in
/// Hebrew), its task saying how many are done; Outlook's views of Tasks in the side pane.
#[test]
fn tasks_under_headings_with_subtasks_further_in() {
    for lang in ["en", "he"] {
        let (mut a, _) = app(&format!("tasks-groups-{lang}"));
        a.ui.language = lang.into();
        let parent = "task-stage@sample.mailcraft";
        let uid = a.session.run("task.create", &json!({"title": "Ask about the lights"})).unwrap()["uid"].as_str().unwrap().to_string();
        let at = a.session.find_task(&uid).unwrap().account;
        let child = a.session.pim_mut(&at).tasks.iter_mut().find(|t| t.task.uid == uid).unwrap();
        child.task.extra.push(format!("RELATED-TO;RELTYPE=PARENT:{parent}"));
        a.run(
            "task.update",
            json!({"uid": uid, "due": a.session.find_task(parent).unwrap().task.due.map(|d| {
                let (y, m, d) = mailcraft_engine::model::dates::civil_from_days(d / 86_400);
                format!("{y:04}-{m:02}-{d:02}")
            })}),
        );
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        a.run("view.module", json!({"name": "tasks"}));
        let size = egui::vec2(1280.0, 800.0);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, size);
        let ink = |texts: &[Drawn], name: &str| texts.iter().find(|d| d.text == name).map(|d| d.ink);
        let overdue = if lang == "he" { "באיחור" } else { "Overdue" };
        // The heading (the side pane has an Overdue too), with how many it holds beside it.
        let heading = texts.iter().filter(|d| d.text == overdue).find(|h| {
            texts
                .iter()
                .any(|d| d.text == "(1)" && (d.ink.center().y - h.ink.center().y).abs() < 4.0 && (d.ink.center().x - h.ink.center().x).abs() < 80.0)
        });
        assert!(heading.is_some(), "{lang}: the Overdue heading and how many it holds: {texts:?}");
        let (task, sub) = (ink(&texts, "Book the sound stage").unwrap(), ink(&texts, "Ask about the lights").unwrap());
        assert!(sub.top() > task.top(), "{lang}: right under it");
        if lang == "he" {
            assert!(sub.right() < task.right() - 15.0, "{lang}: further in, from the right: {sub:?} {task:?}");
        } else {
            assert!(sub.left() > task.left() + 15.0, "{lang}: further in: {sub:?} {task:?}");
        }
        if lang == "en" {
            assert!(texts.iter().any(|d| d.text.contains("0 of 1 subtasks done")), "{texts:?}");
            // Folded with a click, and back with another.
            click_named(&ctx, &mut a, "Overdue (1)");
            frame(&ctx, &mut a, vec![]);
            let strings = drawn_strings(&ctx, &mut a, size);
            assert!(!strings.iter().any(|t| t == "Order the festival posters"), "{strings:?}");
            click_named(&ctx, &mut a, "Overdue (1), folded");
            frame(&ctx, &mut a, vec![]);
            assert!(drawn_strings(&ctx, &mut a, size).iter().any(|t| t == "Order the festival posters"));
            // Outlook's views, in the side pane.
            click_named(&ctx, &mut a, "Next 7 days");
            frame(&ctx, &mut a, vec![]);
            assert_eq!(a.session.tasks_view_code(), "next7Days");
            assert!(!drawn_strings(&ctx, &mut a, size).iter().any(|t| t == "Order the festival posters"));
            // A task in two categories, listed under both: each row its own (egui warned of a
            // control used twice, its done box).
            a.run("task.view", json!({"view": "all"}));
            a.run("task.arrange", json!({"by": "categories"}));
            a.run("task.update", json!({"uid": "task-grade@sample.mailcraft", "categories": ["Work", "Important"]}));
            for _ in 0..2 {
                frame(&ctx, &mut a, vec![]);
            }
            let strings = drawn_strings(&ctx, &mut a, size);
            assert_eq!(strings.iter().filter(|t| *t == "Send the grading notes to the client").count(), 2, "{strings:?}");
            let boxes =
                named(&ctx, &mut a, size).into_iter().filter(|n| n.label.as_deref() == Some("Mark complete: Send the grading notes to the client"));
            assert_eq!(boxes.count(), 2, "a done box on each");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// The task picked is the one row lit.
#[test]
fn only_the_picked_task_is_lit() {
    let (mut a, _) = app("tasks-picked");
    let ctx = egui::Context::default();
    a.run("view.module", json!({"name": "tasks"}));
    let picked = a.session.tasks("").into_iter().find(|t| t.task.title == "Book the sound stage").map(|t| t.task.uid.clone());
    a.ui.task = picked;
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, size, vec![]);
    }
    let out = sized_frame(&ctx, &mut a, size, vec![]);
    let lit = |y: f32| {
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == a.ui.tokens.accent_soft && r.rect.y_range().contains(y) && r.rect.width() > 300.0))
    };
    let texts = texts_in(&out.shapes);
    for (title, want) in [("Book the sound stage", true), ("Renew the font licences", false), ("Send the grading notes to the client", false)] {
        let row = texts.iter().find(|d| d.text == title).map(|d| d.rect.center().y).unwrap();
        assert_eq!(lit(row), want, "{title}");
    }
}

/// Issue #325: a task is dragged to another heading, and takes what it stands for; a heading it
/// can't go to takes nothing. A status no task has is its right-click menu's.
#[test]
fn a_task_is_dragged_to_another_heading() {
    let (mut a, _) = app("tasks-dragged");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("view.module", json!({"name": "tasks"}));
    a.run("task.arrange", json!({"by": "status"}));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, size, vec![]);
    }
    let title = "Renew the font licences";
    let uid = a.session.tasks("").into_iter().find(|t| t.task.title == title).map(|t| t.task.uid.clone()).unwrap();
    let press =
        |at: egui::Pos2, pressed: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    // Dragged onto another task's row: its group's.
    let drag = |a: &mut MailApp, from: &str, to: &str| {
        let texts = drawn_text(&ctx, a, size);
        let at = |t: &str| texts.iter().find(|d| d.text == t).unwrap_or_else(|| panic!("{t}: {texts:?}")).rect.center();
        let (from, to) = (at(from), at(to));
        let mut outlined = false;
        for events in [
            vec![Event::PointerMoved(from)],
            vec![press(from, true)],
            vec![Event::PointerMoved(from + egui::vec2(0.0, 12.0))],
            vec![Event::PointerMoved(to)],
            vec![],
        ] {
            let out = sized_frame(&ctx, a, size, events);
            outlined |= out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.stroke.color == a.ui.tokens.accent && r.stroke.width == 2.0 && r.rect.width() > 300.0));
        }
        sized_frame(&ctx, a, size, vec![press(to, false)]);
        sized_frame(&ctx, a, size, vec![]);
        outlined
    };
    let status = |a: &MailApp| a.session.find_task(&uid).unwrap().task.status;
    let busy = a
        .session
        .tasks("")
        .into_iter()
        .find(|t| t.task.status == mailcraft_engine::model::pim::TaskStatus::InProgress)
        .map(|t| t.task.title.clone())
        .unwrap();
    assert!(drag(&mut a, title, &busy), "the group it goes in is outlined");
    assert_eq!(status(&a), mailcraft_engine::model::pim::TaskStatus::InProgress);
    assert!(a.ui.dialog.is_none() && a.ui.task.as_deref() == Some(uid.as_str()));
    // By due day: Overdue is no day to give it.
    a.run("task.arrange", json!({"by": "due"}));
    sized_frame(&ctx, &mut a, size, vec![]);
    let due = a.session.find_task(&uid).unwrap().task.due;
    assert!(!drag(&mut a, title, "Order the festival posters"));
    assert_eq!(a.session.find_task(&uid).unwrap().task.due, due);
}
