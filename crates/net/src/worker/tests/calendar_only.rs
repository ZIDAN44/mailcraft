//! Issue #61: an account with calendars and contacts only, and no mail server. Its thread syncs
//! them with the CalDAV and CardDAV server and nothing else; what's for mail is answered at once.

use std::time::Duration;

use mailcraft_model::ical::ShowAs;
use mailcraft_model::job::Secret;
use mailcraft_model::{AccountConfig, DavSettings, MessageKey, SyncStatus};

use super::*;
use crate::fakes::fake_dav::{BOOK, CAL, PASSWORD, USER, serve};

fn synced(e: &Event) -> bool {
    matches!(e, Event::DavSynced { .. })
}

fn status(e: &Event) -> Option<&SyncStatus> {
    match e {
        Event::Status { status, .. } if !matches!(status, SyncStatus::Connecting) => Some(status),
        _ => None,
    }
}

/// A calendar-only account at `server` (its root, as the user would give it).
fn account(server: &str) -> AccountConfig {
    let dav = DavSettings { caldav: server.into(), carddav: server.into(), username: None };
    AccountConfig { id: "a1".into(), email: USER.into(), username: USER.into(), dav: Some(dav), ..Default::default() }
}

fn start(name: &str, server: &str, password: &str) -> Pool {
    let store = crate::fake::store(name);
    let mut pool = Pool::new(store, std::sync::Arc::new(MemoryCredentials::default()));
    let account = account(server);
    assert!(account.is_calendar_only() && account.is_local() && account.has_server());
    pool.submit(Job::Start { account, password: Some(Secret(password.into())) });
    pool
}

fn requests(data: &std::sync::Arc<std::sync::Mutex<crate::fakes::fake_dav::Data>>) -> usize {
    data.lock().unwrap().log.len()
}

/// From the server's bare address: its calendars and contacts found and read, the account said
/// to be up to date, and a change asked for sent at once.
#[test]
fn syncs_calendars_and_contacts_from_the_bare_server_address() {
    let server = serve();
    {
        let mut d = server.data.lock().unwrap();
        let event = mailcraft_model::ical::CalEvent {
            uid: "e1".into(),
            summary: "Dentist".into(),
            start: 1_800_000_000,
            end: 1_800_003_600,
            ..Default::default()
        };
        d.put(&format!("{CAL}e1.ics"), &mailcraft_model::ical::write(&[event], None, 0));
        let card = mailcraft_model::vcard::Card { uid: "c1".into(), name: "Zoe Park".into(), ..Default::default() };
        d.put(&format!("{BOOK}c1.vcf"), &mailcraft_model::vcard::write(&card));
    }
    let mut pool = start("calendar-only-sync", &server.base, PASSWORD);
    let first = until(&pool, "the first sync", synced).pop().unwrap();
    let Event::DavSynced { sync, .. } = &first else { panic!("not a sync: {first:?}") };
    assert_eq!(sync.caldav_home.as_deref(), Some(format!("{}/dav/cal/", server.base).as_str()));
    assert_eq!(sync.carddav_home.as_deref(), Some(format!("{}/dav/card/", server.base).as_str()));
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Dentist"]);
    assert_eq!(sync.cards.iter().map(|c| c.card.display()).collect::<Vec<_>>(), ["Zoe Park"]);
    until(&pool, "online", |e| matches!(status(e), Some(SyncStatus::Online { .. })));
    // A change made here: synced again now, not in a quarter of an hour.
    pool.submit(Job::SyncDav { account: "a1".into() });
    until(&pool, "the sync asked for", synced);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A refused password says so, and isn't tried again for every change made meanwhile: only Send /
/// Receive (or a new password) tries again.
#[test]
fn a_wrong_password_waits_for_send_receive() {
    let server = serve();
    let mut pool = start("calendar-only-password", &server.base, "wrong");
    until(&pool, "the password asked for", |e| matches!(status(e), Some(SyncStatus::NeedsPassword { .. })));
    let tried = requests(&server.data);
    pool.submit(Job::SyncDav { account: "a1".into() });
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(requests(&server.data), tried, "tried again for a change: {:?}", server.data.lock().unwrap().log);
    pool.submit(Job::SyncAll { account: "a1".into() });
    until(&pool, "asked again", |e| matches!(status(e), Some(SyncStatus::NeedsPassword { .. })));
    assert!(requests(&server.data) > tried);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// A server that can't be reached is an error the account shows, not a crash or a hang, and it's
/// tried again later.
#[test]
fn a_server_gone_is_an_error_and_tried_again() {
    // A port of the test's own, every connection to it dropped unanswered. Not one let go of:
    // another test's server can be given it meanwhile (found under load: the "gone" server
    // answered, and there was no second error).
    let gone = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}", gone.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for conn in gone.incoming() {
            drop(conn);
        }
    });
    let mut pool = start("calendar-only-gone", &base, PASSWORD);
    let failed = until(&pool, "an error", |e| matches!(status(e), Some(SyncStatus::Error { .. }))).pop().unwrap();
    let Some(SyncStatus::Error { error, .. }) = status(&failed) else { panic!("not an error: {failed:?}") };
    assert!(!error.is_empty());
    // Tried again after the backoff (five seconds), without being asked.
    until(&pool, "a second try", |e| matches!(status(e), Some(SyncStatus::Error { .. })));
    pool.submit(Job::Remove { account: "a1".into() });
}

/// What's for mail gets its answer at once from the pool (it has no mail server): nothing waits
/// on its thread, and nothing is queued to be sent for good.
#[test]
fn mail_jobs_are_answered_without_a_mail_server() {
    let server = serve();
    let mut pool = start("calendar-only-mail", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    pool.submit(Job::Send {
        account: "a1".into(),
        id: 7,
        raw: b"Subject: hi\r\n\r\nhi".to_vec(),
        from: USER.into(),
        recipients: vec!["you@example.org".into()],
        sent_folder: None,
    });
    let e = until(&pool, "the send refused", |e| matches!(e, Event::SendFailed { .. } | Event::Queued { .. } | Event::Sent { .. })).pop().unwrap();
    assert!(matches!(e, Event::SendFailed { id: 7, .. }), "{e:?}");
    let key = MessageKey { account: "a1".into(), folder: "INBOX".into(), uid: 1, ..Default::default() };
    pool.submit(Job::FetchBody { key });
    until(&pool, "the body's answer", |e| matches!(e, Event::BodyFailed { .. } | Event::Body { .. }));
    pool.submit(Job::GetVacation { account: "a1".into() });
    until(&pool, "automatic replies' answer", |e| matches!(e, Event::Vacation { .. }));
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found on a real Baïkal (sabre/dav), whose sign-in is Digest unless set otherwise: every request
/// was refused ("the calendar server refused the user name or password"), as only Basic was sent.
/// Digest is answered, its nonce gone stale is answered again, and a wrong password still asks.
#[test]
fn a_server_taking_digest_only_is_signed_in_to() {
    let server = serve();
    server.data.lock().unwrap().digest = Some("n1".into());
    {
        let mut d = server.data.lock().unwrap();
        let event = mailcraft_model::ical::CalEvent {
            uid: "e1".into(),
            summary: "Dentist".into(),
            start: 1_800_000_000,
            end: 1_800_003_600,
            ..Default::default()
        };
        d.put(&format!("{CAL}e1.ics"), &mailcraft_model::ical::write(&[event], None, 0));
    }
    let mut pool = start("calendar-only-digest", &server.base, PASSWORD);
    let first = until(&pool, "the first sync", synced).pop().unwrap();
    let Event::DavSynced { sync, .. } = &first else { panic!("not a sync: {first:?}") };
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Dentist"]);
    // Answered at once after the first refusal, not refused first every time.
    let refused = |s: &crate::fakes::fake_dav::Server| s.data.lock().unwrap().refused;
    let before = refused(&server);
    pool.submit(Job::SyncDav { account: "a1".into() });
    until(&pool, "a second sync", synced);
    assert_eq!(refused(&server), before, "{:?}", server.data.lock().unwrap().log);
    // The nonce goes stale: answered again with the new one, and the sync goes on.
    server.data.lock().unwrap().digest = Some("n2".into());
    pool.submit(Job::SyncDav { account: "a1".into() });
    until(&pool, "a sync after the nonce went stale", synced);
    assert_eq!(refused(&server), before + 1, "refused once, as stale");
    pool.submit(Job::Remove { account: "a1".into() });
    let mut wrong = start("calendar-only-digest-wrong", &server.base, "wrong");
    until(&wrong, "the password asked for", |e| matches!(status(e), Some(SyncStatus::NeedsPassword { .. })));
    wrong.submit(Job::Remove { account: "a1".into() });
}

/// Where the account's calendars are, kept as the engine keeps it after a sync.
fn save_home(pool: &Pool, base: &str) {
    let pim = mailcraft_model::pim::Pim { caldav_home: Some(format!("{base}/dav/cal/")), ..Default::default() };
    pool.store.save_account_doc("a1", mailcraft_model::pim::PIM_DOC, &pim).unwrap();
}

/// Issue #242: colleagues' free/busy times from a server that schedules (RFC 6638), asked of the
/// user's outbox as the user, an answer each; from one that doesn't, why there are none. Before,
/// the pool answered "not connected" for an account with no mail server, and any account but an
/// Exchange one said only Exchange could.
#[test]
fn colleagues_times_come_from_a_server_that_schedules() {
    let ask = |pool: &mut Pool| {
        let people = vec!["ana@studio.example".to_string(), "nobody@studio.example".into()];
        pool.submit(Job::FreeBusy { account: "a1".into(), people, from: 1_800_000_000, to: 1_800_604_800 });
        let e = until(pool, "the times", |e| matches!(e, Event::FreeBusy { .. })).pop().unwrap();
        let Event::FreeBusy { answers, .. } = e else { panic!("not times: {e:?}") };
        answers
    };
    let server = serve();
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        let lines = "FREEBUSY;FBTYPE=BUSY:20270115T080000Z/20270115T090000Z\r\nFREEBUSY;FBTYPE=BUSY-TENTATIVE:20270115T100000Z/PT30M\r\n";
        d.free_busy.insert("ana@studio.example".into(), lines.into());
    }
    let mut pool = start("calendar-only-free-busy", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    // Not known yet (the engine keeps where the calendars are, once a sync found them): said.
    assert!(ask(&mut pool).iter().all(|a| a.error.as_deref().is_some_and(|e| e.contains("isn't known"))));
    save_home(&pool, &server.base);
    let answers = ask(&mut pool);
    assert_eq!(answers.len(), 2, "{answers:?}");
    let ana: Vec<(i64, i64, ShowAs)> = answers[0].busy.iter().map(|b| (b.start, b.end, b.show_as)).collect();
    assert_eq!(answers[0].error, None, "{answers:?}");
    assert_eq!(ana, [(1_800_000_000, 1_800_003_600, ShowAs::Busy), (1_800_007_200, 1_800_009_000, ShowAs::Tentative)]);
    assert_eq!(answers[1].error.as_deref(), Some("Invalid calendar user"));
    {
        let d = server.data.lock().unwrap();
        let (originator, recipient, body) = d.queries.first().cloned().unwrap();
        assert_eq!(originator, format!("mailto:{USER}"));
        assert_eq!(recipient, "mailto:ana@studio.example, mailto:nobody@studio.example");
        assert!(body.contains(&format!("ORGANIZER:mailto:{USER}\r\n")) && body.contains("DTSTART:20270115T080000Z\r\n"), "{body}");
    }
    pool.submit(Job::Remove { account: "a1".into() });

    // A server that doesn't schedule: said for each, and nothing POSTed.
    let server = serve();
    let mut pool = start("calendar-only-free-busy-none", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    save_home(&pool, &server.base);
    let answers = ask(&mut pool);
    assert!(answers.iter().all(|a| a.busy.is_empty() && a.error.as_deref().is_some_and(|e| e.contains("doesn't give"))), "{answers:?}");
    assert!(server.data.lock().unwrap().queries.is_empty());
    pool.submit(Job::Remove { account: "a1".into() });
}

/// The work time a server that schedules keeps on the user's inbox (RFC 7953's
/// `calendar-availability`, as Nextcloud and Stalwart do): read, set with each day's own hours and
/// read back as set; on one that refuses it (SOGo), why. Before, the pool answered "not
/// connected" for an account with no mail server, and any account but an Exchange one said its
/// server kept none.
#[test]
fn the_work_time_is_kept_by_a_server_that_schedules() {
    use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};
    let ask = |pool: &mut Pool, set: Option<WorkHours>, seen: Option<WorkHours>| {
        pool.submit(Job::WorkTime { account: "a1".into(), request: 7, set, seen });
        let e = until(pool, "the work time", |e| matches!(e, Event::WorkTime { .. })).pop().unwrap();
        let Event::WorkTime { request: 7, work, error, written, .. } = e else { panic!("not the work time, or not to this ask: {e:?}") };
        (work, error, written)
    };
    let server = serve();
    server.data.lock().unwrap().schedules = true;
    let mut pool = start("calendar-only-work-time", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    save_home(&pool, &server.base);
    assert_eq!(ask(&mut pool, None, None), (None, None, false), "none kept yet");
    let zone = WorkZone { name: Some("Europe/Berlin".into()), ..Default::default() };
    let week = vec![WorkPeriod { days: 0b000_1111, start: 8 * 60, end: 17 * 60 }, WorkPeriod { days: 0b001_0000, start: 9 * 60, end: 13 * 60 }];
    let (work, error, written) = ask(&mut pool, Some(WorkHours { periods: week.clone(), zone }), None);
    assert_eq!((error, written), (None, true));
    let work = work.expect("read back");
    assert_eq!((work.periods.clone(), work.zone.name.as_deref()), (week, Some("Europe/Berlin")));
    let kept = server.data.lock().unwrap().availability.clone().unwrap_or_default();
    assert!(kept.contains("RRULE:FREQ=WEEKLY;BYDAY=FR\r\n"), "{kept}");
    // Changed there since it was read (seen as none): what's there, not written over.
    let one = WorkHours { periods: vec![WorkPeriod::default()], zone: WorkZone::default() };
    assert_eq!(ask(&mut pool, Some(one.clone()), None), (Some(work.clone()), None, false));
    assert_eq!(server.data.lock().unwrap().availability.as_deref(), Some(kept.as_str()));
    // Written over one of the server's own: under its UID, not MailCraft's.
    let theirs = "BEGIN:VCALENDAR\r\nBEGIN:VAVAILABILITY\r\nUID:the-servers-own\r\nBEGIN:AVAILABLE\r\nDTSTART:20240101T090000Z\r\n\
DTEND:20240101T170000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY\r\nEND:VCALENDAR\r\n";
    server.data.lock().unwrap().availability = Some(theirs.into());
    let (read, ..) = ask(&mut pool, None, None);
    let (_, error, written) = ask(&mut pool, Some(WorkHours { periods: work.periods.clone(), zone: work.zone.clone() }), read);
    assert_eq!((error, written), (None, true));
    let kept = server.data.lock().unwrap().availability.clone().unwrap_or_default();
    assert!(kept.contains("UID:the-servers-own\r\n") && !kept.contains("UID:mailcraft-work-time\r\n"), "{kept}");
    // Refused: said, with what the server keeps left as it was.
    server.data.lock().unwrap().refuses_availability = Some("403 Forbidden");
    let (work, error, _) = ask(&mut pool, Some(one), Some(work));
    assert!(work.is_none() && error.as_deref().is_some_and(|e| e.contains("HTTP 403")), "{error:?}");
    assert_eq!(server.data.lock().unwrap().availability.as_deref(), Some(kept.as_str()));
    pool.submit(Job::Remove { account: "a1".into() });

    // A server that doesn't schedule has no inbox to keep one in.
    let server = serve();
    let mut pool = start("calendar-only-work-time-none", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    save_home(&pool, &server.base);
    let (work, error, _) = ask(&mut pool, None, None);
    assert!(work.is_none() && error.as_deref().is_some_and(|e| e.contains("keeps no work time")), "{error:?}");
    pool.submit(Job::Remove { account: "a1".into() });
}

/// The work time is never written over one MailCraft can't hold (a holiday blocked out beside
/// the week), never sent to an inbox the server names on another origin, and not set again on
/// a server that refused to keep one.
#[test]
fn a_servers_work_time_is_written_only_where_it_should_be() {
    use mailcraft_model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};
    let ask = |pool: &mut Pool, set: Option<WorkHours>| {
        pool.submit(Job::WorkTime { account: "a1".into(), request: 0, set, seen: None });
        let e = until(pool, "the work time", |e| matches!(e, Event::WorkTime { .. })).pop().unwrap();
        let Event::WorkTime { work, error, .. } = e else { panic!("not the work time: {e:?}") };
        (work, error)
    };
    let one = || Some(WorkHours { periods: vec![WorkPeriod::default()], zone: WorkZone::default() });
    let patched = |server: &crate::fakes::fake_dav::Server| server.data.lock().unwrap().log.iter().filter(|l| l.starts_with("PROPPATCH")).count();
    let server = serve();
    let holiday = "BEGIN:VCALENDAR\r\nBEGIN:VAVAILABILITY\r\nBEGIN:AVAILABLE\r\nDTSTART:20240101T080000Z\r\nDTEND:20240101T170000Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO\r\nEND:AVAILABLE\r\n\
BEGIN:AVAILABLE\r\nDTSTART:20261224T000000Z\r\nDTEND:20261227T000000Z\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY\r\nEND:VCALENDAR\r\n";
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        d.availability = Some(holiday.into());
    }
    let mut pool = start("calendar-only-work-time-kept", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    save_home(&pool, &server.base);
    let (work, error) = ask(&mut pool, one());
    assert!(work.is_none() && error.as_deref().is_some_and(|e| e.contains("aren't every week")), "{error:?}");
    assert_eq!((patched(&server), server.data.lock().unwrap().availability.as_deref()), (0, Some(holiday)), "left as it was");

    // A failure that passes (a 500, a conflict): tried again the next time, and then kept.
    {
        let mut d = server.data.lock().unwrap();
        d.availability = None;
        d.refuses_availability = Some("500 Internal Server Error");
    }
    assert!(ask(&mut pool, one()).1.is_some_and(|e| e.contains("HTTP 500") && !e.contains("doesn't keep")));
    server.data.lock().unwrap().refuses_availability = Some("409 Conflict");
    assert!(ask(&mut pool, one()).1.is_some_and(|e| e.contains("HTTP 409")));
    server.data.lock().unwrap().refuses_availability = None;
    let (work, error) = ask(&mut pool, one());
    assert!(work.is_some() && error.is_none(), "{error:?}");
    assert_eq!(patched(&server), 3);

    // Refused once: not sent again.
    {
        let mut d = server.data.lock().unwrap();
        d.availability = None;
        d.refuses_availability = Some("403 Forbidden");
    }
    assert!(ask(&mut pool, one()).1.is_some_and(|e| e.contains("HTTP 403")));
    assert!(ask(&mut pool, one()).1.is_some_and(|e| e.contains("keeps no work time")));
    assert_eq!(patched(&server), 4, "one refusal");
    pool.submit(Job::Remove { account: "a1".into() });

    // An inbox named on another server: nothing goes there.
    let other = serve();
    other.data.lock().unwrap().schedules = true;
    let server = serve();
    {
        let mut d = server.data.lock().unwrap();
        d.schedules = true;
        d.inbox_elsewhere = Some(format!("{}{}", other.base, crate::fakes::fake_dav::INBOX));
    }
    let mut pool = start("calendar-only-work-time-elsewhere", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    save_home(&pool, &server.base);
    // (What the sync itself asked of it, the default calendar, is another matter.)
    let before = other.data.lock().unwrap().log.len();
    let (work, error) = ask(&mut pool, one());
    assert!(work.is_none() && error.as_deref().is_some_and(|e| e.contains("not one of its own")), "{error:?}");
    assert_eq!(other.data.lock().unwrap().log.len(), before, "{:?}", other.data.lock().unwrap().log);
    pool.submit(Job::Remove { account: "a1".into() });
}

/// Found in review: the rooms, colleagues' free/busy times and the work time were asked where
/// the home kept said, whatever host that was, with the password. Only where a sync keeps it.
#[test]
fn rooms_and_times_are_asked_only_where_a_sync_keeps_the_home() {
    let (server, other) = (serve(), serve());
    other.data.lock().unwrap().schedules = true;
    let mut pool = start("calendar-only-home-elsewhere", &server.base, PASSWORD);
    until(&pool, "the first sync", synced);
    let port = other.base.rsplit(':').next().unwrap_or_default().to_string();
    save_home(&pool, &format!("http://localhost:{port}"));
    pool.submit(Job::FreeBusy { account: "a1".into(), people: vec!["ana@studio.example".into()], from: 1_800_000_000, to: 1_800_604_800 });
    let e = until(&pool, "the times", |e| matches!(e, Event::FreeBusy { .. })).pop().unwrap();
    let Event::FreeBusy { answers, .. } = e else { panic!("not times: {e:?}") };
    assert!(answers.iter().all(|a| a.error.as_deref().is_some_and(|e| e.contains("isn't known"))), "{answers:?}");
    pool.submit(Job::FindRooms { account: "a1".into() });
    let e = until(&pool, "the rooms", |e| matches!(e, Event::Rooms { .. })).pop().unwrap();
    let Event::Rooms { error, .. } = e else { panic!("not rooms: {e:?}") };
    assert!(error.is_some_and(|e| e.contains("isn't known")));
    pool.submit(Job::WorkTime { account: "a1".into(), request: 7, set: None, seen: None });
    until(&pool, "the work time", |e| matches!(e, Event::WorkTime { .. }));
    assert_eq!(requests(&other.data), 0, "{:?}", other.data.lock().unwrap().log);
    // Where it's kept: asked there.
    save_home(&pool, &server.base);
    pool.submit(Job::FindRooms { account: "a1".into() });
    let e = until(&pool, "the rooms", |e| matches!(e, Event::Rooms { .. })).pop().unwrap();
    let Event::Rooms { error, .. } = e else { panic!("not rooms: {e:?}") };
    assert!(!error.is_some_and(|e| e.contains("isn't known")));
    pool.submit(Job::Remove { account: "a1".into() });
}
