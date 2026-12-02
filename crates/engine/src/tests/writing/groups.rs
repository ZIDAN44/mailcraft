//! Issue #321: a distribution group in a message's To, Cc or Bcc, as Outlook's: known to be one
//! once the account's server says (asked once per address, as it's put in), and expanded into
//! its people in its place, one level at a time.

use mailcraft_model::pim::GroupMember;

use super::*;

/// The sample session with an Exchange account writing a message to `to`; the account's id.
fn writing(name: &str, to: &str) -> (Session, String) {
    let mut s = sample_session(name);
    let p = json!({"email": "riley@contoso.example", "password": "pw", "username": "CONTOSO\\riley", "ews": "mail.contoso.example"});
    let account = s.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string();
    s.run("mail.new", &json!({"account": account})).unwrap();
    s.run("compose.update", &json!({"to": to})).unwrap();
    s.take_jobs();
    (s, account)
}

/// The addresses the session asked the server about.
fn asked(s: &mut Session) -> Vec<String> {
    s.take_jobs()
        .into_iter()
        .filter_map(|j| match j {
            Job::ExpandGroups { addresses, .. } => Some(addresses),
            _ => None,
        })
        .flatten()
        .collect()
}

fn member(name: &str, email: &str, group: bool) -> GroupMember {
    GroupMember { name: name.into(), email: email.into(), group, person: !group }
}

fn to(s: &Session) -> String {
    s.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default()
}

#[test]
fn a_group_in_to_is_found_and_expanded_in_its_place() {
    let (mut s, account) = writing("group-expand", "Zoe Park <zoe@studio.example>; Everyone <All@contoso.example>; dan@contoso.example; still typ");
    s.tick();
    // The addresses typed whole, each once; what's still being typed isn't one yet.
    assert_eq!(asked(&mut s), ["zoe@studio.example", "all@contoso.example", "dan@contoso.example"]);
    s.tick();
    assert!(asked(&mut s).is_empty(), "asked once");
    let everyone = vec![
        member("Dan Ito", "dan@contoso.example", false),
        member("Post, production", "post@contoso.example", true),
        member("Bob Stone", "bob@contoso.example", false),
    ];
    s.apply(Event::GroupsExpanded {
        account: account.clone(),
        groups: vec![("zoe@studio.example".into(), None), ("all@contoso.example".into(), Some(everyone)), ("dan@contoso.example".into(), None)],
        error: None,
    });
    assert_eq!(s.recipient_group("all@contoso.example").map(<[GroupMember]>::len), Some(3));
    assert!(s.recipient_group("zoe@studio.example").is_none());
    // Not a group: refused, the box as it was.
    assert!(s.run("compose.expandGroup", &json!({"field": "to", "address": "zoe@studio.example"})).is_err());
    assert!(s.run("compose.expandGroup", &json!({"field": "cc", "address": "all@contoso.example"})).is_err(), "not in Cc");
    let r = s.run("compose.expandGroup", &json!({"field": "to", "address": "all@contoso.example"})).unwrap();
    assert_eq!(r["people"], 2, "Dan is in To already");
    assert_eq!(
        to(&s),
        "Zoe Park <zoe@studio.example>; \"Post, production\" <post@contoso.example>; Bob Stone <bob@contoso.example>; dan@contoso.example; still typ"
    );
    // The group inside it is asked about in turn, and expanded the same way.
    s.tick();
    assert_eq!(asked(&mut s), ["post@contoso.example", "bob@contoso.example"]);
    let post = vec![member("Bob Stone", "bob@contoso.example", false), member("Carol Reyes", "carol@contoso.example", false)];
    s.apply(Event::GroupsExpanded { account, groups: vec![("post@contoso.example".into(), Some(post))], error: None });
    s.run("compose.expandGroup", &json!({"field": "to", "address": "post@contoso.example"})).unwrap();
    assert_eq!(
        to(&s),
        "Zoe Park <zoe@studio.example>; Carol Reyes <carol@contoso.example>; Bob Stone <bob@contoso.example>; dan@contoso.example; still typ"
    );
}

#[test]
fn only_an_exchange_message_asks_and_a_failure_is_asked_again_later() {
    let (mut s, account) = writing("group-ask-again", "all@contoso.example; ");
    s.tick();
    assert_eq!(asked(&mut s), ["all@contoso.example"]);
    s.apply(Event::GroupsExpanded { account, groups: Vec::new(), error: Some("offline".into()) });
    s.tick();
    assert!(asked(&mut s).is_empty(), "not at once");
    s.clock.now += 61;
    s.tick();
    assert_eq!(asked(&mut s), ["all@contoso.example"], "a minute on");
    // From the sample's own account (no Exchange): nothing asked.
    let mut s = sample_session("group-no-exchange");
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "all@contoso.example; "})).unwrap();
    s.take_jobs();
    s.tick();
    assert!(asked(&mut s).is_empty());
    assert!(s.run("compose.expandGroup", &json!({"field": "to", "address": "all@contoso.example"})).is_err());
}
