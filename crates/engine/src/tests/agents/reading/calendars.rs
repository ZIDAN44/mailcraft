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
