//! Distribution groups over Exchange Web Services (issues #320, #321), against grommunio in
//! Docker (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//! MAILCRAFT_REAL_EWS_GROUP="all@gro.test bob@gro.test carol@gro.test dan@gro.test" \
//!   cargo test -p mailcraft-cli --test real_calendar real_ews_group -- --ignored --nocapture --test-threads 1
//! ```
//!
//! `MAILCRAFT_REAL_EWS_GROUP`: a group's address, then everyone in it once the groups inside it
//! are counted in. On grommunio, with users `ann`, `bob`, `carol` and `dan` at `gro.test`:
//! `grommunio-admin mlist create -r bob@gro.test -r carol@gro.test post@gro.test`, and
//! `grommunio-admin mlist create -r dan@gro.test -r post@gro.test -r bob@gro.test all@gro.test`
//! (a group inside a group, and Bob in both).

use mailcraft_engine::model::Event;
use mailcraft_engine::model::pim::shared_calendar_id;
use serde_json::json;

use super::servers::App;

/// The server, the account's user and password, the group and everyone in it.
fn given() -> Option<(String, String, String, String, Vec<String>)> {
    let (Ok(v), Ok(g)) = (std::env::var("MAILCRAFT_REAL_EWS"), std::env::var("MAILCRAFT_REAL_EWS_GROUP")) else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_GROUP isn't set: skipped");
        return None;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    let mut g = g.split_whitespace().map(str::to_ascii_lowercase);
    let group = g.next().expect("MAILCRAFT_REAL_EWS_GROUP: the group's address first");
    let mut people: Vec<String> = g.collect();
    people.sort();
    Some((url.to_string(), user.to_string(), password.to_string(), group, people))
}

/// Issue #320: a group opened as a colleague's calendar opens its people's calendars instead, in
/// a calendar group named after it; the group's own address is no calendar, and nothing's said
/// to have been refused.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_group_opened_as_a_calendar() {
    let Some((url, user, password, group, people)) = given() else { return };
    let mut app = App::open("ews-group-calendar", &password);
    let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    app.sync_dav(&id);
    app.s.run("calendar.openShared", &json!({"email": group, "account": id})).unwrap();
    let ids: Vec<String> = people.iter().filter(|e| !e.eq_ignore_ascii_case(&user)).map(|e| shared_calendar_id(e)).collect();
    app.pump(90, "the group's people's calendars", |s, e| {
        matches!(e, Event::DavSynced { .. }) && ids.iter().all(|c| s.pim[&id].calendars.iter().any(|x| &x.id == c))
    });
    let p = &app.s.pim[&id];
    let mut shared = p.shared.clone();
    shared.sort();
    eprintln!("open: {shared:?}; groups: {:?}", p.groups.iter().map(|g| (&g.name, &g.members)).collect::<Vec<_>>());
    assert!(!shared.contains(&group), "the group's own address isn't open");
    assert!(!p.calendars.iter().any(|c| c.id == shared_calendar_id(&group)), "nor listed");
    let in_group = p.groups.iter().find(|g| g.members.len() == ids.len()).expect("a calendar group of its people");
    let mut members = in_group.members.clone();
    members.sort();
    let mut expected: Vec<String> = people.iter().filter(|e| !e.eq_ignore_ascii_case(&user)).cloned().collect();
    expected.sort();
    assert_eq!(members, expected);
    let name = in_group.name.clone();
    let _ = app.s.run("calendar.groupDelete", &json!({"name": name, "account": id}));
}

/// Issue #321: a group in a message's To is known as one, and Expand puts its people in its
/// place (one level: a group inside it stays a group, expanded in turn).
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_group_expanded_in_to() {
    let Some((url, user, password, group, people)) = given() else { return };
    let mut app = App::open("ews-group-to", &password);
    let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    app.sync_dav(&id);
    app.s.run("mail.new", &json!({"account": id})).unwrap();
    app.s.run("compose.update", &json!({"to": format!("{group}; ")})).unwrap();
    app.s.tick();
    app.pump(60, "who's in the group", |s, e| matches!(e, Event::GroupsExpanded { .. }) && s.recipient_group(&group).is_some());
    let mut to: Vec<String> = Vec::new();
    // Each group in To expanded until none is left.
    for _ in 0..10 {
        let text = app.s.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default();
        let entries = mailcraft_engine::model::addr::parse_valid(&text);
        to = entries.iter().map(|a| a.email.to_ascii_lowercase()).collect();
        let Some(g) = to.iter().find(|e| app.s.recipient_group(e).is_some()).cloned() else { break };
        app.s.run("compose.expandGroup", &json!({"field": "to", "address": g})).unwrap();
        app.s.tick();
        let text = app.s.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default();
        eprintln!("expanded {g}: {text}");
        // Groups inside it are asked about in turn.
        let inner: Vec<String> = mailcraft_engine::model::addr::parse_valid(&text).iter().map(|a| a.email.to_ascii_lowercase()).collect();
        if inner.iter().any(|e| app.s.recipient_group(e).is_none() && !people.contains(e)) {
            app.pump(60, "the groups inside it", |s, e| {
                matches!(e, Event::GroupsExpanded { .. }) && inner.iter().all(|x| people.contains(x) || s.recipient_group(x).is_some())
            });
        }
    }
    to.sort();
    to.dedup();
    assert_eq!(to, people, "everyone in it, once each");
}
