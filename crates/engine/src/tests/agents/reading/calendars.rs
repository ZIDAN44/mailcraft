//! `list_events`: the events of every calendar listed, whatever the Calendar window shows of them.

use mailcraft_model::pim::free_busy::{Busy, FreeBusyAnswer};
use mailcraft_model::pim::{CalendarInfo, shared_calendar_id};

use super::*;

const ANA: &str = "ana@contoso.example";

/// The events an agent is given the week from `NOW`: title and calendar id, in the order given.
fn listed(s: &mut Session) -> Vec<(String, String)> {
    let day = |t: i64| {
        let (y, m, d) = mailcraft_model::dates::civil_from_days(s.clock.local_day(t));
        format!("{y:04}-{m:02}-{d:02}")
    };
    let week = json!({"from": day(NOW), "to": day(NOW + 6 * 86_400)});
    let events = s.agent_read("list_events", &week).unwrap();
    assert_eq!(events["total"], json!(events["events"].as_array().unwrap().len()), "counted, ticked or not");
    let text = |v: &serde_json::Value| v.as_str().unwrap().to_string();
    events["events"].as_array().unwrap().iter().map(|e| (text(&e["title"]), text(&e["calendarId"]))).collect()
}

/// Found with the same fault in `list_tasks`: a calendar unticked in the window, to have it out of
/// sight a while, was left out for an agent too, which took its days to be free. One left out of
/// the list (**Choose calendars…**) still is, and the window goes by its ticks as before.
#[test]
fn an_agent_gets_the_events_of_calendars_ticked_or_not() {
    let mut s = sample_session("agents-calendars-ticked");
    // A colleague's, shared for its times alone, beside the sample's own.
    let ana = shared_calendar_id(ANA);
    s.pim_mut("sample").calendars.push(CalendarInfo { id: ana.clone(), name: ANA.into(), read_only: true, free_busy: true, ..Default::default() });
    let busy = vec![Busy { start: NOW + 86_400, end: NOW + 90_000, subject: "Ana's review".into(), ..Default::default() }];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, error: None, work: None }];
    s.apply(Event::FreeBusy { account: "sample".into(), from: NOW - 86_400, to: NOW + 7 * 86_400, answers });

    let calendars: Vec<String> = s.pim["sample"].calendars.iter().map(|c| c.id.clone()).collect();
    let whole = listed(&mut s);
    assert!(calendars.len() > 2 && calendars.iter().all(|c| whole.iter().any(|(_, of)| of == c)), "{calendars:?} {whole:?}");

    let in_window = |s: &Session, c: &str| s.agenda(NOW - 86_400, NOW + 7 * 86_400).iter().any(|i| !i.task && i.calendar == c);
    for c in &calendars {
        assert!(in_window(&s, c), "{c}");
        s.run("calendar.show", &json!({"account": "sample", "calendar": c, "shown": false})).unwrap();
        assert!(!in_window(&s, c), "unticked, out of the window: {c}");
        assert_eq!(listed(&mut s), whole, "{c} unticked");
    }

    // Left out of the calendars listed: not an agent's either.
    s.run("calendar.list", &json!({"account": "sample", "calendar": ana, "listed": false})).unwrap();
    let without: Vec<_> = whole.iter().filter(|(_, c)| *c != ana).cloned().collect();
    assert_eq!(listed(&mut s), without);
}

/// A colleague's calendar shared for its times alone has them for the weeks Calendar showed: the
/// days outside them looked free. What's known is said, and why there's none.
#[test]
fn an_agent_is_told_whose_times_arent_known() {
    let mut s = sample_session("agents-times-unknown");
    let ask = |s: &mut Session, from: &str, to: &str| s.agent_read("list_events", &json!({"from": from, "to": to})).unwrap()["timesNotKnown"].clone();
    let (monday, friday) = ("2026-10-12", "2026-10-16");
    assert!(ask(&mut s, monday, friday).is_null(), "no such calendar");
    let ana = shared_calendar_id(ANA);
    s.pim_mut("sample").calendars.push(CalendarInfo { id: ana.clone(), name: "Ana".into(), read_only: true, free_busy: true, ..Default::default() });
    // Never asked for.
    let whose = json!({"account": "sample", "calendar": "Ana", "calendarId": ana, "person": ANA});
    assert_eq!(ask(&mut s, monday, friday), json!([whose]));

    let (from, to) = (NOW - 7 * 86_400, NOW + 14 * 86_400);
    let answer = |error: Option<&str>| Event::FreeBusy {
        account: "sample".into(),
        from,
        to,
        answers: vec![FreeBusyAnswer { email: ANA.into(), busy: Vec::new(), error: error.map(Into::into), work: None }],
    };
    s.apply(answer(None));
    assert!(ask(&mut s, monday, friday).is_null(), "all known");
    let known = ask(&mut s, "2026-11-09", "2026-11-13");
    assert_eq!(known[0]["known"], json!({"from": from, "to": to, "asOf": NOW}), "{known}");
    // As they were hours ago: said to be.
    s.set_clock(NOW + 3 * 3600, 0);
    assert_eq!(ask(&mut s, monday, friday)[0]["known"]["asOf"], json!(NOW));
    s.apply(answer(Some("not shared")));
    let failed = ask(&mut s, monday, friday);
    assert!(failed[0]["why"] == "not shared" && failed[0].get("known").is_none(), "{failed}");

    // Not of a calendar not listed, nor of an account kept from agents.
    s.run("calendar.list", &json!({"account": "sample", "calendar": ana, "listed": false})).unwrap();
    assert!(ask(&mut s, monday, friday).is_null());
    s.run("calendar.list", &json!({"account": "sample", "calendar": ana, "listed": true})).unwrap();
    s.prefs.agents_hidden = vec!["sample".into()];
    assert!(ask(&mut s, monday, friday).is_null());
}
