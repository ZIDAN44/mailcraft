//! Engine tests: a meeting the user is invited to, forwarded to someone else (issue #234): the
//! organizer's invitation goes to them, with them among its guests; the user's own copy and
//! answer stay; an organizer who doesn't allow it isn't overruled.

use mailcraft_model::ical::CalEvent;

use super::*;
use super::{WEEK, ZOE, deliver, invitation, parts, weekly_series};

/// The meeting in the message sent with `subject` from the sample's Sent.
fn sent_meeting(s: &Session, subject: &str) -> (String, Vec<String>, CalEvent) {
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let m = st.messages.iter().find(|m| m.subject == subject).unwrap_or_else(|| panic!("no {subject}"));
    let cal = s.message_calendar(&m.key).unwrap();
    (cal.method.unwrap_or_default(), m.to.iter().map(|a| a.email.clone()).collect(), cal.events.into_iter().next().unwrap())
}

#[test]
fn a_meeting_is_forwarded_as_the_organizers_invitation() {
    let mut s = sample_session("forward-meeting");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("f1", "Grade review", 2)], NOW);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let before = s.find_event("f1").unwrap().1.event.clone();
    // Answered, the invitation is tidied away: forwarded from the calendar.
    let r = s.run("invite.forward", &json!({"uid": "f1", "to": "Sam Okafor <sam@studio.example>, riley@studio.example"})).unwrap();
    assert_eq!(r["forwarded"], 1, "not to oneself");
    let (method, to, e) = sent_meeting(&s, "Fwd: Grade review");
    assert_eq!((method.as_str(), to), ("REQUEST", vec!["sam@studio.example".to_string()]));
    assert_eq!((e.uid.as_str(), e.sequence), ("f1", 2), "the same meeting, the same version");
    assert_eq!(e.organizer.as_ref().map(|o| o.email.as_str()), Some(ZOE.1), "the organizer's still");
    let sam = e.attendees.iter().find(|a| a.email == "sam@studio.example").expect("a guest now");
    assert_eq!((sam.partstat.as_str(), sam.rsvp), ("NEEDS-ACTION", true));
    assert!(e.attendees.iter().any(|a| a.email == "riley@studio.example" && a.partstat == "ACCEPTED"), "the user's place as it is");
    assert_eq!(s.find_event("f1").unwrap().1.event, before, "the user's copy unchanged");
    // From an invitation not answered yet, open.
    deliver(&mut s, 3, ZOE, "REQUEST", &[invitation("f3", "Trailer", 0)], NOW);
    s.run("invite.forward", &json!({"to": "ana@soundlab.example"})).unwrap();
    assert_eq!(sent_meeting(&s, "Fwd: Trailer").2.uid, "f3");

    // Not allowed by the organizer, no one to forward to, or one's own meeting: refused.
    let closed = CalEvent { extra: vec!["X-MICROSOFT-DONOTFORWARDMEETING:TRUE".into()], ..invitation("f2", "Board", 0) };
    assert!(!crate::forwarding_allowed(&closed));
    deliver(&mut s, 2, ZOE, "REQUEST", &[closed], NOW);
    assert!(s.run("invite.forward", &json!({"to": "sam@studio.example"})).is_err());
    assert!(s.run("invite.forward", &json!({"uid": "f1", "to": ""})).is_err());
    assert!(s.run("invite.forward", &json!({"uid": "f1", "to": "not an address"})).is_err());
    let own = s.run("event.create", &json!({"summary": "Mine", "start": NOW + 86_400, "attendees": "sam@studio.example"})).unwrap();
    assert!(s.run("invite.forward", &json!({"uid": own["uid"], "to": "ana@soundlab.example"})).is_err());
}

/// Issue #234: one occurrence of a series forwarded ("This occurrence") goes alone, at its own
/// time, as one delegated does; the whole series went to the guest every week. The user's copy
/// stays as it was, no part made for it.
#[test]
fn one_occurrence_is_forwarded_on_its_own() {
    let mut s = sample_session("forward-occurrence");
    let series = weekly_series(&mut s);
    let before: Vec<CalEvent> = parts(&s, &series.uid).iter().map(|p| p.event.clone()).collect();
    let at = series.start + 3 * WEEK;
    let r = s.run("invite.forward", &json!({"uid": series.uid, "to": "Sam Okafor <sam@studio.example>", "occurrence": at})).unwrap();
    assert_eq!(r["occurrence"], at);
    let (method, to, e) = sent_meeting(&s, "Fwd: Mix review");
    assert_eq!((method.as_str(), to), ("REQUEST", vec!["sam@studio.example".to_string()]));
    assert_eq!((e.recurrence_id, e.start, e.rrule.as_deref()), (Some(at), at, None), "that occurrence alone");
    assert!(e.attendees.iter().any(|a| a.email == "sam@studio.example" && a.partstat == "NEEDS-ACTION"));
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let m = st.messages.iter().find(|m| m.subject == "Fwd: Mix review").unwrap();
    let body = String::from_utf8_lossy(&s.store.as_ref().unwrap().read_body(&m.key).unwrap()).to_string();
    let day = mailcraft_model::dates::full_time(at, &s.clock);
    assert!(body.contains(&day), "the mail says that occurrence's day: {day}");
    let after: Vec<CalEvent> = parts(&s, &series.uid).iter().map(|p| p.event.clone()).collect();
    assert_eq!(after, before, "the user's copy unchanged");
    // The whole series, as before; an occurrence the series hasn't, refused.
    s.run("invite.forward", &json!({"uid": series.uid, "to": "kim@studio.example"})).unwrap();
    assert!(s.run("invite.forward", &json!({"uid": series.uid, "to": "kim@studio.example", "occurrence": at + 60})).is_err());
}

/// Issue #469: a team mailbox and a person's in one MailCraft, the team's meeting with the person
/// invited. The person's forward was refused as "one's own meeting" (the team's copy was found,
/// organized by an address of the user's), one occurrence of an invitation not answered yet as
/// "put the meeting in your calendar first", and an outside meeting forwarded to the team's
/// address as "not yourself". Whose meeting it is now goes by the account forwarding it; a
/// refusal is said before an agent's forward is asked about.
#[test]
fn a_meeting_another_of_ones_accounts_organizes_is_forwarded() {
    let mut s = sample_session("forward-other-account");
    let desk = s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let team = ("Team desk", "desk@studio.example");
    let series = CalEvent {
        rrule: Some("FREQ=WEEKLY;COUNT=4".into()),
        organizer: Some(mailcraft_model::ical::Attendee { email: team.1.into(), name: team.0.into(), ..Default::default() }),
        ..invitation("d1", "Team sync", 1)
    };
    // The team's copy, its organizer's.
    let calendar = s.pim.get(&desk).and_then(|p| p.default_calendar()).map(|c| c.id.clone()).unwrap_or_else(|| "local".into());
    s.pim_mut(&desk).events.push(mailcraft_model::pim::StoredEvent { calendar, event: series.clone(), ..Default::default() });
    // Its invitation in the person's Inbox, not answered yet: one occurrence forwarded, made
    // from the invitation's series.
    deliver(&mut s, 1, team, "REQUEST", std::slice::from_ref(&series), NOW);
    let at = series.start + WEEK;
    let r = s.run("invite.forward", &json!({"to": "ana@soundlab.example", "occurrence": at})).unwrap();
    assert_eq!(r["occurrence"], at);
    let (_, to, e) = sent_meeting(&s, "Fwd: Team sync");
    assert_eq!(to, vec!["ana@soundlab.example".to_string()]);
    assert_eq!((e.recurrence_id, e.start, e.rrule.as_deref()), (Some(at), at, None), "that occurrence alone");
    assert_eq!(e.organizer.as_ref().map(|o| o.email.as_str()), Some(team.1), "the team's meeting still");
    assert!(s.run("invite.forward", &json!({"to": "ana@soundlab.example", "occurrence": at + 60})).is_err(), "no such occurrence");
    // Answered (the invitation tidied away), by its uid from the person's calendar.
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let r = s.run("invite.forward", &json!({"uid": "d1", "account": "sample", "to": "kim@studio.example"})).unwrap();
    assert_eq!(r["forwarded"], 1);
    // The team's own copy is its own meeting: refused, before an agent's is asked about.
    s.prefs.agents_run = true;
    let own = json!({"uid": "d1", "account": desk, "to": "kim@studio.example"});
    assert!(s.run("invite.forward", &own).is_err());
    let asked = s.agent_may_run("invite.forward", &own).unwrap_err();
    assert!(asked.contains("one's own meeting"), "{asked}");
    assert!(s.agent_may_run("invite.forward", &json!({"uid": "d1", "account": "sample", "to": "kim@studio.example"})).is_ok());
    // An outside meeting forwarded to the team: another of the user's accounts, not the person.
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation("z1", "Grade review", 0)], NOW);
    let r = s.run("invite.forward", &json!({"to": "desk@studio.example, riley@studio.example"})).unwrap();
    assert_eq!(r["forwarded"], 1, "to the team, not to oneself");
}

/// Issue #469, answering: the person's answer to the team's meeting goes in the person's own
/// calendar. The meeting was looked for in every account, the team's organizer copy found, and
/// the person's answer written as a copy of it: in the team's calendar, with its place on the
/// team's server. The invitation said the meeting was in the calendar already.
#[test]
fn an_answer_goes_in_the_answering_accounts_calendar() {
    let mut s = sample_session("answer-other-account");
    let desk = s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let team = ("Team desk", "desk@studio.example");
    let meeting = CalEvent {
        organizer: Some(mailcraft_model::ical::Attendee { email: team.1.into(), name: team.0.into(), ..Default::default() }),
        ..invitation("d2", "Team lunch", 1)
    };
    let place = ("team-calendar".to_string(), "https://desk.example/d2.ics".to_string());
    let team_copy = mailcraft_model::pim::StoredEvent {
        calendar: place.0.clone(),
        href: place.1.clone(),
        etag: "e1".into(),
        event: meeting.clone(),
        dirty: false,
    };
    s.pim_mut(&desk).events.push(team_copy.clone());
    deliver(&mut s, 1, team, "REQUEST", std::slice::from_ref(&meeting), NOW);
    assert!(!s.invite().unwrap().in_calendar, "not in the person's calendar yet");
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let mine: Vec<&mailcraft_model::pim::StoredEvent> =
        s.pim.get("sample").map(|p| p.events.iter().filter(|e| e.event.uid == "d2").collect()).unwrap_or_default();
    assert_eq!(mine.len(), 1);
    assert!(mine[0].calendar != place.0 && mine[0].href != place.1, "the person's own, not the team's: {:?}", (&mine[0].calendar, &mine[0].href));
    assert!(mine[0].event.attendees.iter().any(|a| a.email == "riley@studio.example" && a.partstat == "ACCEPTED"));
    let theirs: Vec<&mailcraft_model::pim::StoredEvent> =
        s.pim.get(&desk).map(|p| p.events.iter().filter(|e| e.event.uid == "d2").collect()).unwrap_or_default();
    assert_eq!(theirs, [&team_copy], "the team's copy as it was");
}
