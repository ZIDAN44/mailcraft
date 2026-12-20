//! Engine tests: a meeting the user is invited to, forwarded to someone else (issue #234): the
//! organizer's invitation goes to them, with them among its guests; the user's own copy and
//! answer stay; an organizer who doesn't allow it isn't overruled.

use mailcraft_model::ical::{Attendee, CalEvent};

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

    // Not allowed by the organizer, or no one to forward to: refused.
    let closed = CalEvent { extra: vec!["X-MICROSOFT-DONOTFORWARDMEETING:TRUE".into()], ..invitation("f2", "Board", 0) };
    assert!(!crate::forwarding_allowed(&closed));
    deliver(&mut s, 2, ZOE, "REQUEST", &[closed], NOW);
    assert!(s.run("invite.forward", &json!({"to": "sam@studio.example"})).is_err());
    assert!(s.run("invite.forward", &json!({"uid": "f1", "to": ""})).is_err());
    assert!(s.run("invite.forward", &json!({"uid": "f1", "to": "not an address"})).is_err());
}

/// Issue #518: the user's own meeting forwarded, as Outlook lets its organizer: the invitation goes
/// to the one it's forwarded to alone, the guests hear nothing and the list stays as it is; their
/// answer can be recorded. An appointment has no invitation to pass on.
#[test]
fn ones_own_meeting_is_forwarded_to_someone_more() {
    let mut s = sample_session("forward-own");
    let own = s.run("event.create", &json!({"summary": "Mine", "start": NOW + 86_400, "attendees": "sam@studio.example"})).unwrap();
    let uid = own["uid"].as_str().unwrap().to_string();
    let before = s.find_event(&uid).unwrap().1.clone();
    let sent = || s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap().messages.len();
    let mails = sent();
    s.run("invite.forward", &json!({"uid": uid, "to": "Ana <ana@soundlab.example>"})).unwrap();
    assert_eq!(s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap().messages.len(), mails + 1, "one message");
    let (method, to, e) = sent_meeting(&s, "Fwd: Mine");
    assert_eq!((method.as_str(), to), ("REQUEST", vec!["ana@soundlab.example".to_string()]));
    assert_eq!(e.organizer.as_ref().map(|o| o.email.as_str()), Some("riley@studio.example"));
    assert!(e.attendees.iter().any(|a| a.email == "ana@soundlab.example" && a.partstat == "NEEDS-ACTION" && a.rsvp));
    assert_eq!(s.find_event(&uid).unwrap().1, &before, "the meeting as it was");
    let yes = Attendee { email: "ana@soundlab.example".into(), name: "Ana".into(), partstat: "ACCEPTED".into(), ..Default::default() };
    deliver(&mut s, 5, ("Ana", "ana@soundlab.example"), "REPLY", &[CalEvent { attendees: vec![yes], ..e }], NOW);
    s.run("invite.apply", &json!({})).unwrap();
    assert!(s.find_event(&uid).unwrap().1.event.attendees.iter().any(|a| a.email == "ana@soundlab.example" && a.partstat == "ACCEPTED"));
    let alone = s.run("event.create", &json!({"summary": "Dentist", "start": NOW + 90_000})).unwrap();
    assert!(s.run("invite.forward", &json!({"uid": alone["uid"], "to": "ana@soundlab.example"})).is_err());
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
    // The team's own copy is its own meeting, sent from the team's address (#518: refused before);
    // an appointment of its own isn't, before an agent's is asked about.
    s.prefs.agents_run = true;
    let own = json!({"uid": "d1", "account": desk, "to": "kim@studio.example"});
    assert_eq!(s.run("invite.forward", &own).unwrap()["forwarded"], 1);
    for e in s.pim_mut(&desk).events.iter_mut() {
        e.event.attendees.clear();
    }
    assert!(s.run("invite.forward", &own).is_err());
    let asked = s.agent_may_run("invite.forward", &own).unwrap_err();
    assert!(asked.contains("without guests"), "{asked}");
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

/// Found in GHSA-j6hp-9m89-5m2c's thirty-fourth review: an invitation is told to be out of date, or
/// not the organizer's, by the copy its own account has, not by the first account's; by another's
/// only when its own has none.
#[test]
fn an_invitation_is_told_by_its_own_accounts_copy() {
    let mut s = sample_session("invite-own-copy");
    let desk = s.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.accounts.reverse();
    assert_eq!(s.accounts[0].config.id, desk);
    let kim = ("Kim Ito", "kim@studio.example");
    let meeting = invitation("d3", "Grade review", 1);
    // Passed on by Kim, a guest in the person's copy alone.
    deliver(&mut s, 1, kim, "REQUEST", std::slice::from_ref(&meeting), NOW);
    let mut keep = |account: &str, guest: Option<&str>, sequence| {
        let events = &mut s.pim_mut(account).events;
        events.retain(|e| e.event.uid != "d3");
        if let Some(guest) = guest {
            let guest = mailcraft_model::ical::Attendee { email: guest.into(), partstat: "ACCEPTED".into(), ..Default::default() };
            let event = CalEvent { attendees: vec![me("ACCEPTED"), guest], sequence, ..meeting.clone() };
            events.push(mailcraft_model::pim::StoredEvent { event, ..Default::default() });
        }
        s.invite().unwrap().problem
    };
    keep(&desk, Some(ANA.1), 4);
    assert_eq!(keep("sample", Some(kim.1), 1), None);
    assert_eq!(keep("sample", Some(kim.1), 0), Some(InviteProblem::NotFromOrganizer), "newer than the person's copy");
    assert_eq!(keep("sample", None, 0), Some(InviteProblem::NotFromOrganizer), "told by the only copy there is");
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-sixth review: with two versions in the account's calendars, an
/// invitation was told by the first: to the newer one's version, without an occurrence changed
/// since, it wasn't out of date, and answered it dropped that change. Who may send it is asked of
/// every copy.
#[test]
fn an_invitation_is_told_by_the_current_version() {
    let mallory = ("Mallory", "mallory@elsewhere.example");
    for newer_first in [false, true] {
        let mut s = sample_session("invite-current-version");
        let series = |sequence| CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=8".into()), ..invitation("d4", "Grade review", sequence) };
        let at = series(0).start + WEEK;
        let moved = CalEvent { rrule: None, recurrence_id: Some(at), start: at + 3600, end: at + 7200, ..series(4) };
        let keep = |s: &mut Session, organizer: &str| {
            let mut new = series(3);
            new.organizer.as_mut().unwrap().email = organizer.into();
            let mut kept = vec![("Old", series(2)), ("New", new), ("New", moved.clone())];
            if newer_first {
                kept.rotate_left(1);
            }
            let events = &mut s.pim_mut("sample").events;
            events.retain(|e| e.event.uid != "d4");
            let stored =
                |(calendar, event): (&str, CalEvent)| mailcraft_model::pim::StoredEvent { calendar: calendar.into(), event, ..Default::default() };
            events.extend(kept.into_iter().map(stored));
        };
        keep(&mut s, ZOE.1);
        deliver(&mut s, 1, ZOE, "REQUEST", &[series(3)], NOW);
        assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::OutOfDate), "{newer_first}");
        // With the change it's the meeting as it is.
        deliver(&mut s, 2, ZOE, "REQUEST", &[series(3), moved.clone()], NOW);
        assert_eq!(s.invite().unwrap().problem, None, "{newer_first}");
        // One copy someone else's: neither may send an update of both.
        keep(&mut s, mallory.1);
        for (n, from) in [(3, mallory), (4, ZOE)] {
            deliver(&mut s, n, from, "REQUEST", &[series(5)], NOW);
            assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::NotFromOrganizer), "{newer_first} {from:?}");
        }
    }
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-seventh review: a series' invitation passed on by a guest,
/// answered, dropped an occurrence moved since; one to an occurrence the calendar has alone was
/// taken as the guest had altered it, and its organizer answered; and with two copies of two
/// organizers, one's own old invitation replaced both. Only the user's answer changes, and the
/// organizer the calendar has is told.
#[test]
fn an_invitation_passed_on_changes_only_the_answer() {
    use mailcraft_model::ical::Attendee;
    use mailcraft_model::pim::StoredEvent;
    const SAM: (&str, &str) = ("Sam Okafor", "sam@studio.example");
    let guest = |(name, email): (&str, &str)| Attendee { name: name.into(), email: email.into(), partstat: "ACCEPTED".into(), ..Default::default() };
    let series = |sequence| CalEvent {
        rrule: Some("FREQ=WEEKLY;COUNT=8".into()),
        attendees: vec![guest(SAM), guest(ZOE), me("NEEDS-ACTION")],
        dtstamp: NOW - 86_400,
        ..invitation("d5", "Grade review", sequence)
    };
    let week = |n: i64, sequence| {
        let at = series(0).start + n * WEEK;
        CalEvent { rrule: None, recurrence_id: Some(at), start: at + 3600, end: at + 7200, summary: "Moved".into(), ..series(sequence) }
    };
    let by = |e: CalEvent, who: (&str, &str)| CalEvent { organizer: Some(guest(who)), ..e };
    let altered = |e: CalEvent| {
        let (start, end) = (e.start + 7200, e.end + 7200);
        CalEvent {
            summary: "Altered".into(),
            location: "Elsewhere".into(),
            start,
            end,
            dtstamp: NOW,
            ..by(e, ("Mallory", "mallory@elsewhere.example"))
        }
    };
    // What the calendars have, who sends what, and whether that's the whole meeting.
    type Case = (&'static str, Vec<(&'static str, CalEvent)>, (&'static str, &'static str), Vec<CalEvent>, bool);
    let cases: Vec<Case> = vec![
        ("without the move", vec![("One", series(3)), ("One", week(1, 4))], SAM, vec![altered(series(3))], true),
        ("an older version", vec![("One", series(3)), ("One", week(1, 4))], SAM, vec![series(2)], true),
        ("two copies", vec![("One", series(2)), ("Two", series(3)), ("Two", week(1, 4))], SAM, vec![altered(series(3))], true),
        ("an occurrence alone", vec![("One", week(1, 3)), ("One", week(2, 3))], SAM, vec![altered(week(1, 3))], false),
        ("an occurrence of the series", vec![("One", series(3)), ("One", week(1, 4)), ("One", week(2, 4))], SAM, vec![altered(week(1, 4))], false),
        // The organizer's own, from before the move: another copy has another organizer.
        ("two organizers", vec![("Two", series(3)), ("Two", week(1, 4)), ("One", by(series(2), SAM))], ZOE, vec![series(3)], true),
    ];
    // What's the organizer's of each part, and the user's answer to it.
    let kept = |s: &Session| -> Vec<(String, CalEvent, String)> {
        let events = s.pim["sample"].events.iter().filter(|e| e.event.uid == "d5");
        let split = |e: &StoredEvent| {
            let answer = e.event.attendees.iter().find(|a| a.email == me("").email).map(|a| a.partstat.clone()).unwrap_or_default();
            let others = e.event.attendees.iter().filter(|a| a.email != me("").email).cloned().collect();
            (e.calendar.clone(), CalEvent { attendees: others, extra: Vec::new(), ..e.event.clone() }, answer)
        };
        events.map(split).collect()
    };
    for (name, has, from, sent, whole) in cases {
        for (answer, stat) in [("accepted", "ACCEPTED"), ("declined", "DECLINED")] {
            let mut s = sample_session("passed-on-kept");
            let stored =
                has.iter().map(|(calendar, event)| StoredEvent { calendar: calendar.to_string(), event: event.clone(), ..Default::default() });
            s.pim_mut("sample").events.extend(stored);
            let before = kept(&s);
            deliver(&mut s, 1, from, "REQUEST", &sent, NOW);
            assert_eq!(kept(&s), before, "{name}: arrived, it changes nothing");
            let current =
                before.iter().filter(|(_, e, _)| e.recurrence_id == sent[0].recurrence_id).max_by_key(|(_, e, _)| e.sequence).unwrap().1.clone();
            let card = s.invite().unwrap();
            assert_eq!(
                (card.problem, card.event.summary, card.event.start),
                (None, current.summary.clone(), current.start),
                "{name}: shown as it is"
            );
            let told = s.told_by("invite.respond", &json!({"answer": answer}));
            assert!(matches!(&told, Some(crate::cmd::Told::Organizer(o)) if o.email == ZOE.1), "{name}: {told:?}");
            s.run("invite.respond", &json!({"answer": answer})).unwrap();

            let after = kept(&s);
            if whole && stat == "DECLINED" {
                assert!(after.is_empty(), "{name}: {after:?}");
            } else {
                let answered = |e: &CalEvent| whole || e.recurrence_id == sent[0].recurrence_id;
                let want: Vec<_> = before.into_iter().map(|(c, e, was)| (c, e.clone(), if answered(&e) { stat.to_string() } else { was })).collect();
                assert_eq!(after, want, "{name} {answer}");
            }
            let mail = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
            let replies: Vec<_> =
                mail.messages.iter().filter_map(|m| Some((m, s.message_calendar(&m.key)?))).filter(|(_, c)| c.events[0].uid == "d5").collect();
            let [(m, reply)] = replies.as_slice() else { panic!("{name}: {} answers", replies.len()) };
            let e = &reply.events[0];
            assert_eq!((m.to.len(), m.to[0].email.as_str()), (1, ZOE.1), "{name}");
            assert_eq!((e.start, e.sequence, e.recurrence_id), (current.start, current.sequence, current.recurrence_id), "{name}");
        }
    }
}

/// An occurrence passed on that only an older copy has a part of is answered as the current one
/// has it: in a part of its own, made from the series, as answering it from the calendar does.
#[test]
fn an_occurrence_passed_on_is_answered_in_the_current_copy() {
    use mailcraft_model::pim::StoredEvent;
    let mut s = sample_session("passed-on-current");
    let sam = mailcraft_model::ical::Attendee { email: "sam@studio.example".into(), ..Default::default() };
    let series = |sequence| CalEvent {
        rrule: Some("FREQ=WEEKLY;COUNT=8".into()),
        attendees: vec![sam.clone(), me("NEEDS-ACTION")],
        ..invitation("d6", &format!("Review {sequence}"), sequence)
    };
    let at = series(0).start + WEEK;
    let old = CalEvent { rrule: None, recurrence_id: Some(at), start: at + 3600, end: at + 7200, ..series(2) };
    for (calendar, event) in [("Old", series(2)), ("Old", old.clone()), ("New", series(3))] {
        s.pim_mut("sample").events.push(StoredEvent { calendar: calendar.into(), event, ..Default::default() });
    }
    deliver(&mut s, 1, ("Sam Okafor", "sam@studio.example"), "REQUEST", &[old], NOW);
    // An agent's question about it is about what the calendar has.
    let bound = |s: &Session| s.acted_on_digest("invite.respond", &json!({"answer": "accepted"}));
    let asked = bound(&s);
    for location in ["Room 9", ""] {
        s.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == "d6").for_each(|e| e.event.location = location.into());
        assert_eq!(bound(&s) == asked, location.is_empty());
    }
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let parts: Vec<_> =
        parts(&s, "d6").into_iter().map(|e| (e.calendar.as_str(), e.event.recurrence_id, e.event.summary.as_str(), e.event.start)).collect();
    let start = series(0).start;
    assert_eq!(
        parts,
        [
            ("Old", None, "Review 2", start),
            ("Old", Some(at), "Review 2", at + 3600),
            ("New", None, "Review 3", start),
            ("New", Some(at), "Review 3", at)
        ]
    );
}
