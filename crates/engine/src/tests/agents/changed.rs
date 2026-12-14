//! What an AI agent changes or lets go of that the user set up or keeps, asked about
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-sixth review).

use mailcraft_model::ical::{Attendee, CalEvent};
use mailcraft_model::pim::{CalendarInfo, LOCAL, StoredEvent};

use super::*;

fn asks(s: &Session, id: &str, params: Value) -> bool {
    s.registry().get(id).is_some_and(|c| c.agents_ask(s, &params))
}

fn made(s: &mut Session, command: &str, v: Value) -> String {
    s.run(command, &v).unwrap()["uid"].as_str().unwrap().to_string()
}

/// Events moved from this computer to the server's calendar ran unasked, and Exchange's server
/// mails a meeting's guests its invitation: asked about, its meetings with guests found, with no
/// guest of the user's own addresses counted.
#[test]
fn moving_a_meeting_to_the_server_is_asked_about() {
    let mut s = Session::open(Some(temp("agents-move-local")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "riley@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let own = "https://dav.example.org/cal/riley/";
    let person = |email: &str| Attendee { email: email.into(), ..Default::default() };
    let event = |uid: &str, attendees: Vec<Attendee>| StoredEvent {
        calendar: LOCAL.into(),
        event: CalEvent { uid: uid.into(), summary: uid.into(), start: NOW + 3600, end: NOW + 7200, attendees, ..Default::default() },
        ..Default::default()
    };
    let p = s.pim_mut(&id);
    p.calendars.push(CalendarInfo { id: own.into(), name: "Work".into(), ..Default::default() });
    p.events.push(event("Dentist", vec![person("Riley@studio.example")]));
    let params = json!({"account": id, "calendar": "Work"});
    assert!(s.local_move_meetings(&s.local_move(Some(&id), Some("Work")).unwrap()).is_empty(), "no one but the user");
    s.pim_mut(&id).events.push(event("Review", vec![person("riley@studio.example"), person("ana@example.org")]));
    assert!(asks(&s, "calendar.moveLocal", params.clone()));
    let m = s.local_move(Some(&id), Some("Work")).unwrap();
    assert_eq!((m.calendar.name.as_str(), m.uids.len()), ("Work", 2));
    assert_eq!(s.local_move_meetings(&m), [("Review".to_string(), NOW + 3600, vec!["ana@example.org".to_string()])]);
    // One the server has already stays: nothing is mailed of it.
    let mut there = event("Review", Vec::new());
    there.calendar = own.into();
    s.pim_mut(&id).events.push(there);
    assert!(s.local_move_meetings(&s.local_move(Some(&id), Some("Work")).unwrap()).is_empty(), "it stays here");
    let r = s.run("calendar.moveLocal", &params).unwrap();
    assert_eq!((r["moved"].as_u64(), r["kept"].as_u64()), (Some(1), Some(1)), "as it was said");
}

/// An import started again deletes what's in the account: asked about whichever file it reads.
#[test]
fn an_import_started_again_is_asked_about() {
    let s = sample_session("agents-restart-import");
    assert!(asks(&s, "account.restartImport", json!({"account": "sample"})), "the file it came from");
    assert!(asks(&s, "account.restartImport", json!({"account": "sample", "path": "C:/Mail/Old.pst"})));
}

/// Every field of an event, a task or a contact replaced or cleared asks, not its text alone:
/// a series made one event, a task's repeat, a contact's picture, web pages and the rest kept
/// as its file wrote them.
#[test]
fn any_field_replaced_or_cleared_is_asked_about() {
    let mut s = sample_session("agents-any-field");
    let series = made(
        &mut s,
        "event.create",
        json!({"summary": "Stand-up", "start": "2026-10-21T09:00", "end": "2026-10-21T09:30", "repeat": "weekly", "reminder": 15, "categories": "Work"}),
    );
    let task = made(
        &mut s,
        "task.create",
        json!({"title": "Water plants", "start": "2026-10-20", "due": "2026-10-21", "repeat": "weekly", "priority": "high"}),
    );
    let picture = "data:image/png;base64,iVBORw0KGgo=";
    let card = json!({"account": "sample", "name": "Ana Silva", "photo": picture, "webPages": "https://ana.example", "ims": "xmpp:ana@chat.example",
        "nickname": "An", "anniversary": "2010-05-06", "profession": "Cook", "categories": "Friends", "birthday": "1990-01-02"});
    let card = made(&mut s, "contact.create", card);
    for (command, uid, change) in [
        ("event.update", &series, json!({"repeat": "none"})),
        ("event.update", &series, json!({"start": "2026-10-21T10:00"})),
        ("event.update", &series, json!({"end": "2026-10-21T11:00"})),
        ("event.update", &series, json!({"reminder": "none"})),
        ("event.update", &series, json!({"categories": ""})),
        ("task.update", &task, json!({"repeat": "none"})),
        ("task.update", &task, json!({"start": ""})),
        ("task.update", &task, json!({"due": "2026-11-21"})),
        ("task.update", &task, json!({"priority": "low"})),
        ("contact.update", &card, json!({"photo": ""})),
        ("contact.update", &card, json!({"webPages": ""})),
        ("contact.update", &card, json!({"ims": ""})),
        ("contact.update", &card, json!({"nickname": ""})),
        ("contact.update", &card, json!({"anniversary": ""})),
        ("contact.update", &card, json!({"profession": "Baker"})),
        ("contact.update", &card, json!({"categories": ""})),
        ("contact.update", &card, json!({"birthday": ""})),
    ] {
        let mut params = change.clone();
        params["uid"] = json!(uid);
        assert!(asks(&s, command, params), "{command} {change}");
    }
    // As it is, or what's empty filled in: not.
    for (command, uid, change) in [
        ("event.update", &series, json!({"repeat": "weekly", "reminder": 15, "categories": "Work", "start": "2026-10-21T09:00"})),
        ("event.update", &series, json!({"location": "Room 2"})),
        ("task.update", &task, json!({"notes": "The balcony too", "reminder": "2026-10-21T09:00"})),
        ("contact.update", &card, json!({"nickname": "An", "note": "Met at the fair", "org": "Studio"})),
    ] {
        let mut params = change.clone();
        params["uid"] = json!(uid);
        let said = s.text_replaced(command, &params);
        assert!(said.is_empty(), "{command} {change}: {said:?}");
    }
    let said = s.text_replaced("event.update", &json!({"uid": series, "repeat": "none", "reminder": 30}));
    let said: Vec<_> = said.iter().map(|r| (r.field.as_str(), r.was.as_str(), r.now.as_str())).collect();
    assert_eq!(said, [("VALARM", "15", "30"), ("rrule", "FREQ=WEEKLY", "")]);
}

/// Someone's calendar, or one subscribed to, open in an account kept from agents was closed,
/// dropped or read again by theirs; those deleted with no Undo, and a calendar group, ask.
#[test]
fn calendars_of_a_kept_account_are_out_of_an_agents_reach() {
    let (mut s, zoe) = super::sample_kept_from_agents("agents-kept-calendars");
    s.pim_mut("sample").shared.push("ana@example.org".into());
    let kept = s.run("calendar.subscribe", &json!({"account": "sample", "url": "https://kept.example/a.ics"})).unwrap()["calendar"].clone();
    let seen = s.run("calendar.subscribe", &json!({"account": zoe, "url": "https://seen.example/b.ics"})).unwrap()["calendar"].clone();
    s.take_jobs();
    assert!(s.run_for_agent("calendar.closeShared", &json!({"email": "ana@example.org"})).is_err());
    for named in [kept.clone(), json!("https://kept.example/a.ics")] {
        assert!(s.run_for_agent("calendar.unsubscribe", &json!({"calendar": named})).is_err(), "{named}");
        assert!(s.as_agent().subscribed_calendar(named.as_str().unwrap()).is_none(), "nor is it named in a question");
    }
    assert!(s.run_for_agent("calendar.refreshSubscribed", &json!({"calendar": kept})).is_err());
    s.clock.now += 60;
    assert_eq!(s.run_for_agent("calendar.refreshSubscribed", &json!({})).unwrap()["refreshing"], 1, "the one it sees");
    let read: Vec<String> =
        s.take_jobs().into_iter().filter_map(|j| if let Job::FetchCalendar { account, .. } = j { Some(account) } else { None }).collect();
    assert_eq!(read, [zoe.as_str()]);
    assert_eq!((s.pim["sample"].shared.len(), s.pim["sample"].subscribed.len()), (1, 1), "left as they were");
    for (id, params) in [
        ("calendar.closeShared", json!({"email": "ana@example.org"})),
        ("calendar.unsubscribe", json!({"calendar": seen})),
        ("calendar.groupDelete", json!({"name": "Team"})),
    ] {
        assert!(asks(&s, id, params), "{id}");
    }
    s.run_for_agent("calendar.unsubscribe", &json!({"calendar": seen})).unwrap();
    s.run("calendar.unsubscribe", &json!({"calendar": kept})).unwrap();
    s.run("calendar.closeShared", &json!({"email": "ana@example.org"})).unwrap();
}

/// Whom the user's own message goes to written again (everyone put in Bcc, a group put in as
/// its people, names as addresses) asks, and what it would be is what it then is; in the
/// agent's own message, only checking its names does: they're asked of every organisation's
/// directory (found in the twenty-seventh review).
#[test]
fn writing_again_whom_the_users_message_goes_to_is_asked_about() {
    let mut s = sample_session("agents-recipients");
    let p = json!({"email": "riley@contoso.example", "password": "pw", "username": "CONTOSO\\riley", "ews": "mail.contoso.example"});
    let account = s.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string();
    let people = vec![mailcraft_model::pim::GroupMember { name: "Bo Ek".into(), email: "bo@contoso.example".into(), group: false, person: true }];
    let all = [
        ("compose.hideRecipients", json!({})),
        ("compose.expandGroup", json!({"field": "cc", "address": "all@contoso.example"})),
        ("compose.checkNames", json!({})),
    ];
    for (id, params) in &all {
        s.run("mail.new", &json!({"account": account})).unwrap();
        s.run("compose.update", &json!({"to": "zoe; ops@studio.example", "cc": "all@contoso.example; ana@example.org"})).unwrap();
        s.tick();
        s.apply(Event::GroupsExpanded { account: account.clone(), groups: vec![("all@contoso.example".into(), Some(people.clone()))], error: None });
        assert!(asks(&s, id, params.clone()), "{id}");
        // Zoe, a name a directory is asked about first, then known.
        s.ready_names();
        let field = |s: &Session| s.compose.as_ref().map(|c| [c.to.clone(), c.cc.clone(), c.bcc.clone()]).unwrap();
        let before = field(&s);
        let said = s.recipients_after(id, params).unwrap();
        s.run(id, params).unwrap();
        assert_eq!(field(&s), said, "{id}: as it was said");
        assert!(field(&s) != before, "{id}");
        s.run("compose.discard", &json!({})).unwrap();
        s.run_for_agent("mail.new", &json!({"account": account})).unwrap();
        assert_eq!(asks(&s, id, params.clone()), *id == "compose.checkNames", "{id}: the agent's own");
        s.run("compose.discard", &json!({})).unwrap();
    }
}

/// A Quick Step that forwards, renamed or given other actions, and any whose actions change,
/// was edited unasked; asked about however it's edited.
#[test]
fn a_quick_step_changed_is_asked_about() {
    let mut s = sample_session("agents-quick-edit");
    s.run("quickStep.create", &json!({"name": "Pass on", "actions": [{"do": "markRead"}], "forward": {"to": "ana@example.org"}})).unwrap();
    s.run("quickStep.create", &json!({"name": "Tidy", "actions": [{"do": "markRead"}]})).unwrap();
    for params in [
        json!({"name": "Pass on", "newName": "Archive it"}),
        json!({"name": "Pass on", "actions": [{"do": "flag"}]}),
        json!({"name": "Pass on", "forward": null}),
        json!({"name": "Tidy", "actions": [{"do": "flag"}]}),
        json!({"name": "Tidy", "forward": {"to": "ana@example.org"}}),
    ] {
        assert!(asks(&s, "quickStep.edit", params.clone()), "{params}");
        assert!(s.quick_step_edited(&params).is_some_and(|(was, now)| was != now), "{params}");
    }
    for params in
        [json!({"name": "Tidy", "newName": "Tidy up"}), json!({"name": "Tidy", "actions": [{"do": "markRead"}]}), json!({"name": "Pass on"})]
    {
        assert!(asks(&s, "quickStep.edit", params.clone()), "{params}");
    }
}
