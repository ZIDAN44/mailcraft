//! Whom a meeting's commands and a reaction mail, for an AI agent's question to say
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-eighth review: never said). Each is compared with
//! what the run then mails.

use super::*;
use super::{ZOE, deliver, invitation};
use crate::cmd::Told;

/// What's said of `id` with `params`: which of them, and their addresses.
fn told(s: &Session, id: &str, params: &Value) -> Option<(&'static str, Vec<String>)> {
    let emails = |l: Vec<mailcraft_model::EmailAddress>| l.into_iter().map(|a| a.email).collect::<Vec<_>>();
    s.told_by(id, params).map(|t| match t {
        Told::Guests(l) => ("guests", emails(l)),
        Told::Organizer(o) => ("organizer", vec![o.email]),
        Told::People(l) => ("people", emails(l)),
    })
}

/// How many messages are in Sent, and whom the newest went to.
fn sent(s: &Session) -> (usize, Vec<String>) {
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let last = st.messages.iter().max_by_key(|m| m.key.uid).unwrap();
    (st.messages.len(), last.to.iter().chain(&last.cc).map(|a| a.email.clone()).collect())
}

/// What's said is what's mailed: to those, or to no one.
fn said_is_sent(s: &mut Session, id: &str, params: Value, who: &str, to: &[&str]) {
    let want = (!to.is_empty()).then(|| (who, to.iter().map(|t| t.to_string()).collect::<Vec<_>>()));
    assert_eq!(told(s, id, &params), want, "{id} {params}");
    let before = sent(s).0;
    s.run_for_agent(id, &params).unwrap();
    let after = sent(s);
    assert_eq!(after.0 > before, want.is_some(), "{id} {params}");
    if let Some((_, to)) = want {
        assert_eq!(after.1, to, "{id} {params}");
    }
}

const GUESTS: [&str; 2] = ["zoe@studio.example", "sam@studio.example"];

fn meeting(s: &mut Session, repeat: bool) -> (String, i64) {
    let mut p =
        json!({"summary": "Mix", "start": NOW + 86_400, "end": NOW + 90_000, "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    if repeat {
        p["repeat"] = json!("weekly");
    }
    said_is_sent(s, "event.create", p, "guests", &GUESTS);
    let found = s.pim["sample"].events.iter().rev().find(|e| e.event.summary == "Mix").unwrap();
    (found.event.uid.clone(), found.event.start)
}

/// The user's own meeting: its guests are told it's changed, moved or off, unless asked not to,
/// and not of what's the user's alone.
#[test]
fn a_meetings_guests_are_said() {
    let mut s = sample_session("agents-told-guests");
    let (uid, _) = meeting(&mut s, false);
    said_is_sent(&mut s, "event.update", json!({"uid": uid, "reminder": 30}), "guests", &[]);
    said_is_sent(&mut s, "event.update", json!({"uid": uid, "location": "Room 2"}), "guests", &GUESTS);
    said_is_sent(
        &mut s,
        "event.update",
        json!({"uid": uid, "attendees": "Zoe Park <zoe@studio.example>; kim@studio.example"}),
        "guests",
        &["zoe@studio.example", "kim@studio.example"],
    );
    said_is_sent(&mut s, "event.move", json!({"uid": uid, "by": 3600}), "guests", &["zoe@studio.example", "kim@studio.example"]);
    said_is_sent(&mut s, "event.move", json!({"uid": uid, "by": 0}), "guests", &[]);
    said_is_sent(&mut s, "event.delete", json!({"uid": uid}), "guests", &["zoe@studio.example", "kim@studio.example"]);
    let (uid, start) = meeting(&mut s, true);
    let week = start + 7 * 86_400;
    said_is_sent(&mut s, "event.move", json!({"uid": uid, "by": 3600, "occurrence": week}), "guests", &GUESTS);
    said_is_sent(&mut s, "event.delete", json!({"uid": uid, "occurrence": week + 7 * 86_400}), "guests", &GUESTS);
    said_is_sent(&mut s, "event.delete", json!({"uid": uid, "notify": false}), "guests", &[]);
    // An event with no guests tells no one.
    let own = s.run("event.create", &json!({"summary": "Lunch", "start": NOW + 86_400})).unwrap()["uid"].as_str().unwrap().to_string();
    said_is_sent(&mut s, "event.move", json!({"uid": own, "by": 3600}), "guests", &[]);
    said_is_sent(&mut s, "event.delete", json!({"uid": own}), "guests", &[]);
}

/// Someone else's meeting: its organizer is told the answer, the proposal or who goes instead.
#[test]
fn a_meetings_organizer_is_said() {
    let mut s = sample_session("agents-told-organizer");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("t1", "Grade review", 0)], NOW);
    said_is_sent(&mut s, "invite.respond", json!({"answer": "accepted"}), "organizer", &[ZOE.1]);
    said_is_sent(&mut s, "event.respond", json!({"uid": "t1", "answer": "tentative"}), "organizer", &[ZOE.1]);
    said_is_sent(&mut s, "invite.propose", json!({"uid": "t1", "start": NOW + 3 * 86_400}), "organizer", &[ZOE.1]);
    let delegate = json!({"uid": "t1", "to": "kim@studio.example"});
    assert_eq!(told(&s, "invite.delegate", &delegate), Some(("organizer", vec![ZOE.1.to_string()])));
    // A guest's deletion of their own copy tells no one.
    said_is_sent(&mut s, "event.delete", json!({"uid": "t1"}), "guests", &[]);
}

/// One occurrence called off, moved to another time and with other guests: told as it is.
#[test]
fn an_occurrence_called_off_is_told_as_it_is() {
    let mut s = sample_session("agents-told-occurrence");
    let (uid, start) = meeting(&mut s, true);
    let week = start + WEEK;
    let moved = json!({"uid": uid, "occurrence": week, "summary": "Mix, late", "start": week + 7200, "end": week + 10_800, "attendees": "kim@studio.example"});
    said_is_sent(&mut s, "event.update", moved, "guests", &["kim@studio.example"]);
    said_is_sent(&mut s, "event.delete", json!({"uid": uid, "occurrence": week}), "guests", &["kim@studio.example"]);
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let last = st.messages.iter().max_by_key(|m| m.key.uid).unwrap();
    let raw = s.store.as_ref().unwrap().read_body(&last.key).unwrap();
    let raw = String::from_utf8_lossy(&raw);
    let sent = mailcraft_model::ical::parse(&raw[raw.find("BEGIN:VCALENDAR").unwrap()..], 0);
    let [off] = &sent.events[..] else { panic!("{sent:?}") };
    assert_eq!((off.recurrence_id, off.start, off.summary.as_str()), (Some(week), week + 7200, "Mix, late"));
    assert!(off.sequence > 0 && last.subject.contains("Mix, late"), "{}", last.subject);
}

/// A proposal answered from one account's copy answers that one, not the first account's with
/// the same meeting.
#[test]
fn a_proposals_answer_is_that_accounts() {
    let mut s = sample_session("agents-propose-account");
    let other =
        s.run("account.add", &json!({"email": "riley@elsewhere.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.accounts.rotate_right(1);
    let mut e = invitation("t9", "Grade review", 0);
    let copy =
        |e: &mailcraft_model::ical::CalEvent| StoredEvent { event: e.clone(), calendar: mailcraft_model::pim::LOCAL.into(), ..Default::default() };
    s.pim_mut("sample").events.push(copy(&e));
    deliver(&mut s, 1, ZOE, "REQUEST", &[e.clone()], NOW);
    e.attendees.push(mailcraft_model::ical::Attendee {
        email: "riley@elsewhere.example".into(),
        partstat: "NEEDS-ACTION".into(),
        ..Default::default()
    });
    s.pim_mut(&other).events.push(copy(&e));
    let answered = |s: &Session, a: &str| s.find_event_in(Some(a), "t9").unwrap().1.event.attendees.iter().any(|x| x.partstat == "TENTATIVE");
    assert_eq!(s.find_event("t9").unwrap().0, other, "the first with a copy");
    s.run("invite.propose", &json!({"start": NOW + 3 * 86_400, "answer": "tentative"})).unwrap();
    assert!(answered(&s, "sample") && !answered(&s, &other));
}

/// A server that schedules tells the organizer itself as a guest's copy goes, and the guests no
/// longer in a meeting that it's off for them: said, where it's the server that tells.
#[test]
fn those_a_calendar_server_tells_are_said() {
    let mut s = sample_session("agents-told-server");
    let calendar = "https://dav.example/cal/home/";
    s.pim_mut("sample").auto_schedule = true;
    let mut theirs = invitation("srv1", "Grade review", 0);
    let stored = |e: &mailcraft_model::ical::CalEvent, href: &str| StoredEvent {
        event: e.clone(),
        calendar: calendar.into(),
        href: href.into(),
        ..Default::default()
    };
    s.pim_mut("sample").events.push(stored(&theirs, "https://dav.example/cal/home/srv1.ics"));
    let gone = json!({"uid": "srv1"});
    assert_eq!(told(&s, "event.delete", &gone), Some(("organizer", vec![ZOE.1.to_string()])));
    // Put there by MailCraft unanswered, the answer left to the server (issue #537): deleted
    // there without a word.
    s.pim_mut("sample").guest_copies.push("srv1".into());
    assert_eq!(told(&s, "event.delete", &gone), None);
    s.pim_mut("sample").guest_copies.clear();
    // Put there by MailCraft, marked as its own to tell of: no one is told.
    s.pim_mut("sample").events.last_mut().unwrap().event.client_scheduled = true;
    assert_eq!(told(&s, "event.delete", &gone), None);
    // The user's own there, a guest taken out: told it's off, with those still in it.
    theirs.uid = "srv2".into();
    theirs.organizer = Some(me("ACCEPTED"));
    theirs.attendees =
        ["zoe@studio.example", "sam@studio.example"].map(|e| mailcraft_model::ical::Attendee { email: e.into(), ..Default::default() }).into();
    s.pim_mut("sample").events.push(stored(&theirs, "https://dav.example/cal/home/srv2.ics"));
    let fewer = json!({"uid": "srv2", "attendees": "zoe@studio.example"});
    let both = Some(("guests", GUESTS.map(str::to_string).to_vec()));
    assert_eq!(told(&s, "event.update", &fewer), both);
    assert_eq!(told(&s, "event.update", &json!({"uid": "srv2", "attendees": ""})), both, "none left in it");
    s.pim_mut("sample").events.last_mut().unwrap().event.client_scheduled = true;
    assert_eq!(told(&s, "event.update", &fewer), Some(("guests", vec![ZOE.1.to_string()])));
}

/// A guest's proposal taken tells every guest; turned down, that one.
#[test]
fn a_proposals_guests_are_said() {
    let mut s = sample_session("agents-told-proposal");
    let (uid, _) = meeting(&mut s, false);
    let own = s.find_event(&uid).unwrap().1.event.clone();
    let counter = |own: &mailcraft_model::ical::CalEvent, by: i64| mailcraft_model::ical::CalEvent {
        start: own.start + by,
        end: own.end + by,
        attendees: own.attendees.iter().filter(|a| a.email == ZOE.1).cloned().collect(),
        ..own.clone()
    };
    deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&own, 7200)], NOW);
    said_is_sent(&mut s, "invite.declineProposal", json!({}), "guests", &[ZOE.1]);
    deliver(&mut s, 2, ZOE, "COUNTER", &[counter(&own, 7200)], NOW);
    said_is_sent(&mut s, "invite.acceptProposal", json!({}), "guests", &GUESTS);
}

/// A reaction goes to the sender and everyone else the message went to.
#[test]
fn whom_a_reaction_goes_to_is_said() {
    let mut s = sample_session("agents-told-react");
    let key = s.list.iter().find(|m| m.from.email.starts_with("ana")).map(|m| m.key.to_id()).unwrap();
    s.run("list.open", &json!({"key": key})).unwrap();
    let params = json!({"emoji": "👍", "key": key});
    let Some(("people", to)) = told(&s, "mail.react", &params) else { panic!("whom to") };
    assert!(!to.is_empty());
    let r = s.run_for_agent("mail.react", &params).unwrap();
    assert_eq!(r["to"], json!(to));
}

/// Microsoft Graph tells a meeting's guests itself, whatever `notify` says: said all the same.
#[test]
fn guests_a_server_tells_are_said() {
    let mut s = Session::open(Some(temp("agents-told-graph")), mailcraft_model::dates::Clock::new(NOW, 0));
    s.oauth_available = vec!["microsoft".into()];
    let id = s.run("account.add", &json!({"email": "ana@contoso.example", "graph": true})).unwrap()["account"].as_str().unwrap().to_string();
    let calendar = mailcraft_model::pim::CalendarInfo { id: "graph:calendar".into(), name: "Calendar".into(), ..Default::default() };
    s.pim_mut(&id).calendars.push(calendar);
    let p =
        json!({"account": id, "calendar": "graph:calendar", "summary": "Planning", "start": "2026-11-10T10:00", "attendees": "ann@contoso.example"});
    let uid = s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let want = Some(("guests", vec!["ann@contoso.example".to_string()]));
    for notify in [true, false] {
        assert_eq!(told(&s, "event.delete", &json!({"uid": uid, "notify": notify})), want, "{notify}");
    }
}
