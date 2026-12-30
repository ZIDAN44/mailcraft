use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use super::*;

fn spawn_mock(handler: impl Fn(String, String) -> (u16, String) + Send + 'static, count: usize) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for stream in listener.incoming().take(count) {
            let Ok(mut s) = stream else { break };
            let mut buf = Vec::new();
            let mut chunk = [0u8; 4096];
            let mut content_len: Option<usize> = None;
            let mut header_end: Option<usize> = None;
            loop {
                match s.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buf.extend_from_slice(&chunk[..n]);
                        if header_end.is_none()
                            && let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n")
                        {
                            let end = pos + 4;
                            header_end = Some(end);
                            let head = String::from_utf8_lossy(&buf[..pos]);
                            content_len = head.lines().find_map(|l| {
                                let (k, v) = l.split_once(':')?;
                                k.trim().eq_ignore_ascii_case("content-length").then(|| v.trim().parse().ok()).flatten()
                            });
                        }
                        if let Some(end) = header_end {
                            let need = content_len.unwrap_or(0);
                            if buf.len() >= end + need {
                                break;
                            }
                        }
                    }
                }
            }
            let raw = String::from_utf8_lossy(&buf).to_string();
            let req_line = raw.lines().next().unwrap_or("").to_string();
            let body = raw.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
            let (status, resp_body) = handler(req_line, body);
            let resp = format!(
                "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                resp_body.len()
            );
            let _ = s.write_all(resp.as_bytes());
            let _ = s.flush();
        }
    });
    format!("http://127.0.0.1:{port}")
}

#[test]
fn refuses_plain_http_for_non_loopback() {
    assert!(GooglePimClient::with_bases("tok", "http://example.com/cal", "https://people.googleapis.com/v1").is_err());
}

#[test]
fn parses_and_encodes_google_event_and_contact() {
    let ev_json = json!({
        "id": "ev1",
        "iCalUID": "ev1@google.com",
        "etag": "\"e1\"",
        "summary": "Standup",
        "location": "Room A",
        "start": { "dateTime": "2026-12-24T09:00:00Z" },
        "end": { "dateTime": "2026-12-24T09:30:00Z" },
        "recurrence": ["RRULE:FREQ=DAILY"]
    });
    let parsed = parse_google_event("primary", &ev_json).unwrap();
    assert_eq!(parsed.event.summary, "Standup");
    assert_eq!(parsed.event.rrule.as_deref(), Some("FREQ=DAILY"));
    assert!(!parsed.event.all_day);
    let encoded = encode_google_event(&parsed.event);
    assert_eq!(encoded["summary"], "Standup");
    assert_eq!(encoded["recurrence"][0], "RRULE:FREQ=DAILY");

    let person_json = json!({
        "resourceName": "people/c123",
        "etag": "%abc",
        "names": [{ "displayName": "Ada Lovelace", "givenName": "Ada", "familyName": "Lovelace" }],
        "emailAddresses": [{ "value": "ada@example.org", "type": "work" }],
        "phoneNumbers": [{ "value": "+33123456789", "type": "mobile" }],
        "organizations": [{ "name": "Analytical", "title": "Engineer" }],
        "biographies": [{ "value": "Pioneer" }]
    });
    let card = parse_google_contact(&person_json).unwrap();
    assert_eq!(card.href, "gpeople:people/c123");
    assert_eq!(card.card.display(), "Ada Lovelace");
    assert_eq!(card.card.emails[0].value, "ada@example.org");
    let card_enc = encode_google_contact(&card.card);
    assert_eq!(card_enc["names"][0]["givenName"], "Ada");
}

#[test]
fn encodes_name_only_contacts_with_unstructured_name() {
    let name_only = Card { uid: "c2".into(), name: "Acme Support".into(), ..Card::default() };
    let enc = encode_google_contact(&name_only);
    assert_eq!(enc["names"][0]["unstructuredName"], "Acme Support");
    assert!(enc["names"][0].get("displayName").is_none());
}

#[test]
fn round_trips_rrule_exdate_and_rdate() {
    let ev_json = json!({
        "id": "rec1",
        "summary": "Daily",
        "start": { "dateTime": "2026-12-24T09:00:00Z" },
        "end": { "dateTime": "2026-12-24T09:30:00Z" },
        "recurrence": [
            "RRULE:FREQ=DAILY",
            "EXDATE:20261225T090000Z",
            "RDATE:20261231T100000Z"
        ]
    });
    let parsed = parse_google_event("primary", &ev_json).unwrap();
    assert_eq!(parsed.event.exdates.len(), 1);
    assert_eq!(parsed.event.rdates.len(), 1);
    let encoded = encode_google_event(&parsed.event);
    let rec = encoded["recurrence"].as_array().unwrap();
    assert!(rec.iter().any(|v| v == "RRULE:FREQ=DAILY"));
    assert!(rec.iter().any(|v| v == "EXDATE:20261225T090000Z"));
    assert!(rec.iter().any(|v| v == "RDATE:20261231T100000Z"));
    // Removing recurrence sends empty array so PATCH clears stale values.
    let mut cleared = parsed.event;
    cleared.rrule = None;
    cleared.exdates.clear();
    cleared.rdates.clear();
    assert_eq!(encode_google_event(&cleared)["recurrence"], json!([]));
}

#[test]
fn treats_quota_403_as_retryable_later_error() {
    let base = spawn_mock(
        |_line, _body| {
            (
                403,
                json!({
                    "error": { "errors": [{ "reason": "userRateLimitExceeded" }] }
                })
                .to_string(),
            )
        },
        1,
    );
    let client = GooglePimClient::with_bases("tok", &base, &base).unwrap();
    let err = client.get_json(&format!("{base}/users/me/calendarList")).unwrap_err();
    assert!(matches!(err, NetError::Later(_)), "expected NetError::Later, got {err:?}");
}

#[test]
fn pushes_create_with_ical_uid_patch_on_edit_and_move_on_calendar_change() {
    use std::sync::{Arc, Mutex};
    let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
    let seen_c = seen.clone();
    let base = spawn_mock(
        move |line, body| {
            seen_c.lock().unwrap().push((line.clone(), body.clone()));
            if line.starts_with("POST /calendars/calA/events ") {
                (200, json!({ "id": "srv1", "etag": "\"v1\"" }).to_string())
            } else if line.starts_with("PATCH /calendars/calA/events/srv1 ") {
                (200, json!({ "id": "srv1", "etag": "\"v2\"" }).to_string())
            } else if line.starts_with("POST /calendars/calA/events/srv1/move?destination=calB ") {
                (200, json!({ "id": "srv1", "etag": "\"v3\"" }).to_string())
            } else if line.starts_with("PATCH /calendars/calB/events/srv1 ") {
                (200, json!({ "id": "srv1", "etag": "\"v4\"" }).to_string())
            } else {
                (404, "{}".into())
            }
        },
        4,
    );
    let client = GooglePimClient::with_bases("tok", &base, &base).unwrap();
    let ev = CalEvent { uid: "local-uid-1".into(), summary: "Hello".into(), start: 1_800_000_000, end: 1_800_003_600, ..Default::default() };
    let PushOutcome::Done(created) =
        push_event(&client, &StoredEvent { calendar: "calA".into(), event: ev, dirty: true, ..Default::default() }).unwrap()
    else {
        panic!("expected PushOutcome::Done");
    };
    assert_eq!(created.href, "gcal:calA/srv1");

    let mut edited = created;
    edited.event.summary = "Updated".into();
    let PushOutcome::Done(patched) = push_event(&client, &edited).unwrap() else {
        panic!("expected PushOutcome::Done");
    };
    assert_eq!(patched.etag, "\"v2\"");

    let mut moved = patched;
    moved.calendar = "calB".into();
    let PushOutcome::Done(moved_res) = push_event(&client, &moved).unwrap() else {
        panic!("expected PushOutcome::Done");
    };
    assert_eq!(moved_res.href, "gcal:calB/srv1");

    let log = seen.lock().unwrap();
    assert!(log[0].1.contains("\"iCalUID\":\"local-uid-1\""), "create must send iCalUID: {}", log[0].1);
    assert!(log[1].0.starts_with("PATCH /calendars/calA/events/srv1 "), "edit must use PATCH: {}", log[1].0);
    assert!(!log[1].1.contains("iCalUID"), "edit must not overwrite iCalUID: {}", log[1].1);
    assert!(log[2].0.contains("/move?destination=calB"), "move must use move endpoint: {}", log[2].0);
}

#[test]
fn retains_destination_href_when_patch_fails_after_move() {
    let base = spawn_mock(
        |line, _body| {
            if line.starts_with("POST /calendars/calA/events/srv1/move?destination=calB ") {
                (200, json!({ "id": "srv1-moved", "etag": "\"v3\"" }).to_string())
            } else if line.starts_with("PATCH /calendars/calB/events/srv1-moved ") {
                (500, "{}".into())
            } else {
                (404, "{}".into())
            }
        },
        2,
    );
    let client = GooglePimClient::with_bases("tok", &base, &base).unwrap();
    let moved_input = StoredEvent {
        calendar: "calB".into(),
        href: "gcal:calA/srv1".into(),
        etag: "\"v2\"".into(),
        event: CalEvent { uid: "u1".into(), summary: "Moved".into(), start: 1_800_000_000, end: 1_800_003_600, ..Default::default() },
        dirty: true,
    };
    let PushOutcome::PartialMove { moved, error } = push_event(&client, &moved_input).unwrap() else {
        panic!("expected PushOutcome::PartialMove");
    };
    assert_eq!(moved.calendar, "calB");
    assert_eq!(moved.href, "gcal:calB/srv1-moved");
    assert_eq!(moved.etag, "\"v3\"");
    assert!(moved.dirty, "unfinished PATCH must remain dirty for retry at destination");
    assert!(matches!(error, NetError::No(_)));
}

#[test]
fn syncs_events_and_contacts_against_mock_google_apis() {
    let base = spawn_mock(
        |line, _body| {
            if line.contains("/users/me/calendarList") {
                (
                    200,
                    json!({
                        "items": [{ "id": "primary", "summary": "Personal", "accessRole": "owner", "primary": true }]
                    })
                    .to_string(),
                )
            } else if line.contains("/calendars/primary/events") && line.starts_with("GET") {
                (
                    200,
                    json!({
                        "nextSyncToken": "cal-tok-2",
                        "items": [
                            {
                                "id": "e1",
                                "summary": "Sync Meeting",
                                "start": { "date": "2026-12-25" },
                                "end": { "date": "2026-12-26" }
                            },
                            {
                                "id": "e2",
                                "status": "cancelled"
                            }
                        ]
                    })
                    .to_string(),
                )
            } else if line.contains("/people/me/connections") {
                (
                    200,
                    json!({
                        "nextSyncToken": "ppl-tok-2",
                        "connections": [
                            {
                                "resourceName": "people/1",
                                "etag": "et1",
                                "names": [{ "displayName": "Grace Hopper" }],
                                "emailAddresses": [{ "value": "grace@example.org", "type": "work" }]
                            },
                            {
                                "resourceName": "people/2",
                                "metadata": { "deleted": true }
                            }
                        ]
                    })
                    .to_string(),
                )
            } else {
                (404, "{}".into())
            }
        },
        4,
    );
    let client = GooglePimClient::with_bases("test-token", &base, &base).unwrap();
    let sync_res = sync(&client, &Pim::default(), 1_800_000_000).unwrap();
    assert_eq!(sync_res.calendars.as_ref().map(|c| c.len()), Some(1));
    assert_eq!(sync_res.events.len(), 1);
    assert_eq!(sync_res.events[0].event.summary, "Sync Meeting");
    assert!(sync_res.events[0].event.all_day);
    assert_eq!(sync_res.cards.len(), 1);
    assert_eq!(sync_res.cards[0].card.display(), "Grace Hopper");
}
