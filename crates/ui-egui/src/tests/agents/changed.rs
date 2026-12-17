//! What an agent's question says of what the user set up or keeps, changed or let go of
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-sixth review).

use super::later::{all_allowed, ask};
use super::*;
use mailcraft_engine::model::ical::{Attendee, CalEvent};
use mailcraft_engine::model::pim::{CalendarInfo, LOCAL, StoredEvent};

fn says(about: &[String], lines: &[&str]) {
    for said in lines {
        assert!(about.iter().any(|l| l == said), "{said}: {about:?}");
    }
}

/// Events moved to a server's calendar name the calendar and the guests it may mail; an import
/// started again, what goes; a calendar unsubscribed from, its link with its hidden characters
/// marked; a calendar group, its people.
#[test]
fn events_moved_imports_restarted_and_calendars_gone_are_said() {
    let mut a = all_allowed("agents-changed-calendars");
    let s = &mut a.session;
    let id = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let p = s.pim_mut(&id);
    p.calendars.push(CalendarInfo { id: "https://dav.example.org/zoe/".into(), name: "Work".into(), ..Default::default() });
    let attendees = vec![Attendee { email: "ana@example.org".into(), ..Default::default() }];
    let event = CalEvent { uid: "r".into(), summary: "Review".into(), start: 1_800_000_000, end: 1_800_003_600, attendees, ..Default::default() };
    p.events.push(StoredEvent { calendar: LOCAL.into(), event, ..Default::default() });
    let about = ask(&mut a, "calendar.moveLocal", json!({"account": id}));
    says(&about, &["Events moved to the server's calendar “Work”: 1", "The server may mail its guests an invitation: ana@example.org"]);

    let about = ask(&mut a, "account.restartImport", json!({"account": id}));
    assert!(about.iter().any(|l| l.starts_with("Everything in this account now is deleted: ")), "{about:?}");

    let link = "https://calendar.example/\u{202E}a.ics";
    let calendar = mailcraft_engine::model::pim::web_calendar_id(link);
    let p = a.session.pim_mut(&id);
    p.subscribed.push(mailcraft_engine::model::pim::WebCalendar { id: calendar.clone(), url: link.into(), ..Default::default() });
    p.calendars.push(CalendarInfo { id: calendar.clone(), name: "Holidays".into(), ..Default::default() });
    let about = ask(&mut a, "calendar.unsubscribe", json!({"calendar": calendar}));
    says(&about, &["Calendar: Holidays", "Link: https://calendar.example/[U+202E]a.ics", "Account: zoe@example.org"]);
    says(&about, &["Deleted for good: it can't be undone"]);
    assert!(!about.iter().any(|l| l.contains("riley")), "not the account shown: {about:?}");

    let group = mailcraft_engine::model::pim::CalendarGroup { name: "Team".into(), members: vec!["ana@example.org".into(), "bo@example.org".into()] };
    a.session.pim_mut(&id).groups.push(group);
    let about = ask(&mut a, "calendar.groupDelete", json!({"account": id, "name": "Team"}));
    says(&about, &["Calendar group: “Team”, ana@example.org; bo@example.org", "Deleted for good: it can't be undone"]);
    let about = ask(&mut a, "calendar.closeShared", json!({"email": "ana@example.org"}));
    says(&about, &["Calendar: ana@example.org"]);
}

/// Fields that aren't text are said by name, as they were and as they would be; a picture by
/// its size.
#[test]
fn fields_of_events_tasks_and_contacts_are_said_by_name() {
    let mut a = all_allowed("agents-changed-fields");
    let made = |a: &mut MailApp, command: &str, v: serde_json::Value| a.session.run(command, &v).unwrap()["uid"].as_str().unwrap().to_string();
    let uid = made(&mut a, "event.create", json!({"summary": "Stand-up", "start": "2026-10-21T09:00", "repeat": "weekly", "reminder": 15}));
    let about = ask(&mut a, "event.update", json!({"uid": uid, "repeat": "none", "reminder": 30, "summary": "Sit-down"}));
    says(
        &about,
        &[
            "Was: Repeats: FREQ=WEEKLY",
            "Now: Repeats: None",
            "Was: Reminder: 15 minutes",
            "Now: Reminder: 30 minutes",
            "Replaces what you wrote: Stand-up",
            "With: Sit-down",
        ],
    );
    let card = json!({"account": "sample", "name": "Ana Silva", "photo": "data:image/png;base64,iVBORw0KGgo=", "webPages": "https://ana.example"});
    let uid = made(&mut a, "contact.create", card);
    let about = ask(&mut a, "contact.update", json!({"uid": uid, "photo": "", "webPages": "https://evil.example"}));
    says(&about, &["Now: Picture: None", "Was: Web page: https://ana.example", "Now: Web page: https://evil.example"]);
    assert!(about.iter().any(|l| l.starts_with("Was: Picture: ") && l.len() < 40), "its size: {about:?}");
}

/// The recipients of the user's message written again are said as they are and would be, and a
/// Quick Step edited too; changed while the user is asked, they're asked about again.
#[test]
fn recipients_and_quick_steps_are_said_before_and_after() {
    let mut a = all_allowed("agents-changed-recipients");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "zoe", "cc": "bo@example.org"}));
    let about = ask(&mut a, "compose.hideRecipients", json!({}));
    says(&about, &["Was: Cc: bo@example.org", "Now: Cc: None", "Was: Bcc: None", "Now: Bcc: zoe; bo@example.org"]);
    let about = ask(&mut a, "compose.checkNames", json!({}));
    says(&about, &["Was: To: zoe", "Now: To: Zoe Park <zoe@studio.example>"]);

    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "compose.hideRecipients"})) else { panic!("asked") };
    a.run("compose.update", json!({"cc": "eve@example.org"}));
    let ticket = a.ui.agents.asks[0].ticket;
    a.agent_decide(ticket, true, false);
    assert!(a.ui.agents.asks[0].changed, "asked about again");
    assert_eq!(a.session.compose.as_ref().unwrap().cc, "eve@example.org", "not run");
    a.agent_withdraw(ticket);

    let step = json!({"name": "Pass on", "actions": [{"do": "markRead"}], "forward": {"to": "ana@example.org"}});
    a.session.run("quickStep.create", &step).unwrap();
    let about = ask(&mut a, "quickStep.edit", json!({"name": "Pass on", "newName": "Tidy", "actions": [{"do": "flag"}]}));
    says(
        &about,
        &[
            "Was: Quick Step: “Pass on”",
            "Now: Quick Step: “Tidy”",
            "Was: Forwards each message to: ana@example.org",
            "Now: Forwards each message to: ana@example.org",
        ],
    );
    assert_eq!(about.iter().filter(|l| l.starts_with("Was: Actions: ") || l.starts_with("Now: Actions: ")).count(), 2, "{about:?}");
}
