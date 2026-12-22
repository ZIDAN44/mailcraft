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
