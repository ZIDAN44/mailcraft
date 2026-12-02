//! The calendar's agenda over a lot of events.

use super::*;

/// The calendar's month view over a busy calendar, timed as a frame asks for it: the month's
/// agenda, the small months' busy days (each an agenda of its own) and the To-Do Bar's week.
/// 20,000 events, one every six hours from five years ago, each with two guests, 50 of them
/// weekly series. Run under the heavy lock:
/// `cargo test --release -p mailcraft-engine --lib measure_agenda_frame -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_agenda_frame() {
    use mailcraft_model::ical::{Attendee, CalEvent};
    use mailcraft_model::pim::{LOCAL, StoredEvent};
    let mut s = sample_session("measure-agenda");
    let guest = |email: &str| Attendee { email: email.into(), name: "Guest".into(), partstat: "ACCEPTED".into(), rsvp: true, ..Default::default() };
    let p = s.pim_mut("sample");
    for i in 0..20000_i64 {
        let start = NOW - 5 * 365 * 86_400 + i * 3 * 3600 * 2;
        let e = CalEvent {
            uid: format!("e{i}"),
            summary: format!("Review {i}"),
            location: "Room 4".into(),
            start,
            end: start + 3600,
            attendees: vec![guest("riley@studio.example"), guest(&format!("guest{i}@example.org"))],
            categories: vec!["Work".into()],
            rrule: (i % 400 == 0).then(|| "FREQ=WEEKLY".to_string()),
            ..Default::default()
        };
        p.events.push(StoredEvent { calendar: LOCAL.into(), event: e, ..Default::default() });
    }
    let day = 86_400;
    let (from, to) = (NOW - NOW.rem_euclid(day) - 3 * day, NOW - NOW.rem_euclid(day) + 39 * day);
    let frame = |s: &Session| s.agenda(from, to).len() + s.agenda(from - 42 * day, to).len() + s.agenda(NOW, NOW + 7 * day).len();
    let n = frame(&s);
    let t = std::time::Instant::now();
    for _ in 0..50 {
        assert_eq!(frame(&s), n);
    }
    println!("MEASURE agenda per frame ({n} items): {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 50.0);
}

/// A month's calendar of 200 daily series begun ten years ago, drawn: each was walked from its
/// first day, 3,650 of them, each time.
/// `cargo test --release -p mailcraft-engine --lib measure_old_series_frame -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_old_series_frame() {
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::{LOCAL, StoredEvent};
    let mut s = sample_session("measure-old-series");
    let p = s.pim_mut("sample");
    for i in 0..200_i64 {
        let start = NOW - 10 * 365 * 86_400 + i * 300;
        let e = CalEvent {
            uid: format!("d{i}"),
            summary: format!("Standup {i}"),
            start,
            end: start + 900,
            rrule: Some("FREQ=DAILY".into()),
            ..Default::default()
        };
        p.events.push(StoredEvent { calendar: LOCAL.into(), event: e, ..Default::default() });
    }
    let day = 86_400;
    let from = NOW - NOW.rem_euclid(day) - 3 * day;
    let n = s.agenda(from, from + 42 * day).len();
    let t = std::time::Instant::now();
    for _ in 0..20 {
        assert_eq!(s.agenda(from, from + 42 * day).len(), n);
    }
    println!("MEASURE old series per frame ({n} items): {:.2} ms", t.elapsed().as_secs_f64() * 1000.0 / 20.0);
}

/// Six weeks of 3,000 events as Outlook writes them (some 18 lines kept as written each): each
/// one's classification and Show as read for every item drawn.
/// `cargo test --release -p mailcraft-engine --lib measure_outlook_events_frame -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_outlook_events_frame() {
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::{LOCAL, StoredEvent};
    let mut s = sample_session("measure-outlook-events");
    let extra: Vec<String> = [
        "X-MICROSOFT-CDO-APPT-SEQUENCE:0",
        "X-MICROSOFT-CDO-OWNERAPPTID:2120000000",
        "X-MICROSOFT-CDO-INTENDEDSTATUS:BUSY",
        "X-MICROSOFT-CDO-ALLDAYEVENT:FALSE",
        "X-MICROSOFT-CDO-IMPORTANCE:1",
        "X-MICROSOFT-CDO-INSTTYPE:0",
        "X-MICROSOFT-DONOTFORWARDMEETING:FALSE",
        "X-MICROSOFT-DISALLOW-COUNTER:FALSE",
        "X-MICROSOFT-LOCATIONS:[]",
        "PRIORITY:5",
        "X-ALT-DESC;FMTTYPE=text/html:<html><body><p>Agenda</p></body></html>",
        "TRANSP:OPAQUE",
        "X-MICROSOFT-CDO-BUSYSTATUS:BUSY",
        "BEGIN:VALARM",
        "DESCRIPTION:REMINDER",
        "TRIGGER;RELATED=START:-PT15M",
        "ACTION:DISPLAY",
        "END:VALARM",
    ]
    .map(String::from)
    .to_vec();
    let day = 86_400;
    let from = NOW - NOW.rem_euclid(day) - 3 * day;
    let p = s.pim_mut("sample");
    for i in 0..3000_i64 {
        let start = from + (i % 42) * day + 8 * 3600 + (i / 42) * 300;
        let e = CalEvent { uid: format!("o{i}"), summary: format!("Sync {i}"), start, end: start + 1800, extra: extra.clone(), ..Default::default() };
        p.events.push(StoredEvent { calendar: LOCAL.into(), event: e, ..Default::default() });
    }
    let n = s.agenda(from, from + 42 * day).len();
    let t = std::time::Instant::now();
    for _ in 0..50 {
        assert_eq!(s.agenda(from, from + 42 * day).len(), n);
    }
    println!("MEASURE outlook events per frame ({n} items): {:.3} ms", t.elapsed().as_secs_f64() * 1000.0 / 50.0);
}

/// Issue #337: calendars were drawn in colours given in turn, whatever their server said, and
/// none could be chosen. A calendar is drawn in its server's colour, its events too; one chosen
/// here (`calendar.color`, its menu's Colour) is drawn over it, through the server's next sync
/// and a restart, until Automatic gives it its own again.
#[test]
fn a_calendar_has_its_servers_colour_or_the_one_chosen_here() {
    use crate::CalColor;
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::{CalendarInfo, DavSync, StoredEvent};
    let store = temp("calendar-colour");
    let mut s = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let cal = "https://dav.example.org/cal/work/".to_string();
    let synced = |server_color: Option<[u8; 3]>| DavSync {
        caldav_home: Some("https://dav.example.org/cal/".into()),
        calendars: Some(vec![CalendarInfo { id: cal.clone(), name: "Work".into(), color: 2, server_color, ..Default::default() }]),
        events: vec![StoredEvent {
            calendar: cal.clone(),
            href: format!("{cal}a.ics"),
            event: CalEvent { uid: "a".into(), summary: "Review".into(), start: NOW + 3600, end: NOW + 7200, ..Default::default() },
            ..Default::default()
        }],
        synced_calendars: vec![cal.clone()],
        checked: NOW,
        ..Default::default()
    };
    let colour = |s: &Session| {
        let shown = s.shown_calendars().into_iter().find(|c| c.1 == cal).map(|c| c.3);
        let events: Vec<CalColor> = s.agenda(NOW, NOW + 86_400).into_iter().filter(|i| i.calendar == cal).map(|i| i.color).collect();
        assert!(events.iter().all(|e| Some(*e) == shown), "its events in its colour: {events:?} {shown:?}");
        shown
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(synced(Some([0xFF, 0x29, 0x68]))) });
    assert_eq!(colour(&s), Some(CalColor::Rgb([0xFF, 0x29, 0x68])), "the server's own");

    let r = s.run("calendar.color", &json!({"account": id, "calendar": "Work", "color": 3})).unwrap();
    assert_eq!((r["calendar"].as_str(), r["color"].as_u64()), (Some(cal.as_str()), Some(3)));
    assert_eq!(colour(&s), Some(CalColor::Palette(3)), "the one chosen, over the server's");
    // Changed on the server meanwhile: still the one chosen here.
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(synced(Some([0, 0x82, 0xC9]))) });
    assert_eq!(colour(&s), Some(CalColor::Palette(3)));
    let s2 = Session::open(Some(store.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    assert_eq!(colour(&s2), Some(CalColor::Palette(3)), "kept through a restart");

    s.run("calendar.color", &json!({"account": id, "calendar": cal, "color": null})).unwrap();
    assert_eq!(colour(&s), Some(CalColor::Rgb([0, 0x82, 0xC9])), "Automatic: the server's again");
    // None from the server: the one given in turn.
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(synced(None)) });
    assert_eq!(colour(&s), Some(CalColor::Palette(1)));

    for bad in [
        json!({"account": id, "calendar": cal, "color": 8}),
        json!({"account": id, "calendar": cal, "color": -1}),
        json!({"account": id, "calendar": cal, "color": "red"}),
        json!({"account": id, "calendar": cal, "color": 300}),
        json!({"account": id, "calendar": "Nowhere", "color": 1}),
        json!({"account": "nobody", "calendar": cal, "color": 1}),
    ] {
        assert!(s.run("calendar.color", &bad).is_err(), "{bad}");
    }
    assert!(s.pim[&id].chosen_colors.is_empty(), "nothing refused was kept");
    assert!(!s.pim.contains_key("nobody"), "no calendars made for an account that isn't one");

    // Gone from the server: its colour goes with it, and one made again there later has its own.
    s.run("calendar.color", &json!({"account": id, "calendar": cal, "color": 5})).unwrap();
    let gone = DavSync { calendars: Some(Vec::new()), checked: NOW, ..synced(None) };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(DavSync { events: Vec::new(), synced_calendars: Vec::new(), ..gone }) });
    assert!(s.pim[&id].chosen_colors.is_empty());
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(synced(None)) });
    assert_eq!(colour(&s), Some(CalColor::Palette(1)));
}
