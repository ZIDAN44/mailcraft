//! Meetings answered on an Exchange account, on premises (EWS) or Microsoft 365 (Graph): the
//! answer is the server's to give and mail, as Outlook gives it there (on its copy), not mailed
//! by MailCraft beside it.

use mailcraft_model::Job;
use mailcraft_model::pim::EWS_CALENDAR;

use super::*;

/// The kinds of Exchange account: on premises, then Microsoft 365.
const KINDS: [bool; 2] = [false, true];

/// An Exchange account (Microsoft 365's, `graph`) Zoe's weekly meeting is in, as the server put
/// it in its calendar from the invitation (not answered yet): the session, the account and the
/// series.
fn exchange_meeting(name: &str, graph: bool) -> (Session, String, CalEvent) {
    let mut s = Session::open(Some(temp(&format!("{name}-{}", if graph { "graph" } else { "ews" }))), mailcraft_model::dates::Clock::new(NOW, 0));
    s.oauth_available = vec!["microsoft".into()];
    let account = if graph {
        json!({"email": "riley@studio.example", "graph": true})
    } else {
        json!({"email": "riley@studio.example", "password": "pw", "ews": "https://mail.studio.example/EWS/Exchange.asmx"})
    };
    let id = s.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    let series = CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=6".into()), ..invitation("weekly@studio.example", "Mix review", 0) };
    let cal = calendar(graph);
    let sync = DavSync {
        calendars: Some(vec![CalendarInfo { id: cal.clone(), name: "Calendar".into(), ..Default::default() }]),
        synced_calendars: vec![cal.clone()],
        events: vec![StoredEvent { calendar: cal, href: "S1".into(), etag: "ck".into(), event: series.clone(), dirty: false }],
        checked: NOW,
        ..Default::default()
    };
    s.apply_dav(&id, &sync);
    s.take_jobs();
    (s, id, series)
}

/// The account's own calendar: EWS's, or one of Graph's (its id is the server's).
fn calendar(graph: bool) -> String {
    if graph { "AAMkAGI2-calendar".into() } else { EWS_CALENDAR.into() }
}

/// Whether a message was queued to send.
fn mailed(jobs: &[Job]) -> bool {
    jobs.iter().any(|j| matches!(j, Job::Send { .. }))
}

/// The meeting's parts on the account.
fn kept<'a>(s: &'a Session, id: &str, uid: &str) -> Vec<&'a StoredEvent> {
    s.pim[id].events.iter().filter(|e| e.event.uid == uid).collect()
}

/// Accepted from the calendar, the answer goes to the server with the meeting (a sync is asked
/// for), and isn't mailed: Exchange answers the organizer itself. Once the server has it, nothing
/// more is sent.
#[test]
fn an_answer_on_exchange_is_the_servers_to_send() {
    for graph in KINDS {
        let (mut s, id, series) = exchange_meeting("answer", graph);
        s.run("event.respond", &json!({"uid": series.uid, "answer": "accepted"})).unwrap();
        let jobs = s.take_jobs();
        assert!(!mailed(&jobs), "{graph}: {jobs:?}");
        assert!(jobs.iter().any(|j| matches!(j, Job::SyncDav { .. })), "{jobs:?}");
        let parts = kept(&s, &id, &series.uid);
        let [master] = &parts[..] else { panic!("{parts:?}") };
        assert!(master.dirty);
        assert_eq!(master.event.attendees[0].partstat, "ACCEPTED");
        // Stored, and read back answered: nothing is mailed.
        let back = StoredEvent { etag: "ck2".into(), dirty: false, ..(*master).clone() };
        let sync = DavSync {
            calendars: Some(vec![CalendarInfo { id: calendar(graph), name: "Calendar".into(), ..Default::default() }]),
            synced_calendars: vec![calendar(graph)],
            pushed_events: vec![back.clone()],
            events: vec![back],
            checked: NOW,
            ..Default::default()
        };
        s.apply_dav(&id, &sync);
        assert!(!mailed(&s.take_jobs()), "{graph}");
        assert!(s.pim[&id].notices.is_empty(), "{:?}", s.pim[&id].notices);
    }
}

/// One occurrence declined: that occurrence goes to the server with the answer (Exchange
/// declines it there), and nothing is mailed. One the server can't answer (its copy the user's
/// own there) is mailed once the sync says so.
#[test]
fn an_occurrence_declined_on_exchange_and_one_the_server_cant_answer() {
    for graph in KINDS {
        let (mut s, id, series) = exchange_meeting("decline-one", graph);
        let second = series.start + WEEK;
        s.run("event.respond", &json!({"uid": series.uid, "answer": "declined", "occurrence": second})).unwrap();
        assert!(!mailed(&s.take_jobs()), "{graph}");
        let one = kept(&s, &id, &series.uid).into_iter().find(|e| e.event.recurrence_id == Some(second)).expect("the occurrence");
        assert!(one.dirty);
        assert_eq!(one.event.attendees[0].partstat, "DECLINED");
        // The server couldn't answer it: mailed.
        let sync = DavSync { mail_answers: vec![(series.uid.clone(), Some(second))], checked: NOW, ..Default::default() };
        let mut stored = one.clone();
        stored.dirty = false;
        stored.href = "S1-2".into();
        let sync = DavSync { pushed_events: vec![stored], ..sync };
        s.apply_dav(&id, &sync);
        let jobs = s.take_jobs();
        assert!(mailed(&jobs), "{graph}: {jobs:?}");
    }
}

/// The whole meeting declined from its invitation: the server's copy stays, declined, to be
/// declined there (Exchange takes it out of the calendar), rather than deleted without a word to
/// the organizer; nothing is mailed.
#[test]
fn a_meeting_declined_from_its_invitation_on_exchange() {
    for graph in KINDS {
        let (mut s, id, series) = exchange_meeting("decline-invite", graph);
        let ics = mailcraft_model::ical::write(std::slice::from_ref(&series), Some("REQUEST"), NOW);
        let raw = calendar_mail(ZOE, "Mix review", "text/calendar; method=REQUEST", ics.into_bytes(), "<i1@x>");
        let inbox = mailcraft_model::Folder {
            account: id.clone(),
            path: "INBOX".into(),
            role: mailcraft_model::FolderRole::Inbox,
            selectable: true,
            ..Default::default()
        };
        s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
        let key = file_whole(&mut s, mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 1 }, &raw);
        s.run("folder.open", &json!({"account": id, "folder": "INBOX"})).unwrap();
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        s.run("invite.respond", &json!({"answer": "declined"})).unwrap();
        let jobs = s.take_jobs();
        assert!(!mailed(&jobs), "{graph}: {jobs:?}");
        let parts = kept(&s, &id, &series.uid);
        let [master] = &parts[..] else { panic!("{graph}: {parts:?}") };
        assert_eq!((master.href.as_str(), master.dirty), ("S1", true));
        assert_eq!(master.event.attendees[0].partstat, "DECLINED");
        assert!(s.pim[&id].deleted.is_empty(), "not deleted unsaid: {:?}", s.pim[&id].deleted);
    }
}

/// An invitation that arrives on an Exchange account (issue #364): Exchange puts the meeting in
/// the calendar itself as it's delivered, as Outlook finds it there, so no copy of MailCraft's is
/// made beside it (the meeting was in the calendar twice); the calendar is read again to show the
/// server's. Answered before that copy is here, the answer waits for it rather than making one
/// (issue #385: it was refused, and lost).
#[test]
fn an_invitation_on_exchange_is_the_servers_to_put_in_the_calendar() {
    for graph in KINDS {
        let (mut s, id, _) = exchange_meeting("arrives", graph);
        let new = invitation("new@studio.example", "Grade review", 0);
        let ics = mailcraft_model::ical::write(std::slice::from_ref(&new), Some("REQUEST"), NOW);
        let raw = calendar_mail(ZOE, "Grade review", "text/calendar; method=REQUEST", ics.into_bytes(), "<i2@x>");
        let inbox = mailcraft_model::Folder {
            account: id.clone(),
            path: "INBOX".into(),
            role: mailcraft_model::FolderRole::Inbox,
            selectable: true,
            ..Default::default()
        };
        s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
        let key = file_whole(&mut s, mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 2 }, &raw);
        let arrived = s.summary(&key).cloned().expect("the invitation's summary");
        s.take_jobs();
        s.invitations_arrived(&[arrived]);
        assert!(kept(&s, &id, &new.uid).is_empty(), "{graph}: no copy of MailCraft's beside the server's");
        let jobs = s.take_jobs();
        assert!(jobs.iter().any(|j| matches!(j, Job::SyncDav { .. })), "{graph}: the calendar read again: {jobs:?}");

        // Another, to one occurrence of it.
        let one = CalEvent { recurrence_id: Some(new.start), sequence: 1, ..new.clone() };
        let ics = mailcraft_model::ical::write(&[one], Some("REQUEST"), NOW);
        let raw = calendar_mail(ZOE, "Grade review", "text/calendar; method=REQUEST", ics.into_bytes(), "<i3@x>");
        let only = file_whole(&mut s, mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 3 }, &raw);
        // Answered before the server's copy is read: nothing made, nothing mailed.
        s.run("folder.open", &json!({"account": id, "folder": "INBOX"})).unwrap();
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        let said = s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        assert_eq!(said["waiting"], true, "{graph}: {said}");
        assert_eq!(s.invite().unwrap().answer, "ACCEPTED", "{graph}: said at once");
        assert!(kept(&s, &id, &new.uid).is_empty(), "{graph}");
        assert!(!mailed(&s.take_jobs()), "{graph}");
        // Nor handed to someone else (found in GHSA-j6hp-9m89-5m2c's thirty-fourth review; with
        // Graph, the server mails what's sent of a meeting, and none is), and with an occurrence
        // of it alone there too, nor answered then (the thirty-fifth).
        let alone = CalEvent { recurrence_id: Some(new.start), ..new.clone() };
        for there in [vec![], vec![StoredEvent { calendar: calendar(graph), href: "S3".into(), event: alone, ..Default::default() }]] {
            s.pim.get_mut(&id).unwrap().events.extend(there.iter().cloned());
            assert!(s.run("invite.delegate", &json!({"to": "sam@studio.example"})).is_err(), "{graph}");
            assert_eq!(kept(&s, &id, &new.uid).len(), there.len(), "{graph}");
            let jobs = s.take_jobs();
            assert!(!mailed(&jobs) && (graph || jobs.iter().any(|j| matches!(j, Job::SyncDav { .. }))), "{graph}: {jobs:?}");
            assert_eq!(s.run("invite.respond", &json!({"answer": "tentative"})).unwrap()["waiting"], true, "{graph}");
            assert_eq!(s.pim[&id].awaited.len(), 1, "{graph}: the last answer alone");
            assert_eq!(kept(&s, &id, &new.uid).len(), there.len(), "{graph}");
            let jobs = s.take_jobs();
            assert!(!mailed(&jobs) && jobs.iter().any(|j| matches!(j, Job::SyncDav { .. })), "{graph}: {jobs:?}");
        }
        // An invitation to that occurrence is answered on it, as before.
        s.run("list.open", &json!({"key": only.to_id()})).unwrap();
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        let parts = kept(&s, &id, &new.uid);
        let [one] = &parts[..] else { panic!("{graph}: {parts:?}") };
        assert_eq!((one.href.as_str(), one.event.attendees[0].partstat.as_str()), ("S3", "ACCEPTED"), "{graph}");
        s.take_jobs();
        s.run("list.open", &json!({"key": key.to_id()})).unwrap();
        s.pim.get_mut(&id).unwrap().events.retain(|e| e.event.uid != new.uid);

        // The server's copy comes with the sync: the meeting is there once, and answered there.
        let theirs = StoredEvent { calendar: calendar(graph), href: "S2".into(), etag: "ck".into(), event: new.clone(), dirty: false };
        let sync = DavSync {
            calendars: Some(vec![CalendarInfo { id: calendar(graph), name: "Calendar".into(), ..Default::default() }]),
            synced_calendars: vec![calendar(graph)],
            events: vec![theirs],
            checked: NOW,
            ..Default::default()
        };
        s.apply_dav(&id, &sync);
        let parts = kept(&s, &id, &new.uid);
        let [one] = &parts[..] else { panic!("{graph}: {parts:?}") };
        assert_eq!((one.event.attendees[0].partstat.as_str(), one.dirty), ("TENTATIVE", true), "{graph}: given as it came");
        assert!(s.pim[&id].awaited.is_empty());
        assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { .. })), "{graph}: and sent");
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        let parts = kept(&s, &id, &new.uid);
        let [one] = &parts[..] else { panic!("{graph}: {parts:?}") };
        assert_eq!((one.href.as_str(), one.event.attendees[0].partstat.as_str()), ("S2", "ACCEPTED"));
        assert!(!mailed(&s.take_jobs()), "{graph}");
    }
}

/// A series made here with one occurrence changed, stored by an Exchange server that names it by
/// a uid of its own: the occurrence follows it and goes next (found testing #506 on grommunio:
/// it kept the uid the series no longer had, and was never sent).
#[test]
fn a_new_series_changed_occurrence_follows_the_uid_exchange_gives() {
    for graph in KINDS {
        let (mut s, id, series) = exchange_meeting("new-uid", graph);
        let cal = calendar(graph);
        let made = CalEvent { uid: "made@here.example".into(), organizer: None, attendees: vec![], summary: "Stand-up".into(), ..series };
        let moved = CalEvent { rrule: None, recurrence_id: Some(made.start + 7 * 86_400), summary: "Moved".into(), ..made.clone() };
        let part = |event: &CalEvent, href: &str, dirty| StoredEvent {
            calendar: cal.clone(),
            href: href.into(),
            etag: "1".into(),
            event: event.clone(),
            dirty,
        };
        s.pim_mut(&id).events = vec![part(&made, "", true), part(&moved, "", true)];
        let theirs = CalEvent { uid: "0400-theirs".into(), ..made.clone() };
        let sync = DavSync {
            synced_calendars: vec![cal.clone()],
            calendars: Some(s.pim[&id].calendars.clone()),
            pushed_events: vec![part(&made, "S2", false)],
            events: vec![part(&theirs, "S2", false)],
            checked: NOW,
            ..Default::default()
        };
        s.apply_dav(&id, &sync);
        let now: Vec<(&str, &str, bool)> =
            kept(&s, &id, "0400-theirs").into_iter().map(|e| (e.event.summary.as_str(), e.href.as_str(), e.dirty)).collect();
        assert!(now.contains(&("Stand-up", "S2", false)) && now.contains(&("Moved", "", true)) && now.len() == 2, "{graph}: {now:?}");
        assert!(kept(&s, &id, "made@here.example").is_empty());
        assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { .. })), "{graph}: sent next");
    }
}

/// An account of `graph`'s kind with the invitation `event` from `from` open, its meeting not in
/// the calendar yet: the session and the account.
fn invited(name: &str, graph: bool, from: (&str, &str), event: &CalEvent) -> (Session, String) {
    let (mut s, id, _) = exchange_meeting(name, graph);
    let ics = mailcraft_model::ical::write(std::slice::from_ref(event), Some("REQUEST"), NOW);
    let raw = calendar_mail(from, "Invitation: Colour test", "text/calendar; method=REQUEST", ics.into_bytes(), "<g1@x>");
    let inbox = mailcraft_model::Folder {
        account: id.clone(),
        path: "INBOX".into(),
        role: mailcraft_model::FolderRole::Inbox,
        selectable: true,
        ..Default::default()
    };
    s.apply(Event::Folders { account: id.clone(), folders: vec![inbox] });
    let key = file_whole(&mut s, mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 2 }, &raw);
    s.run("folder.open", &json!({"account": id, "folder": "INBOX"})).unwrap();
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    s.take_jobs();
    (s, id)
}

/// The calendar read: the server's copies `events` in it.
fn read(s: &mut Session, id: &str, graph: bool, events: Vec<CalEvent>, checked: i64) {
    let cal = calendar(graph);
    let item = |(n, event)| StoredEvent { calendar: cal.clone(), href: format!("G{n}"), etag: "ck".into(), event, dirty: false };
    let sync = DavSync {
        calendars: Some(s.pim[id].calendars.clone()),
        synced_calendars: vec![cal.clone()],
        events: events.into_iter().enumerate().map(item).collect(),
        checked,
        ..Default::default()
    };
    s.apply_dav(id, &sync);
}

/// Issue #385: an invitation from Google Calendar, sent from an address of Google's for the
/// organizer, accepted before Exchange's copy was read: the answer was lost, and with that copy
/// here (its subject the mail's, no version of it said) the invitation "wasn't sent by the
/// meeting's organizer" and couldn't be answered at all.
#[test]
fn googles_invitation_is_answered_on_exchange() {
    const GOOGLE: (&str, &str) = ("Google Calendar", "calendar-notification@google.com");
    for graph in KINDS {
        let event = CalEvent { dtstamp: NOW - 60, ..invitation("g7@google.com", "Colour test", 2) };
        let theirs = CalEvent { summary: "Invitation: Colour test".into(), dtstamp: 0, sequence: 0, ..event.clone() };
        let (mut s, id) = invited("google", graph, GOOGLE, &event);
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        read(&mut s, &id, graph, vec![theirs.clone()], NOW);
        let there = |s: &Session| kept(s, &id, &event.uid).iter().map(|e| (e.event.attendees[0].partstat.clone(), e.dirty)).collect::<Vec<_>>();
        assert_eq!(there(&s), [("ACCEPTED".to_string(), true)], "{graph}");
        // Stored there, and read back: accepted still, and another answer can be given.
        let mut answered = theirs.clone();
        answered.attendees[0].partstat = "ACCEPTED".into();
        s.pim_mut(&id).events.iter_mut().for_each(|e| e.dirty = false);
        read(&mut s, &id, graph, vec![answered], NOW);
        let inv = s.invite().unwrap();
        assert_eq!((inv.problem, inv.answer.as_str(), inv.in_calendar), (None, "ACCEPTED", true), "{graph}");
        s.run("invite.respond", &json!({"answer": "tentative"})).unwrap();
        assert_eq!(there(&s), [("TENTATIVE".to_string(), true)], "{graph}");
        assert!(!mailed(&s.take_jobs()), "{graph}: the server tells the organizer");

        // Another time, or another's meeting under its uid, isn't that invitation.
        for other in [CalEvent { start: theirs.start + 3600, ..theirs.clone() }, CalEvent { organizer: Some(me("")), ..theirs.clone() }] {
            let (mut s, id) = invited("google-other", graph, GOOGLE, &event);
            s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
            read(&mut s, &id, graph, vec![other], NOW);
            assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::NotFromOrganizer), "{graph}");
            let parts = kept(&s, &id, &event.uid);
            assert!(parts.iter().all(|e| !e.dirty && e.event.attendees[0].partstat == "NEEDS-ACTION"), "{graph}: {parts:?}");
            assert!(s.pim[&id].awaited.is_empty(), "{graph}: not tried again");
        }
    }
}

/// An answer waits for the server's copy through a restart, for ten minutes of calendars read;
/// then Exchange isn't putting the meeting there, and it's put there and mailed as where no
/// server does. Called off meanwhile, there's nothing to answer.
#[test]
fn an_answer_waits_so_long_for_the_servers_copy() {
    let event = invitation("late@studio.example", "Grade review", 0);
    let (mut s, id) = invited("late", false, ZOE, &event);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let saved = serde_json::to_string(&s.pim[&id]).unwrap();
    let back: mailcraft_model::pim::Pim = serde_json::from_str(&saved).unwrap();
    assert_eq!(back.awaited, s.pim[&id].awaited);
    s.take_jobs();
    s.clock.now += 300;
    read(&mut s, &id, false, Vec::new(), NOW + 300);
    assert!(kept(&s, &id, &event.uid).is_empty() && !mailed(&s.take_jobs()) && s.pim[&id].awaited.len() == 1);
    s.clock.now += 400;
    read(&mut s, &id, false, Vec::new(), NOW + 700);
    let parts = kept(&s, &id, &event.uid);
    let [one] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!(one.event.attendees[0].partstat, "ACCEPTED");
    assert!(s.pim[&id].awaited.is_empty() && mailed(&s.take_jobs()));

    let (mut s, id) = invited("late-off", false, ZOE, &event);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let off = CalEvent { status: "CANCELLED".into(), sequence: 1, ..event.clone() };
    let ics = mailcraft_model::ical::write(&[off], Some("CANCEL"), NOW);
    let raw = calendar_mail(ZOE, "Cancelled", "text/calendar; method=CANCEL", ics.into_bytes(), "<g2@x>");
    let key = file_whole(&mut s, mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 3 }, &raw);
    let inbox = s.store.as_ref().unwrap().load_folder(&id, "INBOX").unwrap();
    let arrived: Vec<_> = inbox.messages.iter().filter(|m| m.key == key).map(|m| mailcraft_model::Summary::clone(m)).collect();
    assert_eq!((arrived.len(), s.pim[&id].awaited.len()), (1, 1));
    s.invitations_arrived(&arrived);
    assert!(s.pim[&id].awaited.is_empty());
}

/// A meeting message for the account, from `from`, as it arrives (`n`, the message's number).
fn arrives(s: &mut Session, id: &str, from: (&str, &str), event: CalEvent, method: &str, n: u32) {
    let ics = mailcraft_model::ical::write(&[event], Some(method), NOW);
    let raw = calendar_mail(from, "Grade review", &format!("text/calendar; method={method}"), ics.into_bytes(), &format!("<m{n}@x>"));
    let key = file_whole(s, mailcraft_model::MessageKey { account: id.into(), folder: "INBOX".into(), validity: 1, uid: n }, &raw);
    let inbox = s.store.as_ref().unwrap().load_folder(id, "INBOX").unwrap();
    let arrived: Vec<_> = inbox.messages.iter().filter(|m| m.key == key).map(|m| mailcraft_model::Summary::clone(m)).collect();
    s.invitations_arrived(&arrived);
}

/// A waiting answer isn't given on the say of anything but the calendar read: what a pass sends
/// before it reads, or a pass of contacts alone, left it to wait ten minutes and then mailed it
/// beside Exchange's copy. Given on a copy the organizer has moved since, it isn't: as the
/// answer is the invitation's, it put the meeting back to its old time on the server.
#[test]
fn a_waiting_answer_goes_on_the_calendar_read_and_not_on_a_moved_meeting() {
    let event = invitation("moved@studio.example", "Grade review", 0);
    let (mut s, id) = invited("moved-wait", false, ZOE, &event);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    s.take_jobs();
    s.clock.now += 700;
    for sync in [DavSync { sent_only: true, checked: NOW + 700, ..Default::default() }, DavSync { checked: NOW + 700, ..Default::default() }] {
        s.apply_dav(&id, &sync);
        assert!(s.pim[&id].awaited.len() == 1 && !mailed(&s.take_jobs()), "{sync:?}");
    }
    let moved = CalEvent { start: event.start + 3600, end: event.end + 3600, dtstamp: 0, sequence: 0, ..event.clone() };
    read(&mut s, &id, false, vec![moved.clone()], NOW + 700);
    let parts = kept(&s, &id, &event.uid);
    let [one] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((one.event.start, one.dirty, one.event.attendees[0].partstat.as_str()), (moved.start, false, "NEEDS-ACTION"));
    assert!(s.pim[&id].awaited.is_empty() && !mailed(&s.take_jobs()));
    assert!(s.notices.iter().any(|n| n.text == crate::session::pim::invite::ANSWER_AGAIN), "{:?}", s.notices);
}

/// Only the organizer's message ends a waiting answer: a cancellation from anyone else (a guest
/// knows the meeting's uid) left the user's answer lost without a word. The organizer's newer
/// invitation ends it, to be answered anew.
#[test]
fn only_the_organizers_message_ends_a_waiting_answer() {
    let event = invitation("forged@studio.example", "Grade review", 0);
    let (mut s, id) = invited("forged-cancel", false, ZOE, &event);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let off = CalEvent { status: "CANCELLED".into(), sequence: 1, ..event.clone() };
    arrives(&mut s, &id, ("Sam", "sam@studio.example"), off, "CANCEL", 3);
    assert_eq!(s.pim[&id].awaited.len(), 1, "a guest's cancellation");
    let again = CalEvent { sequence: 1, start: event.start + 3600, end: event.end + 3600, ..event.clone() };
    arrives(&mut s, &id, ZOE, again, "REQUEST", 4);
    assert!(s.pim[&id].awaited.is_empty());
    assert!(s.notices.iter().any(|n| n.text == crate::session::pim::invite::ANSWER_AGAIN), "{:?}", s.notices);
}
