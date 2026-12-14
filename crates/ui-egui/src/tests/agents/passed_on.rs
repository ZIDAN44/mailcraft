//! What an agent's question says of a meeting it passes on, beside the mail that goes out once
//! it's allowed (GHSA-j6hp-9m89-5m2c, found in the thirty-third review: an occurrence moved or
//! renamed was asked about by its place in the series, another account's copy was named, and a
//! calendar's single occurrences went where the invitation's series was named).

use mailcraft_engine::model::ical::CalEvent;
use mailcraft_engine::model::pim::StoredEvent;

use super::*;

const UID: &str = "mix-33";
const WEEK: i64 = 7 * 86_400;

/// Agents let in and let ask, with the invitation to a weekly meeting open (its third version),
/// and the series it has.
fn invited(name: &str) -> (MailApp, CalEvent) {
    invited_to(name, "RRULE:FREQ=WEEKLY;COUNT=6")
}

/// [`invited`], to the meeting with this line of its own.
fn invited_to(name: &str, line: &str) -> (MailApp, CalEvent) {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let key = a.session.list.iter().find(|m| m.subject == "Sound mix, version 3").map(|m| m.key.clone()).unwrap();
    let raw = format!(
        "From: Ana Lima <ana@soundlab.example>\r\nTo: riley@studio.example\r\nSubject: Mix\r\nMIME-Version: 1.0\r\n\
         Content-Type: text/calendar; method=REQUEST; charset=utf-8\r\n\r\n\
         BEGIN:VCALENDAR\r\nVERSION:2.0\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:{UID}\r\nSEQUENCE:3\r\nSUMMARY:Mix invited\r\n\
         DTSTART:20261201T090000Z\r\nDTEND:20261201T100000Z\r\n{line}\r\nORGANIZER:mailto:ana@soundlab.example\r\n\
         ATTENDEE:mailto:riley@studio.example\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n"
    );
    a.session.store.clone().unwrap().write_body(&key, raw.as_bytes()).unwrap();
    a.run("list.open", json!({"key": key.to_id()}));
    let series = a.session.invite().expect("the invitation").event;
    (a, series)
}

/// The occurrence of `series` in its `week`, an hour later and called `summary`.
fn moved(series: &CalEvent, week: i64, summary: &str) -> CalEvent {
    let at = series.start + week * WEEK;
    CalEvent { summary: summary.into(), recurrence_id: Some(at), start: at + 3600, end: at + 7200, rrule: None, ..series.clone() }
}

/// `account`'s calendar, with these events of the meeting alone.
fn keep(a: &mut MailApp, account: &str, events: &[CalEvent]) {
    keep_in(a, account, &[("", events)]);
}

/// `account`'s calendars, each with these events of the meeting alone.
fn keep_in(a: &mut MailApp, account: &str, calendars: &[(&str, &[CalEvent])]) {
    let kept = &mut a.session.pim.entry(account.into()).or_default().events;
    kept.retain(|e| e.event.uid != UID);
    for (calendar, events) in calendars {
        kept.extend(events.iter().map(|e| StoredEvent { calendar: calendar.to_string(), event: e.clone(), ..Default::default() }));
    }
}

/// How a question says an event: by its name and when it is.
fn named(a: &MailApp, e: &CalEvent) -> String {
    format!("“{}”, {}", e.summary, mailcraft_engine::model::dates::full_time(e.start, &a.session.clock))
}

/// `command` asked for and allowed: what the mail that goes out has is what the question named,
/// all of it and nothing else.
fn goes_as_asked(mut a: MailApp, command: &str, params: &serde_json::Value) -> Vec<CalEvent> {
    let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
    let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
    let about = asked(&a);
    a.agent_decide(ticket, true, false);
    let done = a.agent_decisions();
    assert!(matches!(done.as_slice(), [(_, Ok(_))]), "{command} {params}: {done:?}");
    let sent = a.session.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let mails = sent.messages.iter().filter_map(|m| Some((&m.subject, a.session.message_calendar(&m.key)?)));
    let mut went: Vec<_> = mails.filter(|(_, c)| c.method.as_deref() == Some("REQUEST") && c.events.iter().any(|e| e.uid == UID)).collect();
    assert_eq!(went.len(), 1, "{command} {params}");
    let (subject, went) = went.remove(0);
    let events = went.events;
    let alone = params.get("occurrence").is_some();
    // The mail is called as what goes is (one occurrence, as its series).
    assert!(alone || events.iter().any(|e| subject.contains(&e.summary)), "{command} {params}: {subject}");
    let lines: &[&str] = if alone { &["This occurrence: "] } else { &["Event: ", "Invitation: "] };
    let says: Vec<&String> = about.iter().filter(|l| lines.iter().any(|start| l.starts_with(start))).collect();
    for e in &events {
        assert!(says.iter().any(|l| l.contains(&named(&a, e))), "{command} {params}: {} in {about:?}", named(&a, e));
    }
    assert_eq!(says.len(), events.len(), "{command} {params}: {about:?}");
    events
}

/// Every way to pass the meeting on: by its invitation or by its uid, with `rest`.
fn ways(rest: &serde_json::Value) -> Vec<(&'static str, serde_json::Value)> {
    let mut out = Vec::new();
    for command in ["invite.forward", "invite.delegate"] {
        let mut params = rest.clone();
        params["to"] = json!("jane@studio.example");
        out.push((command, params.clone()));
        params["uid"] = json!(UID);
        out.push((command, params));
    }
    out
}

/// Another of the user's accounts, "other", first in their order.
fn another_account(a: &mut MailApp) {
    let mut other = a.session.accounts[0].clone();
    other.config.id = "other".into();
    other.config.email = "robin@studio.example".into();
    a.session.accounts.insert(0, other);
}

/// Found in the thirty-fourth review: with the account named, whether the invitation open is out
/// of date was told by the first account's copy as it was asked about, and by the named one's as
/// it ran: the calendar's version was named, and the invitation's went.
#[test]
fn a_meeting_two_accounts_have_is_named_as_it_goes() {
    for (theirs, ours, goes) in [(4, 2, "Mix invited"), (2, 4, "Mix kept"), (4, 4, "Mix kept"), (2, 2, "Mix invited")] {
        for (command, mut params) in ways(&json!({})) {
            for named in [true, false] {
                let (mut a, series) = invited("agents-passed-versions");
                another_account(&mut a);
                let kept = |sequence, summary: &str| CalEvent { sequence, summary: summary.into(), ..series.clone() };
                keep(&mut a, "other", &[kept(theirs, "Mix of another")]);
                keep(&mut a, "sample", &[kept(ours, "Mix kept")]);
                if named {
                    params["account"] = json!("sample");
                } else {
                    params.as_object_mut().unwrap().remove("account");
                }
                let went = goes_as_asked(a, command, &params);
                assert_eq!(went.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), [goes], "{command} {params} {theirs} {ours}");
            }
        }
    }
}

#[test]
fn an_occurrence_passed_on_is_named_as_it_goes() {
    let names = |events: Vec<CalEvent>| events.into_iter().map(|e| e.summary).collect::<Vec<_>>();
    let at = invited("agents-passed-at").1.start + WEEK;
    for (command, params) in ways(&json!({"occurrence": at})) {
        // Moved and renamed in the calendar.
        let (mut a, series) = invited("agents-passed-occurrence");
        keep(&mut a, "sample", &[series.clone(), moved(&series, 1, "Mix moved")]);
        assert_eq!(names(goes_as_asked(a, command, &params)), ["Mix moved"]);
        // Another of the user's accounts has the meeting too, first in their order.
        let (mut a, series) = invited("agents-passed-accounts");
        another_account(&mut a);
        keep(&mut a, "other", &[series.clone(), moved(&series, 1, "Mix of another")]);
        keep(&mut a, "sample", &[series.clone(), moved(&series, 1, "Mix moved")]);
        assert_eq!(names(goes_as_asked(a, command, &params)), ["Mix moved"]);
    }
}

#[test]
fn all_of_a_meeting_passed_on_is_named_as_it_goes() {
    for (command, params) in ways(&json!({})) {
        // Its changed occurrences go with it, and not its copy in another of the account's
        // calendars.
        let (mut a, series) = invited("agents-passed-series");
        let copied = [CalEvent { summary: "Mix copied".into(), ..series.clone() }, moved(&series, 1, "Mix copied")];
        let own = [series.clone(), moved(&series, 1, "Mix moved"), moved(&series, 2, "Mix late")];
        keep_in(&mut a, "sample", &[("Work", &own), ("Copies", &copied)]);
        let went = goes_as_asked(a, command, &params);
        assert_eq!((went.len(), went.iter().any(|e| e.summary == "Mix copied")), (3, false));
        // Two of the account's calendars have it, one an earlier version: the newer goes,
        // whichever is first (found in the thirty-fifth review), the invitation open or closed.
        for (first, second) in [(2, 3), (3, 2)] {
            for open in [true, false] {
                if !open && params.get("uid").is_none() {
                    continue;
                }
                let (mut a, series) = invited("agents-passed-newest");
                let copy = |sequence| {
                    let name = |what: &str| format!("Mix {what} {sequence}");
                    [CalEvent { sequence, summary: name("kept"), ..series.clone() }, CalEvent { sequence, ..moved(&series, 1, &name("moved")) }]
                };
                keep_in(&mut a, "sample", &[("One", &copy(first)), ("Two", &copy(second))]);
                if !open {
                    a.session.reading = None;
                }
                let went = goes_as_asked(a, command, &params);
                let names: Vec<_> = went.iter().map(|e| e.summary.as_str()).collect();
                assert_eq!(names, ["Mix kept 3", "Mix moved 3"], "{command} {params} {first} {second} {open}");
            }
        }
        // The calendar has one occurrence alone, of an earlier version or of the same one, and
        // the invitation is to the series.
        for sequence in [1, series.sequence] {
            let (mut a, series) = invited("agents-passed-alone");
            keep(&mut a, "sample", &[CalEvent { sequence, ..moved(&series, 1, "Mix alone") }]);
            let went = goes_as_asked(a, command, &params);
            assert_eq!(went.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), ["Mix invited"], "{sequence}");
        }
        // And with no invitation open, its occurrences go.
        if params.get("uid").is_some() {
            let (mut a, series) = invited("agents-passed-closed");
            a.session.reading = None;
            keep(&mut a, "sample", &[moved(&series, 1, "Mix alone"), moved(&series, 2, "Mix late")]);
            // A forward sends the first alone.
            assert_eq!(goes_as_asked(a, command, &params).len(), if command == "invite.forward" { 1 } else { 2 });
        }
        // The same, with a newer invitation to that occurrence open: delegated, the calendar's
        // goes.
        let (mut a, open) = invited_to("agents-passed-newer", "RECURRENCE-ID:20261201T090000Z");
        keep(&mut a, "sample", &[CalEvent { sequence: 1, summary: "Mix alone".into(), ..open }]);
        let went = goes_as_asked(a, command, &params);
        let name = if command == "invite.forward" { "Mix invited" } else { "Mix alone" };
        assert_eq!(went.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), [name]);
    }
}

/// A sync that changes an occurrence while the question waits makes it another question.
#[test]
fn an_occurrence_changed_while_asked_about_is_asked_about_again() {
    let (mut a, series) = invited("agents-passed-changed");
    let at = series.start + WEEK;
    let mut all = ways(&json!({}));
    all.extend(ways(&json!({"occurrence": at})));
    // It answers the meeting first, every occurrence of it.
    all.push(("invite.propose", json!({"start": "2026-12-01T10:00"})));
    for (command, params) in all {
        keep(&mut a, "sample", &[series.clone(), moved(&series, 1, "Mix moved")]);
        let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
        let AgentAnswer::Asking(ticket) = answer else { panic!("{command} {params}: {answer:?}") };
        keep(&mut a, "sample", &[series.clone(), moved(&series, 1, "Mix moved again")]);
        a.agent_decide(ticket, true, false);
        assert!(a.agent_decisions().is_empty(), "{command} {params}: not run");
        assert!(a.ui.agents.asks.first().is_some_and(|q| q.changed && q.ticket == ticket), "{command} {params}");
        let again = asked(&a);
        assert!(command == "invite.propose" || again.iter().any(|l| l.contains("“Mix moved again”")), "{command} {params}: {again:?}");
        a.agent_withdraw(ticket);
    }
}

/// Found in the thirty-sixth review: with two versions in the account's calendars, one
/// occurrence passed on was the first's, under the newer one's name, or refused when only the
/// newer has it; and it could be a colleague's, from a calendar of theirs.
#[test]
fn an_occurrence_passed_on_is_of_the_current_version() {
    let longer = invited_to("agents-passed-longer", "RRULE:FREQ=WEEKLY;COUNT=8").1.rrule;
    let start = invited("agents-passed-start").1.start;
    for (week, name) in [(1, "Mix moved 3"), (7, "Mix kept 3")] {
        for (command, params) in ways(&json!({"occurrence": start + week * WEEK})) {
            for newer_first in [true, false] {
                let (mut a, series) = invited("agents-passed-current");
                let copy = |sequence: u32| {
                    let rrule = if sequence == 2 { series.rrule.clone() } else { longer.clone() };
                    let kept = CalEvent { sequence, rrule, summary: format!("Mix kept {sequence}"), ..series.clone() };
                    [kept.clone(), moved(&kept, 1, &format!("Mix moved {sequence}"))]
                };
                let (old, new) = (copy(2), copy(3));
                let mut calendars: Vec<(&str, &[CalEvent])> = vec![("Old", &old), ("New", &new)];
                if newer_first {
                    calendars.reverse();
                }
                // A colleague's, newer still, before them.
                let theirs = copy(5);
                calendars.insert(0, ("Theirs", &theirs));
                keep_in(&mut a, "sample", &calendars);
                let info = mailcraft_engine::model::pim::CalendarInfo { id: "Theirs".into(), foreign: true, ..Default::default() };
                a.session.pim.get_mut("sample").unwrap().calendars.push(info);
                let went = goes_as_asked(a, command, &params);
                let went: Vec<_> = went.iter().map(|e| (e.summary.as_str(), e.sequence)).collect();
                assert_eq!(went, [(name, 3)], "{command} {params} {newer_first}");
            }
        }
    }
}

/// Found in the thirty-sixth review: the newer version of a meeting went with an occurrence
/// another calendar had changed from the one before. One changed since goes with it.
#[test]
fn versions_of_a_meeting_passed_on_dont_mix() {
    // The version the other calendar's occurrence is of, and whether the newer one's has it too.
    let cases = [
        (2, false, vec!["Mix kept"]),
        (3, false, vec!["Mix kept", "Mix changed"]),
        (4, false, vec!["Mix kept", "Mix changed"]),
        (3, true, vec!["Mix kept", "Mix own"]),
        (4, true, vec!["Mix kept", "Mix changed"]),
    ];
    for (changed, own, names) in cases {
        for (command, params) in ways(&json!({})) {
            for newer_first in [true, false] {
                let (mut a, series) = invited("agents-passed-mixed");
                let mut new = vec![CalEvent { summary: "Mix kept".into(), start: series.start + 3600, end: series.end + 3600, ..series.clone() }];
                new.extend(own.then(|| moved(&series, 1, "Mix own")));
                let before = CalEvent { sequence: 2, summary: "Mix before".into(), ..series.clone() };
                let old = [before, CalEvent { sequence: changed, ..moved(&series, 1, "Mix changed") }];
                let mut calendars: Vec<(&str, &[CalEvent])> = vec![("Old", &old), ("New", &new)];
                if newer_first {
                    calendars.reverse();
                }
                keep_in(&mut a, "sample", &calendars);
                let went = goes_as_asked(a, command, &params);
                assert_eq!(went.iter().map(|e| e.summary.as_str()).collect::<Vec<_>>(), names, "{command} {params} {changed} {newer_first}");
            }
        }
    }
}

/// Found in the thirty-seventh review: one calendar with the meeting twice had the newer
/// version named, and the older handed over and mailed.
#[test]
fn a_calendar_with_a_meeting_twice_passes_on_the_version_named() {
    let start = invited("agents-passed-start").1.start;
    let cases = [
        (json!({"occurrence": start + WEEK}), vec!["Mix moved 3"]),
        (json!({"occurrence": start + 2 * WEEK}), vec!["Mix kept 3"]),
        (json!({}), vec!["Mix kept 3", "Mix moved 3"]),
    ];
    for (rest, names) in cases {
        for (command, params) in ways(&rest) {
            for newer_first in [true, false] {
                let (mut a, series) = invited("agents-passed-twice");
                let copy = |sequence: u32| {
                    let kept = CalEvent { sequence, summary: format!("Mix kept {sequence}"), ..series.clone() };
                    [kept.clone(), moved(&kept, 1, &format!("Mix moved {sequence}"))]
                };
                let kept = if newer_first { [copy(3), copy(2)] } else { [copy(2), copy(3)] }.concat();
                keep(&mut a, "sample", &kept);
                let went = goes_as_asked(a, command, &params);
                let went: Vec<_> = went.iter().map(|e| (e.summary.as_str(), e.sequence)).collect();
                assert_eq!(went, names.iter().map(|n| (*n, 3)).collect::<Vec<_>>(), "{command} {params} {newer_first}");
            }
        }
    }
}

/// Found in the thirty-seventh review: an answer is the calendar's current copy's, by its
/// uid or to an invitation a guest passed on and altered: that one's named, and its organizer.
#[test]
fn an_answer_is_named_as_its_given() {
    let start = invited("agents-answered-start").1.start;
    let cases = [
        ("event.respond", json!({"uid": UID}), "Event: “Mix kept 3”"),
        ("event.respond", json!({"uid": UID, "occurrence": start + WEEK}), "This occurrence: “Mix moved 3”"),
        ("invite.respond", json!({}), "Invitation: “Mix kept 3”"),
    ];
    for (command, mut params, says) in cases {
        for newer_first in [true, false] {
            let (mut a, series) = invited("agents-answered");
            let copy = |sequence: u32| {
                let mut kept = CalEvent { sequence, summary: format!("Mix kept {sequence}"), ..series.clone() };
                // Ana, whose invitation is open, is a guest here: another organizes each.
                kept.attendees.extend(kept.organizer.clone());
                if let Some(o) = kept.organizer.as_mut() {
                    o.email = format!("organizer{sequence}@studio.example");
                }
                [kept.clone(), moved(&kept, 1, &format!("Mix moved {sequence}"))]
            };
            let (old, new) = (copy(2), copy(3));
            let mut calendars: Vec<(&str, &[CalEvent])> = vec![("Old", &old), ("New", &new)];
            if newer_first {
                calendars.reverse();
            }
            keep_in(&mut a, "sample", &calendars);
            params["answer"] = json!("accepted");
            let answer = a.agent_request("engine.execute", &json!({"command": command, "params": params}));
            let AgentAnswer::Asking(ticket) = answer else { panic!("{command}: {answer:?}") };
            let about = asked(&a);
            assert!(about.iter().any(|l| l.starts_with(says)), "{command} {newer_first}: {about:?}");
            assert!(
                about.iter().any(|l| l.contains("told by mail") && l.contains("organizer3@studio.example")),
                "{command} {newer_first}: {about:?}"
            );
            a.agent_decide(ticket, true, false);
            assert!(matches!(a.agent_decisions().as_slice(), [(_, Ok(_))]), "{command}");
            let sent = a.session.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
            let to: Vec<_> = sent
                .messages
                .iter()
                .filter(|m| a.session.message_calendar(&m.key).is_some_and(|c| c.method.as_deref() == Some("REPLY") && c.events[0].uid == UID))
                .flat_map(|m| m.to.iter().map(|t| t.email.clone()))
                .collect();
            assert_eq!(to, ["organizer3@studio.example"], "{command} {newer_first}");
        }
    }
}
