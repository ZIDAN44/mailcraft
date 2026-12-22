//! The calendar to a screen reader: each event's box says what it is, when, where and whether it
//! waits for an answer, in every view; each day of the small months beside it says its date.

use mailcraft_engine::model::ical::{Attendee, CalEvent};
use mailcraft_engine::model::pim::{LOCAL, StoredEvent};

use super::*;

/// Every hour of the day on screen, and room for a day's events in the month.
const SIZE: egui::Vec2 = egui::vec2(1400.0, 1700.0);

/// The calendar in `view` on Wednesday 3 March 2027, with an event at a place, a meeting not
/// answered and one overnight.
fn calendar(name: &str, view: &str) -> (MailApp, egui::Context, i64) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("view.calendar", json!({}));
    a.run("calendar.view", json!({"mode": view}));
    a.run("calendar.goto", json!({"date": "2027-03-03"}));
    let day = a.session.local_midnight(a.session.cal_day());
    let at = |h: i64| day + h * 3600;
    let me = Attendee { email: a.session.accounts[0].config.email.clone(), partstat: "NEEDS-ACTION".into(), ..Default::default() };
    let event =
        |uid: &str, summary: &str, start: i64, end: i64| CalEvent { uid: uid.into(), summary: summary.into(), start, end, ..Default::default() };
    let events = [
        CalEvent { location: "Room 2".into(), ..event("grade", "Colour grade", at(10), at(11)) },
        CalEvent { attendees: vec![me], ..event("review", "Script review", at(13), at(14)) },
        event("night", "Night shoot", at(22), at(25)),
    ];
    let account = a.session.accounts[0].config.id.clone();
    a.session.pim_mut(&account).events.extend(events.map(|event| StoredEvent { calendar: LOCAL.into(), event, ..Default::default() }));
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, SIZE, vec![]);
    }
    (a, ctx, day)
}

/// The names of the buttons on screen.
fn buttons(ctx: &egui::Context, a: &mut MailApp) -> Vec<String> {
    named(ctx, a, SIZE).into_iter().filter(|n| n.role == Role::Button && n.rect.is_some()).filter_map(|n| n.label).collect()
}

/// `view` names each event, and the button named is the event's: pressed, it opens.
fn names_its_events(view: &str) {
    let (mut a, ctx, _) = calendar(&format!("access-calendar-{view}"), view);
    let all = buttons(&ctx, &mut a);
    for want in [
        "Colour grade, Wed 2027-03-03 10:00 – 11:00, Room 2",
        "Script review, Wed 2027-03-03 13:00 – 14:00, You haven't answered",
        "Night shoot, Wed 2027-03-03 22:00 – Thu 2027-03-04 01:00",
    ] {
        assert!(all.iter().any(|n| n == want), "{view}: no {want:?} in {all:?}");
    }
    let at = named(&ctx, &mut a, SIZE).iter().find(|n| n.name().is_some_and(|n| n.starts_with("Colour grade, "))).and_then(Named::centre).unwrap();
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
        sized_frame(&ctx, &mut a, SIZE, events);
    }
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if f.summary == "Colour grade"), "{view}: it opens");
}

#[test]
fn the_day_names_its_events() {
    names_its_events("day");
}

#[test]
fn the_week_names_its_events() {
    names_its_events("week");
}

#[test]
fn the_month_names_its_events() {
    names_its_events("month");
}

#[test]
fn the_schedule_names_its_events() {
    names_its_events("schedule");
}

/// One that takes whole days says so, with its last day; a task due that day says it's a task, and
/// when it's done.
#[test]
fn whole_days_and_tasks_are_said_as_such() {
    let (mut a, ctx, day) = calendar("access-calendar-all-day", "week");
    let first = day.div_euclid(86_400) * 86_400;
    a.act(crate::Action::Submit("event.create", json!({"summary": "Film festival", "start": first, "end": first + 2 * 86_400, "allDay": true})));
    a.act(crate::Action::Submit("event.create", json!({"summary": "Bank holiday", "start": first, "end": first + 86_400, "allDay": true})));
    a.act(crate::Action::Submit("task.create", json!({"title": "Book the van", "due": "2027-03-03"})));
    a.act(crate::Action::Submit("task.create", json!({"title": "Pay the crew", "due": "2027-03-03"})));
    let paid = a.session.task_items(day, day + 86_400).iter().find(|t| t.summary == "Pay the crew").unwrap().uid.clone();
    a.act(crate::Action::Submit("task.complete", json!({"uid": paid, "done": true})));
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, SIZE, vec![]);
    }
    let all = buttons(&ctx, &mut a);
    for want in [
        "Film festival, Wed 2027-03-03 – Thu 2027-03-04, All day",
        "Bank holiday, Wed 2027-03-03, All day",
        "Book the van, Task, Wed 2027-03-03",
        "Pay the crew, Task, Wed 2027-03-03, Completed",
    ] {
        assert!(all.iter().any(|n| n == want), "no {want:?} in {all:?}");
    }
}

/// The small months' days are read by their date, the day shown as picked.
#[test]
fn the_small_months_name_their_days() {
    let (mut a, ctx, _) = calendar("access-calendar-days", "day");
    let days = named(&ctx, &mut a, SIZE);
    let find = |name: &str| days.iter().find(|n| n.role == Role::Button && n.name() == Some(name)).unwrap_or_else(|| panic!("no {name}"));
    assert!(find("Wednesday, 3 March 2027").selected, "the day shown");
    assert!(!find("Thursday, 4 March 2027").selected);
}

/// The views with their own way of drawing, by their code.
const VIEWS: [&str; 4] = ["day", "week", "month", "schedule"];

/// The node of the button named `name`, as a frame tells it.
fn button_id(ctx: &egui::Context, a: &mut MailApp, name: &str) -> egui::accesskit::NodeId {
    let out = sized_frame(ctx, a, SIZE, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    let names: Vec<&str> = nodes.iter().filter(|(_, n)| n.role() == Role::Button).filter_map(|(_, n)| n.label()).collect();
    let found = nodes.iter().find(|(_, n)| n.role() == Role::Button && n.label() == Some(name)).map(|(id, _)| *id);
    found.unwrap_or_else(|| panic!("no {name:?} in {names:?}"))
}

/// The button named `name` pressed by a screen reader, which has no pointer: the event form it
/// opens, closed again.
fn pressed(ctx: &egui::Context, a: &mut MailApp, name: &str) -> Box<crate::pim_dialogs::EventForm> {
    let target_node = button_id(ctx, a, name);
    let press = egui::accesskit::ActionRequest { action: Action::Click, target_node, target_tree: egui::accesskit::TreeId::ROOT, data: None };
    sized_frame(ctx, a, SIZE, vec![Event::AccessKitActionRequest(press)]);
    let Some(Dialog::Event(f)) = a.ui.dialog.take() else { panic!("{name}: no event form opened") };
    f
}

/// Another calendar of the user's beside the first.
fn with_edits(ctx: &egui::Context, a: &mut MailApp) {
    let account = a.session.accounts[0].config.id.clone();
    let edits = mailcraft_engine::model::pim::CalendarInfo { id: "edits".into(), name: "Edits".into(), ..Default::default() };
    a.session.pim_mut(&account).calendars.push(edits);
    for _ in 0..3 {
        sized_frame(ctx, a, SIZE, vec![]);
    }
}

/// Nothing among the calendar's days is read as nameless: not its empty times and days, nor the edges of an
/// event, which are the pointer's alone to drag.
#[test]
fn nothing_among_the_days_is_nameless() {
    for view in VIEWS {
        let (mut a, ctx, _) = calendar(&format!("access-calendar-nameless-{view}"), view);
        with_edits(&ctx, &mut a);
        let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
        let nameless = nameless_in(&out, |r| r.min.x > 300.0);
        assert!(nameless.is_empty(), "{view}: {} nameless:\n{}", nameless.len(), nameless.join("\n"));
    }
}

/// A day's empty time, and a day of the month, is a button that makes an event that day: pressed
/// with no pointer to say when, at nine for an hour, as a double click in the month makes one.
#[test]
fn a_days_empty_time_makes_an_event_that_day() {
    for view in ["day", "week", "month"] {
        let (mut a, ctx, _) = calendar(&format!("access-calendar-new-{view}"), view);
        let f = pressed(&ctx, &mut a, "New event, Wed 2027-03-03");
        assert_eq!((f.date.as_str(), f.start.as_str(), f.end.as_str()), ("2027-03-03", "09:00", "10:00"), "{view}");
        assert!(f.uid.is_none(), "{view}: a new one");
    }
}

/// Calendars side by side, and the Schedule's rows, say whose empty time it is, and the event made
/// there goes in that calendar.
#[test]
fn empty_time_says_whose_calendar_it_is_in() {
    for view in ["day", "schedule"] {
        let (mut a, ctx, _) = calendar(&format!("access-calendar-whose-{view}"), view);
        a.run("calendar.sideBySide", json!({"on": true}));
        with_edits(&ctx, &mut a);
        let f = pressed(&ctx, &mut a, "New event, Wed 2027-03-03, Edits");
        assert_eq!((f.date.as_str(), f.start.as_str(), f.end.as_str()), ("2027-03-03", "09:00", "10:00"), "{view}");
        assert_eq!(f.calendars.get(f.calendar).map(|c| c.1.as_str()), Some("edits"), "{view}");
        if view == "schedule" {
            let f = pressed(&ctx, &mut a, "New event, Wed 2027-03-03, All together");
            assert_eq!(f.date, "2027-03-03");
        }
    }
}

/// One click of the pointer on a day of the month still opens nothing; two make an event.
#[test]
fn a_click_on_a_day_of_the_month_opens_nothing() {
    let (mut a, ctx, _) = calendar("access-calendar-month-click", "month");
    let id = button_id(&ctx, &mut a, "New event, Wed 2027-03-03");
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let nodes = out.platform_output.accesskit_update.expect("AccessKit is on").nodes;
    let b = nodes.iter().find(|(n, _)| *n == id).and_then(|(_, n)| n.bounds()).expect("its place");
    // Its bottom, clear of its events.
    let at = egui::pos2(((b.x0 + b.x1) / 2.0) as f32, b.y1 as f32 - 6.0);
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let click = |a: &mut MailApp| {
        for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)]] {
            sized_frame(&ctx, a, SIZE, events);
        }
    };
    click(&mut a);
    assert!(a.ui.dialog.is_none(), "one click");
    click(&mut a);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if f.date == "2027-03-03" && f.start == "09:00"), "two");
}
