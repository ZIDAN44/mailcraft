//! Distribution groups (issues #320, #321) against the fake EWS server: who's in one, groups
//! inside groups, and a group opened as someone's calendar.

use mailcraft_model::pim::{Pim, shared_calendar_id};

use super::*;

/// Post production (Bob and Carol), and Everyone (Dan, Bob again, and Post production inside
/// it); Loop and Round have each other inside them.
fn organisation() -> Data {
    let mut d = Data::default();
    d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    for (n, a) in [
        ("Bob Stone", "bob@contoso.example"),
        ("Carol Reyes", "carol@contoso.example"),
        ("Dan Ito", "dan@contoso.example"),
        ("Post production", "post@contoso.example"),
        ("Everyone", "all@contoso.example"),
    ] {
        d.directory.push((n.into(), a.into()));
    }
    let group = |a: &str, m: &[&str]| (a.to_string(), m.iter().map(|x| x.to_string()).collect::<Vec<_>>());
    d.groups.push(group("post@contoso.example", &["bob@contoso.example", "carol@contoso.example"]));
    d.groups.push(group("all@contoso.example", &["dan@contoso.example", "post@contoso.example", "bob@contoso.example"]));
    d.groups.push(group("loop@contoso.example", &["round@contoso.example", "dan@contoso.example"]));
    d.groups.push(group("round@contoso.example", &["loop@contoso.example"]));
    d
}

fn client(server: &Server) -> crate::ews::Client {
    crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap()
}

/// A group's people, a group inside it marked as one; a person's address is no group's.
#[test]
fn a_groups_people_are_listed() {
    let server = serve(organisation());
    let c = client(&server);
    let all = c.group_members("all@contoso.example").unwrap().expect("a group");
    let listed: Vec<(&str, &str, bool)> = all.iter().map(|m| (m.name.as_str(), m.email.as_str(), m.group)).collect();
    assert_eq!(
        listed,
        [("Dan Ito", "dan@contoso.example", false), ("Post production", "post@contoso.example", true), ("Bob Stone", "bob@contoso.example", false)]
    );
    assert_eq!(c.group_members("bob@contoso.example").unwrap(), None);
    assert_eq!(c.group_members("not an address").unwrap(), None);
}

/// Issue #320: a group opened as someone's calendar ("No mailbox with such guid" on Exchange) is
/// said to be one, with everyone in it (the group inside it counted in, Bob once; groups inside
/// each other gone round once), and no calendar of its own, nor an error.
#[test]
fn a_group_opened_as_a_calendar_is_found_with_its_people() {
    let server = serve(organisation());
    let c = client(&server);
    let pim = Pim { shared: vec!["all@contoso.example".into(), "loop@contoso.example".into(), "bob@contoso.example".into()], ..Default::default() };
    let people = ["all@contoso.example".to_string(), "loop@contoso.example".into()];
    let sync = crate::ews_pim::read_people(&c, &pim, &people, 1_792_000_000);
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let calendars = sync.calendars.unwrap_or_default();
    assert!(!calendars.iter().any(|x| x.id == shared_calendar_id("all@contoso.example") || x.id == shared_calendar_id("loop@contoso.example")));
    let found: Vec<(&str, &str, Vec<&str>)> =
        sync.groups.iter().map(|g| (g.address.as_str(), g.name.as_str(), g.members.iter().map(|m| m.email.as_str()).collect())).collect();
    assert_eq!(
        found,
        [
            ("all@contoso.example", "Everyone", vec!["dan@contoso.example", "bob@contoso.example", "carol@contoso.example"]),
            ("loop@contoso.example", "", vec!["dan@contoso.example"]),
        ]
    );
    // A whole pass finds it too; asked about once on the connection, not at every sync.
    let asked = |s: &Server| s.data.lock().unwrap().calls.iter().filter(|op| *op == "ExpandDL").count();
    let whole = crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap();
    assert_eq!(whole.groups.len(), 2);
    let before = asked(&server);
    assert_eq!(crate::ews_pim::sync(&c, &pim, 1_792_000_000).unwrap().groups.len(), 2);
    assert_eq!(asked(&server), before, "kept for the connection");
}

/// Issue #321, through the account's worker: who's in a group asked for as a message is begun,
/// before the account's connection is made, is answered (it said "not connected").
#[test]
fn the_worker_says_whos_in_a_group_asked_at_once() {
    let server = serve(organisation());
    let store = Store::open(crate::data_files::scratch::scratch("ews-groups-worker")).unwrap();
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    pool.submit(Job::ExpandGroups { account: "a1".into(), addresses: vec!["post@contoso.example".into(), "bob@contoso.example".into()] });
    let seen = until(&pool, "who's in it", |e| matches!(e, Event::GroupsExpanded { .. }));
    let Some(Event::GroupsExpanded { account, groups, error }) = seen.into_iter().rev().find(|e| matches!(e, Event::GroupsExpanded { .. })) else {
        panic!("no answer")
    };
    assert_eq!((account.as_str(), error), ("a1", None));
    let said: Vec<(&str, Option<usize>)> = groups.iter().map(|(a, m)| (a.as_str(), m.as_ref().map(Vec::len))).collect();
    assert_eq!(said, [("post@contoso.example", Some(2)), ("bob@contoso.example", None)]);
}
