//! Issue #241: one occurrence of a series changed, moved or answered on its own, as Outlook's
//! "this occurrence": kept as a changed occurrence of the same event, the series' others as they
//! are; the guests (or the organizer) told of that one alone.

use super::*;

/// The occurrences of `uid` from `from` for `weeks` weeks: (start, summary).
fn shown(s: &Session, uid: &str, from: i64, weeks: i64) -> Vec<(i64, String)> {
    s.agenda(from, from + weeks * WEEK).into_iter().filter(|a| a.uid == uid).map(|a| (a.start, a.summary)).collect()
}

/// A weekly stand-up the user organizes, with Zoe invited, in the sample's own calendar: its uid
/// and its first occurrence.
fn my_series(s: &mut Session) -> (String, i64) {
    let r = s
        .run(
            "event.create",
            &json!({"summary": "Stand-up", "start": "2026-10-21T09:00", "repeat": "weekly", "attendees": "Zoe Park <zoe@studio.example>"}),
        )
        .unwrap();
    let uid = r["uid"].as_str().unwrap().to_string();
    let first = s.find_event(&uid).unwrap().1.event.start;
    (uid, first)
}

#[test]
fn one_occurrence_is_changed_on_its_own() {
    let mut s = sample_session("occurrence-change");
    let (uid, first) = my_series(&mut s);
    let second = first + WEEK;
    // The series has a week taken out and a day added: its own, not the occurrence's.
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.exdates = vec![first + 6 * WEEK];
        e.event.rdates = vec![first + 6 * WEEK + 86_400];
    }
    s.run(
        "event.update",
        &json!({"uid": uid, "occurrence": second, "summary": "Stand-up (Room 2)", "location": "Room 2", "start": "2026-10-28T10:00", "end": "2026-10-28T10:30"}),
    )
    .unwrap();
    // The series as it was; that week alone changed, at its new time.
    let m = s.find_event(&uid).unwrap().1.event.clone();
    assert_eq!((m.summary.as_str(), m.rrule.as_deref(), m.start), ("Stand-up", Some("FREQ=WEEKLY"), first));
    let weeks = shown(&s, &uid, first, 3);
    assert_eq!(weeks.len(), 3, "{weeks:?}");
    assert_eq!(weeks[0], (first, "Stand-up".to_string()));
    assert_eq!(weeks[1], (second + 3600, "Stand-up (Room 2)".to_string()));
    assert_eq!(weeks[2], (first + 2 * WEEK, "Stand-up".to_string()));
    let own = parts(&s, &uid).into_iter().find(|e| e.event.recurrence_id == Some(second)).expect("kept as a changed occurrence");
    assert!(own.event.rrule.is_none() && own.event.exdates.is_empty() && own.event.rdates.is_empty());
    assert_eq!(own.event.sequence, m.sequence + 1, "a new version of that occurrence");
    // Zoe is sent that occurrence alone: one event, naming it.
    let (method, raw) = sent_calendar(&s, "Sent", "Updated: Stand-up (Room 2)");
    assert_eq!(method, "REQUEST");
    let cal = mailcraft_model::ical::parse(&raw[raw.find("BEGIN:VCALENDAR").unwrap()..], 0);
    assert_eq!(cal.events.len(), 1, "{raw}");
    assert_eq!(cal.events[0].recurrence_id, Some(second));
    // Changed again, the same part; saved unchanged, nothing new and nobody told.
    s.run("event.update", &json!({"uid": uid, "occurrence": second, "location": "Room 3"})).unwrap();
    assert_eq!(parts(&s, &uid).len(), 2);
    let sent = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap().messages.len();
    s.run("event.update", &json!({"uid": uid, "occurrence": first + 2 * WEEK, "summary": "Stand-up"})).unwrap();
    assert_eq!(parts(&s, &uid).len(), 2, "nothing kept for an occurrence saved unchanged");
    assert_eq!(s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap().messages.len(), sent);
}

#[test]
fn one_occurrence_is_moved_and_the_series_keeps_it() {
    let mut s = sample_session("occurrence-move");
    let (uid, first) = my_series(&mut s);
    let third = first + 2 * WEEK;
    // Dragged a day on and an hour later: that occurrence alone.
    let items = s.agenda(third, third + 3600);
    let it = items.iter().find(|a| a.uid == uid).unwrap();
    assert!(s.movable(it), "a repeating event's occurrence is dragged");
    s.run("event.move", &json!({"uid": uid, "occurrence": third, "by": 86_400 + 3600})).unwrap();
    let weeks = shown(&s, &uid, first, 4);
    assert_eq!(weeks.iter().map(|w| w.0).collect::<Vec<_>>(), [first, first + WEEK, third + 86_400 + 3600, first + 3 * WEEK]);
    // Moved again from where it is now.
    s.run("event.move", &json!({"uid": uid, "occurrence": third, "by": -3600})).unwrap();
    assert!(shown(&s, &uid, first, 4).iter().any(|w| w.0 == third + 86_400));
    // The whole series still moves only in its form; moved there, the changed occurrence keeps
    // to its own time (issue #100).
    assert!(s.run("event.move", &json!({"uid": uid, "by": 3600})).is_err());
    s.run("event.update", &json!({"uid": uid, "start": "2026-10-21T08:00", "end": "2026-10-21T08:30"})).unwrap();
    let weeks = shown(&s, &uid, first - 3600, 4);
    assert!(weeks.iter().any(|w| w.0 == third + 86_400), "{weeks:?}");
    assert_eq!(weeks.len(), 4);
}

#[test]
fn only_an_occurrence_the_series_has_is_changed() {
    let mut s = sample_session("occurrence-refused");
    let (uid, first) = my_series(&mut s);
    for at in [first + 3600, first - WEEK, first + WEEK / 2] {
        let e = s.run("event.update", &json!({"uid": uid, "occurrence": at, "summary": "x"})).unwrap_err();
        assert!(e.to_string().contains("occurrence"), "{at}: {e}");
    }
    // One taken out (deleted) isn't there to change.
    s.run("event.delete", &json!({"uid": uid, "occurrence": first + WEEK})).unwrap();
    assert!(s.run("event.update", &json!({"uid": uid, "occurrence": first + WEEK, "summary": "x"})).is_err());
    assert!(s.run("event.respond", &json!({"uid": uid, "occurrence": first + WEEK, "answer": "declined"})).is_err());
    assert_eq!(parts(&s, &uid).len(), 1, "nothing kept for the refused");
    // An event that doesn't repeat: the occurrence named is the event.
    let once = s.run("event.create", &json!({"summary": "Once", "start": "2026-10-22T09:00"})).unwrap()["uid"].as_str().unwrap().to_string();
    let at = s.find_event(&once).unwrap().1.event.start;
    s.run("event.update", &json!({"uid": once, "occurrence": at, "summary": "Once, renamed"})).unwrap();
    assert_eq!(s.find_event(&once).unwrap().1.event.summary, "Once, renamed");
    assert_eq!(parts(&s, &once).len(), 1);
}

/// A guest answers one occurrence from the calendar: their answer in that occurrence alone, kept
/// in the series' item for the server, the organizer told of it (a REPLY naming it); the
/// series' other occurrences keep the answer they had.
#[test]
fn one_occurrence_is_answered_on_its_own() {
    let mut s = sample_session("occurrence-answer");
    let master = weekly_series(&mut s);
    let uid = master.uid.clone();
    let week3 = master.start + 3 * WEEK;
    s.run("event.respond", &json!({"uid": uid, "occurrence": week3, "answer": "declined"})).unwrap();
    let mine = |e: &CalEvent| e.attendees.iter().find(|a| a.email == "riley@studio.example").map(|a| a.partstat.clone());
    let own = parts(&s, &uid).into_iter().find(|e| e.event.recurrence_id == Some(week3)).expect("kept as a changed occurrence");
    assert_eq!(mine(&own.event).as_deref(), Some("DECLINED"));
    assert!(own.dirty, "to the server");
    assert_eq!(own.event.start, week3, "at its time");
    assert_eq!(mine(&s.find_event(&uid).unwrap().1.event).as_deref(), Some("ACCEPTED"), "the series keeps its answer");
    let week1 = parts(&s, &uid).into_iter().find(|e| e.event.recurrence_id == Some(master.start + WEEK)).unwrap();
    assert_eq!(mine(&week1.event).as_deref(), Some("ACCEPTED"));
    // The organizer is told of that occurrence alone.
    let notices = &s.pim["sample"].notices;
    let reply = notices.iter().find(|n| n.method == "REPLY").map(|n| n.event.clone());
    let sent = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let mailed = sent.messages.iter().find(|m| m.subject.starts_with("Declined")).and_then(|m| s.message_calendar(&m.key));
    let told = reply.or_else(|| mailed.and_then(|c| c.events.into_iter().next())).expect("a reply, to send or sent");
    assert_eq!(told.recurrence_id, Some(week3));
    // Accepted again: the same part.
    s.run("event.respond", &json!({"uid": uid, "occurrence": week3, "answer": "accepted"})).unwrap();
    assert_eq!(parts(&s, &uid).iter().filter(|e| e.event.recurrence_id == Some(week3)).count(), 1);
    assert!(s.run("event.respond", &json!({"uid": uid, "occurrence": week3, "answer": "maybe"})).is_err());
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-seventh review: an occurrence taken out of the series and
/// called again went in the current copy's calendar, and was brought back in the first one's.
#[test]
fn an_occurrence_is_brought_back_where_its_put() {
    use mailcraft_model::pim::StoredEvent;
    for newer_first in [false, true] {
        let mut s = sample_session("occurrence-back");
        let series = |sequence| CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=8".into()), ..invitation("d7", "Grade review", sequence) };
        let at = series(0).start + WEEK;
        let mut kept = vec![("Old", 2), ("New", 3)];
        if newer_first {
            kept.reverse();
        }
        for (calendar, sequence) in kept {
            let event = CalEvent { exdates: vec![at], ..series(sequence) };
            s.pim_mut("sample").events.push(StoredEvent { calendar: calendar.into(), event, ..Default::default() });
        }
        let back = CalEvent { rrule: None, recurrence_id: Some(at), start: at + 3600, end: at + 7200, ..series(4) };
        deliver(&mut s, 1, ZOE, "REQUEST", &[back], NOW);
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        let now = parts(&s, "d7");
        let without = |c: &str| now.iter().find(|e| e.calendar == c && e.event.recurrence_id.is_none()).map(|e| e.event.exdates.clone());
        assert_eq!((without("New"), without("Old")), (Some(vec![]), Some(vec![at])), "{newer_first}");
        assert!(now.iter().any(|e| e.calendar == "New" && e.event.recurrence_id == Some(at)), "{newer_first}");
        // Both have a part for it: the current one's is changed.
        let part = |sequence| CalEvent { rrule: None, recurrence_id: Some(at), start: at + 3600, end: at + 7200, ..series(sequence) };
        let events = &mut s.pim_mut("sample").events;
        let at_old = events.iter().position(|e| e.calendar == "Old").unwrap();
        events.insert(at_old, StoredEvent { calendar: "Old".into(), event: part(2), ..Default::default() });
        deliver(&mut s, 2, ZOE, "REQUEST", &[CalEvent { summary: "Again".into(), ..part(5) }], NOW);
        s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
        let again: Vec<_> = parts(&s, "d7").into_iter().filter(|e| e.event.summary == "Again").map(|e| e.calendar.as_str()).collect();
        assert_eq!(again, ["New"], "{newer_first}");
    }
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-seventh review: one occurrence answered from the calendar was
/// the first copy's: an older one's, or a colleague's, so refused though the user has their own.
#[test]
fn an_occurrence_is_answered_in_the_users_current_copy() {
    use mailcraft_model::pim::StoredEvent;
    let series = |sequence| CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=8".into()), ..invitation("d8", &format!("Review {sequence}"), sequence) };
    let at = series(0).start + WEEK;
    for copies in [["Theirs", "Old", "New"], ["New", "Theirs", "Old"]] {
        for occurrence in [Some(at), None] {
            let mut s = sample_session("occurrence-current");
            s.pim_mut("sample").calendars.push(CalendarInfo { id: "Theirs".into(), foreign: true, ..Default::default() });
            for calendar in copies {
                let event = series(match calendar {
                    "Old" => 2,
                    "New" => 3,
                    _ => 5,
                });
                s.pim_mut("sample").events.push(StoredEvent { calendar: calendar.into(), event, ..Default::default() });
            }
            // Another account, first, whose only copy is a colleague's.
            let mut other = s.accounts[0].clone();
            other.config.id = "other".into();
            s.accounts.insert(0, other);
            let p = s.pim.entry("other".into()).or_default();
            p.calendars.push(CalendarInfo { id: "Theirs".into(), foreign: true, ..Default::default() });
            p.events.push(StoredEvent { calendar: "Theirs".into(), event: series(6), ..Default::default() });

            let mut params = json!({"uid": "d8", "answer": "accepted"});
            if let Some(at) = occurrence {
                params["occurrence"] = json!(at);
            }
            let told = s.event_answered(None, "d8", occurrence).map(|(a, e)| (a, e.summary));
            assert_eq!(told, Some(("sample".to_string(), "Review 3".to_string())));
            s.run("event.respond", &params).unwrap_or_else(|e| panic!("{copies:?}: {e}"));
            let answered = |e: &&StoredEvent| e.event.attendees.iter().any(|a| a.partstat == "ACCEPTED");
            let now: Vec<_> = parts(&s, "d8").into_iter().filter(answered).map(|e| (e.calendar.clone(), e.event.recurrence_id)).collect();
            match occurrence {
                Some(at) => assert_eq!(now, [("New".to_string(), Some(at))], "{copies:?}"),
                None => assert!(now.len() == 2 && now.iter().all(|(c, _)| c != "Theirs"), "{copies:?}: {now:?}"),
            }
        }
    }
}

/// Found in GHSA-j6hp-9m89-5m2c's thirty-eighth review: an occurrence the user declined, updated by
/// the organizer, took the answer to the series; and a colleague's copy of it could say theirs.
#[test]
fn an_updated_occurrence_keeps_its_own_answer() {
    use mailcraft_model::pim::StoredEvent;
    for theirs in [false, true] {
        let mut s = sample_session("occurrence-answer-kept");
        let series = |answer: &str| CalEvent {
            rrule: Some("FREQ=WEEKLY;COUNT=8".into()),
            attendees: vec![me(answer)],
            dtstamp: NOW - 86_400,
            ..invitation("d9", "Grade review", 1)
        };
        let week = |n: i64, answer: &str| {
            let at = series("").start + n * WEEK;
            CalEvent { rrule: None, recurrence_id: Some(at), start: at, end: at + 3600, ..series(answer) }
        };
        let mut kept = vec![("Mine", series("ACCEPTED")), ("Mine", week(3, "DECLINED"))];
        if theirs {
            s.pim_mut("sample").calendars.push(CalendarInfo { id: "Theirs".into(), foreign: true, ..Default::default() });
            kept.splice(0..0, [("Theirs", series("TENTATIVE")), ("Theirs", week(3, "TENTATIVE"))]);
        }
        for (calendar, event) in kept {
            s.pim_mut("sample").events.push(StoredEvent { calendar: calendar.into(), event, ..Default::default() });
        }
        let update = |n: i64| CalEvent { sequence: 2, dtstamp: NOW, summary: "Updated".into(), ..week(n, "NEEDS-ACTION") };
        deliver(&mut s, 1, ZOE, "REQUEST", &[update(3)], NOW);
        deliver(&mut s, 2, ZOE, "REQUEST", &[update(4)], NOW);
        let own = parts(&s, "d9").into_iter().filter(|e| e.event.summary == "Updated");
        let own: Vec<_> = own.map(|e| (e.calendar.as_str(), e.event.recurrence_id, e.event.attendees[0].partstat.as_str())).collect();
        let at = |n: i64| week(n, "").recurrence_id;
        assert_eq!(own, [("Mine", at(3), "DECLINED"), ("Mine", at(4), "ACCEPTED")], "{theirs}");
    }
}
