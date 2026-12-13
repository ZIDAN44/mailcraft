//! Engine tests: guests' answers to the user's meetings recorded as they arrive (issue #236), as
//! Outlook, Exchange and SOGo do; those that need a decision (someone not on the list, an answer
//! to an earlier version, one not from the guest it names) wait for Record the answer.

use mailcraft_model::ical::{Attendee, CalEvent};

use super::*;
use super::{ZOE, deliver};

/// The user's meeting a day out with Zoe and Sam invited; its event.
fn meeting(s: &mut Session) -> CalEvent {
    let p = json!({"summary": "Mix", "start": NOW + 86_400, "end": NOW + 90_000, "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    let r = s.run("event.create", &p).unwrap();
    s.find_event(r["uid"].as_str().unwrap()).unwrap().1.event.clone()
}

/// `from`'s answer `stat` to `own`, as their program sends it.
fn reply(own: &CalEvent, from: (&str, &str), stat: &str) -> CalEvent {
    CalEvent {
        organizer: Some(Attendee { email: "riley@studio.example".into(), ..Default::default() }),
        attendees: vec![Attendee { email: from.1.into(), name: from.0.into(), partstat: stat.into(), rsvp: false, ..Default::default() }],
        ..own.clone()
    }
}

/// What the meeting in the calendar says of `email`'s answer.
fn answer_of(s: &Session, uid: &str, email: &str) -> Option<String> {
    s.find_event(uid).and_then(|(_, e)| e.event.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(email)).map(|a| a.partstat.clone()))
}

/// A message carrying `events` with `method` arriving in the sample Inbox, not opened (one tidied as
/// it arrives isn't there to open).
fn arrive(s: &mut Session, n: u32, from: (&str, &str), method: &str, events: &[CalEvent]) {
    let ics = mailcraft_model::ical::write(events, Some(method), NOW);
    let raw = calendar_mail(from, &format!("{method} {n}"), &format!("text/calendar; method={method}"), ics.into_bytes(), &format!("<r{n}@x>"));
    let key = mailcraft_model::MessageKey { uid: 9100 + n, ..next_key(s, "sample", "INBOX") };
    file_whole(s, key, &raw);
}

fn in_inbox(s: &mut Session, subject: &str) -> bool {
    let path = s.account("sample").and_then(|a| a.folder(FolderRole::Inbox)).map(|f| f.path.clone()).unwrap_or_default();
    s.folder_state("sample", &path).messages.iter().any(|m| m.subject == subject)
}

#[test]
fn a_guests_answer_is_recorded_as_it_arrives() {
    let mut s = sample_session("recorded-arrives");
    let own = meeting(&mut s);
    deliver(&mut s, 1, ZOE, "REPLY", &[reply(&own, ZOE, "ACCEPTED")], NOW);
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("ACCEPTED"), "recorded without asking");
    assert!(s.find_event(&own.uid).unwrap().1.dirty || s.find_event(&own.uid).unwrap().1.calendar == mailcraft_model::pim::LOCAL);
    let inv = s.invite().expect("the answer");
    assert!(inv.recorded && inv.problem.is_none(), "the card says so: {inv:?}");
    assert!(in_inbox(&mut s, "REPLY 1"), "tidied only as the option for answers says (off)");
    // Recorded again by the button: nothing more changes, and it says so the same.
    s.run("invite.apply", &json!({})).unwrap();
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("ACCEPTED"));
    // With answers tidied: recorded, and moved out of the Inbox.
    s.run("options.answeredInvites", &json!({"replies": true})).unwrap();
    arrive(&mut s, 2, ("Sam", "sam@studio.example"), "REPLY", &[reply(&own, ("Sam", "sam@studio.example"), "DECLINED")]);
    assert_eq!(answer_of(&s, &own.uid, "sam@studio.example").as_deref(), Some("DECLINED"));
    assert!(!in_inbox(&mut s, "REPLY 2"), "tidied");
}

#[test]
fn answers_that_need_a_decision_wait() {
    let mut s = sample_session("recorded-waits");
    let own = meeting(&mut s);
    // Someone not on the list (the meeting forwarded to them): theirs waits.
    let bo = ("Bo", "bo@elsewhere.example");
    deliver(&mut s, 1, bo, "REPLY", &[reply(&own, bo, "ACCEPTED")], NOW);
    assert_eq!(answer_of(&s, &own.uid, bo.1), None, "not added without asking");
    assert!(!s.invite().unwrap().recorded);
    s.run("invite.apply", &json!({})).unwrap();
    assert_eq!(answer_of(&s, &own.uid, bo.1).as_deref(), Some("ACCEPTED"), "added when asked");
    // Not from the guest it names (sent by someone else): not taken.
    deliver(&mut s, 2, ("Mallory", "mallory@evil.example"), "REPLY", &[reply(&own, ZOE, "DECLINED")], NOW);
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("NEEDS-ACTION"));
    // An answer to an earlier version of the meeting: waits.
    let p = s.pim_mut("sample");
    if let Some(e) = p.events.iter_mut().find(|e| e.event.uid == own.uid) {
        e.event.sequence = own.sequence + 1;
    }
    deliver(&mut s, 3, ZOE, "REPLY", &[reply(&own, ZOE, "ACCEPTED")], NOW);
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("NEEDS-ACTION"), "to an earlier version");
    // The option off: nothing recorded by itself.
    s.run("calendar.recordAnswers", &json!({"on": false})).unwrap();
    let newest = CalEvent { sequence: own.sequence + 1, ..own.clone() };
    deliver(&mut s, 4, ZOE, "REPLY", &[reply(&newest, ZOE, "TENTATIVE")], NOW);
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("NEEDS-ACTION"), "off");
    s.run("calendar.recordAnswers", &json!({"on": true})).unwrap();
    deliver(&mut s, 5, ZOE, "REPLY", &[reply(&newest, ZOE, "TENTATIVE")], NOW);
    assert_eq!(answer_of(&s, &own.uid, ZOE.1).as_deref(), Some("TENTATIVE"), "on again");
}

/// Issue #470: a weekly meeting moved (15:00 to 15:30) kept its guests' answers, though Outlook
/// then asked its guest again. Moved, the meeting's guests are asked to answer again, the update
/// saying so; changed in its title or place alone, their answers stay. An occurrence moved before
/// to a time of its own keeps its answers; one moved on its own asks its guests again, for it.
#[test]
fn guests_answer_again_when_their_meeting_moves() {
    let mut s = sample_session("answers-moved");
    let p = json!({"summary": "Weekly", "start": NOW + 86_400, "end": NOW + 90_000, "repeat": "weekly", "count": 4, "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    let own = s.run("event.create", &p).unwrap();
    let uid = own["uid"].as_str().unwrap().to_string();
    let series = s.find_event(&uid).unwrap().1.event.clone();
    deliver(&mut s, 1, ZOE, "REPLY", &[reply(&series, ZOE, "ACCEPTED")], NOW);
    assert_eq!(answer_of(&s, &uid, ZOE.1).as_deref(), Some("ACCEPTED"));
    // Its third occurrence moved to a time of its own, which Zoe accepts.
    let third = series.start + 2 * 7 * 86_400;
    s.run("event.update", &json!({"uid": uid, "occurrence": third, "start": third + 7200, "end": third + 10_800})).unwrap();
    let moved = s.pim["sample"].events.iter().find(|e| e.event.uid == uid && e.event.recurrence_id == Some(third)).unwrap().event.clone();
    deliver(&mut s, 2, ZOE, "REPLY", &[reply(&moved, ZOE, "ACCEPTED")], NOW);
    let zoe_in = |s: &Session, at: Option<i64>| {
        let e = s.pim["sample"].events.iter().find(|e| e.event.uid == uid && e.event.recurrence_id == at).map(|e| e.event.clone()).unwrap();
        e.attendees.iter().find(|a| a.email == ZOE.1).map(|a| (a.partstat.clone(), a.rsvp)).unwrap()
    };
    assert_eq!(zoe_in(&s, Some(third)).0, "ACCEPTED");
    // Its title changed: the answers stay.
    s.run("event.update", &json!({"uid": uid, "summary": "Weekly sync", "location": "Room 2"})).unwrap();
    assert_eq!(answer_of(&s, &uid, ZOE.1).as_deref(), Some("ACCEPTED"), "not moved");
    // Moved half an hour: asked again, the occurrence with a time of its own aside.
    s.run("event.update", &json!({"uid": uid, "start": series.start + 1800, "end": series.end + 1800})).unwrap();
    assert_eq!(zoe_in(&s, None), ("NEEDS-ACTION".to_string(), true), "asked again");
    // (It's the series' third occurrence still, now half an hour later.)
    assert_eq!(zoe_in(&s, Some(third + 1800)).0, "ACCEPTED", "the occurrence at its own time keeps hers");
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let update = st.messages.iter().filter(|m| m.subject.contains("Weekly sync")).max_by_key(|m| m.key.uid).expect("the update sent");
    let sent = s.message_calendar(&update.key).unwrap();
    let zoe = sent.events.iter().find(|e| e.recurrence_id.is_none()).and_then(|e| e.attendees.iter().find(|a| a.email == ZOE.1)).unwrap();
    assert_eq!((zoe.partstat.as_str(), zoe.rsvp), ("NEEDS-ACTION", true), "the update asks her");
    // Her answer to the new time recorded; then one occurrence moved on its own: asked again for
    // it alone.
    let now = s.find_event(&uid).unwrap().1.event.clone();
    deliver(&mut s, 3, ZOE, "REPLY", &[reply(&now, ZOE, "ACCEPTED")], NOW);
    assert_eq!(zoe_in(&s, None).0, "ACCEPTED");
    let second = now.start + 7 * 86_400;
    s.run("event.update", &json!({"uid": uid, "occurrence": second, "start": second + 3600, "end": second + 7200})).unwrap();
    assert_eq!(zoe_in(&s, Some(second)), ("NEEDS-ACTION".to_string(), true));
    assert_eq!(zoe_in(&s, None).0, "ACCEPTED", "the series keeps hers");
}

/// Issue #473: a guest's answer (Microsoft 365's, to a weekly meeting on SOGo) waited for Record
/// the answer, though recording is on. An IMAP sync shows a folder's new mail before it downloads
/// the newest bodies (issue #357), and says nothing of each body it downloads, only that the
/// folder changed again: the answer, its body not there yet as it arrived, was never looked at.
/// It is once the folder changes with its body there; another message's isn't taken for it.
#[test]
fn an_answer_whose_body_comes_after_it_is_recorded() {
    let (mut s, id) = super::invite_placing::imap_session("answers-body-later");
    let p = json!({"account": id, "summary": "Weekly", "start": NOW + 86_400, "end": NOW + 90_000, "repeat": "weekly", "attendees": "Zoe Park <zoe@studio.example>"});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let own = s.find_event(&uid).unwrap().1.event.clone();
    let zoe = |s: &Session| s.find_event(&uid).and_then(|(_, e)| e.event.attendees.iter().find(|a| a.email == ZOE.1).map(|a| a.partstat.clone()));
    // Listed, its body still to come.
    let ics = mailcraft_model::ical::write(&[reply(&own, ZOE, "ACCEPTED")], Some("REPLY"), NOW).into_bytes();
    let raw = calendar_mail(ZOE, "Accepted: Weekly", "text/calendar; method=REPLY", ics, "<accepted@x>");
    let key = mailcraft_model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 7, uid: 1000 };
    let summary = mailcraft_mime::summary_from_full(&raw, key.clone(), mailcraft_model::Flags::default(), 0, NOW);
    file_in(&mut s, summary, None);
    assert_eq!(zoe(&s).as_deref(), Some("NEEDS-ACTION"), "nothing to read yet");
    // A plain message's body downloaded first: the folder changes, the answer still waits.
    let plain = mailcraft_model::MessageKey { uid: 1001, ..key.clone() };
    file_whole(&mut s, plain, b"From: Sam <sam@studio.example>\r\nSubject: Lunch\r\n\r\nNoon?\r\n");
    assert_eq!(zoe(&s).as_deref(), Some("NEEDS-ACTION"));
    // Then its own, written by the sync as it downloads the newest: the folder changes again.
    s.store.as_ref().unwrap().write_body(&key, &raw).unwrap();
    s.apply(Event::FolderChanged { account: id.clone(), folder: "INBOX".into() });
    assert_eq!(zoe(&s).as_deref(), Some("ACCEPTED"), "recorded");
}
