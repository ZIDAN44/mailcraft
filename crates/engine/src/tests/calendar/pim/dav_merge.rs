//! A calendar server's sync of a lot of events merged here.

use mailcraft_model::ical::CalEvent;
use mailcraft_model::pim::{CalendarInfo, DavSync, StoredEvent};

use super::*;

const CAL: &str = "https://dav.example.org/cal/work/";

/// A sync of the calendar `CAL` that read `events` (and found `kept` unchanged).
fn sync(events: Vec<StoredEvent>, kept: Vec<String>) -> DavSync {
    DavSync {
        caldav_home: Some("https://dav.example.org/cal/".into()),
        calendars: Some(vec![CalendarInfo { id: CAL.into(), name: "Work".into(), ctag: "1".into(), ..Default::default() }]),
        events,
        kept,
        synced_calendars: vec![CAL.into()],
        checked: NOW,
        ..Default::default()
    }
}

/// `n` events of the calendar as the server has them.
fn served(n: usize) -> Vec<StoredEvent> {
    (0..n)
        .map(|i| {
            let start = NOW + i64::try_from(i).unwrap_or(0) * 3600;
            let event =
                CalEvent { uid: format!("e{i}@dav.example.org"), summary: format!("Meeting {i}"), start, end: start + 1800, ..Default::default() };
            StoredEvent { calendar: CAL.into(), href: format!("{CAL}e{i}.ics"), etag: "1".into(), event, dirty: false }
        })
        .collect()
}

/// A first sync of a calendar of 5,000 events, then one that finds them unchanged, then one that
/// reads them all again, timed. Run under the heavy lock:
/// `cargo test --release -p mailcraft-engine --lib measure_dav_merge -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_dav_merge() {
    let mut s = Session::open(Some(temp("measure-dav-merge")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let events = served(20_000);
    let hrefs: Vec<String> = events.iter().map(|e| e.href.clone()).collect();
    for (what, sync) in
        [("first", sync(events.clone(), Vec::new())), ("unchanged", sync(Vec::new(), hrefs.clone())), ("all again", sync(events, Vec::new()))]
    {
        let t = std::time::Instant::now();
        s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
        println!("MEASURE dav merge of 20000, {what}: {} ms", t.elapsed().as_millis());
        assert_eq!(s.pim[&id].events.len(), 20_000, "{what}");
    }
}

/// One of each part after a merge: an event the server sent twice is kept once, as it last sent
/// it; one changed here stays as it was changed; read again in full, nothing is doubled.
#[test]
fn a_merge_keeps_one_of_each_part() {
    let mut s = Session::open(Some(temp("dav-merge-parts")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut events = served(3);
    let mut newer = events[1].clone();
    newer.event.summary = "Meeting 1, moved".into();
    events.push(newer);
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync(events, Vec::new())) });
    let summaries = |s: &Session| {
        let mut v: Vec<String> = s.pim[&id].events.iter().map(|e| e.event.summary.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(summaries(&s), ["Meeting 0", "Meeting 1, moved", "Meeting 2"]);
    s.run("event.update", &json!({"uid": "e0@dav.example.org", "summary": "Meeting 0, here"})).unwrap();
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync(served(3), Vec::new())) });
    assert_eq!(summaries(&s), ["Meeting 0, here", "Meeting 1", "Meeting 2"]);
}

/// Issue #312: one occurrence changed here, the change refused for good (Exchange keeping a
/// field of it for itself): the series as the server has it comes back, and that occurrence
/// with it. Made here and never stored, the changed occurrence stayed, as if stored, for good.
#[test]
fn an_occurrence_changed_here_and_refused_gives_way_to_the_series() {
    let mut s = Session::open(Some(temp("dav-merge-refused-occurrence")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut weekly = served(1);
    weekly[0].event.rrule = Some("FREQ=WEEKLY".into());
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync(weekly.clone(), Vec::new())) });
    let at = NOW + 7 * 86_400;
    s.run("event.update", &json!({"uid": "e0@dav.example.org", "occurrence": at, "summary": "Meeting 0, that week"})).unwrap();
    let parts = |s: &Session| s.pim[&id].events.iter().map(|e| (e.event.recurrence_id, e.dirty)).collect::<Vec<_>>();
    assert_eq!(parts(&s), [(None, false), (Some(at), true)]);
    let mut refused = sync(weekly, Vec::new());
    refused.refused = vec!["e0@dav.example.org".into()];
    refused.errors = vec!["Meeting 0, that week: the server refused: Set action is invalid for property.; the server's copy is kept".into()];
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(refused) });
    assert_eq!(parts(&s), [(None, false)], "the series as the server has it");
}

/// Issue #365: an Exchange appointment that names no zone is in the computer's, so that its
/// series keeps its time of day there when summer time ends (it was taken as UTC, an hour
/// off); one in a zone, UTC too, and an all-day one stay as they came.
#[test]
fn an_exchange_appointment_with_no_zone_is_in_the_computers() {
    let mut s = Session::open(Some(temp("no-zone")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.clock = s.clock.in_zone(mailcraft_model::zone::Zone::named("Europe/Berlin"));
    let account = json!({"email": "riley@studio.example", "password": "pw", "ews": "https://mail.studio.example/EWS/Exchange.asmx"});
    let id = s.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    let cal = mailcraft_model::pim::EWS_CALENDAR;
    // Mondays at 09:00 in Berlin, from before summer time ends (25 October 2026).
    let start = mailcraft_model::dates::days_from_civil(2026, 10, 19) * 86_400 + 7 * 3600;
    let part = |uid: &str, tzid: &str, all_day: bool| StoredEvent {
        calendar: cal.into(),
        href: uid.into(),
        etag: "1".into(),
        event: CalEvent {
            uid: uid.into(),
            summary: uid.into(),
            start,
            end: start + 1800,
            all_day,
            tzid: tzid.into(),
            rrule: Some("FREQ=WEEKLY;COUNT=3".into()),
            ..Default::default()
        },
        dirty: false,
    };
    let sync = DavSync {
        calendars: Some(vec![CalendarInfo { id: cal.into(), name: "Calendar".into(), ..Default::default() }]),
        synced_calendars: vec![cal.into()],
        events: vec![part("none", "", false), part("utc", "UTC", false), part("day", "", true)],
        checked: NOW,
        ..Default::default()
    };
    s.apply_dav(&id, &sync);
    let zone = |uid: &str| s.pim[&id].events.iter().find(|e| e.event.uid == uid).map(|e| e.event.tzid.clone());
    assert_eq!(zone("none").as_deref(), Some("Europe/Berlin"));
    assert_eq!(zone("utc").as_deref(), Some("UTC"));
    assert_eq!(zone("day").as_deref(), Some(""));
    let none: Vec<&CalEvent> = s.pim[&id].events.iter().filter(|e| e.event.uid == "none").map(|e| &e.event).collect();
    let after = mailcraft_model::ical::occurrences(&none, start + 86_400, start + 9 * 86_400);
    assert_eq!(after.iter().map(|o| o.start).collect::<Vec<_>>(), [start + 7 * 86_400 + 3600], "09:00 in winter time too");
}
