/// A Teams meeting through Graph: its join address from `onlineMeeting`, not only its body.
#[test]
fn a_teams_meetings_join_address_is_kept() {
    let v = serde_json::json!({
        "iCalUId": "t1", "subject": "Sync", "isAllDay": false,
        "start": {"dateTime": "2026-10-20T13:00:00.0000000", "timeZone": "UTC"},
        "end": {"dateTime": "2026-10-20T13:30:00.0000000", "timeZone": "UTC"},
        "body": {"contentType": "text", "content": "See you"},
        "onlineMeeting": {"joinUrl": "https://teams.microsoft.com/l/meetup-join/19%3ameeting_g%40thread.v2/0"}
    });
    let e = event_of(&v).unwrap();
    assert_eq!(e.join_link().as_deref(), Some("https://teams.microsoft.com/l/meetup-join/19%3ameeting_g%40thread.v2/0"));
    let odd = serde_json::json!({"iCalUId": "t2", "start": {"dateTime": "2026-10-20T13:00:00", "timeZone": "UTC"}, "onlineMeeting": {"joinUrl": "javascript:alert(1)"}});
    assert_eq!(event_of(&odd).unwrap().join_url, "");
}

use super::*;

#[test]
fn recurrences_both_ways() {
    let weekly = json!({"pattern": {"type": "weekly", "interval": 2, "daysOfWeek": ["monday", "wednesday"]}, "range": {"type": "endDate", "startDate": "2026-10-01", "endDate": "2026-12-31"}});
    assert_eq!(rrule_of(&weekly).as_deref(), Some("FREQ=WEEKLY;BYDAY=MO,WE;INTERVAL=2;UNTIL=20261231T235959Z"));
    let monthly = json!({"pattern": {"type": "relativeMonthly", "interval": 1, "daysOfWeek": ["friday"], "index": "last"}, "range": {"type": "numbered", "numberOfOccurrences": 6}});
    assert_eq!(rrule_of(&monthly).as_deref(), Some("FREQ=MONTHLY;BYDAY=-1FR;COUNT=6"));
    let yearly = json!({"pattern": {"type": "absoluteYearly", "month": 3, "dayOfMonth": 14}, "range": {"type": "noEnd"}});
    assert_eq!(rrule_of(&yearly).as_deref(), Some("FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=14"));
    assert_eq!(rrule_of(&json!({"pattern": {"type": "hourly"}})), None);
    // And back.
    let start = mailcraft_jmap::utc_date("2026-10-05T09:00:00Z").unwrap();
    let r = recurrence_of("FREQ=WEEKLY;BYDAY=MO,WE;INTERVAL=2;UNTIL=20261231T235959Z", start).unwrap();
    assert_eq!(r["pattern"]["daysOfWeek"], json!(["monday", "wednesday"]));
    assert_eq!((r["pattern"]["interval"].as_u64(), r["range"]["endDate"].as_str()), (Some(2), Some("2026-12-31")));
    let r = recurrence_of("FREQ=MONTHLY;BYDAY=-1FR;COUNT=6", start).unwrap();
    assert_eq!(
        (r["pattern"]["type"].as_str(), r["pattern"]["index"].as_str(), r["range"]["numberOfOccurrences"].as_u64()),
        (Some("relativeMonthly"), Some("last"), Some(6))
    );
    let r = recurrence_of("FREQ=WEEKLY", start).unwrap();
    assert_eq!(r["pattern"]["daysOfWeek"], json!(["monday"]), "the start's own day");
    assert!(recurrence_of("FREQ=SECONDLY", start).is_none() && recurrence_of("junk", start).is_none());
    // Found in a second review: the nth of several weekdays, and the 31st or the month's
    // last, as a data file's reader writes them, are said to Exchange as they are (the
    // last weekday went as the first, the 31st as the day the series began), and read
    // from it the same way.
    let r = recurrence_of("FREQ=MONTHLY;INTERVAL=1;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", start).unwrap();
    assert_eq!((r["pattern"]["type"].as_str(), r["pattern"]["index"].as_str()), (Some("relativeMonthly"), Some("last")));
    assert_eq!(r["pattern"]["daysOfWeek"].as_array().map(Vec::len), Some(5));
    assert_eq!(rrule_of(&r).unwrap(), "FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1");
    let r = recurrence_of("FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1", start).unwrap();
    assert_eq!((r["pattern"]["type"].as_str(), r["pattern"]["dayOfMonth"].as_u64()), (Some("absoluteMonthly"), Some(31)));
    assert_eq!(rrule_of(&r).unwrap(), "FREQ=MONTHLY;BYMONTHDAY=28,29,30,31;BYSETPOS=-1");
    // The day weeks start on goes both ways; Monday needn't be said.
    let r = recurrence_of("FREQ=WEEKLY;INTERVAL=2;BYDAY=SA,SU;WKST=SU", start).unwrap();
    assert_eq!(r["pattern"]["firstDayOfWeek"], "sunday");
    assert_eq!(rrule_of(&r).unwrap(), "FREQ=WEEKLY;BYDAY=SA,SU;WKST=SU;INTERVAL=2");
    let r = recurrence_of("FREQ=WEEKLY;INTERVAL=2;BYDAY=MO", start).unwrap();
    assert_eq!(r["pattern"]["firstDayOfWeek"], "monday");
    assert_eq!(rrule_of(&r).unwrap(), "FREQ=WEEKLY;BYDAY=MO;INTERVAL=2");
    // An end that isn't a date is no end, and never a panic (found in review).
    for odd in ["202\u{e9}1231", "\u{e9}\u{e9}\u{e9}\u{e9}", "2026123", "2026-12-31", "\u{1F600}\u{1F600}", ""] {
        let r = recurrence_of(&format!("FREQ=DAILY;UNTIL={odd}"), start).unwrap();
        assert_eq!(r["range"]["type"], "noEnd", "{odd}");
    }
}

/// Issue #25: an online meeting added in MailCraft goes to Graph in the place and the
/// notes (Graph has no `CONFERENCE`); Exchange gives the notes back as HTML, and the block
/// read from it is still found, joined and taken out.
#[test]
fn an_online_meeting_goes_through_graph_in_its_place_and_notes() {
    use mailcraft_model::ical::{MeetingLabels, MeetingRoom};
    let room = MeetingRoom::new("Jitsi", "https://meet.example.edu/rooms/abc-def-ghi", "42", "").unwrap();
    let mut e = CalEvent {
        uid: "g1".into(),
        summary: "Seminar".into(),
        description: "Bring the slides".into(),
        start: 1_800_000_000,
        end: 1_800_003_600,
        ..Default::default()
    };
    e.add_online_meeting(&room, &MeetingLabels::default());
    let sent = event_json(&e);
    assert_eq!(sent["location"]["displayName"], room.url);
    let text = sent["body"]["content"].as_str().unwrap();
    // As Exchange keeps a text body: HTML, a line a paragraph or a break, links made links.
    let html = format!(
        "<html><body><div>{}</div></body></html>",
        text.lines()
            .map(|l| if l.contains("https://") { l.replace(&room.url, &format!("<a href=\"{0}\">{0}</a>", room.url)) } else { l.to_string() })
            .collect::<Vec<_>>()
            .join("<br>")
    );
    let v = json!({"iCalUId": "g1", "subject": "Seminar", "body": {"contentType": "html", "content": html},
        "start": {"dateTime": "2030-01-15T08:00:00", "timeZone": "UTC"}, "location": {"displayName": room.url}});
    let mut back = event_of(&v).unwrap();
    assert_eq!(back.join_link().as_deref(), Some(room.url.as_str()));
    assert!(back.description.contains("---- Online meeting ----"), "{}", back.description);
    assert!(back.remove_online_meeting());
    assert_eq!((back.description.trim(), back.location.as_str()), ("Bring the slides", ""), "{:?}", back.description);
}

#[test]
fn events_and_contacts_both_ways() {
    let v = json!({
        "id": "E1", "iCalUId": "uid-1", "subject": "Mix review", "changeKey": "ck1",
        "body": {"contentType": "html", "content": "<p>Bring the <b>stems</b></p>"},
        "start": {"dateTime": "2026-10-16T14:00:00.0000000", "timeZone": "UTC"},
        "end": {"dateTime": "2026-10-16T15:00:00.0000000", "timeZone": "UTC"},
        "location": {"displayName": "Lab"}, "categories": ["Clients", " ", "Mix"],
        "organizer": {"emailAddress": {"name": "Ana", "address": "ana@contoso.example"}},
        "attendees": [{"type": "required", "status": {"response": "tentativelyAccepted"}, "emailAddress": {"name": "Me", "address": "me@contoso.example"}},
                      {"type": "optional", "status": {"response": "none"}, "emailAddress": {"name": "Bo", "address": "bo@contoso.example"}},
                      {"type": "resource", "status": {"response": "accepted"}, "emailAddress": {"name": "Harbour room", "address": "harbour@contoso.example"}}],
    });
    let e = event_of(&v).unwrap();
    // Issue #293: the room stays a resource both ways.
    assert_eq!(
        e.attendees.iter().map(|a| (a.cutype.as_str(), a.partstat.as_str(), a.optional)).collect::<Vec<_>>(),
        [("", "TENTATIVE", false), ("", "NEEDS-ACTION", true), ("RESOURCE", "ACCEPTED", false)]
    );
    // Issue #429: an optional guest stays one.
    assert_eq!(
        event_json(&e)["attendees"].as_array().unwrap().iter().map(|a| a["type"].clone()).collect::<Vec<_>>(),
        [json!("required"), json!("optional"), json!("resource")]
    );
    assert_eq!((e.uid.as_str(), e.summary.as_str(), e.location.as_str()), ("uid-1", "Mix review", "Lab"));
    assert_eq!(e.end - e.start, 3600);
    assert!(e.description.contains("stems"));
    assert_eq!(e.attendees[0].partstat, "TENTATIVE");
    assert_eq!(e.organizer.as_ref().unwrap().email, "ana@contoso.example");
    assert_eq!(e.categories, ["Clients", "Mix"]);
    let back = event_json(&e);
    assert_eq!(back["start"]["dateTime"], "2026-10-16T14:00:00");
    assert_eq!(back["categories"], json!(["Clients", "Mix"]));
    assert_eq!(back["subject"], "Mix review");
    let all_day = CalEvent { all_day: true, start: e.start - 14 * 3600, end: e.start - 14 * 3600 + 86_400, ..e.clone() };
    assert_eq!(event_json(&all_day)["end"]["dateTime"], "2026-10-17T00:00:00");
    assert!(event_of(&json!({"id": "x"})).is_none(), "no start, no event");

    let c = json!({"id": "C1", "displayName": "Ana Lima", "givenName": "Ana", "surname": "Lima",
        "emailAddresses": [{"name": "Ana", "address": "ana@contoso.example"}], "businessPhones": ["+1 555 0100"],
        "mobilePhone": "+1 555 0101", "companyName": "Sound Lab", "jobTitle": "Mixer"});
    let card = card_of(&c).unwrap();
    assert_eq!(
        (card.display(), card.emails[0].value.as_str(), card.phones.len(), card.org.as_str()),
        ("Ana Lima".to_string(), "ana@contoso.example", 2, "Sound Lab")
    );
    let back = card_json(&card);
    assert_eq!((back["mobilePhone"].as_str(), back["businessPhones"][0].as_str()), (Some("+1 555 0101"), Some("+1 555 0100")));
}

/// Issue #32: Graph's sensitivity and showAs come in as the event's CLASS and Show as, and
/// go back as Graph names them; "unknown" and nonsense leave it busy.
#[test]
fn private_and_show_as_both_ways() {
    let base = json!({"id": "E1", "subject": "Doctor", "start": {"dateTime": "2026-10-16T14:00:00", "timeZone": "UTC"},
        "end": {"dateTime": "2026-10-16T15:00:00", "timeZone": "UTC"}});
    for (sens, show, p, st) in [
        ("normal", "busy", Privacy::Public, ShowAs::Busy),
        ("private", "free", Privacy::Private, ShowAs::Free),
        ("private", "oof", Privacy::Private, ShowAs::OutOfOffice),
        ("confidential", "workingElsewhere", Privacy::Confidential, ShowAs::WorkingElsewhere),
        ("normal", "tentative", Privacy::Public, ShowAs::Tentative),
        ("junk", "unknown", Privacy::Public, ShowAs::Busy),
    ] {
        let mut v = base.clone();
        v["sensitivity"] = json!(sens);
        v["showAs"] = json!(show);
        let e = event_of(&v).unwrap();
        assert_eq!((privacy(&e), show_as(&e)), (p, st), "{sens} {show}");
        let back = event_json(&e);
        assert_eq!(back["showAs"], json!(st.code()));
        let want = match p {
            Privacy::Public => "normal",
            Privacy::Private => "private",
            Privacy::Confidential => "confidential",
        };
        assert_eq!(back["sensitivity"], json!(want));
    }
    assert!(EVENT_FIELDS.contains("sensitivity") && EVENT_FIELDS.contains("showAs"), "asked for");
    // Personal: private here, personal again on the way back.
    let mut v = base.clone();
    v["sensitivity"] = json!("personal");
    let mut e = event_of(&v).unwrap();
    assert_eq!(privacy(&e), Privacy::Private);
    set_privacy(&mut e, Privacy::Private);
    assert_eq!(event_json(&e)["sensitivity"], json!("personal"));
    set_privacy(&mut e, Privacy::Public);
    assert_eq!(event_json(&e)["sensitivity"], json!("normal"));
}

/// Issue #365: an event's zone, as Graph names it (`originalStartTimeZone`), is the event's, so
/// that its series repeats at its time of day there; and one written goes in its zone, its rule
/// counted from its day there.
#[test]
fn an_events_zone_both_ways() {
    let read = |zone: &str| {
        let v = json!({
            "iCalUId": "z1", "subject": "Stand-up", "isAllDay": false, "originalStartTimeZone": zone,
            "start": {"dateTime": "2026-10-19T07:00:00.0000000", "timeZone": "UTC"},
            "end": {"dateTime": "2026-10-19T07:15:00.0000000", "timeZone": "UTC"}
        });
        event_of(&v).unwrap().tzid
    };
    assert_eq!(read("W. Europe Standard Time"), "Europe/Berlin");
    assert_eq!(read("Europe/Paris"), "Europe/Paris");
    assert_eq!(read("tzone://Microsoft/Utc"), "UTC");
    assert_eq!(read("tzone://Microsoft/Custom"), "", "not one MailCraft knows");

    // Mondays at 00:30 in Berlin: Sunday evenings in UTC.
    let start = mailcraft_jmap::utc_date("2026-10-18T22:30:00Z").unwrap();
    let e = CalEvent {
        summary: "Night run".into(),
        start,
        end: start + 1800,
        tzid: "Europe/Berlin".into(),
        rrule: Some("FREQ=WEEKLY".into()),
        ..Default::default()
    };
    let v = event_json(&e);
    assert_eq!(v["start"]["timeZone"], "W. Europe Standard Time", "{v}");
    assert!(v["start"]["dateTime"].as_str().unwrap().starts_with("2026-10-19T00:30:00"), "{v}");
    assert!(v["end"]["dateTime"].as_str().unwrap().starts_with("2026-10-19T01:00:00"), "{v}");
    assert_eq!(v["recurrence"]["pattern"]["daysOfWeek"], json!(["monday"]), "{v}");
    assert_eq!(v["recurrence"]["range"]["startDate"], "2026-10-19", "{v}");
    // In no zone: UTC, as before.
    let v = event_json(&CalEvent { tzid: String::new(), ..e });
    assert_eq!(v["start"]["timeZone"], "UTC", "{v}");
}
