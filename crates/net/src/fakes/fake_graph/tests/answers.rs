//! Meetings answered on a Microsoft 365 account against the fake Graph: each answer given on the
//! server's copy, as Outlook gives it there, and mailed by MailCraft only where that copy can't
//! take one.

use mailcraft_model::pim::{Pim, StoredEvent};
use serde_json::json;

use super::*;

/// 2026-11-02 09:00 UTC, a Monday.
const FIRST: i64 = 1_793_610_000;
const WEEK: i64 = 7 * 86_400;
const ME: &str = "me@contoso.example";

/// A meeting Zoe organizes with the user invited, not answered yet, as Graph has it in the user's
/// calendar: `extra` its other fields.
fn meeting(id: &str, subject: &str, start: i64, extra: Value) -> Value {
    let at = |t: i64| json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
    let mut v = json!({
        "id": id, "iCalUId": format!("uid-{id}"), "calendar": "CAL1", "subject": subject, "changeKey": "ck1",
        "start": at(start), "end": at(start + 1800),
        "organizer": {"emailAddress": {"name": "Zoe", "address": "zoe@contoso.example"}},
        "attendees": [{"type": "required", "status": {"response": "none"}, "emailAddress": {"name": "Me", "address": ME}}],
        "responseStatus": {"response": "notResponded"}, "isOrganizer": false,
    });
    for (k, x) in extra.as_object().cloned().unwrap_or_default() {
        v[k.as_str()] = x;
    }
    v
}

/// The user's answer `partstat` in the meeting `id` as read, to be sent.
fn answered(read: &[StoredEvent], href: &str, partstat: &str) -> StoredEvent {
    let mut e = read.iter().find(|e| e.href == href).unwrap().clone();
    e.event.attendees.iter_mut().filter(|a| a.email == ME).for_each(|a| a.partstat = partstat.into());
    e.dirty = true;
    e
}

/// Accepted, tentatively accepted and declined here, each answer goes as Graph's own on its copy
/// (the series, one occurrence's instance), sent to the organizer unless they asked for none,
/// and isn't left for MailCraft to mail; read back, the answers stay, the declined meeting and
/// occurrence gone from the calendar. A copy that's the user's own there (put in the calendar
/// from the invitation's mail) can't take one: it's said, for MailCraft to mail.
#[test]
fn answers_are_given_on_graphs_copies() {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"));
    d.calendars.push(("CAL1".into(), "Calendar".into()));
    let weekly = json!({"recurrence": {"pattern": {"type": "weekly", "interval": 1, "daysOfWeek": ["monday"]},
        "range": {"type": "numbered", "startDate": "2026-11-02", "numberOfOccurrences": 4}}});
    d.events.push(meeting("EV-weekly", "Stand-up", FIRST, weekly));
    d.events.push(meeting("EV-quiet", "Town hall", FIRST + 3600, json!({"responseRequested": false})));
    d.events.push(meeting("EV-no", "Offsite", FIRST + 7200, json!({})));
    d.events.push(meeting("EV-own", "Lunch", FIRST + 10_800, json!({"isOrganizer": true, "responseStatus": {"response": "organizer"}})));
    let at = |t: i64| json!({"dateTime": mailcraft_model::dates::utc_date_time(t), "timeZone": "UTC"});
    let instances = (0..4)
        .map(|n| {
            let start = FIRST + n * WEEK;
            json!({"id": format!("EV-weekly-{}", n + 1), "start": at(start), "originalStart": mailcraft_model::dates::utc_stamp(start),
                "responseStatus": {"response": "notResponded"}})
        })
        .collect();
    d.instances.push(("EV-weekly".into(), instances));
    let server = serve(d);
    let c = crate::graph::Client::connect(&server.base, TOKEN).unwrap().with_addresses([ME]);
    let read = crate::graph_pim::sync(&c, &Pim::default(), FIRST - 86_400, Zone::UTC).unwrap();
    assert!(read.errors.is_empty(), "{:?}", read.errors);
    let series = answered(&read.events, "EV-weekly", "ACCEPTED");
    let second = FIRST + WEEK;
    let mut one = StoredEvent { href: String::new(), etag: String::new(), ..answered(&read.events, "EV-weekly", "DECLINED") };
    one.event = mailcraft_model::ical::CalEvent { recurrence_id: Some(second), rrule: None, start: second, end: second + 1800, ..one.event };
    let pim = Pim {
        events: vec![
            series,
            one,
            answered(&read.events, "EV-quiet", "TENTATIVE"),
            answered(&read.events, "EV-no", "DECLINED"),
            answered(&read.events, "EV-own", "ACCEPTED"),
        ],
        ..Default::default()
    };
    let sync = crate::graph_pim::sync(&c, &pim, FIRST - 86_000, Zone::UTC).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    {
        let d = server.data.lock().unwrap();
        let given: Vec<(&str, &str, &Value)> = d.answered.iter().map(|(a, id, body)| (a.as_str(), id.as_str(), &body["sendResponse"])).collect();
        assert_eq!(
            given,
            [
                ("accept", "EV-weekly", &json!(true)),
                ("decline", "EV-weekly-2", &json!(true)),
                ("tentativelyAccept", "EV-quiet", &json!(false)),
                ("decline", "EV-no", &json!(true)),
            ]
        );
        assert!(!d.events.iter().any(|e| e["id"] == "EV-no"), "declined, gone from the calendar");
    }
    let own_uid = read.events.iter().find(|e| e.href == "EV-own").unwrap().event.uid.clone();
    assert_eq!(sync.mail_answers, [(own_uid, None)]);
    assert_eq!(sync.pushed_events.len(), 5, "each done: {:?}", sync.pushed_events);
    // Read back: the answers are the server's now.
    let mine = |href: &str| {
        let e = sync.events.iter().find(|e| e.href == href && e.event.recurrence_id.is_none()).unwrap();
        e.event.attendees.iter().find(|a| a.email == ME).unwrap().partstat.clone()
    };
    assert_eq!((mine("EV-weekly"), mine("EV-quiet")), ("ACCEPTED".to_string(), "TENTATIVE".to_string()));
    assert!(!sync.events.iter().any(|e| e.href == "EV-no"));
    let back = sync.events.iter().find(|e| e.href == "EV-weekly").unwrap();
    assert_eq!(back.event.exdates, [second], "the occurrence declined, out of the series");
    // Nothing more is given.
    let again = crate::graph_pim::sync(&c, &Pim { events: sync.events.clone(), ..Default::default() }, FIRST, Zone::UTC).unwrap();
    assert!(again.errors.is_empty() && again.mail_answers.is_empty(), "{again:?}");
    assert_eq!(server.data.lock().unwrap().answered.len(), 4);
}
