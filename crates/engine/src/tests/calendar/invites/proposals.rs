//! Engine tests: a new time proposed for a meeting (issue #238, iTIP's COUNTER and
//! DECLINECOUNTER): sent by a guest, taken or turned down by the organizer, refused where the
//! organizer takes none.

use mailcraft_model::ical::{Attendee, CalEvent};

use super::*;
use super::{ZOE, deliver, invitation};

const SAM: (&str, &str) = ("Sam Okafor", "sam@studio.example");

#[test]
fn a_guest_proposes_a_new_time() {
    let mut s = sample_session("propose-guest");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("p1", "Grade review", 0)], NOW);
    let later = NOW + 3 * 86_400;
    let r = s.run("invite.propose", &json!({"start": later, "answer": "tentative"})).unwrap();
    assert_eq!(r["proposed"], later);
    // Answered as asked; the meeting itself not moved here.
    let stored = s.find_event("p1").unwrap().1.event.clone();
    assert_eq!(stored.start, NOW + 2 * 86_400, "the organizer moves it, if they take it");
    assert_eq!(stored.attendees.iter().find(|a| a.email == "riley@studio.example").map(|a| a.partstat.as_str()), Some("TENTATIVE"));
    let (method, raw) = sent_calendar(&s, "Sent", "New time proposed: Grade review");
    assert_eq!(method, "COUNTER");
    assert!(raw.contains("COUNTER"));
    let key = s
        .store
        .as_ref()
        .unwrap()
        .load_folder("sample", "Sent")
        .unwrap()
        .messages
        .iter()
        .find(|m| m.subject.starts_with("New time"))
        .map(|m| m.key.clone())
        .unwrap();
    let sent = s.message_calendar(&key).unwrap().events.into_iter().find(|e| e.uid == "p1").expect("the meeting");
    assert_eq!((sent.start, sent.end), (later, later + 3600), "as long as the meeting");
    assert!(sent.attendees.len() == 1 && sent.attendees[0].email == "riley@studio.example", "the user's place only");
    // From the calendar too, with an end of its own.
    s.run("invite.propose", &json!({"uid": "p1", "start": later + 3600, "end": later + 9000})).unwrap();
    // The same time as the meeting's: nothing to propose.
    assert!(s.run("invite.propose", &json!({"uid": "p1", "start": stored.start})).is_err());
    // An organizer who takes no proposals: none sent.
    let closed = CalEvent { extra: vec!["X-MICROSOFT-DISALLOW-COUNTER:TRUE".into()], ..invitation("p2", "Board", 0) };
    assert!(!crate::proposals_allowed(&closed));
    deliver(&mut s, 2, ZOE, "REQUEST", &[closed], NOW);
    assert!(s.run("invite.propose", &json!({"start": later})).is_err());
    // The user's own meeting: not theirs to propose for.
    let own = s.run("event.create", &json!({"summary": "Mine", "start": NOW + 86_400, "attendees": "sam@studio.example"})).unwrap();
    assert!(s.run("invite.propose", &json!({"uid": own["uid"], "start": later})).is_err());
}

/// Issue #519: a time proposed from the calendar for one occurrence of a series, already answered:
/// that occurrence alone, from its own time, answered so alone; the series stays as it was.
#[test]
fn a_new_time_for_one_occurrence() {
    let mut s = sample_session("propose-one-occurrence");
    let series = super::weekly_series(&mut s);
    let at = series.start + 2 * super::WEEK;
    let answers = |s: &Session| -> Vec<(Option<i64>, String)> {
        let mine = |e: &CalEvent| e.attendees.iter().find(|a| a.email == "riley@studio.example").map(|a| a.partstat.clone()).unwrap_or_default();
        super::parts(s, &series.uid).iter().map(|p| (p.event.recurrence_id, mine(&p.event))).collect()
    };
    let before = answers(&s);
    s.run("invite.propose", &json!({"uid": series.uid, "occurrence": at, "start": at + 3600, "answer": "tentative"})).unwrap();
    let (method, raw) = sent_calendar(&s, "Sent", "New time proposed: Mix review");
    assert_eq!(method, "COUNTER");
    let sent = mailcraft_model::ical::parse(&raw, 0).events;
    let [e] = sent.as_slice() else { panic!("{sent:?}") };
    assert_eq!((e.recurrence_id, e.start, e.end - e.start, e.rrule.is_none()), (Some(at), at + 3600, series.end - series.start, true));
    let mut want = before.clone();
    want.push((Some(at), "TENTATIVE".into()));
    assert_eq!(answers(&s), want);
    // Its own time again, and an occurrence there isn't: nothing to propose.
    for (one, start) in [(at, at), (at + 60, at + 3600)] {
        assert!(s.run("invite.propose", &json!({"uid": series.uid, "occurrence": one, "start": start})).is_err());
    }
}

/// The user's meeting a day out with Zoe and Sam invited.
fn meeting(s: &mut Session) -> CalEvent {
    let p = json!({"summary": "Mix", "start": NOW + 86_400, "end": NOW + 90_000, "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    let r = s.run("event.create", &p).unwrap();
    s.find_event(r["uid"].as_str().unwrap()).unwrap().1.event.clone()
}

/// `from`'s proposal of `start`..`end` for `own`.
fn counter(own: &CalEvent, from: (&str, &str), start: i64, end: i64) -> CalEvent {
    CalEvent {
        start,
        end,
        organizer: Some(Attendee { email: "riley@studio.example".into(), ..Default::default() }),
        attendees: vec![Attendee { email: from.1.into(), name: from.0.into(), partstat: "TENTATIVE".into(), rsvp: false, ..Default::default() }],
        ..own.clone()
    }
}

#[test]
fn the_organizer_takes_or_turns_down_a_proposal() {
    let mut s = sample_session("propose-organizer");
    let own = meeting(&mut s);
    let (start, end) = (NOW + 2 * 86_400, NOW + 2 * 86_400 + 3600);
    deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&own, ZOE, start, end)], NOW);
    let inv = s.invite().expect("the proposal");
    assert_eq!((inv.method.as_str(), inv.problem, inv.replier.map(|r| r.email)), ("COUNTER", None, Some(ZOE.1.to_string())));
    assert_eq!(inv.event.start, start, "the time proposed");
    s.run("invite.acceptProposal", &json!({})).unwrap();
    let moved = s.find_event(&own.uid).unwrap().1.event.clone();
    assert_eq!((moved.start, moved.end), (start, end));
    assert!(moved.sequence > own.sequence, "a new version for the guests");
    let (method, raw) = sent_calendar(&s, "Sent", "Invitation: Mix");
    assert_eq!(method, "REQUEST");
    assert!(raw.contains("zoe@studio.example") && raw.contains("sam@studio.example"), "every guest told");

    // Sam proposes too, for the version before: out of date, nothing to take.
    deliver(&mut s, 2, SAM, "COUNTER", &[counter(&own, SAM, start + 3600, end + 3600)], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::OutOfDate));
    assert!(s.run("invite.acceptProposal", &json!({})).is_err());
    // For the meeting as it is: turned down, Sam told, the meeting as it was.
    deliver(&mut s, 3, SAM, "COUNTER", &[counter(&moved, SAM, start + 3600, end + 3600)], NOW);
    s.run("invite.declineProposal", &json!({})).unwrap();
    assert_eq!(s.find_event(&own.uid).unwrap().1.event.start, start);
    let (method, raw) = sent_calendar(&s, "Sent", "New time declined: Mix");
    assert_eq!(method, "DECLINECOUNTER");
    assert!(raw.contains(SAM.1));

    // Someone not on the list, or proposing for a guest they aren't: not taken.
    let bo = ("Bo", "bo@elsewhere.example");
    deliver(&mut s, 4, bo, "COUNTER", &[counter(&moved, bo, start + 7200, end + 7200)], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::NotFromGuest));
    deliver(&mut s, 5, ("Mallory", "mallory@evil.example"), "COUNTER", &[counter(&moved, ZOE, start + 7200, end + 7200)], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::NotFromGuest));
    assert!(s.run("invite.acceptProposal", &json!({})).is_err());
    assert_eq!(s.find_event(&own.uid).unwrap().1.event.start, start, "unmoved");
}

/// Issue #471: a guest's proposal for one occurrence of a weekly meeting was offered, and Accept
/// proposal refused it. Taken, that occurrence alone moves and its guests are told of it; turned
/// down, its guest is told for that occurrence; the series stays as it was.
#[test]
fn a_proposal_for_one_occurrence_moves_it_alone() {
    let mut s = sample_session("propose-occurrence");
    s.prefs.answered_invites = crate::AnsweredInvites::Keep;
    let p = json!({"summary": "Mix", "start": NOW + 86_400, "end": NOW + 90_000, "repeat": "weekly", "attendees": "Zoe Park <zoe@studio.example>, sam@studio.example"});
    let r = s.run("event.create", &p).unwrap();
    let own = s.find_event(r["uid"].as_str().unwrap()).unwrap().1.event.clone();
    let occurrence = |at: i64| CalEvent { recurrence_id: Some(at), rrule: None, start: at, end: at + 3600, ..own.clone() };
    let told = |s: &Session, subject: &str| {
        let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
        let raw =
            |m: &std::sync::Arc<mailcraft_model::Summary>| String::from_utf8_lossy(&s.store.as_ref().unwrap().read_body(&m.key).unwrap()).to_string();
        st.messages.iter().filter(|m| m.subject == subject).map(raw).filter(|r| r.contains("RECURRENCE-ID")).collect::<Vec<_>>()
    };
    let at = own.start + 7 * 86_400;
    let (start, end) = (at + 3600, at + 7200);
    deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&occurrence(at), ZOE, start, end)], NOW);
    let key = s.reading.as_ref().map(|r| r.key.clone()).unwrap();
    assert_eq!(s.invite().unwrap().problem, None);
    s.run("invite.acceptProposal", &json!({})).unwrap();
    let moved = s.occurrence_event(&own.uid, at).unwrap();
    assert_eq!((moved.start, moved.end), (start, end), "that occurrence moved");
    let series = s.find_event(&own.uid).unwrap().1.event.clone();
    assert_eq!((series.start, series.end, series.sequence), (own.start, own.end, own.sequence), "the series as it was");
    let sent = told(&s, "Updated: Mix");
    assert!(sent.len() == 1 && sent[0].contains(SAM.1) && sent[0].contains(ZOE.1), "every guest told of that occurrence");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    assert!(s.invite().unwrap().recorded, "said to be taken");
    // Sam's for it as it was: out of date now that it moved.
    deliver(&mut s, 2, SAM, "COUNTER", &[counter(&occurrence(at), SAM, start + 3600, end + 3600)], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::OutOfDate));

    // Another occurrence's, turned down: Sam told for that one, nothing moved.
    let next = at + 7 * 86_400;
    deliver(&mut s, 3, SAM, "COUNTER", &[counter(&occurrence(next), SAM, next + 3600, next + 7200)], NOW);
    s.run("invite.declineProposal", &json!({})).unwrap();
    assert_eq!(s.occurrence_event(&own.uid, next).map(|e| e.start), Some(next), "unmoved");
    let (method, _) = sent_calendar(&s, "Sent", "New time declined: Mix");
    assert_eq!(method, "DECLINECOUNTER");
    assert_eq!(told(&s, "New time declined: Mix").len(), 1, "for that occurrence");
}

/// The organizer's no to the user's proposal: said, from them only.
#[test]
fn a_declined_proposal_is_said() {
    let mut s = sample_session("propose-declined");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("p3", "Grade review", 0)], NOW);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let mut no = invitation("p3", "Grade review", 0);
    no.attendees = vec![super::me("ACCEPTED")];
    deliver(&mut s, 2, ZOE, "DECLINECOUNTER", std::slice::from_ref(&no), NOW);
    let inv = s.invite().unwrap();
    assert_eq!((inv.method.as_str(), inv.problem), ("DECLINECOUNTER", None));
    deliver(&mut s, 3, ("Mallory", "mallory@evil.example"), "DECLINECOUNTER", &[no], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::NotFromOrganizer));
}

/// Found with GreenMail and Radicale: a proposal made from an update not answered yet is for that
/// version, not the calendar's older one (which the organizer took for out of date).
#[test]
fn a_proposal_is_for_the_newest_version() {
    let mut s = sample_session("propose-newest");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("p4", "Grade review", 0)], NOW);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let moved = CalEvent { start: NOW + 3 * 86_400, end: NOW + 3 * 86_400 + 3600, ..invitation("p4", "Grade review", 1) };
    deliver(&mut s, 2, ZOE, "REQUEST", &[moved], NOW + 60);
    s.run("invite.propose", &json!({"start": NOW + 4 * 86_400})).unwrap();
    let st = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let key = st.messages.iter().find(|m| m.subject.starts_with("New time proposed")).map(|m| m.key.clone()).unwrap();
    let sent = s.message_calendar(&key).unwrap().events.into_iter().next().unwrap();
    assert_eq!((sent.sequence, sent.end - sent.start), (1, 3600), "the update's version, its length");
}

/// Issue #238: the proposal just accepted read "This invitation is out of date" (the calendar's
/// meeting a new version for having taken it). It's said to be taken, nothing to do; and, as an
/// answered invitation's (#31), its mail goes where File › Options sends those.
#[test]
fn an_accepted_proposal_is_said_to_be_taken_and_tidied() {
    let mut s = sample_session("propose-taken");
    let own = meeting(&mut s);
    s.prefs.answered_invites = crate::AnsweredInvites::Keep;
    let (start, end) = (NOW + 2 * 86_400, NOW + 2 * 86_400 + 3600);
    deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&own, ZOE, start, end)], NOW);
    let key = s.reading.as_ref().map(|r| r.key.clone()).unwrap();
    assert!(!s.invite().unwrap().recorded, "not taken yet");
    let r = s.run("invite.acceptProposal", &json!({})).unwrap();
    assert_eq!(r["moved"], 0, "kept where it is: answered invitations are left by these settings");
    s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    let inv = s.invite().unwrap();
    assert_eq!((inv.problem, inv.recorded), (None, true), "taken, not out of date");
    assert!(s.run("invite.acceptProposal", &json!({})).is_ok(), "taking it again changes nothing");
    assert_eq!(s.find_event(&own.uid).unwrap().1.event.start, start);

    // Answered invitations to Deleted Items: the proposal goes there once taken, or turned down.
    s.prefs.answered_invites = crate::AnsweredInvites::Delete;
    let moved = s.find_event(&own.uid).unwrap().1.event.clone();
    deliver(&mut s, 2, SAM, "COUNTER", &[counter(&moved, SAM, start + 3600, end + 3600)], NOW);
    let sam = s.reading.as_ref().map(|r| r.key.clone()).unwrap();
    assert_eq!(s.run("invite.declineProposal", &json!({})).unwrap()["moved"], 1);
    assert!(s.summary(&sam).is_none(), "out of the Inbox");
    deliver(&mut s, 3, ZOE, "COUNTER", &[counter(&moved, ZOE, start + 7200, end + 7200)], NOW);
    assert_eq!(s.run("invite.acceptProposal", &json!({})).unwrap()["moved"], 1);
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-sixth review: with two versions in the account's calendars, the
/// new time was proposed for the newer, and the answer sent with it was to the last one.
#[test]
fn an_answer_with_a_proposal_is_to_the_version_proposed_for() {
    for versions in [[2, 3], [3, 2]] {
        let mut s = sample_session("propose-versions");
        for (calendar, sequence) in ["One", "Two"].into_iter().zip(versions) {
            let event = invitation("p7", &format!("Review {sequence}"), sequence);
            s.pim_mut("sample").events.push(mailcraft_model::pim::StoredEvent { calendar: calendar.into(), event, ..Default::default() });
        }
        s.run("invite.propose", &json!({"uid": "p7", "start": NOW + 3 * 86_400, "answer": "tentative"})).unwrap();
        let sent = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
        let mut went: Vec<(String, String, u32)> = sent
            .messages
            .iter()
            .filter_map(|m| s.message_calendar(&m.key))
            .flat_map(|c| c.events.iter().map(|e| (c.method.clone().unwrap_or_default(), e.summary.clone(), e.sequence)).collect::<Vec<_>>())
            .filter(|(_, summary, _)| summary.starts_with("Review"))
            .collect();
        went.sort();
        assert_eq!(went, ["COUNTER", "REPLY"].map(|method| (method.to_string(), "Review 3".to_string(), 3)), "{versions:?}");
    }
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-seventh review: with two versions of the user's meeting in
/// their calendars, a guest's proposal was judged by the current one, and taken or turned down in
/// the first; and one for an occurrence, by another calendar's older than the series is now.
#[test]
fn a_proposal_is_taken_in_the_current_version() {
    use mailcraft_model::pim::StoredEvent;
    const WEEK: i64 = 7 * 86_400;
    let series = |sequence| CalEvent {
        rrule: Some("FREQ=WEEKLY;COUNT=8".into()),
        organizer: Some(super::me("")),
        attendees: vec![Attendee { email: ZOE.1.into(), name: ZOE.0.into(), partstat: "ACCEPTED".into(), ..Default::default() }],
        ..invitation("p8", &format!("Review {sequence}"), sequence)
    };
    let week = |n: i64, sequence| {
        let at = series(0).start + n * WEEK;
        CalEvent { rrule: None, recurrence_id: Some(at), start: at, end: at + 3600, ..series(sequence) }
    };
    for (one, two) in [("Old", "New"), ("New", "Old"), ("Same", "Same")] {
        let keep = |s: &mut Session| {
            let copy = |calendar: &str, sequence| [series(sequence), week(1, sequence)].map(|event| (calendar.to_string(), event));
            let (old, new) = if one == "New" { (copy(two, 2), copy(one, 3)) } else { (copy(one, 2), copy(two, 3)) };
            let copies = if one == "New" { [new, old] } else { [old, new] };
            for (calendar, event) in copies.into_iter().flatten() {
                s.pim_mut("sample").events.push(StoredEvent { calendar, event, ..Default::default() });
            }
        };
        for for_it in [series(3), week(1, 3), week(2, 3)] {
            for (command, subject) in [("invite.acceptProposal", "Updated: Review 3"), ("invite.declineProposal", "New time declined: Review 3")] {
                let mut s = sample_session("proposal-current");
                keep(&mut s);
                let before = s.pim["sample"].clone();
                deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&for_it, ZOE, for_it.start + 7200, for_it.end + 7200)], NOW);
                assert_eq!(s.invite().unwrap().problem, None, "{one}");
                assert_eq!(s.proposed_to().unwrap().1.summary, "Review 3", "{one}");
                s.run(command, &json!({})).unwrap();
                let sent = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
                assert!(
                    sent.messages.iter().any(|m| m.subject == subject),
                    "{one} {command}: {:?}",
                    sent.messages.iter().map(|m| &m.subject).collect::<Vec<_>>()
                );
                let changed: Vec<_> =
                    s.pim["sample"].events.iter().filter(|e| e.event.uid == "p8" && !before.events.iter().any(|b| b.event == e.event)).collect();
                if command == "invite.declineProposal" {
                    assert!(changed.is_empty(), "{one}: {changed:?}");
                    continue;
                }
                // The older version's series stays as it was.
                assert!(s.pim["sample"].events.iter().any(|e| e.event == series(2)), "{one}");
                // The series moved, its changed occurrence moves with it.
                let first = changed.iter().find(|e| e.event.recurrence_id == for_it.recurrence_id).unwrap_or_else(|| panic!("{one}: {changed:?}"));
                assert_eq!((first.event.summary.as_str(), first.event.start), ("Review 3", for_it.start + 7200), "{one}");
                assert!(one == "Same" || changed.iter().all(|e| e.calendar == "New"), "{one}: {changed:?}");
            }
        }
    }
    // For the version before: the older copy has that occurrence, the meeting is past it.
    let mut s = sample_session("proposal-older");
    for (calendar, event) in [("Old", series(2)), ("Old", week(1, 2)), ("New", series(3))] {
        s.pim_mut("sample").events.push(StoredEvent { calendar: calendar.into(), event, ..Default::default() });
    }
    let old = week(1, 2);
    deliver(&mut s, 1, ZOE, "COUNTER", &[counter(&old, ZOE, old.start + 7200, old.end + 7200)], NOW);
    assert_eq!(s.invite().unwrap().problem, Some(InviteProblem::OutOfDate));
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-eighth review: a guest's proposal was taken in the first
/// account that had the meeting, a guest's copy too: that one moved, nobody was told, and the
/// organizer's stayed. It's for the copy of the account that organizes it, the one it came to
/// first; where the user is a guest, it's refused.
#[test]
fn a_proposal_is_for_the_account_that_organizes_the_meeting() {
    use super::{ROBIN, another_account, copy_in};
    const NOT_MINE: &str = "You don't organize this meeting, so this message can't change your calendar.";
    let riley = super::me("").email;
    // It comes to the sample's account, Riley's. Whose the meeting is, and the accounts with it
    // (a data file too, opened first); both accounts have Riley's address where both are
    // organizers.
    for (organizer, owner, has) in [
        (riley.as_str(), Some("sample"), vec!["other", "sample"]),
        (riley.as_str(), Some("sample"), vec!["file", "both", "other", "sample"]),
        (ROBIN, Some("other"), vec!["other", "sample"]),
        (ROBIN, Some("other"), vec!["file", "other", "sample"]),
        (ROBIN, Some("other"), vec!["other"]),
        (ZOE.1, None, vec!["other", "sample"]),
        (ZOE.1, None, vec!["sample"]),
    ] {
        for occurrence in [false, true] {
            for command in ["invite.acceptProposal", "invite.declineProposal"] {
                let name = format!("{organizer} {has:?} {occurrence} {command}");
                let mut s = sample_session("proposal-organizer");
                another_account(&mut s);
                if has.contains(&"both") {
                    s.accounts[0].config.identities.push(mailcraft_model::Identity { email: riley.clone(), ..Default::default() });
                }
                let mut file = s.accounts[1].clone();
                (file.config.id, file.config.email, file.config.username) = ("file".into(), "Old.pst".into(), String::new());
                s.accounts.insert(0, file);
                let own = has.iter().filter(|a| **a != "both").map(|a| copy_in(&mut s, a, "p9", organizer)).last().unwrap();
                let at = own.start + 7 * 86_400;
                let asked =
                    if occurrence { CalEvent { recurrence_id: Some(at), rrule: None, start: at, end: at + 3600, ..own.clone() } } else { own };
                let kept = |s: &Session, a: &str| s.pim.get(a).map(|p| p.events.clone()).unwrap_or_default();
                let accounts = ["sample", "other", "file"];
                let before = accounts.map(|a| kept(&s, a));
                let sent = |s: &Session, a: &str| -> Vec<String> {
                    let folder = s.store.as_ref().unwrap().load_folder(a, "Sent").unwrap();
                    let filed = folder.messages.iter().filter(|m| m.subject.contains("Grade review")).flat_map(|m| m.to.clone()).map(|t| t.email);
                    let jobs = s.jobs.iter().filter_map(|j| match j {
                        mailcraft_model::Job::Send { account, recipients, from, .. } if account == a => {
                            assert_eq!(from, ROBIN);
                            Some(recipients.clone())
                        }
                        _ => None,
                    });
                    filed.chain(jobs.flatten()).collect()
                };
                deliver(&mut s, 1, SAM, "COUNTER", &[counter(&asked, SAM, asked.start + 7200, asked.end + 7200)], NOW);
                // One kept in the Inbox once answered, its card to read again; the other out of it.
                if occurrence {
                    s.run("options.answeredInvites", &json!({"after": "keep"})).unwrap();
                }
                let problem = s.invite().unwrap().problem.map(|p| p.reason());
                let told = s.told_by(command, &json!({}));
                let ran = s.run(command, &json!({}));
                let Some(owner) = owner else {
                    assert_eq!((problem, told), (Some(NOT_MINE), None), "{name}");
                    assert!(ran.is_err_and(|e| e.to_string().contains(NOT_MINE)), "{name}");
                    assert_eq!(accounts.map(|a| kept(&s, a)), before, "{name}");
                    assert!(sent(&s, "sample").is_empty() && sent(&s, "other").is_empty(), "{name}");
                    continue;
                };
                assert_eq!(problem, None, "{name}");
                let ran = ran.unwrap_or_else(|e| panic!("{name}: {e}"));
                assert_eq!(ran["moved"], usize::from(!occurrence), "{name}: the proposal, from the Inbox it's in");
                let Some(crate::cmd::Told::Guests(told)) = told else { panic!("{name}: {told:?}") };
                let mut told: Vec<String> = told.into_iter().map(|t| t.email).collect();
                let mut mailed = sent(&s, owner);
                told.sort();
                mailed.sort();
                assert_eq!(told, mailed, "{name}");
                assert!(mailed.contains(&SAM.1.to_string()), "{name}");
                for (other, before) in accounts.iter().zip(&before).filter(|(a, _)| **a != owner) {
                    assert!(sent(&s, other).is_empty(), "{name}");
                    assert_eq!(kept(&s, other), *before, "{name}: {other}'s copy as it was");
                }
                let own = kept(&s, owner);
                let moved = own.iter().find(|e| e.event.recurrence_id == asked.recurrence_id && e.event.start == asked.start + 7200);
                assert_eq!(moved.map(|e| e.event.sequence), (command == "invite.acceptProposal").then_some(3), "{name}");
                if command == "invite.acceptProposal" && occurrence {
                    let card = s.invite().unwrap();
                    assert!(card.recorded && card.problem.is_none(), "{name}: {card:?}");
                }
            }
        }
    }
}
