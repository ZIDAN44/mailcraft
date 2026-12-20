//! Engine tests: online meetings (issue #25): rooms and hosts kept in the options, a room's
//! meeting added to an event and taken out, sent with the invitation, and added to every
//! meeting with guests when asked.

use super::*;

#[test]
fn rooms_and_hosts_are_kept_and_checked() {
    let mut s = sample_session("meeting-rooms");
    let r = s.run("meetings.addRoom", &json!({"name": "BBB", "url": "meet.example.edu/rooms/abc-def-ghi", "code": "123-456-789"})).unwrap();
    assert_eq!(r["rooms"][0]["url"], "https://meet.example.edu/rooms/abc-def-ghi");
    s.run("meetings.addRoom", &json!({"name": "Jitsi", "url": "https://jitsi.example.org/Team"})).unwrap();
    // The same name again: changed, not doubled.
    s.run("meetings.addRoom", &json!({"name": "bbb", "url": "https://meet.example.edu/rooms/abc-def-ghi", "code": "999"})).unwrap();
    assert_eq!(s.prefs.meeting_rooms.len(), 2);
    assert_eq!(s.prefs.meeting_rooms[0].code, "999");
    s.run("meetings.defaultRoom", &json!({"room": "jitsi"})).unwrap();
    assert_eq!(s.prefs.meeting_rooms[0].name, "Jitsi");
    for bad in [json!({"url": "javascript:alert(1)"}), json!({"url": ""}), json!({"name": "x"}), json!({"url": 5})] {
        assert!(s.run("meetings.addRoom", &bad).is_err(), "{bad}");
    }
    assert!(s.run("meetings.removeRoom", &json!({"room": "nope"})).is_err());
    // Two rooms on one server, given no names: both kept, told apart by their links.
    s.run("meetings.addRoom", &json!({"url": "https://bbb.example.edu/rooms/aaa-bbb-ccc"})).unwrap();
    s.run("meetings.addRoom", &json!({"url": "https://bbb.example.edu/rooms/ddd-eee-fff"})).unwrap();
    let names: Vec<&str> = s.prefs.meeting_rooms.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["Jitsi", "bbb", "bbb.example.edu", "bbb.example.edu/rooms/ddd-eee-fff"]);
    s.run("meetings.removeRoom", &json!({"room": "bbb.example.edu"})).unwrap();
    s.run("meetings.removeRoom", &json!({"room": "bbb.example.edu/rooms/ddd-eee-fff"})).unwrap();
    // Links that differ in case only are two rooms: removing one by its link leaves the other.
    s.run("meetings.addRoom", &json!({"name": "Upper", "url": "https://jitsi.example.org/TEAM"})).unwrap();
    s.run("meetings.removeRoom", &json!({"room": "https://jitsi.example.org/TEAM"})).unwrap();
    assert!(s.prefs.meeting_rooms.iter().any(|r| r.url == "https://jitsi.example.org/Team"), "{:?}", s.prefs.meeting_rooms);

    // Another organisation's self-hosted Jitsi: its links join once its host is listed.
    let e = mailcraft_model::ical::CalEvent { location: "https://video.partner.example/Kickoff".into(), ..Default::default() };
    assert_eq!(s.join_link(&e), None);
    s.run("meetings.addHost", &json!({"host": "https://Video.Partner.example/"})).unwrap();
    s.run("meetings.addHost", &json!({"host": "video.partner.example"})).unwrap();
    assert_eq!(s.prefs.meeting_hosts, ["video.partner.example"], "once, as a host");
    assert_eq!(s.join_link(&e).as_deref(), Some("https://video.partner.example/Kickoff"));
    // The rooms' servers count too.
    let other = mailcraft_model::ical::CalEvent { description: "Use https://jitsi.example.org/Other".into(), ..Default::default() };
    assert_eq!(s.join_link(&other).as_deref(), Some("https://jitsi.example.org/Other"));
    assert!(s.run("meetings.addHost", &json!({"host": "not a host"})).is_err());
    s.run("meetings.removeHost", &json!({"host": "VIDEO.partner.example"})).unwrap();
    assert_eq!(s.join_link(&e), None);
    s.run("meetings.removeRoom", &json!({"room": "https://jitsi.example.org/Team"})).unwrap();
    assert_eq!(s.prefs.meeting_rooms.len(), 1);
    // The options are saved with the rest.
    let kept: crate::session::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    assert_eq!(kept.meeting_rooms, s.prefs.meeting_rooms);
}

/// The issue's example, end to end: a meeting with a room's link as its place, a `CONFERENCE`
/// property and the block in its notes, sent to the guests in the invitation; then taken out.
#[test]
fn a_rooms_meeting_goes_into_the_event_and_the_invitation() {
    let mut s = sample_session("meeting-add");
    s.run("meetings.addRoom", &json!({"name": "BigBlueButton", "url": "https://meet.example.edu/rooms/abc-def-ghi", "code": "123-456-789"})).unwrap();
    let uid = s
        .run(
            "event.create",
            &json!({"summary": "Team meeting", "description": "Team meeting", "start": "2026-10-21T15:00", "attendees": "Zoe Park <zoe@studio.example>", "onlineMeeting": "BigBlueButton"}),
        )
        .unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    let e = s.find_event(&uid).unwrap().1.event.clone();
    assert_eq!(e.location, "https://meet.example.edu/rooms/abc-def-ghi");
    assert!(e.description.contains("---- Online meeting ----\nJoin: https://meet.example.edu/rooms/abc-def-ghi\nAccess code: 123-456-789\n"));
    assert_eq!(s.join_link(&e).as_deref(), Some("https://meet.example.edu/rooms/abc-def-ghi"));
    let (method, raw) = sent_calendar(&s, "Sent", "Invitation: Team meeting");
    assert_eq!(method, "REQUEST");
    let unfolded = raw.replace("\r\n ", "");
    assert!(
        unfolded.contains("CONFERENCE;VALUE=URI;FEATURE=AUDIO,VIDEO;LABEL=\"BigBlueButton\":https://meet.example.edu/rooms/abc-def-ghi"),
        "{raw}"
    );
    assert!(unfolded.contains("LOCATION:https://meet.example.edu/rooms/abc-def-ghi"), "{raw}");
    assert!(unfolded.contains("---- Online meeting ----\\nJoin: https://meet.example.edu/rooms/abc-def-ghi\\nAccess code: 123-456-789"), "{raw}");
    // The guest's copy has it too: their Join finds it.
    let cal = s
        .message_calendar(
            &s.store
                .as_ref()
                .unwrap()
                .load_folder("sample", "Sent")
                .unwrap()
                .messages
                .iter()
                .find(|m| m.subject == "Invitation: Team meeting")
                .unwrap()
                .key,
        )
        .unwrap();
    assert_eq!(cal.events[0].join_link().as_deref(), Some("https://meet.example.edu/rooms/abc-def-ghi"));

    // Saved again with the meeting asked for: nothing doubles, and nothing changed is no news
    // (issue #102); then taken out, and the guests hear.
    let version = s.find_event(&uid).unwrap().1.event.sequence;
    s.run("event.update", &json!({"uid": uid, "onlineMeeting": true})).unwrap();
    assert_eq!(s.find_event(&uid).unwrap().1.event.description.matches("---- Online meeting").count(), 1);
    assert_eq!(s.find_event(&uid).unwrap().1.event.sequence, version);
    s.run("event.update", &json!({"uid": uid, "onlineMeeting": false})).unwrap();
    let e = s.find_event(&uid).unwrap().1.event.clone();
    assert_eq!((e.description.as_str(), e.location.as_str()), ("Team meeting", ""));
    assert!(e.conferences().is_empty());
    assert_eq!(s.join_link(&e), None);
    assert_eq!(e.sequence, version + 1, "the guests are told");

    // A room given whole, in the user's language; and ones that aren't rooms.
    let p = json!({"summary": "Sprechstunde", "start": "2026-10-22T09:00", "onlineMeeting": {"name": "Jitsi", "url": "https://jitsi.example.org/Office", "labels": {"heading": "Onlinebesprechung", "join": "Teilnehmen:"}}});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    assert!(
        s.find_event(&uid).unwrap().1.event.description.starts_with("---- Onlinebesprechung ----\nTeilnehmen: https://jitsi.example.org/Office\n")
    );
    for bad in [json!("nope"), json!({"url": "javascript:x"}), json!({"name": "x"}), json!(5), json!([1])] {
        assert!(s.run("event.create", &json!({"summary": "x", "start": "2026-10-22T09:00", "onlineMeeting": bad})).is_err(), "{bad}");
    }
    s.prefs.meeting_rooms.clear();
    assert!(s.run("event.create", &json!({"summary": "x", "start": "2026-10-22T09:00", "onlineMeeting": true})).is_err(), "no rooms");
}

/// Outlook's "Add online meeting to all meetings": only meetings with guests, only when no
/// meeting is asked for or there already, and not when it was taken out.
#[test]
fn every_meeting_with_guests_gets_one_when_asked() {
    let mut s = sample_session("meeting-all");
    let make = |s: &mut Session, p: Value| {
        let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
        s.find_event(&uid).unwrap().1.event.clone()
    };
    let guests = json!({"summary": "Sync", "start": "2026-10-21T15:00", "attendees": "zoe@studio.example"});
    s.run("meetings.forAll", &json!({"on": true})).unwrap();
    assert_eq!(make(&mut s, guests.clone()).online_meeting(), None, "no rooms yet");
    s.run("meetings.addRoom", &json!({"name": "Jitsi", "url": "https://jitsi.example.org/Team"})).unwrap();
    assert_eq!(make(&mut s, guests.clone()).online_meeting().as_deref(), Some("https://jitsi.example.org/Team"));
    assert_eq!(make(&mut s, json!({"summary": "Alone", "start": "2026-10-21T15:00"})).online_meeting(), None, "no guests");
    let mut off = guests.clone();
    off["onlineMeeting"] = json!(false);
    assert_eq!(make(&mut s, off).online_meeting(), None, "taken out in the form");
    let mut zoom = guests.clone();
    zoom["location"] = json!("https://zoom.us/j/123");
    let e = make(&mut s, zoom);
    assert_eq!((e.online_meeting(), e.location.as_str()), (None, "https://zoom.us/j/123"), "a meeting of its own already");
    s.run("meetings.forAll", &json!({"on": false})).unwrap();
    assert_eq!(make(&mut s, guests).online_meeting(), None);
}

/// Issue #429: a guest invited as optional stays one when the meeting's guests are saved again
/// from the form (it rebuilds them from the names typed); a guest added is required.
#[test]
fn an_optional_guest_stays_one_when_saved() {
    let mut s = sample_session("optional-guest");
    let made = s
        .run(
            "event.create",
            &json!({"summary": "Mix", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "attendees": "ana@x.example, bo@x.example"}),
        )
        .unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        for a in e.event.attendees.iter_mut().filter(|a| a.email == "bo@x.example") {
            a.optional = true;
        }
    }
    s.run("event.update", &json!({"uid": uid, "attendees": "ana@x.example, bo@x.example, cy@x.example"})).unwrap();
    let e = s.find_event(&uid).unwrap().1.event.clone();
    let roles: Vec<(&str, bool)> = e.attendees.iter().map(|a| (a.email.as_str(), a.optional)).collect();
    assert_eq!(roles, [("ana@x.example", false), ("bo@x.example", true), ("cy@x.example", false)]);
}

/// Issue #429: what a guest changes of their copy of a meeting (Private, Show as, the reminder,
/// one occurrence's too) keeps the organizer's version: a higher one had the organizer's next
/// update refused as older. The user's own meeting still gets a new version for its guests.
#[test]
fn a_guests_own_changes_keep_the_organizers_version() {
    let mut s = sample_session("guest-version");
    let made = s
        .run(
            "event.create",
            &json!({"summary": "Mix", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "repeat": "weekly", "attendees": "ana@x.example"}),
        )
        .unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let me = s.account("sample").unwrap().config.email.clone();
    let mine = s.find_event(&uid).unwrap().1.event.clone();
    assert!(!s.guest_in("sample", &mine), "the user's own");
    // Ana's meeting, the user among its guests.
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_model::ical::Attendee { email: "ana@x.example".into(), ..Default::default() });
        e.event.attendees.push(mailcraft_model::ical::Attendee { email: me.clone(), partstat: "ACCEPTED".into(), ..Default::default() });
        e.event.sequence = 3;
    }
    let theirs = s.find_event(&uid).unwrap().1.event.clone();
    assert!(s.guest_in("sample", &theirs));
    s.run("event.update", &json!({"uid": uid, "privacy": "private", "showAs": "free", "reminders": [5]})).unwrap();
    let e = s.find_event(&uid).unwrap().1.event.clone();
    assert_eq!((mailcraft_model::ical::privacy(&e), e.sequence), (mailcraft_model::ical::Privacy::Private, 3));
    let at = e.start + 7 * 86_400;
    s.run("event.update", &json!({"uid": uid, "occurrence": at, "privacy": "public"})).unwrap();
    assert_eq!(s.occurrence_event(&uid, at).unwrap().sequence, 3, "one occurrence of it too");
    // Organised from an alias of this account: its own (it was a guest's to the drag, #429).
    let mut aliased = theirs.clone();
    aliased.organizer = Some(mailcraft_model::ical::Attendee { email: "Front@studio.example".into(), ..Default::default() });
    for a in s.accounts.iter_mut().filter(|a| a.config.id == "sample") {
        a.config.identities.push(mailcraft_model::Identity { email: "front@studio.example".into(), ..Default::default() });
    }
    assert!(s.organizes(&aliased) && !s.guest_in("sample", &aliased));
    // Organised by another of the user's accounts: this account's copy is still a guest's.
    let desk = s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut other = theirs.clone();
    other.organizer = Some(mailcraft_model::ical::Attendee { email: "DESK@studio.example".into(), ..Default::default() });
    assert!(s.guest_in("sample", &other) && s.organizes(&other));
    assert!(!s.guest_in(&desk, &other), "the organizing account's own copy");
    // That copy, a guest's, isn't dragged to another time as if it were the organizer's.
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer.clone_from(&other.organizer);
    }
    assert_eq!(s.why_not_movable_at(&uid, Some(at)), Some("only its organizer moves a meeting"));
    // No organizer said (a file another program wrote): no one else's, the user's to change.
    other.organizer = None;
    assert!(!s.guest_in("sample", &other));
    // An appointment, no guests, organizer or not: no one's guest.
    other.attendees.clear();
    assert!(!s.guest_in("sample", &other));
}

/// A meeting two of the user's accounts each have a copy of (one organizes it, the other is
/// invited): what's done to a copy is done to that one, named by its account, and the one meant
/// when none is named is always the same (the first account's), not whichever a map gave first.
#[test]
fn each_accounts_copy_of_a_meeting_is_its_own() {
    let mut s = sample_session("two-copies");
    let desk = s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let made = s
        .run(
            "event.create",
            &json!({"account": "sample", "summary": "Mix", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "attendees": "ana@x.example"}),
        )
        .unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let me = s.account("sample").unwrap().config.email.clone();
    // Desk's meeting: its copy the organizer's, the sample account's a guest's.
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_model::ical::Attendee { email: "desk@studio.example".into(), ..Default::default() });
        e.event.attendees.push(mailcraft_model::ical::Attendee { email: me.clone(), partstat: "ACCEPTED".into(), ..Default::default() });
        e.event.sequence = 2;
    }
    let mut theirs = s.find_event(&uid).unwrap().1.clone();
    theirs.calendar = s.pim.get(&desk).and_then(|p| p.default_calendar()).map(|c| c.id.clone()).unwrap_or_default();
    s.pim_mut(&desk).events.push(theirs);
    for _ in 0..20 {
        assert_eq!(s.find_event(&uid).map(|(a, _)| a), Some("sample"), "the first account's");
    }
    assert_eq!(s.find_event_in(Some(&desk), &uid).map(|(a, _)| a), Some(desk.as_str()));
    assert_eq!(s.find_event_in(Some("nowhere"), &uid).map(|(a, _)| a), Some("sample"), "one it isn't in: the first");
    // The organizer's copy changed: a new version there, the guest's copy as it was.
    s.run("event.update", &json!({"account": desk, "uid": uid, "summary": "Mix, longer"})).unwrap();
    let copy = |s: &crate::Session, a: &str| s.find_event_in(Some(a), &uid).map(|(_, e)| (e.event.summary.clone(), e.event.sequence)).unwrap();
    assert_eq!(copy(&s, &desk), ("Mix, longer".to_string(), 3));
    assert_eq!(copy(&s, "sample"), ("Mix".to_string(), 2));
    // The guest's copy: its own part, its version kept.
    s.run("event.update", &json!({"account": "sample", "uid": uid, "privacy": "private"})).unwrap();
    let private = |s: &crate::Session, a: &str| s.find_event_in(Some(a), &uid).map(|(_, e)| mailcraft_model::ical::privacy(&e.event)).unwrap();
    assert_eq!(private(&s, "sample"), mailcraft_model::ical::Privacy::Private);
    assert_eq!(private(&s, &desk), mailcraft_model::ical::Privacy::Public);
    assert_eq!(copy(&s, "sample").1, 2);
    // Moved by the organizer's copy; the guest's, named, isn't the organizer's to move.
    assert_eq!(s.why_not_movable_at_in(Some(&desk), &uid, None), None);
    assert!(s.run("event.move", &json!({"account": "sample", "uid": uid, "by": 3600})).is_err());
    s.run("event.move", &json!({"account": desk, "uid": uid, "by": 3600})).unwrap();
    // Deleted from the guest's account alone.
    s.run("event.delete", &json!({"account": "sample", "uid": uid, "notify": false})).unwrap();
    assert!(s.find_event_in(Some(&desk), &uid).is_some_and(|(a, _)| a == desk));
    assert!(s.pim.get("sample").is_some_and(|p| !p.events.iter().any(|e| e.event.uid == uid)));
}

/// A meeting is saved with all its guests, past 200 too: they were cut to 200, and the rest taken
/// off it on Exchange as it was saved again. One with more than Exchange's lists are read with is
/// refused, not cut.
#[test]
fn a_meeting_keeps_every_guest() {
    let mut s = sample_session("many-guests");
    let list = |n: usize| (0..n).map(|i| format!("guest{i}@studio.example")).collect::<Vec<_>>().join(", ");
    let p = json!({"summary": "All hands", "start": "2026-10-22T09:00", "end": "2026-10-22T10:00", "attendees": list(300)});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    assert_eq!(s.find_event(&uid).unwrap().1.event.attendees.len(), 300);
    let p = json!({"summary": "Everyone", "start": "2026-10-22T09:00", "end": "2026-10-22T10:00", "attendees": list(1501)});
    assert!(matches!(s.run("event.create", &p), Err(CmdError::Params(_))));
}
