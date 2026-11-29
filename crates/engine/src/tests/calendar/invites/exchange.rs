//! Meetings answered on an Exchange (EWS) account: the answer is the server's to give and mail,
//! as Outlook gives it there (a response object on its copy), not mailed by MailCraft beside it.

use mailcraft_model::Job;
use mailcraft_model::pim::EWS_CALENDAR;

use super::*;

/// An Exchange account Zoe's weekly meeting is in, as the server put it in its calendar from the
/// invitation (not answered yet): the session, the account and the series.
fn exchange_meeting(name: &str) -> (Session, String, CalEvent) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s
        .run("account.add", &json!({"email": "riley@studio.example", "password": "pw", "ews": "https://mail.studio.example/EWS/Exchange.asmx"}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let series = CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=6".into()), ..invitation("weekly@studio.example", "Mix review", 0) };
    let sync = DavSync {
        calendars: Some(vec![CalendarInfo { id: EWS_CALENDAR.into(), name: "Calendar".into(), ..Default::default() }]),
        synced_calendars: vec![EWS_CALENDAR.into()],
        events: vec![StoredEvent { calendar: EWS_CALENDAR.into(), href: "S1".into(), etag: "ck".into(), event: series.clone(), dirty: false }],
        checked: NOW,
        ..Default::default()
    };
    s.apply_dav(&id, &sync);
    s.take_jobs();
    (s, id, series)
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
    let (mut s, id, series) = exchange_meeting("ews-answer");
    s.run("event.respond", &json!({"uid": series.uid, "answer": "accepted"})).unwrap();
    let jobs = s.take_jobs();
    assert!(!mailed(&jobs), "{jobs:?}");
    assert!(jobs.iter().any(|j| matches!(j, Job::SyncDav { .. })), "{jobs:?}");
    let parts = kept(&s, &id, &series.uid);
    let [master] = &parts[..] else { panic!("{parts:?}") };
    assert!(master.dirty);
    assert_eq!(master.event.attendees[0].partstat, "ACCEPTED");
    // Stored, and read back answered: nothing is mailed.
    let back = StoredEvent { etag: "ck2".into(), dirty: false, ..(*master).clone() };
    let sync = DavSync {
        calendars: Some(vec![CalendarInfo { id: EWS_CALENDAR.into(), name: "Calendar".into(), ..Default::default() }]),
        synced_calendars: vec![EWS_CALENDAR.into()],
        pushed_events: vec![back.clone()],
        events: vec![back],
        checked: NOW,
        ..Default::default()
    };
    s.apply_dav(&id, &sync);
    assert!(!mailed(&s.take_jobs()));
    assert!(s.pim[&id].notices.is_empty(), "{:?}", s.pim[&id].notices);
}

/// One occurrence declined: that occurrence goes to the server with the answer (Exchange
/// declines it there), and nothing is mailed. One the server can't answer (its copy the user's
/// own there) is mailed once the sync says so.
#[test]
fn an_occurrence_declined_on_exchange_and_one_the_server_cant_answer() {
    let (mut s, id, series) = exchange_meeting("ews-decline-one");
    let second = series.start + WEEK;
    s.run("event.respond", &json!({"uid": series.uid, "answer": "declined", "occurrence": second})).unwrap();
    assert!(!mailed(&s.take_jobs()));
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
    assert!(mailed(&jobs), "{jobs:?}");
}

/// The whole meeting declined from its invitation: the server's copy stays, declined, to be
/// declined there (Exchange takes it out of the calendar), rather than deleted without a word to
/// the organizer; nothing is mailed.
#[test]
fn a_meeting_declined_from_its_invitation_on_exchange() {
    let (mut s, id, series) = exchange_meeting("ews-decline-invite");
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
    assert!(!mailed(&jobs), "{jobs:?}");
    let parts = kept(&s, &id, &series.uid);
    let [master] = &parts[..] else { panic!("{parts:?}") };
    assert_eq!((master.href.as_str(), master.dirty), ("S1", true));
    assert_eq!(master.event.attendees[0].partstat, "DECLINED");
    assert!(s.pim[&id].deleted.is_empty(), "not deleted unsaid: {:?}", s.pim[&id].deleted);
}
