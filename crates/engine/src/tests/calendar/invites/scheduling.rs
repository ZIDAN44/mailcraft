//! Engine tests: meeting messages and a calendar server that schedules them itself (RFC 6638),
//! as SOGo, Stalwart, Nextcloud do. MailCraft stays the one that mails them, once the server has
//! the change; a guest's answer to a meeting the server put in the calendar is the server's to
//! send. Found against a real Mailcow, Stalwart and Radicale
//! (`apps/mailcraft-cli/tests/real_scheduling.rs`).

use mailcraft_model::ical::{self, Attendee, CalEvent};
use mailcraft_model::pim::{CalendarInfo, DavSync, StoredEvent};

use super::invite_placing::{OWN, account_parts, arrive, imap_session};
use super::*;

const ANN: &str = "ann@studio.example";

/// What the server said in a sync: whether it schedules, what it stored and deleted, and its
/// copies read again.
fn synced(s: &mut Session, id: &str, schedules: bool, pushed: Vec<StoredEvent>, events: Vec<StoredEvent>, deleted: Vec<String>) {
    let sync = DavSync {
        caldav_home: Some("https://dav.example.org/SOGo/dav/riley/Calendar/".into()),
        calendars: Some(vec![CalendarInfo { id: OWN.into(), name: "Personal Calendar".into(), ctag: "1".into(), ..Default::default() }]),
        events,
        synced_calendars: vec![OWN.into()],
        pushed_events: pushed,
        deleted,
        auto_schedule: Some(schedules),
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.into(), sync: Box::new(sync) });
}

/// The meeting messages sent: their method and calendar.
fn sent(s: &mut Session) -> Vec<(String, String)> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::Send { raw, .. } => {
                let text = String::from_utf8_lossy(&raw).to_string();
                // `method=REQUEST` or `method="REQUEST"` (RFC 2045 §5.1: the same).
                let method = text
                    .split("method=")
                    .nth(1)
                    .map(|m| m.trim_start_matches('"').chars().take_while(char::is_ascii_alphabetic).collect())
                    .unwrap_or_default();
                let ics = mailcraft_mime::parse(&raw)
                    .and_then(|p| {
                        p.attachments
                            .iter()
                            .find(|a| a.mime.starts_with("text/calendar"))
                            .and_then(|a| mailcraft_mime::attachment_data(&raw, a.index))
                    })
                    .map(|d| String::from_utf8_lossy(&d).to_string())
                    .unwrap_or_default();
                Some((method, ics))
            }
            _ => None,
        })
        .collect()
}

/// The stored copy of an event as the server has it now: its item, a new etag, and what the
/// server changed (`change`).
fn as_stored(s: &Session, id: &str, uid: &str, change: impl Fn(&mut CalEvent)) -> StoredEvent {
    let mine = account_parts(s, id, uid)[0].clone();
    let mut e = mine.event.clone();
    change(&mut e);
    StoredEvent { href: format!("{OWN}{uid}.ics"), etag: format!("\"{}\"", e.sequence + 7), event: e, dirty: false, ..mine }
}

/// The server stored what was sent (`pushed`), and its copy is read again.
fn stored(s: &mut Session, id: &str, uid: &str, change: impl Fn(&mut CalEvent)) {
    let server = as_stored(s, id, uid, change);
    let mine = account_parts(s, id, uid)[0].clone();
    let pushed = StoredEvent { href: server.href.clone(), etag: server.etag.clone(), dirty: false, ..mine };
    synced(s, id, true, vec![pushed], vec![server], Vec::new());
}

/// The user's meeting on a server that schedules: nothing is mailed until the server has it,
/// then the guests get the version it stored (SOGo raised its SEQUENCE: the copy it put in a
/// colleague's calendar is that one, so MailCraft's mail isn't "out of date" there). A change,
/// the same; the meeting called off, once the server deleted it.
#[test]
fn the_users_meeting_is_mailed_once_the_server_has_it() {
    let (mut s, id) = imap_session("sched-organizer");
    synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
    s.take_jobs();
    let uid = s
        .run("event.create", &json!({"account": id, "summary": "Planning", "start": "2026-11-10T10:00", "attendees": format!("Ann <{ANN}>")}))
        .unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(sent(&mut s).is_empty(), "not before the server has it");
    assert_eq!(s.pim[&id].notices.len(), 1);
    // The sync failed: still waiting.
    synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
    assert!(sent(&mut s).is_empty() && s.pim[&id].notices.len() == 1);
    stored(&mut s, &id, &uid, |e| e.sequence = 1);
    let mail = sent(&mut s);
    assert_eq!(mail.len(), 1, "{mail:?}");
    assert_eq!(mail[0].0, "REQUEST");
    assert!(mail[0].1.contains("SEQUENCE:1") && !mail[0].1.contains("SCHEDULE-AGENT"), "{}", mail[0].1);
    assert!(s.pim[&id].notices.is_empty());

    s.run("event.update", &json!({"uid": uid, "summary": "Planning (moved)"})).unwrap();
    assert!(sent(&mut s).is_empty());
    stored(&mut s, &id, &uid, |e| e.sequence = 3);
    let mail = sent(&mut s);
    assert!(mail.len() == 1 && mail[0].1.contains("SEQUENCE:3") && mail[0].1.contains("Planning (moved)"), "{mail:?}");

    s.run("event.delete", &json!({"uid": uid})).unwrap();
    assert!(sent(&mut s).is_empty(), "not before the server deleted it");
    let href = format!("{OWN}{uid}.ics");
    assert!(s.pim[&id].deleted.iter().any(|t| t.href == href));
    synced(&mut s, &id, true, Vec::new(), Vec::new(), vec![href]);
    let mail = sent(&mut s);
    assert!(mail.len() == 1 && mail[0].0 == "CANCEL" && mail[0].1.contains("SEQUENCE:4"), "{mail:?}");
}

/// Issue #293: a room on the server that schedules is the server's to book. MailCraft mails the
/// people once the server has the meeting, never the room, and the room's booking (the server's
/// `SCHEDULE-STATUS` on its line, as Nextcloud and Stalwart write it) isn't taken for the people
/// having been invited.
#[test]
fn a_room_is_booked_by_the_server_and_never_mailed() {
    const ROOM: &str = "harbour@studio.example";
    let (mut s, id) = imap_session("sched-room");
    synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
    let room = mailcraft_model::pim::rooms::Room { email: ROOM.into(), name: "Harbour room".into(), cutype: "ROOM".into() };
    s.apply(Event::Rooms { account: id.clone(), rooms: vec![room], error: None });
    s.take_jobs();
    let guests = format!("Ann <{ANN}>, Harbour room <{ROOM}>");
    let made = s.run("event.create", &json!({"account": id, "summary": "Planning", "start": "2026-11-10T10:00", "attendees": guests})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    // Stored as the sync stores the user's meeting (`SCHEDULE-AGENT=CLIENT`), then booked.
    let booked = |e: &mut CalEvent| {
        e.client_scheduled = true;
        if let Some(a) = e.attendees.iter_mut().find(|a| a.email == ROOM) {
            a.partstat = "ACCEPTED".into();
        }
    };
    let server = as_stored(&s, &id, &uid, booked);
    let written = ical::write_for_server(std::slice::from_ref(&server.event), NOW).replace("\r\n ", "");
    // The server's copy as it keeps it: the room booked by it.
    let kept = written.replace("ATTENDEE;CUTYPE=ROOM;", "ATTENDEE;CUTYPE=ROOM;SCHEDULE-STATUS=2.0;");
    let read = ical::parse(&kept, 0).events.remove(0);
    assert!(read.client_scheduled && !read.server_delivered, "{kept}");
    let mine = account_parts(&s, &id, &uid)[0].clone();
    let pushed = StoredEvent { href: server.href.clone(), etag: server.etag.clone(), dirty: false, ..mine };
    synced(&mut s, &id, true, vec![pushed], vec![StoredEvent { event: read, ..server }], Vec::new());
    let to: Vec<Vec<String>> = s
        .take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::Send { recipients, .. } => Some(recipients),
            _ => None,
        })
        .collect();
    assert_eq!(to, [vec![ANN.to_string()]], "Ann alone, by mail");
}

/// Called off before the server had it: the guests, never invited, hear nothing. And a server
/// that delivered the invitations itself after all (it says so: `SCHEDULE-STATUS`), though
/// asked not to: MailCraft doesn't send them again.
#[test]
fn nothing_is_mailed_twice_or_for_nothing() {
    let (mut s, id) = imap_session("sched-nothing");
    synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
    let create = |s: &mut Session, title: &str| {
        s.run("event.create", &json!({"account": id, "summary": title, "start": "2026-11-10T10:00", "attendees": ANN})).unwrap()["uid"]
            .as_str()
            .unwrap()
            .to_string()
    };
    let gone = create(&mut s, "Gone");
    s.run("event.delete", &json!({"uid": gone})).unwrap();
    assert!(sent(&mut s).is_empty() && s.pim[&id].notices.is_empty(), "{:?}", s.pim[&id].notices);

    let theirs = create(&mut s, "Delivered");
    stored(&mut s, &id, &theirs, |e| e.server_delivered = true);
    assert!(sent(&mut s).is_empty(), "the server sent them");
}

/// On a server that doesn't schedule, everything is mailed at once, as before.
#[test]
fn a_server_that_doesnt_schedule_changes_nothing() {
    let (mut s, id) = imap_session("sched-plain");
    synced(&mut s, &id, false, Vec::new(), Vec::new(), Vec::new());
    s.take_jobs();
    s.run("event.create", &json!({"account": id, "summary": "Planning", "start": "2026-11-10T10:00", "attendees": ANN})).unwrap();
    assert_eq!(sent(&mut s).len(), 1);
    assert!(s.pim[&id].notices.is_empty());
}

/// A meeting a colleague on the same server organised, as the server put it in the user's
/// calendar.
fn colleagues(uid: &str, partstat: &str) -> StoredEvent {
    let e = CalEvent {
        uid: uid.into(),
        summary: "Review".into(),
        start: NOW + 86_400,
        end: NOW + 90_000,
        organizer: Some(Attendee { email: ANN.into(), ..Default::default() }),
        attendees: vec![Attendee { email: "riley@studio.example".into(), partstat: partstat.into(), rsvp: true, ..Default::default() }],
        // Copied as the organizer's MailCraft stored it.
        client_scheduled: true,
        ..Default::default()
    };
    StoredEvent { calendar: OWN.into(), href: format!("{OWN}{uid}.ics"), etag: "\"1\"".into(), event: e, dirty: false }
}

/// A meeting the server put in the user's calendar: answered there, and the server takes the
/// answer to the organizer (SOGo mails it, or writes it in the organizer's copy). MailCraft
/// mailing it too gave the organizer two.
#[test]
fn an_answer_to_a_meeting_the_server_put_there_is_the_servers_to_send() {
    let (mut s, id) = imap_session("sched-delivered");
    synced(&mut s, &id, true, Vec::new(), vec![colleagues("c1", "NEEDS-ACTION")], Vec::new());
    s.take_jobs();
    s.run("event.respond", &json!({"uid": "c1", "answer": "accepted"})).unwrap();
    assert!(sent(&mut s).is_empty());
    stored(&mut s, &id, "c1", |_| {});
    assert!(sent(&mut s).is_empty(), "the server sends it");
    assert!(s.pim[&id].notices.is_empty());
    // Declined: deleted on the server, which tells the organizer.
    s.run("event.respond", &json!({"uid": "c1", "answer": "declined"})).unwrap();
    stored(&mut s, &id, "c1", |_| {});
    assert!(sent(&mut s).is_empty());
}

/// An invitation from elsewhere, put in the calendar by MailCraft (the copy is marked as the
/// guest's own): answered from the calendar, and again, MailCraft mails each answer once the
/// server has it.
#[test]
fn an_answer_to_a_guests_own_copy_is_mailed() {
    let (mut s, id) = imap_session("sched-guest-copy");
    let mut copy = colleagues("g1", "ACCEPTED");
    copy.event.organizer = Some(Attendee { email: "zoe@elsewhere.example".into(), ..Default::default() });
    ical::mark_guest_copy(&mut copy.event);
    synced(&mut s, &id, true, Vec::new(), vec![copy], Vec::new());
    assert_eq!(s.pim[&id].guest_copies, ["g1"], "learnt from the mark");
    s.take_jobs();
    s.run("event.respond", &json!({"uid": "g1", "answer": "tentative"})).unwrap();
    assert!(sent(&mut s).is_empty(), "not before the server has it");
    stored(&mut s, &id, "g1", |_| {});
    let mail = sent(&mut s);
    assert!(mail.len() == 1 && mail[0].0 == "REPLY", "{mail:?}");
    assert!(mail[0].1.contains("PARTSTAT=TENTATIVE") && !mail[0].1.contains(ical::GUEST_COPY), "{}", mail[0].1);
}

/// An invitation answered in its message before the calendar was read again: MailCraft can't
/// tell yet whether the server has the meeting (a colleague's) or not (from elsewhere). The
/// answer waits for the sync: the server had it, so it's the server's to send; it didn't, so
/// the copy MailCraft stored is the guest's own, and MailCraft mails it.
#[test]
fn an_answer_from_the_message_waits_to_know_who_sends_it() {
    for server_had_it in [true, false] {
        let (mut s, id) = imap_session(if server_had_it { "sched-msg-theirs" } else { "sched-msg-mine" });
        synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
        let inv = CalEvent { client_scheduled: false, ..colleagues("m1", "NEEDS-ACTION").event };
        let key = arrive(&mut s, &id, 1, "REQUEST", &[inv]);
        s.take_jobs();
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        assert!(sent(&mut s).is_empty());
        stored(&mut s, &id, "m1", |e| {
            if !server_had_it {
                ical::mark_guest_copy(e);
            }
        });
        let mail = sent(&mut s);
        assert_eq!(mail.len(), usize::from(!server_had_it), "{mail:?}");
    }
}

/// An invitation from elsewhere declined in its message, its copy stored on the server before:
/// the answer is mailed once the copy is deleted there (MailCraft's own copy, which the server
/// answers nothing for).
#[test]
fn a_guests_own_copy_declined_is_mailed_once_deleted() {
    let (mut s, id) = imap_session("sched-declined");
    let mut copy = colleagues("d1", "NEEDS-ACTION");
    copy.event.organizer = Some(Attendee { email: "zoe@studio.example".into(), ..Default::default() });
    ical::mark_guest_copy(&mut copy.event);
    synced(&mut s, &id, true, Vec::new(), vec![copy.clone()], Vec::new());
    let mut inv = copy.event.clone();
    inv.extra.clear();
    inv.client_scheduled = false;
    let key = arrive(&mut s, &id, 1, "REQUEST", &[inv]);
    s.take_jobs();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.run("invite.respond", &json!({"answer": "declined"})).unwrap();
    assert!(account_parts(&s, &id, "d1").is_empty());
    assert!(sent(&mut s).is_empty(), "not before it's deleted");
    synced(&mut s, &id, true, Vec::new(), Vec::new(), vec![copy.href.clone()]);
    let mail = sent(&mut s);
    assert!(mail.len() == 1 && mail[0].0 == "REPLY" && mail[0].1.contains("PARTSTAT=DECLINED"), "{mail:?}");
}

/// Microsoft Graph mails the invitations, changes and cancellations of a meeting stored there
/// itself ("When you create an event that includes attendees, the server sends invitations"):
/// MailCraft's own made two of each.
#[test]
fn graph_sends_the_users_meeting_itself() {
    let mut s = Session::open(Some(temp("sched-graph")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "ana@contoso.example", "graph": true})).unwrap()["account"].as_str().unwrap().to_string();
    let cal = "graph:calendar".to_string();
    let sync = DavSync {
        calendars: Some(vec![CalendarInfo { id: cal.clone(), name: "Calendar".into(), ..Default::default() }]),
        synced_calendars: vec![cal.clone()],
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    s.take_jobs();
    let uid = s.run("event.create", &json!({"account": id, "summary": "Planning", "start": "2026-11-10T10:00", "attendees": ANN})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(account_parts(&s, &id, &uid)[0].calendar, cal);
    s.run("event.update", &json!({"uid": uid, "summary": "Planning (moved)"})).unwrap();
    s.run("event.delete", &json!({"uid": uid})).unwrap();
    assert!(sent(&mut s).is_empty());
    assert!(s.pim[&id].notices.is_empty());
    // One occurrence of a series off: Graph deletes that occurrence (its instance) and cancels it
    // itself, as the whole meeting; MailCraft's own made two of it.
    let uid = s
        .run("event.create", &json!({"account": id, "summary": "Weekly", "start": "2026-11-10T10:00", "repeat": "weekly", "attendees": ANN}))
        .unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(sent(&mut s).is_empty());
    let week = account_parts(&s, &id, &uid)[0].event.start + 7 * 86_400;
    s.run("event.delete", &json!({"uid": uid, "occurrence": week})).unwrap();
    assert!(sent(&mut s).is_empty());
    assert!(s.pim[&id].notices.is_empty());
    let master = account_parts(&s, &id, &uid).into_iter().find(|e| e.event.recurrence_id.is_none()).cloned().unwrap();
    assert!(master.dirty && master.event.exdates == [week], "taken out, for the sync to delete there: {master:?}");
}

/// Issue #235: one occurrence of the user's series changed, on a server that schedules: once the
/// server has it, the guests get that occurrence, its own day in the mail. The series went
/// instead, its mail naming the series' start.
#[test]
fn an_occurrences_update_names_that_occurrence() {
    let (mut s, id) = imap_session("sched-occurrence");
    synced(&mut s, &id, true, Vec::new(), Vec::new(), Vec::new());
    s.take_jobs();
    let p = json!({"account": id, "summary": "Stand-up", "start": "2026-11-10T10:00", "repeat": "FREQ=DAILY;COUNT=5", "attendees": format!("Ann <{ANN}>")});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    stored(&mut s, &id, &uid, |e| e.sequence = 1);
    sent(&mut s);
    let first = account_parts(&s, &id, &uid)[0].event.start;
    let third = first + 2 * 86_400;
    s.run("event.update", &json!({"uid": uid, "occurrence": third, "start": third + 3600, "end": third + 5400})).unwrap();
    assert!(sent(&mut s).is_empty(), "not before the server has it");
    // The server stores both parts, and reads them back.
    let parts: Vec<StoredEvent> = account_parts(&s, &id, &uid)
        .into_iter()
        .map(|p| StoredEvent { href: format!("{OWN}{uid}.ics"), etag: "\"9\"".into(), dirty: false, ..p.clone() })
        .collect();
    synced(&mut s, &id, true, parts.clone(), parts, Vec::new());
    let mail: Vec<(String, String, String)> = s
        .take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::Send { raw, .. } => {
                let p = mailcraft_mime::parse(&raw)?;
                let ics = p
                    .attachments
                    .iter()
                    .find(|a| a.mime.starts_with("text/calendar"))
                    .and_then(|a| mailcraft_mime::attachment_data(&raw, a.index))?;
                Some((p.subject.clone(), p.text.clone(), String::from_utf8_lossy(&ics).to_string()))
            }
            _ => None,
        })
        .collect();
    let [(subject, body, ics)] = mail.as_slice() else { panic!("one update: {mail:?}") };
    let events = ical::parse(ics, 0).events;
    assert_eq!(events.iter().map(|e| (e.recurrence_id, e.start)).collect::<Vec<_>>(), [(Some(third), third + 3600)], "that occurrence alone");
    let day = mailcraft_model::dates::full_time(third + 3600, &s.clock);
    assert!(body.contains(&format!("When: {day}")), "its own day: {body}");
    assert!(subject.starts_with("Updated: "), "an update says so: {subject}");
}
