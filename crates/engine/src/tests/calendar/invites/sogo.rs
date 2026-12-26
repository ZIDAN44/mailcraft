//! Engine tests: what a real Mailcow's SOGo does that other calendar servers don't, found
//! against one (`apps/mailcraft-cli/tests/real_mailcow_*.rs`).

use mailcraft_model::ical::{self, CalEvent};
use mailcraft_model::pim::{CalendarInfo, DavSync, StoredEvent};

use super::*;

/// SOGo's copy of ann's private event for bob, who may see its date and time only: in a
/// calendar of ann's that bob may change (SOGo's "modify" role for public events), so not
/// read-only. It shows as a private appointment, busy, and can't be changed: saving it would
/// write SOGo's stand-in over ann's event.
#[test]
fn an_event_sogo_hid_shows_as_private_and_is_not_changed() {
    let mut s = Session::open(Some(temp("sogo-hidden")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "bob@mc31.test", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let theirs = "https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/ann_A_mc31_D_test_personal/".to_string();
    let data = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\nDTSTAMP:20261031T080000Z\r\nDTSTART:20261104T090000Z\r\nDTEND:20261104T100000Z\r\n\
                SUMMARY:(Private event)\r\nUID:d620a8857101682c5479e45f\r\nX-SOGO-SECURE:YES\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let event: CalEvent = ical::parse(data, 0).events.into_iter().next().unwrap();
    let sync = DavSync {
        caldav_home: Some("https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/".into()),
        calendars: Some(vec![CalendarInfo {
            id: theirs.clone(),
            name: "Personal Calendar (Ann Tester)".into(),
            foreign: true,
            ctag: "1".into(),
            ..Default::default()
        }]),
        events: vec![StoredEvent { calendar: theirs.clone(), href: format!("{theirs}x.ics"), etag: "\"1\"".into(), event, dirty: false }],
        synced_calendars: vec![theirs.clone()],
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    let shown = s.run("calendar.events", &json!({"from": "2026-10-01", "to": "2026-12-31"})).unwrap();
    let e = shown.as_array().unwrap().iter().find(|e| e["uid"] == "d620a8857101682c5479e45f").cloned().unwrap();
    assert_eq!((e["summary"].as_str(), e["privacy"].as_str(), e["showAs"].as_str()), (Some(""), Some("private"), Some("busy")), "{e}");
    assert!(s.run("calendar.search", &json!({"query": "is:private"})).unwrap().as_array().is_some_and(|h| h.len() == 1));
    assert!(
        s.run("calendar.search", &json!({"query": "Private event"})).unwrap().as_array().is_some_and(Vec::is_empty),
        "SOGo's words aren't its title"
    );
    s.take_jobs();
    let r = s.run("event.update", &json!({"uid": "d620a8857101682c5479e45f", "summary": "Bob was here"}));
    assert!(r.is_err(), "{r:?}");
    let (_, kept) = s.find_event("d620a8857101682c5479e45f").unwrap();
    assert!(!kept.dirty && kept.event.summary.is_empty());
}

const OWN: &str = "https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/personal/";
const ANNS: &str = "https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/ann_A_mc31_D_test_personal/";

/// A meeting ann organised with bob: SOGo puts bob's copy in his calendar, and ann's is in hers.
fn meeting(uid: &str, calendar: &str, partstat: &str) -> StoredEvent {
    let e = CalEvent {
        uid: uid.into(),
        summary: "Planning".into(),
        start: NOW + 86_400,
        end: NOW + 90_000,
        organizer: Some(ical::Attendee { email: "ann@mc31.test".into(), name: "Ann".into(), ..Default::default() }),
        attendees: vec![ical::Attendee { email: "riley@studio.example".into(), partstat: partstat.into(), rsvp: true, ..Default::default() }],
        ..Default::default()
    };
    StoredEvent { calendar: calendar.into(), href: format!("{calendar}{uid}.ics"), etag: "\"gcs00000000\"".into(), event: e, dirty: false }
}

/// bob's calendars as SOGo lists them: ann's (subscribed to, read-only) first, then his own.
fn sogo_synced(s: &mut Session, id: &str, synced: &[&str], events: Vec<StoredEvent>) {
    synced_as(s, id, synced, events, true);
}

/// [`sogo_synced`], ann's calendar listed as someone else's (`foreign`) or only as one he may read.
fn synced_as(s: &mut Session, id: &str, synced: &[&str], events: Vec<StoredEvent>, foreign: bool) {
    let sync = DavSync {
        caldav_home: Some("https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/".into()),
        calendars: Some(vec![
            CalendarInfo {
                id: ANNS.into(),
                name: "Personal Calendar (Ann)".into(),
                foreign,
                read_only: true,
                ctag: "1".into(),
                ..Default::default()
            },
            CalendarInfo { id: OWN.into(), name: "Personal Calendar".into(), ctag: "1".into(), ..Default::default() },
        ]),
        events,
        synced_calendars: synced.iter().map(|c| c.to_string()).collect(),
        unchanged_calendars: [ANNS, OWN].iter().filter(|c| !synced.contains(c)).map(|c| c.to_string()).collect(),
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.into(), sync: Box::new(sync) });
}

/// A real Mailcow: a meeting ann organised with bob is in his calendar (SOGo put it there) and
/// in hers, which he subscribed to in SOGo, under one uid. Read together, ann's copy took the
/// place of bob's, the one he answers in. His own is kept, and ann's shows only when his is gone.
#[test]
fn a_meeting_in_a_colleagues_calendar_too_keeps_the_users_own_copy() {
    let (mut s, id) = super::invite_placing::imap_session("sogo-two-copies");
    sogo_synced(&mut s, &id, &[ANNS, OWN], vec![meeting("m1", ANNS, "NEEDS-ACTION"), meeting("m1", OWN, "NEEDS-ACTION")]);
    let cals = |s: &Session| super::invite_placing::account_parts(s, &id, "m1").iter().map(|e| e.calendar.clone()).collect::<Vec<_>>();
    assert_eq!(cals(&s), [OWN], "bob's copy, not ann's");
    // ann's calendar read again (his unchanged): still his.
    sogo_synced(&mut s, &id, &[ANNS], vec![meeting("m1", ANNS, "NEEDS-ACTION")]);
    assert_eq!(cals(&s), [OWN]);
    // Answered from the calendar: in his own, sent to his own.
    s.run("event.respond", &json!({"uid": "m1", "answer": "accepted"})).unwrap();
    let mine = super::invite_placing::account_parts(&s, &id, "m1")[0].clone();
    assert!(mine.calendar == OWN && mine.dirty && mine.event.attendees[0].partstat == "ACCEPTED", "{mine:?}");
    // Gone from his calendar (he deleted it in SOGo's web pages): ann's shows.
    sogo_synced(&mut s, &id, &[ANNS, OWN], vec![meeting("m1", ANNS, "ACCEPTED")]);
    let still = super::invite_placing::account_parts(&s, &id, "m1");
    assert_eq!(still.len(), 1, "{still:?}");
}

/// An invitation from someone outside to ann and bob, already in ann's calendar that bob
/// subscribed to, arrives in bob's Inbox: it goes in his own calendar, as a new invitation, not
/// taken for an update of ann's copy (one he may only read, which the server refuses to store).
#[test]
fn an_invitation_already_in_a_colleagues_calendar_goes_in_the_users_own() {
    let (mut s, id) = super::invite_placing::imap_session("sogo-invited-too");
    sogo_synced(&mut s, &id, &[ANNS, OWN], vec![meeting("m2", ANNS, "ACCEPTED")]);
    assert_eq!(super::invite_placing::account_parts(&s, &id, "m2")[0].calendar, ANNS);
    let mut inv = meeting("m2", OWN, "NEEDS-ACTION").event;
    inv.organizer = Some(ical::Attendee { email: "zoe@studio.example".into(), name: "Zoe".into(), ..Default::default() });
    super::invite_placing::arrive(&mut s, &id, 1, "REQUEST", &[inv]);
    let parts = super::invite_placing::account_parts(&s, &id, "m2");
    assert_eq!(parts.len(), 1, "{parts:?}");
    assert!(parts[0].calendar == OWN && parts[0].dirty && parts[0].href.is_empty(), "{:?}", parts[0]);
    s.run("event.respond", &json!({"uid": "m2", "answer": "tentative"})).unwrap();
    assert!(super::invite_placing::account_parts(&s, &id, "m2").iter().all(|e| e.calendar == OWN));
    // ann's copy read again afterwards doesn't come back beside it.
    sogo_synced(&mut s, &id, &[ANNS], vec![meeting("m2", ANNS, "ACCEPTED")]);
    assert_eq!(super::invite_placing::account_parts(&s, &id, "m2").len(), 1);
}

/// The same, for a weekly meeting with one occurrence moved, ann's calendar one bob may only
/// read but not listed as someone else's (a server that doesn't say whose it is): none of her
/// copy stays beside his once the invitation is in his own calendar. Her moved occurrence did,
/// shown beside his series.
#[test]
fn an_invitation_already_in_a_read_only_calendar_is_shown_once() {
    let (mut s, id) = super::invite_placing::imap_session("read-only-invited-too");
    let mut series = meeting("m3", ANNS, "ACCEPTED");
    series.event.rrule = Some("FREQ=WEEKLY".into());
    let mut moved = series.clone();
    moved.event.rrule = None;
    moved.event.recurrence_id = Some(series.event.start + 7 * 86_400);
    moved.event.start += 7 * 86_400 + 3600;
    moved.event.end += 7 * 86_400 + 3600;
    synced_as(&mut s, &id, &[ANNS, OWN], vec![series.clone(), moved.clone()], false);
    assert_eq!(super::invite_placing::account_parts(&s, &id, "m3").len(), 2);
    let theirs = series.clone();
    let mut inv = series.event;
    inv.organizer = Some(ical::Attendee { email: "zoe@studio.example".into(), name: "Zoe".into(), ..Default::default() });
    super::invite_placing::arrive(&mut s, &id, 1, "REQUEST", &[inv]);
    let parts = super::invite_placing::account_parts(&s, &id, "m3");
    assert_eq!(parts.iter().map(|e| e.calendar.as_str()).collect::<Vec<_>>(), [OWN]);
    // Her calendar read again afterwards (changed, or all of it): her copy doesn't come back
    // beside his, with his calendar read in the same sync or not.
    for synced in [&[ANNS][..], &[ANNS, OWN]] {
        let own: Vec<StoredEvent> = super::invite_placing::account_parts(&s, &id, "m3").into_iter().cloned().collect();
        synced_as(&mut s, &id, synced, [vec![theirs.clone(), moved.clone()], own].concat(), false);
        let parts = super::invite_placing::account_parts(&s, &id, "m3");
        assert_eq!(parts.iter().map(|e| e.calendar.as_str()).collect::<Vec<_>>(), [OWN], "{synced:?}");
    }
}

/// A change the server refused for good (SOGo's roles let bob change ann's public events, not
/// her confidential one): the server's copy, read again, takes its place, and it's not sent
/// again at every sync.
#[test]
fn a_change_the_server_refused_gives_way_to_its_copy() {
    let (mut s, id) = super::invite_placing::imap_session("sogo-refused");
    sogo_synced(&mut s, &id, &[ANNS, OWN], vec![meeting("c1", OWN, "ACCEPTED")]);
    s.run("event.update", &json!({"uid": "c1", "summary": "Bob was here"})).unwrap();
    assert!(super::invite_placing::account_parts(&s, &id, "c1")[0].dirty);
    let sync = DavSync {
        caldav_home: Some("https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/".into()),
        calendars: Some(vec![CalendarInfo { id: OWN.into(), name: "Personal Calendar".into(), ctag: "2".into(), ..Default::default() }]),
        events: vec![meeting("c1", OWN, "ACCEPTED")],
        synced_calendars: vec![OWN.into()],
        refused: vec!["c1".into()],
        errors: vec!["Bob was here: the server doesn't allow this change (HTTP 403)".into()],
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    let parts = super::invite_placing::account_parts(&s, &id, "c1");
    assert_eq!(parts.len(), 1);
    assert!(!parts[0].dirty && parts[0].event.summary == "Planning", "{:?}", parts[0]);
}

/// A real Mailcow: ann invites bob in SOGo (or from MailCraft, through SOGo's calendar); SOGo
/// puts the meeting in bob's calendar and mails him the invitation. SOGo stamps the copy it
/// keeps whenever it writes it, later than the mail, with the same SEQUENCE: answering the mail
/// said "This invitation is out of date". It's answered now, in the copy the calendar has.
#[test]
fn sogos_invitation_is_answered_though_its_copy_was_stamped_later() {
    let (mut s, id) = super::invite_placing::imap_session("sogo-stamped-later");
    // From Zoe (the test's mail comes from her), as SOGo's comes from its organizer.
    let zoe = Some(ical::Attendee { email: "zoe@studio.example".into(), name: "Zoe".into(), ..Default::default() });
    let mut copy = meeting("m3", OWN, "NEEDS-ACTION");
    copy.event.organizer = zoe.clone();
    copy.event.dtstamp = NOW + 180;
    copy.event.extra = vec!["CLASS:PUBLIC".into()];
    sogo_synced(&mut s, &id, &[ANNS, OWN], vec![copy]);
    let mut mailed = meeting("m3", OWN, "NEEDS-ACTION").event;
    mailed.summary = "Planning (as mailed)".into();
    mailed.organizer = zoe;
    let key = super::invite_placing::arrive(&mut s, &id, 1, "REQUEST", &[mailed]);
    s.run("folder.open", &json!({"account": id, "folder": "INBOX"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert_eq!(s.invite().unwrap().problem, None);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let parts = super::invite_placing::account_parts(&s, &id, "m3");
    assert_eq!(parts.len(), 1);
    let e = &parts[0];
    assert!(e.calendar == OWN && e.dirty && e.href.ends_with("m3.ics"), "{e:?}");
    assert_eq!((e.event.summary.as_str(), e.event.attendees[0].partstat.as_str()), ("Planning", "ACCEPTED"), "the calendar's version, answered");
    assert!(e.event.extra.iter().any(|l| l == "CLASS:PUBLIC"));
    // A meeting only a colleague's calendar holds isn't answered there.
    sogo_synced(&mut s, &id, &[ANNS], vec![meeting("m4", ANNS, "NEEDS-ACTION")]);
    assert!(s.run("event.respond", &json!({"uid": "m4", "answer": "accepted"})).is_err());
    assert!(!super::invite_placing::account_parts(&s, &id, "m4")[0].dirty);
}

/// A weekly meeting Exchange invited bob to, as the server keeps it: marked tentative as it came,
/// `intended` what its organizer meant it to show as once accepted.
fn from_exchange(partstat: &str, intended: &str, etag: &str) -> StoredEvent {
    let mut m = meeting("weekly", OWN, partstat);
    m.etag = etag.into();
    m.event.extra = vec!["TRANSP:OPAQUE".into(), "X-MICROSOFT-CDO-BUSYSTATUS:TENTATIVE".into()];
    if !intended.is_empty() {
        m.event.extra.push(format!("X-MICROSOFT-CDO-INTENDEDSTATUS:{intended}"));
    }
    m
}

/// Issue #541: a meeting accepted in another program shows as its organizer meant it to (busy),
/// not tentative for good, the server's copy left as it is; answered tentatively it stays
/// tentative, and so does one the user sets so by hand.
#[test]
fn a_meeting_accepted_elsewhere_shows_as_busy() {
    let dir = temp("sogo-accepted");
    let mut s = Session::open(Some(dir), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let show = |s: &Session| s.find_event("weekly").map(|(_, e)| (ical::show_as(&e.event), e.dirty)).unwrap();
    for (partstat, intended, want) in [
        ("NEEDS-ACTION", "BUSY", ical::ShowAs::Tentative),
        ("TENTATIVE", "BUSY", ical::ShowAs::Tentative),
        ("ACCEPTED", "BUSY", ical::ShowAs::Busy),
        ("ACCEPTED", "OOF", ical::ShowAs::OutOfOffice),
        // Meant to show as tentative, accepted or not.
        ("ACCEPTED", "TENTATIVE", ical::ShowAs::Tentative),
    ] {
        sogo_synced(&mut s, &id, &[OWN], vec![from_exchange(partstat, intended, partstat)]);
        assert_eq!(show(&s), (want, false), "{partstat}, meant as {intended}");
    }
    // Set by hand: it stays, once the server has it too.
    sogo_synced(&mut s, &id, &[OWN], vec![from_exchange("ACCEPTED", "BUSY", "5")]);
    s.run("event.update", &json!({"uid": "weekly", "showAs": "tentative"})).unwrap();
    let mut sent = s.find_event("weekly").map(|(_, e)| e.clone()).unwrap();
    assert!(sent.dirty);
    sent.dirty = false;
    s.pim_mut(&id).events.clear();
    sogo_synced(&mut s, &id, &[OWN], vec![sent]);
    assert_eq!(show(&s).0, ical::ShowAs::Tentative, "the user's own choice");

    // With nothing said of how it's meant: busy as the answer changes there, but one already
    // accepted and tentative as it's first seen is left.
    s.pim_mut(&id).events.clear();
    sogo_synced(&mut s, &id, &[OWN], vec![from_exchange("ACCEPTED", "", "1")]);
    assert_eq!(show(&s).0, ical::ShowAs::Tentative);
    s.pim_mut(&id).events.clear();
    sogo_synced(&mut s, &id, &[OWN], vec![from_exchange("NEEDS-ACTION", "", "1")]);
    sogo_synced(&mut s, &id, &[OWN], vec![from_exchange("ACCEPTED", "", "2")]);
    assert_eq!(show(&s).0, ical::ShowAs::Busy);
    // Changed there again (another guest's answer written in it): still busy.
    for etag in ["3", "4"] {
        sogo_synced(&mut s, &id, &[OWN], vec![from_exchange("ACCEPTED", "", etag)]);
        assert_eq!(show(&s).0, ical::ShowAs::Busy, "{etag}");
    }
}

/// Issue #541: one synced before this version is put right as MailCraft starts, as the server
/// doesn't send it again until it changes.
#[test]
fn a_meeting_accepted_elsewhere_before_shows_as_busy_at_start() {
    let dir = temp("sogo-accepted-start");
    let open = || Session::open(Some(dir.clone()), mailcraft_model::dates::Clock::new(NOW, 0));
    let mut s = open();
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.pim_mut(&id).events.push(from_exchange("ACCEPTED", "BUSY", "1"));
    s.save_pim(&id);
    drop(s);
    let s = open();
    let (_, e) = s.find_event("weekly").unwrap();
    assert_eq!((ical::show_as(&e.event), e.dirty), (ical::ShowAs::Busy, false));
}

/// #546: Google doesn't say whose a calendar is, but which is the user's before the others: a
/// meeting in it and in one they may change too stays in theirs, whichever is read.
#[test]
fn a_meeting_in_two_calendars_stays_in_the_users_own() {
    const TEAM: &str = "https://dav.example.org/caldav/v2/team/events/";
    let (mut s, id) = super::invite_placing::imap_session("google-two-copies");
    let mut synced = |calendars: &[&str]| {
        let sync = DavSync {
            caldav_home: Some("https://dav.example.org/caldav/v2/me/".into()),
            calendars: Some([OWN, TEAM].map(|c| CalendarInfo { id: c.into(), ctag: "1".into(), ..Default::default() }).into()),
            events: calendars.iter().map(|c| meeting("m1", c, "NEEDS-ACTION")).collect(),
            synced_calendars: calendars.iter().map(|c| c.to_string()).collect(),
            own_calendar: Some(OWN.into()),
            checked: NOW,
            ..Default::default()
        };
        s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
        super::invite_placing::account_parts(&s, &id, "m1").iter().map(|e| e.calendar.clone()).collect::<Vec<_>>()
    };
    assert_eq!(synced(&[OWN, TEAM]), [OWN]);
    assert_eq!(synced(&[TEAM]), [OWN]);
}

/// Issue #569: a holiday in a calendar shared with the user, and in one of their own too (the
/// same list put in both), shows in each; so do two shared ones'. Its copy here gone, the other is
/// the event; a calendar no longer shared takes its copy along.
#[test]
fn a_holiday_in_two_calendars_shows_in_both() {
    let holiday = |calendar: &str| {
        let mut e = meeting("h1", calendar, "ACCEPTED");
        e.event.attendees.clear();
        e.event.all_day = true;
        (e.event.start, e.event.end) = (NOW - NOW.rem_euclid(86_400), NOW - NOW.rem_euclid(86_400) + 86_400);
        e
    };
    let shown = |s: &Session| {
        let mut cals: Vec<String> = s.agenda(NOW - 86_400, NOW + 86_400).into_iter().filter(|i| i.uid == "h1").map(|i| i.calendar).collect();
        cals.sort();
        cals
    };
    let both = {
        let mut b = vec![ANNS.to_string(), OWN.to_string()];
        b.sort();
        b
    };
    for foreign in [true, false] {
        let (mut s, id) = super::invite_placing::imap_session(&format!("two-holidays-{foreign}"));
        synced_as(&mut s, &id, &[ANNS, OWN], vec![holiday(ANNS), holiday(OWN)], foreign);
        assert_eq!(shown(&s), both, "{foreign}");
        // Either read again alone: both still, once each.
        synced_as(&mut s, &id, &[ANNS], vec![holiday(ANNS)], foreign);
        assert_eq!(shown(&s), both);
        synced_as(&mut s, &id, &[OWN], vec![holiday(OWN)], foreign);
        assert_eq!(shown(&s), both);
        assert_eq!(
            super::invite_placing::account_parts(&s, &id, "h1").iter().map(|e| e.calendar.as_str()).collect::<Vec<_>>(),
            [OWN],
            "the user's to change"
        );
        // One hidden, the other's still there.
        s.run("calendar.show", &json!({"account": id, "calendar": OWN, "shown": false})).unwrap();
        assert_eq!(shown(&s), [ANNS]);
        s.run("calendar.show", &json!({"account": id, "calendar": OWN, "shown": true})).unwrap();
        // Gone from the user's own: the shared one's is the event, found when it's opened.
        synced_as(&mut s, &id, &[OWN], vec![], foreign);
        assert_eq!(shown(&s), [ANNS]);
        assert!(s.find_event("h1").is_some());
        synced_as(&mut s, &id, &[ANNS], vec![], foreign);
        assert!(shown(&s).is_empty());
    }
}

/// Issue #569: calendars kept by a version that left the other copies out are read once more,
/// unchanged or not; those read since, only once they change.
#[test]
fn calendars_from_before_are_read_once_more() {
    let (mut s, id) = super::invite_placing::imap_session("holidays-from-before");
    let store = s.store.clone().unwrap();
    let clock = s.clock;
    synced_as(&mut s, &id, &[ANNS, OWN], vec![meeting("m1", OWN, "ACCEPTED")], true);
    let tags = |s: &Session| s.pim[&id].calendars.iter().map(|c| c.ctag.clone()).collect::<Vec<_>>();
    s.pim_mut(&id).twins_read = false;
    s.save_pim(&id);
    let mut again = Session::open(Some(store.clone()), clock);
    assert!(tags(&again).iter().all(String::is_empty), "{:?}", tags(&again));
    synced_as(&mut again, &id, &[ANNS, OWN], vec![meeting("m1", OWN, "ACCEPTED")], true);
    let later = Session::open(Some(store), clock);
    assert!(tags(&later).iter().all(|t| t == "1"), "{:?}", tags(&later));
}

/// Found in review of #569: read again with one of its copies unchanged (not sent again), a
/// holiday went from that calendar; it reminded, was found and was deleted as the other's.
#[test]
fn each_copy_of_a_holiday_is_its_own() {
    let holiday = |calendar: &str, reminds: bool| {
        let mut e = meeting("h1", calendar, "ACCEPTED");
        e.event.attendees.clear();
        (e.event.start, e.event.end) = (NOW + 600, NOW + 4_200);
        e.event.extra =
            if reminds { vec!["BEGIN:VALARM".into(), "ACTION:DISPLAY".into(), "TRIGGER:-PT15M".into(), "END:VALARM".into()] } else { vec![] };
        e
    };
    let shown = |s: &Session| {
        let mut cals: Vec<String> = s.agenda(NOW - 86_400, NOW + 86_400).into_iter().filter(|i| i.uid == "h1").map(|i| i.calendar).collect();
        cals.sort();
        cals
    };
    let (mut s, id) = super::invite_placing::imap_session("holiday-copies");
    synced_as(&mut s, &id, &[ANNS, OWN], vec![holiday(ANNS, true), holiday(OWN, true)], false);
    let both = shown(&s);
    assert_eq!(both.len(), 2);
    // Each kept in turn while the other is sent again.
    for (sent, kept) in [(ANNS, OWN), (OWN, ANNS)] {
        let mut sync = DavSync {
            calendars: Some(s.pim[&id].calendars.clone()),
            events: vec![holiday(sent, true)],
            kept: vec![holiday(kept, true).href],
            synced_calendars: vec![ANNS.into(), OWN.into()],
            checked: NOW,
            ..Default::default()
        };
        sync.caldav_home = Some("https://mail.mc31.test/SOGo/dav/bob@mc31.test/Calendar/".into());
        s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
        assert_eq!(shown(&s), both, "{kept} kept");
    }
    // Reminded of once, and still with either calendar's reminders off.
    let due = |s: &Session| s.due_reminders(NOW).iter().filter(|r| r.uid == "h1").count();
    assert_eq!(due(&s), 1);
    for cal in [ANNS, OWN] {
        s.run("calendar.reminders", &json!({"account": id, "calendar": cal, "on": false})).unwrap();
        assert_eq!(due(&s), 1, "{cal} off");
        s.run("calendar.reminders", &json!({"account": id, "calendar": cal, "on": true})).unwrap();
    }
    let hits = s.run("calendar.search", &json!({"query": "Planning", "account": id})).unwrap();
    assert_eq!(hits.as_array().map(Vec::len), Some(2), "{hits}");
    // Opened in Ann's calendar, which is read-only, it isn't deleted from the user's own.
    let delete = |s: &mut Session, cal: &str| s.run("event.delete", &json!({"account": id, "uid": "h1", "shownIn": cal}));
    assert!(delete(&mut s, ANNS).is_err());
    assert_eq!(shown(&s), both);
    delete(&mut s, OWN).unwrap();
    assert_eq!(shown(&s), [ANNS]);
    assert!(s.find_event("h1").is_some_and(|(_, e)| e.calendar == ANNS), "the other is the event now");
}

/// A weekly series with no guests, in `calendar`; with `moved`, one of its occurrences moved.
fn series(calendar: &str, moved: Option<i64>) -> Vec<StoredEvent> {
    let mut e = meeting("h1", calendar, "ACCEPTED");
    e.event.attendees.clear();
    e.event.rrule = Some("FREQ=WEEKLY;COUNT=6".into());
    let mut out = vec![e.clone()];
    out.extend(moved.map(|at| {
        e.event.rrule = None;
        e.event.recurrence_id = Some(at);
        (e.event.start, e.event.end) = (at + 3_600, at + 7_200);
        e
    }));
    out
}

/// Found in review of #569: a series in two calendars, one occurrence moved in the other alone:
/// deleting it (or that occurrence) from the user's own took the other calendar's item off its
/// server too, as that occurrence was held for the user's series'.
#[test]
fn a_series_deleted_from_one_calendar_stays_whole_in_the_other() {
    let week = NOW + 86_400 + 7 * 86_400;
    let anns = |s: &Session, id: &str| {
        let p = &s.pim[id];
        let all: Vec<&StoredEvent> = p.events.iter().chain(&p.twins).filter(|e| e.calendar == ANNS).collect();
        assert!(all.iter().all(|e| !e.dirty), "{all:?}");
        assert!(p.deleted.iter().all(|t| t.calendar == OWN), "{:?}", p.deleted);
        all.len()
    };
    for occurrence in [None, Some(week)] {
        let (mut s, id) = super::invite_placing::imap_session(&format!("series-copies-{}", occurrence.is_some()));
        let events: Vec<StoredEvent> = series(OWN, None).into_iter().chain(series(ANNS, Some(week))).collect();
        synced_as(&mut s, &id, &[ANNS, OWN], events, false);
        assert!(s.pim[&id].events.iter().all(|e| e.calendar == OWN), "the parts of one copy: {:?}", s.pim[&id].events);
        assert_eq!(anns(&s, &id), 2);
        let mut asked = json!({"account": id, "uid": "h1", "shownIn": OWN});
        if let Some(at) = occurrence {
            asked["occurrence"] = json!(at);
        }
        s.run("event.delete", &asked).unwrap();
        assert_eq!(anns(&s, &id), 2, "{occurrence:?}");
        let own = s.pim[&id].events.iter().filter(|e| e.calendar == OWN).count();
        assert_eq!((own, s.pim[&id].deleted.len()), if occurrence.is_some() { (1, 0) } else { (0, 1) });
    }
}

/// Found in review of #569: an event deleted while its change was being stored, with a copy in
/// another calendar: the copy took the stored one's place on the server.
#[test]
fn a_copy_isnt_taken_for_the_one_deleted_while_it_was_stored() {
    let (mut s, id) = super::invite_placing::imap_session("copy-deleted-stored");
    let events: Vec<StoredEvent> = series(OWN, None).into_iter().chain(series(ANNS, None)).collect();
    synced_as(&mut s, &id, &[ANNS, OWN], events, false);
    s.run("event.update", &json!({"account": id, "uid": "h1", "location": "Harbour"})).unwrap();
    let mut stored = s.pim[&id].events.iter().find(|e| e.calendar == OWN && e.dirty).cloned().expect("changed here");
    s.run("event.delete", &json!({"account": id, "uid": "h1", "shownIn": OWN})).unwrap();
    (stored.etag, stored.dirty) = ("\"new\"".into(), false);
    let sync = DavSync { pushed_events: vec![stored], checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    let p = &s.pim[&id];
    let [copy] = &p.events[..] else { panic!("{:?}", p.events) };
    assert!(copy.calendar == ANNS && copy.href.starts_with(ANNS) && !copy.dirty, "{copy:?}");
    assert_eq!(p.deleted.iter().map(|t| t.etag.as_str()).collect::<Vec<_>>(), ["\"new\""], "deleted as it's stored now");
}

/// Found in review of #569: a holiday brought into the calendar on this computer, and in one
/// shared with the user: the shared one opens, and the user's outlasts the next sync.
#[test]
fn a_copy_opens_beside_one_on_this_computer() {
    use mailcraft_model::pim::LOCAL;
    let (mut s, id) = super::invite_placing::imap_session("copy-beside-local");
    let own = |mut e: StoredEvent| {
        (e.calendar, e.href, e.etag) = (LOCAL.into(), String::new(), String::new());
        e
    };
    s.pim_mut(&id).events.extend(series(LOCAL, None).into_iter().map(own));
    synced_as(&mut s, &id, &[ANNS, OWN], series(ANNS, None), true);
    let here = |s: &Session| s.pim[&id].events.iter().chain(&s.pim[&id].twins).filter(|e| e.calendar == LOCAL).count();
    assert!(s.is_other_copy(&id, ANNS, "h1") && here(&s) == 1);
    s.act_on_copy(&id, ANNS, "h1").unwrap();
    assert!(s.find_event("h1").is_some_and(|(_, e)| e.calendar == ANNS));
    synced_as(&mut s, &id, &[ANNS, OWN], series(ANNS, None), true);
    assert_eq!(here(&s), 1);
    assert!(s.pim[&id].calendars.iter().any(|c| c.id == LOCAL), "its calendar is still listed");
}
