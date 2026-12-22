//! Answers to meetings crossing on a real Mailcow on this computer, where SOGo writes them into
//! the calendars itself: an answer given on another device isn't undone by the invitation's mail
//! taken in later, and an organizer's change made while a guest answered keeps both. A guest's
//! answer from elsewhere, mailed as Outlook writes one, is recorded as it arrives (issue #473),
//! and is asked for again when the meeting moves (issue #470). A guest's proposal of a new time
//! for one occurrence of a series is taken (issue #471).
//! Never a real account; run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_MAILCOW="127.0.0.1:22143 127.0.0.1:22588 http://127.0.0.1:22080 \
//!   ann@mc31.test:<password> bob@mc31.test:<password> carol@mc31.test:<password>" \
//!   cargo test -p mailcraft-cli --test real_mailcow_answers -- --ignored --nocapture --test-threads 1
//! ```
//!
//! See `real_mailcow_mail.rs` for the Mailcow it needs.

#[path = "support/mailcow.rs"]
mod mailcow;

use std::time::{Duration, Instant};

use mailcow::{App, Mailcow};
use mailcraft_engine::model::ical::CalEvent;
use mailcraft_engine::model::{Event, Job, SyncStatus};
use serde_json::json;

const MARK: &str = "Mailcow answers";

fn online(app: &mut App) {
    app.pump(120, "online", |_, e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
}

/// A meeting ann's MailCraft organizes with bob, stored in her SOGo calendar; its uid.
fn invite_bob(m: &Mailcow, ann: &mut App, aid: &str, title: &str, start: &str) -> String {
    let uid = ann.s.run("event.create", &json!({"account": aid, "summary": title, "start": start, "attendees": m.user(1).0})).unwrap()["uid"]
        .as_str()
        .unwrap()
        .to_string();
    ann.pump(120, "the meeting stored", |s, _| s.find_event(&uid).is_some_and(|(_, e)| !e.dirty && !e.href.is_empty()));
    ann.settle(5);
    uid
}

/// bob's copy of a meeting in his SOGo calendar: its address and data.
fn bobs_copy(m: &Mailcow, uid: &str) -> Option<(String, String)> {
    m.calendar(1, &format!("{}personal/", m.dav_home(1))).into_iter().find(|(_, d)| d.contains(uid))
}

/// SOGo stores a new item over one of the same name, though asked not to, and keeps the meeting
/// in bob's calendar under the name MailCraft gives it by its uid. bob accepts on his phone while
/// his laptop sleeps; the laptop wakes, takes the invitation in from the mail and used to store it
/// over the calendar's copy: back to "needs action".
#[test]
#[ignore = "needs a Mailcow on this computer in MAILCRAFT_REAL_MAILCOW"]
fn real_mailcow_an_answer_from_another_device_stays() {
    let Some(m) = Mailcow::from_env() else { return };
    let mark = format!("{MARK} phone");
    m.clean_calendars(&[0, 1], &mark);
    let web = format!("{}/", m.web);
    let (mut bob, bid) = App::new(&m, 1, "answers-phone");
    bob.s.run("account.dav", &json!({"account": bid, "caldav": web})).unwrap();
    online(&mut bob);
    bob.sync_dav(&bid);
    bob.settle(3);
    // bob's MailCraft sleeps (nothing taken in) from here.
    let (mut ann, aid) = App::new(&m, 0, "answers-phone");
    ann.s.run("account.dav", &json!({"account": aid, "caldav": web})).unwrap();
    ann.sync_dav(&aid);
    let title = format!("{mark} {}", std::process::id());
    let uid = invite_bob(&m, &mut ann, &aid, &title, &mailcow::day(5, "10:00"));
    let (href, data) = bobs_copy(&m, &uid).expect("SOGo's copy in bob's calendar");
    let (u, p) = m.user(1);
    let auth = format!("Basic {}", mailcow::base64(format!("{u}:{p}").as_bytes()));
    let accepted = data.replace("PARTSTAT=NEEDS-ACTION", "PARTSTAT=ACCEPTED");
    let headers = [("Authorization", auth.as_str()), ("Content-Type", "text/calendar; charset=utf-8")];
    let st = mailcow::http("PUT", &format!("{}{href}", m.web), &headers, accepted.as_bytes()).status;
    assert!((200..300).contains(&st), "accepted on the phone: {st}");

    // The laptop wakes: the mail, and the calendar.
    let end = Instant::now() + Duration::from_secs(120);
    while bob.s.find_event(&uid).is_none_or(|(_, e)| e.dirty) {
        assert!(Instant::now() < end, "the meeting didn't settle in bob's MailCraft");
        bob.pool.submit(Job::SyncFolder { account: bid.clone(), folder: "INBOX".into() });
        bob.settle(3);
    }
    bob.sync_dav(&bid);
    let (_, now) = bobs_copy(&m, &uid).expect("still there");
    eprintln!("bob's copy on SOGo:\n{now}");
    assert!(now.contains("PARTSTAT=ACCEPTED") && !now.contains("PARTSTAT=NEEDS-ACTION"), "the answer given on the phone stays: {now}");
    let local = bob.s.find_event(&uid).map(|(_, e)| e.event.attendees.iter().map(|a| a.partstat.clone()).collect::<Vec<_>>());
    assert_eq!(local, Some(vec!["ACCEPTED".to_string()]));
    assert_eq!(m.calendar(1, &format!("{}personal/", m.dav_home(1))).iter().filter(|(_, d)| d.contains(&uid)).count(), 1);
    m.clean_calendars(&[0, 1], &mark);
}

/// SOGo writes bob's answer into ann's copy itself. ann's MailCraft takes the same answer in from
/// his mail and, before its calendar syncs, she writes the agenda: the change was refused (412)
/// and SOGo's copy kept, the agenda gone without a word. Both are on SOGo now.
#[test]
#[ignore = "needs a Mailcow on this computer in MAILCRAFT_REAL_MAILCOW"]
fn real_mailcow_an_agenda_written_as_a_guest_answers_stays() {
    let Some(m) = Mailcow::from_env() else { return };
    let mark = format!("{MARK} agenda");
    m.clean_calendars(&[0, 1], &mark);
    let web = format!("{}/", m.web);
    let (mut ann, aid) = App::new(&m, 0, "answers-agenda");
    ann.s.run("account.dav", &json!({"account": aid, "caldav": web})).unwrap();
    online(&mut ann);
    ann.sync_dav(&aid);
    let title = format!("{mark} {}", std::process::id());
    let uid = invite_bob(&m, &mut ann, &aid, &title, &mailcow::day(6, "10:00"));
    let (mut bob, bid) = App::new(&m, 1, "answers-agenda");
    bob.s.run("account.dav", &json!({"account": bid, "caldav": web})).unwrap();
    bob.sync_dav(&bid);
    bob.s.run("event.respond", &json!({"uid": uid, "answer": "accepted"})).unwrap();
    bob.pump(120, "bob's answer stored", |s, _| s.find_event(&uid).is_some_and(|(_, e)| !e.dirty));
    bob.settle(5);

    let end = Instant::now() + Duration::from_secs(120);
    let key = loop {
        ann.pool.submit(Job::SyncFolder { account: aid.clone(), folder: "INBOX".into() });
        ann.settle(3);
        // SOGo's ("Accepted invitation: …"): bob answered in the copy SOGo put in his calendar.
        let reply = ann.s.folder_state(&aid, "INBOX").messages.iter().find(|x| x.subject.contains(&title) && x.subject.starts_with("Accepted"));
        if let Some(k) = reply.map(|x| x.key.to_id()) {
            break k;
        }
        assert!(Instant::now() < end, "bob's answer didn't come");
    };
    ann.s.run("folder.open", &json!({"account": aid, "folder": "INBOX"})).unwrap();
    ann.s.run("list.open", &json!({"key": key})).unwrap();
    ann.s.run("invite.apply", &json!({})).unwrap();
    ann.s.run("event.update", &json!({"uid": uid, "description": "Agenda: budget"})).unwrap();
    let t0 = mailcow::now();
    let mut errors = Vec::new();
    ann.pump(120, "a sync after the change", |s, e| match e {
        Event::DavSynced { sync, .. } => {
            errors.extend(sync.errors.clone());
            sync.checked >= t0 && s.find_event(&uid).is_some_and(|(_, e)| !e.dirty)
        }
        _ => false,
    });
    ann.settle(3);
    assert!(errors.is_empty(), "{errors:?}");
    let (_, local) = ann.s.find_event(&uid).unwrap();
    assert_eq!(local.event.description, "Agenda: budget");
    let (_, stored) = m.dav(0, "GET", &local.href.clone(), None, "");
    eprintln!("ann's copy on SOGo:\n{stored}");
    assert!(stored.contains("Agenda: budget") && stored.contains("PARTSTAT=ACCEPTED"), "both: {stored}");
    m.clean_calendars(&[0, 1], &mark);
}

/// A weekly meeting (four times) ann's MailCraft organizes on SOGo with `guest`: ann's MailCraft,
/// its id, and the meeting's uid and title.
fn weekly_with(m: &Mailcow, tag: &str, mark: &str, guest: &str) -> (App, String, String, String) {
    let (mut ann, aid) = App::new(m, 0, tag);
    ann.s.run("account.dav", &json!({"account": aid, "caldav": format!("{}/", m.web)})).unwrap();
    online(&mut ann);
    ann.sync_dav(&aid);
    let title = format!("{mark} {}", std::process::id());
    let p = json!({"account": aid, "summary": title, "start": mailcow::day(7, "15:00"), "repeat": "FREQ=WEEKLY;COUNT=4", "attendees": guest});
    let uid = ann.s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    ann.pump(120, "the series stored", |s, _| s.find_event(&uid).is_some_and(|(_, e)| !e.dirty && !e.href.is_empty()));
    ann.settle(5);
    (ann, aid, uid, title)
}

/// `guest`'s answer `stat` to `meeting` (the series, as their invitation had it), to ann, as
/// Outlook on the web writes one, from their own address. `big`: with a long note before the
/// calendar (1.5 MB), whose download the sync's listing of the Inbox comes well before.
fn answer_as_outlook(m: &Mailcow, guest: &str, meeting: &CalEvent, title: &str, stat: &str, n: u32, big: bool) -> Vec<u8> {
    let ann = m.user(0).0;
    let at = |t: i64| mailcraft_engine::model::dates::utc_stamp(t).replace(['-', ':'], "");
    let ics = format!(
        "BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nPRODID:Microsoft Exchange Server 2010\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
         ATTENDEE;PARTSTAT={stat};CN=Guest:mailto:{guest}\r\nSUMMARY;LANGUAGE=en-US:{stat}: {title}\r\n\
         DTSTART:{}\r\nDTEND:{}\r\nRRULE:FREQ=WEEKLY;COUNT=4\r\nUID:{}\r\nCLASS:PUBLIC\r\nPRIORITY:5\r\n\
         DTSTAMP:{}\r\nTRANSP:OPAQUE\r\nSTATUS:CONFIRMED\r\nSEQUENCE:{seq}\r\nX-MICROSOFT-CDO-APPT-SEQUENCE:{seq}\r\n\
         END:VEVENT\r\nEND:VCALENDAR\r\n",
        at(meeting.start),
        at(meeting.end),
        meeting.uid,
        at(mailcow::now()),
        seq = meeting.sequence,
    );
    let head = format!(
        "From: Guest <{guest}>\r\nTo: {ann}\r\nSubject: {stat}: {title}\r\nMessage-ID: <{}-reply{n}@x>\r\n\
         Date: Sat, 12 Dec 2026 09:00:00 +0000\r\nMIME-Version: 1.0\r\n",
        meeting.uid
    );
    if big {
        let note = "Looking forward to it.\r\n".repeat(64_000);
        format!(
            "{head}Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{note}\
             --b\r\nContent-Type: text/calendar; charset=utf-8; method=REPLY\r\n\r\n{ics}--b--\r\n"
        )
    } else {
        format!("{head}Content-Type: text/calendar; charset=utf-8; method=REPLY\r\n\r\n{ics}")
    }
    .into_bytes()
}

/// `guest`'s answer in ann's copy of the meeting `uid`, and whether they're asked for one.
fn answer_in(ann: &App, uid: &str, guest: &str) -> Option<(String, bool)> {
    let e = ann.s.find_event(uid)?.1.event.clone();
    e.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(guest)).map(|a| (a.partstat.clone(), a.rsvp))
}

/// Sync ann's Inbox until `guest`'s answer `stat` (its mail said so) is recorded, as it arrives.
fn recorded(ann: &mut App, aid: &str, uid: &str, guest: &str, title: &str, stat: &str) {
    let end = Instant::now() + Duration::from_secs(120);
    while answer_in(ann, uid, guest).is_none_or(|(a, _)| a != stat) {
        let came = ann.s.folder_state(aid, "INBOX").messages.iter().any(|x| x.subject == format!("{stat}: {title}"));
        assert!(Instant::now() < end, "{guest}'s {stat} not recorded (it came: {came}): {:?}", answer_in(ann, uid, guest));
        ann.pool.submit(Job::SyncFolder { account: aid.to_string(), folder: "INBOX".into() });
        ann.settle(3);
    }
}

/// `guest`'s proposal of `start`..`end` for the occurrence `at` of `meeting` (the series, as their
/// invitation had it), to ann, as Outlook's Propose New Time on one occurrence writes it.
fn proposal_as_outlook(m: &Mailcow, guest: &str, meeting: &CalEvent, title: &str, at: i64, start: i64, end: i64) -> Vec<u8> {
    let ann = m.user(0).0;
    let utc = |t: i64| mailcraft_engine::model::dates::utc_stamp(t).replace(['-', ':'], "");
    let ics = format!(
        "BEGIN:VCALENDAR\r\nMETHOD:COUNTER\r\nPRODID:Microsoft Exchange Server 2010\r\nVERSION:2.0\r\nBEGIN:VEVENT\r\n\
         ORGANIZER:mailto:{ann}\r\nATTENDEE;PARTSTAT=TENTATIVE;CN=Guest:mailto:{guest}\r\nSUMMARY;LANGUAGE=en-US:{title}\r\n\
         DTSTART:{}\r\nDTEND:{}\r\nRECURRENCE-ID:{}\r\nUID:{}\r\nCLASS:PUBLIC\r\nPRIORITY:5\r\nDTSTAMP:{}\r\n\
         TRANSP:OPAQUE\r\nSTATUS:CONFIRMED\r\nSEQUENCE:{seq}\r\nX-MICROSOFT-CDO-APPT-SEQUENCE:{seq}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n",
        utc(start),
        utc(end),
        utc(at),
        meeting.uid,
        utc(mailcow::now()),
        seq = meeting.sequence,
    );
    format!(
        "From: Guest <{guest}>\r\nTo: {ann}\r\nSubject: New Time Proposed: {title}\r\nMessage-ID: <{}-counter@x>\r\n\
         Date: Sat, 12 Dec 2026 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: text/calendar; charset=utf-8; method=COUNTER\r\n\r\n{ics}",
        meeting.uid
    )
    .into_bytes()
}

/// The meeting as ann's MailCraft last sent it to its guests.
fn sent_meeting(ann: &mut App, aid: &str, title: &str) -> CalEvent {
    let sent = ann.s.folder_state(aid, "Sent").messages.iter().filter(|x| x.subject.contains(title)).max_by_key(|x| x.key.uid).map(|x| x.key.clone());
    ann.s.message_calendar(&sent.expect("sent")).expect("its meeting").events.into_iter().find(|e| e.recurrence_id.is_none()).unwrap()
}

/// Issue #473: a weekly meeting ann's MailCraft organizes on SOGo, a guest elsewhere (Microsoft
/// 365) accepting the series in Outlook on the web: the answer, from the guest's own address,
/// waited for Record the answer, though recording is on. carol stands in for the guest, her
/// answer mailed as Outlook writes one, not through SOGo. The sync lists the Inbox before it
/// downloads the newest bodies: an answer whose body came after it was listed (a long one here)
/// was never looked at. Recorded now, and so is one that came while MailCraft was closed, with
/// the first sync after it opens.
#[test]
#[ignore = "needs a Mailcow on this computer in MAILCRAFT_REAL_MAILCOW"]
fn real_mailcow_an_answer_from_elsewhere_to_a_series_is_recorded() {
    let Some(m) = Mailcow::from_env() else { return };
    let mark = format!("{MARK} elsewhere");
    m.clean_calendars(&[0, 2], &mark);
    let (carol, ann_email) = (m.user(2).0.to_string(), m.user(0).0.to_string());
    let (mut ann, aid, uid, title) = weekly_with(&m, "answers-elsewhere", &mark, &carol);
    let invited = sent_meeting(&mut ann, &aid, &title);
    m.send(2, &[&ann_email], &answer_as_outlook(&m, &carol, &invited, &title, "ACCEPTED", 1, true));
    recorded(&mut ann, &aid, &uid, &carol, &title, "ACCEPTED");
    // Closed; her next answer comes meanwhile.
    ann.settle(3);
    ann.close();
    m.send(2, &[&ann_email], &answer_as_outlook(&m, &carol, &invited, &title, "TENTATIVE", 2, false));
    std::thread::sleep(Duration::from_secs(5));
    ann.reopen();
    online(&mut ann);
    recorded(&mut ann, &aid, &uid, &carol, &title, "TENTATIVE");
    m.clean_calendars(&[0, 2], &mark);
}

/// Issue #470: a weekly meeting on SOGo moved (15:00 to 15:30) kept its guest's answer (a
/// guest elsewhere, Microsoft 365), though Outlook then asked her again. Moved, the guest is
/// asked to answer again, in ann's copy on SOGo and in the update mailed to her, and her answer
/// to it is recorded. Her answers are put in ann's Inbox. Mailcow's SOGo asks every guest again
/// itself on any change of the organizer's copy, its title too, so it doesn't show what MailCraft
/// does where the server doesn't (the engine's tests do); MailCraft takes SOGo's copy.
#[test]
#[ignore = "needs a Mailcow on this computer in MAILCRAFT_REAL_MAILCOW"]
fn real_mailcow_a_series_moved_asks_its_guest_again() {
    let Some(m) = Mailcow::from_env() else { return };
    let mark = format!("{MARK} moved");
    m.clean_calendars(&[0], &mark);
    let guest = "dana@elsewhere.example";
    let (mut ann, aid, uid, title) = weekly_with(&m, "answers-moved", &mark, guest);
    let invited = sent_meeting(&mut ann, &aid, &title);
    m.imap_as(0).append("INBOX", "", &answer_as_outlook(&m, guest, &invited, &title, "ACCEPTED", 1, false));
    recorded(&mut ann, &aid, &uid, guest, &title, "ACCEPTED");
    let stored = |ann: &mut App| {
        if ann.s.find_event(&uid).is_some_and(|(_, e)| e.dirty) {
            ann.pump(120, "the change stored", |s, _| s.find_event(&uid).is_some_and(|(_, e)| !e.dirty));
        }
        ann.settle(5);
        let (_, data) = m.calendar(0, &format!("{}personal/", m.dav_home(0))).into_iter().find(|(_, d)| d.contains(&uid)).unwrap();
        mailcraft_engine::model::ical::parse(&data, 0).events.into_iter().find(|e| e.recurrence_id.is_none()).unwrap()
    };
    let theirs = |e: &CalEvent| e.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(guest)).map(|a| (a.partstat.clone(), a.rsvp));
    assert_eq!(theirs(&stored(&mut ann)).map(|c| c.0).as_deref(), Some("ACCEPTED"));
    // Moved half an hour: asked again, on SOGo and in the update.
    ann.s.run("event.update", &json!({"uid": uid, "start": invited.start + 1800, "end": invited.end + 1800})).unwrap();
    assert_eq!(theirs(&stored(&mut ann)), Some(("NEEDS-ACTION".to_string(), true)), "asked again on SOGo");
    let update = sent_meeting(&mut ann, &aid, &title);
    assert_eq!((update.start, theirs(&update)), (invited.start + 1800, Some(("NEEDS-ACTION".to_string(), true))), "and in the update");
    m.imap_as(0).append("INBOX", "", &answer_as_outlook(&m, guest, &update, &title, "TENTATIVE", 2, false));
    recorded(&mut ann, &aid, &uid, guest, &title, "TENTATIVE");
    m.clean_calendars(&[0], &mark);
}

/// Issue #471: a guest elsewhere (Microsoft 365) proposed a new time for one occurrence of ann's
/// weekly meeting on SOGo; Accept proposal refused it. Taken now: that occurrence moves on SOGo
/// alone, and its guest is sent it.
#[test]
#[ignore = "needs a Mailcow on this computer in MAILCRAFT_REAL_MAILCOW"]
fn real_mailcow_a_proposal_for_one_occurrence_is_taken() {
    let Some(m) = Mailcow::from_env() else { return };
    let mark = format!("{MARK} proposal");
    m.clean_calendars(&[0], &mark);
    let guest = "dana@elsewhere.example";
    let (mut ann, aid, uid, title) = weekly_with(&m, "answers-proposal", &mark, guest);
    let invited = sent_meeting(&mut ann, &aid, &title);
    let at = invited.start + 7 * 86_400;
    let (start, end) = (at + 3600, at + 3600 + (invited.end - invited.start));
    m.imap_as(0).append("INBOX", "", &proposal_as_outlook(&m, guest, &invited, &title, at, start, end));
    let subject = format!("New Time Proposed: {title}");
    let until = Instant::now() + Duration::from_secs(120);
    let key = loop {
        if let Some(k) = ann.s.folder_state(&aid, "INBOX").messages.iter().find(|x| x.subject == subject).map(|x| x.key.clone()) {
            break k;
        }
        assert!(Instant::now() < until, "the proposal never came");
        ann.pool.submit(Job::SyncFolder { account: aid.clone(), folder: "INBOX".into() });
        ann.settle(3);
    };
    ann.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    while ann.s.invite().is_none() {
        assert!(Instant::now() < until, "the proposal never opened");
        ann.settle(1);
    }
    assert_eq!(ann.s.invite().map(|i| (i.problem, i.event.recurrence_id)), Some((None, Some(at))));
    ann.s.run("invite.acceptProposal", &json!({})).unwrap();
    // On SOGo: that occurrence moved, the series as it was.
    let on_sogo = loop {
        ann.settle(3);
        let found = m.calendar(0, &format!("{}personal/", m.dav_home(0))).into_iter().find(|(_, d)| d.contains(&uid));
        let events = found.map(|(_, d)| mailcraft_engine::model::ical::parse(&d, 0).events).unwrap_or_default();
        if events.iter().any(|e| e.recurrence_id == Some(at)) {
            break events;
        }
        assert!(Instant::now() < until + Duration::from_secs(60), "the occurrence never reached SOGo");
    };
    let moved = on_sogo.iter().find(|e| e.recurrence_id == Some(at)).unwrap();
    assert_eq!((moved.start, moved.end), (start, end), "that occurrence moved");
    let series = on_sogo.iter().find(|e| e.recurrence_id.is_none()).unwrap();
    assert_eq!(series.start, invited.start, "the series as it was");
    // Its guest told of that occurrence.
    let update =
        ann.s.folder_state(&aid, "Sent").messages.iter().filter(|x| x.subject.contains(&title)).max_by_key(|x| x.key.uid).map(|x| x.key.clone());
    let told = ann.s.message_calendar(&update.expect("sent")).expect("its meeting").events;
    assert!(told.iter().any(|e| e.recurrence_id == Some(at) && e.start == start), "{told:?}");
    m.clean_calendars(&[0], &mark);
}
