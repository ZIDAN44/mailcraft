//! A repeating event's occurrences against the fake Graph: one deleted here is deleted there,
//! and those the series has lost there are read as taken out.

use mailcraft_model::pim::{Pim, StoredEvent};

use super::*;

/// 2026-11-02 09:00 UTC, a Monday: the weekly series' first occurrence.
const FIRST: i64 = 1_793_610_000;
const WEEK: i64 = 7 * 86_400;

/// The fake with a weekly series of six on Mondays at 09:00 UTC (`EV-weekly`), its occurrences
/// listed as Graph lists its instances: the third moved two hours later, the fifth lost already.
fn weekly() -> Data {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.calendars.push(("CAL1".into(), "Calendar".into()));
    let at = |t: i64| serde_json::json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
    d.events.push(serde_json::json!({
        "id": "EV-weekly", "iCalUId": "weekly-1", "calendar": "CAL1", "subject": "Stand-up", "changeKey": "ck1",
        "start": at(FIRST), "end": at(FIRST + 1800),
        "recurrence": {"pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"], "firstDayOfWeek": "sunday"},
            "range": {"type": "numbered", "startDate": "2026-11-02", "numberOfOccurrences": 6}},
    }));
    let instances = (0..6)
        .filter(|n| *n != 4)
        .map(|n| {
            let original = FIRST + n * WEEK;
            let start = if n == 2 { original + 2 * 3600 } else { original };
            serde_json::json!({"id": format!("EV-weekly-{}", n + 1), "start": at(start), "originalStart": mailcraft_model::dates::utc_stamp(original)})
        })
        .collect();
    d.instances.push(("EV-weekly".into(), instances));
    d.cancelled.push(("EV-weekly".into(), "OID.EV-weekly.2026-11-30".into()));
    d
}

/// One occurrence deleted here (the second), and one moved there (the third): each deleted on
/// the server, its instance found by when the series started it. The fifth, lost there already,
/// is read as taken out and asks for nothing more; read again, the series keeps all three out,
/// and nothing more is deleted.
#[test]
fn occurrences_deleted_here_are_deleted_on_graph_and_stay_out() {
    let server = serve(weekly());
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let first = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400, Zone::UTC).unwrap();
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    let series = first.events.iter().find(|e| e.href == "EV-weekly").unwrap().clone();
    assert_eq!(series.event.exdates, [FIRST + 4 * WEEK], "lost there, out here");
    let mut changed = StoredEvent { dirty: true, ..series };
    changed.event.exdates.extend([FIRST + WEEK, FIRST + 2 * WEEK]);
    let pim = Pim { events: vec![changed], ..Default::default() };
    let second = crate::graph_pim::sync(&c, &pim, FIRST - 86_000, Zone::UTC).unwrap();
    assert!(second.errors.is_empty(), "{:?}", second.errors);
    {
        let d = server.data.lock().unwrap();
        let left: Vec<&str> = d.instances[0].1.iter().filter_map(|o| o["id"].as_str()).collect();
        assert_eq!(left, ["EV-weekly-1", "EV-weekly-4", "EV-weekly-6"]);
        let deletes: Vec<&String> = d.calls.iter().filter(|c| c.starts_with("DELETE")).collect();
        assert_eq!(deletes.len(), 2, "{deletes:?}");
    }
    let back = second.events.iter().find(|e| e.href == "EV-weekly").unwrap();
    let mut out = back.event.exdates.clone();
    out.sort_unstable();
    assert_eq!(out, [FIRST + WEEK, FIRST + 2 * WEEK, FIRST + 4 * WEEK]);
    // Read again: still out, and nothing more deleted.
    let third = crate::graph_pim::sync(&c, &Pim { events: vec![back.clone()], ..Default::default() }, FIRST, Zone::UTC).unwrap();
    assert_eq!(third.events.iter().find(|e| e.href == "EV-weekly").unwrap().event.exdates.len(), 3);
    assert_eq!(server.data.lock().unwrap().calls.iter().filter(|c| c.starts_with("DELETE")).count(), 2);
}

/// An occurrence taken out here that the server has no instance of (gone already, unlisted) is
/// done, not an error at every sync; nothing else of the series is deleted.
#[test]
fn an_occurrence_already_gone_on_graph_is_done() {
    let mut d = weekly();
    d.instances[0].1.retain(|o| o["id"] != "EV-weekly-2");
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let read = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400, Zone::UTC).unwrap();
    let mut changed = StoredEvent { dirty: true, ..read.events.iter().find(|e| e.href == "EV-weekly").unwrap().clone() };
    changed.event.exdates.push(FIRST + WEEK);
    let sync = crate::graph_pim::sync(&c, &Pim { events: vec![changed], ..Default::default() }, FIRST - 86_000, Zone::UTC).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.pushed_events.len(), 1);
    let d = server.data.lock().unwrap();
    assert!(!d.calls.iter().any(|c| c.starts_with("DELETE")), "{:?}", d.calls);
    assert_eq!(d.instances[0].1.len(), 4);
}

/// Issue #204 on Graph: an occurrence changed in Outlook (the fourth, an hour later in Room 2) is
/// read as that occurrence of the series, by when the series started it, with the series' uid;
/// an occurrence changed here (the second, moved and renamed) changes its instance there, not a
/// new event beside the series, and comes back as the series' changed occurrence. One changed
/// here that the series there has lost is left to the server's copy.
#[test]
fn changed_occurrences_go_both_ways_through_graph() {
    let mut d = weekly();
    let at = |t: i64| serde_json::json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
    let fourth = FIRST + 3 * WEEK;
    let changed = d.instances[0].1.iter_mut().find(|o| o["id"] == "EV-weekly-4").unwrap();
    for (k, v) in [
        ("type", serde_json::json!("exception")),
        ("iCalUId", serde_json::json!("its-own")),
        ("subject", serde_json::json!("Stand-up (Room 2)")),
        ("start", at(fourth + 3600)),
        ("end", at(fourth + 5400)),
        ("changeKey", serde_json::json!("ck-4")),
    ] {
        changed[k] = v;
    }
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let read = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400, Zone::UTC).unwrap();
    assert!(read.errors.is_empty(), "{:?}", read.errors);
    let parts: Vec<&StoredEvent> = read.events.iter().filter(|e| e.event.uid == "weekly-1").collect();
    assert_eq!(parts.len(), 2, "{parts:?}");
    let four = parts.iter().find(|e| e.event.recurrence_id.is_some()).unwrap();
    assert_eq!((four.event.recurrence_id, four.event.start, four.href.as_str()), (Some(fourth), fourth + 3600, "EV-weekly-4"));
    assert_eq!((four.event.summary.as_str(), four.event.rrule.as_deref()), ("Stand-up (Room 2)", None));
    // The second changed here.
    let series = read.events.iter().find(|e| e.href == "EV-weekly").unwrap().clone();
    let second = FIRST + WEEK;
    let mut moved = StoredEvent { href: String::new(), etag: String::new(), dirty: true, ..series.clone() };
    moved.event = mailcraft_model::ical::CalEvent {
        recurrence_id: Some(second),
        rrule: None,
        exdates: Vec::new(),
        summary: "Stand-up (moved)".into(),
        start: second + 1800,
        end: second + 3600,
        ..series.event.clone()
    };
    // And one the series there has lost (the fifth).
    let lost = StoredEvent {
        event: mailcraft_model::ical::CalEvent { recurrence_id: Some(FIRST + 4 * WEEK), start: FIRST + 4 * WEEK, ..moved.event.clone() },
        ..moved.clone()
    };
    let pim = Pim { events: vec![series, moved, lost], ..Default::default() };
    let sync = crate::graph_pim::sync(&c, &pim, FIRST - 86_000, Zone::UTC).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.refused, ["weekly-1"], "the lost one left to the server's copy");
    {
        let d = server.data.lock().unwrap();
        assert!(!d.calls.iter().any(|c| c.starts_with("POST /me/calendars")), "no new event: {:?}", d.calls);
        assert_eq!(d.events.len(), 1);
        let two = d.instances[0].1.iter().find(|o| o["id"] == "EV-weekly-2").unwrap();
        assert_eq!((two["subject"].as_str(), two["type"].as_str()), (Some("Stand-up (moved)"), Some("exception")));
    }
    let stored = sync.pushed_events.iter().find(|e| e.event.recurrence_id == Some(second)).unwrap();
    assert_eq!(stored.href, "EV-weekly-2");
    let back = sync.events.iter().find(|e| e.event.uid == "weekly-1" && e.event.recurrence_id == Some(second)).unwrap();
    assert_eq!((back.event.summary.as_str(), back.event.start), ("Stand-up (moved)", second + 1800));
}

/// A series made here with one occurrence changed before it was first sent (a calendar file
/// opened, #506): the series is made, under the uid the server gives it, and the occurrence waits,
/// refused nothing; under that uid (the engine's `apply_dav` gives it) it's changed there next.
#[test]
fn a_new_series_and_its_changed_occurrence_reach_graph() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.calendars.push(("CAL1".into(), "Calendar".into()));
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap();
    let made = mailcraft_model::ical::CalEvent {
        uid: "made@here.example".into(),
        summary: "Stand-up".into(),
        start: FIRST,
        end: FIRST + 1800,
        rrule: Some("FREQ=WEEKLY;COUNT=6;BYDAY=MO".into()),
        ..Default::default()
    };
    let second = FIRST + WEEK;
    let moved = mailcraft_model::ical::CalEvent {
        rrule: None,
        recurrence_id: Some(second),
        summary: "Stand-up (moved)".into(),
        start: second + 1800,
        end: second + 3600,
        ..made.clone()
    };
    let part = |event| StoredEvent { calendar: "CAL1".into(), event, dirty: true, ..Default::default() };
    let pim = Pim { events: vec![part(made), part(moved.clone())], ..Default::default() };
    let first = crate::graph_pim::sync(&c, &pim, FIRST - 86_400, Zone::UTC).unwrap();
    assert!(first.errors.is_empty() && first.refused.is_empty(), "{:?} {:?}", first.errors, first.refused);
    assert_eq!(first.pushed_events.len(), 1, "the series alone: {:?}", first.pushed_events);
    let series = first.events.iter().find(|e| e.event.summary == "Stand-up").unwrap().clone();
    assert_ne!(series.event.uid, "made@here.example");
    // The server lists the occurrences of the series it made.
    {
        let mut d = server.data.lock().unwrap();
        assert_eq!(d.events.len(), 1, "no event of its own for the occurrence");
        let at = |t: i64| serde_json::json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
        let all = (0..6)
            .map(|n| FIRST + n * WEEK)
            .map(|t| serde_json::json!({"id": format!("{}-{t}", series.href), "start": at(t), "originalStart": mailcraft_model::dates::utc_stamp(t)}))
            .collect();
        d.instances.push((series.href.clone(), all));
    }
    let moved = part(mailcraft_model::ical::CalEvent { uid: series.event.uid.clone(), ..moved });
    let pim = Pim { events: vec![series.clone(), moved], ..Default::default() };
    let next = crate::graph_pim::sync(&c, &pim, FIRST - 86_000, Zone::UTC).unwrap();
    assert!(next.errors.is_empty() && next.refused.is_empty(), "{:?} {:?}", next.errors, next.refused);
    let d = server.data.lock().unwrap();
    let there = d.instances[0].1.iter().find(|o| o["id"] == format!("{}-{second}", series.href)).unwrap();
    assert_eq!((there["subject"].as_str(), there["type"].as_str()), (Some("Stand-up (moved)"), Some("exception")));
}
