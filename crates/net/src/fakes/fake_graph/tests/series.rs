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
    let first = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400).unwrap();
    assert!(first.errors.is_empty(), "{:?}", first.errors);
    let series = first.events.iter().find(|e| e.href == "EV-weekly").unwrap().clone();
    assert_eq!(series.event.exdates, [FIRST + 4 * WEEK], "lost there, out here");
    let mut changed = StoredEvent { dirty: true, ..series };
    changed.event.exdates.extend([FIRST + WEEK, FIRST + 2 * WEEK]);
    let pim = Pim { events: vec![changed], ..Default::default() };
    let second = crate::graph_pim::sync(&c, &pim, FIRST - 86_000).unwrap();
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
    let third = crate::graph_pim::sync(&c, &Pim { events: vec![back.clone()], ..Default::default() }, FIRST).unwrap();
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
    let read = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400).unwrap();
    let mut changed = StoredEvent { dirty: true, ..read.events.iter().find(|e| e.href == "EV-weekly").unwrap().clone() };
    changed.event.exdates.push(FIRST + WEEK);
    let sync = crate::graph_pim::sync(&c, &Pim { events: vec![changed], ..Default::default() }, FIRST - 86_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.pushed_events.len(), 1);
    let d = server.data.lock().unwrap();
    assert!(!d.calls.iter().any(|c| c.starts_with("DELETE")), "{:?}", d.calls);
    assert_eq!(d.instances[0].1.len(), 4);
}
