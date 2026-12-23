//! The user's LDAP directories (issue #536): added, changed, checked and removed, and people
//! looked up in them with the organisation's.

use mailcraft_model::{Checked, CheckedAt, DirectoryPerson, LdapDirectory, Security};

use super::*;

mod given;
mod sign_ins;

/// A directory asked without a sign-in, added.
fn studio(s: &mut Session) -> String {
    let r = s.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio", "base": "dc=studio,dc=example"})).unwrap();
    s.take_jobs();
    r["directory"].as_str().unwrap().to_string()
}

fn searched(s: &mut Session) -> Vec<(String, String)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| if let Job::SearchLdap { directory, query, .. } = j { Some((directory.id, query)) } else { None }).collect()
}

/// The password jobs taken: whose (its server and user), and what is kept (empty: forgotten).
fn passwords(s: &mut Session) -> Vec<(String, String, String)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| match j {
        Job::LdapPassword { directory: d, password: Some(p), .. } => Some((d.server.host, d.user, p.0)),
        _ => None,
    })
    .collect()
}

/// Asked as names are typed, with no Exchange account at all, and its people suggested, listed
/// and put in by Check Names as the organisation's are.
#[test]
fn its_people_are_found_wherever_people_are_looked_up() {
    let mut s = sample_session("ldap-people");
    assert!(s.run("contact.searchDirectory", &json!({"query": "dana"})).is_err());
    let id = studio(&mut s);
    assert!(s.suggest_contacts("dana", 10).is_empty());
    assert_eq!(searched(&mut s), [(id.clone(), "dana".to_string())]);
    assert!(s.directory_pending("dana"));
    let dana = DirectoryPerson {
        name: "Dana Reyes".into(),
        email: "dana@studio.example".into(),
        title: "Colourist".into(),
        department: "Post-production".into(),
        ..Default::default()
    };
    s.apply(Event::Directory { account: id.clone(), query: "dana".into(), people: vec![dana], error: None, consent: false });
    assert_eq!(s.suggest_contacts("dana", 10)[0].address.email, "dana@studio.example");
    assert_eq!(s.address_book("all", "dana").len(), 1);
    assert_eq!(s.address_book(&format!("directory:{id}"), "dana").len(), 1);
    assert!(s.address_book("directory", "dana").is_empty(), "the organisation's alone");
    assert_eq!(s.directory_details("dana@studio.example"), Some(("Colourist", "Post-production")));
    assert_eq!(s.ldap_books(), [(format!("directory:{id}"), "Studio".to_string())]);
    s.run("mail.new", &json!({})).unwrap();
    s.run("compose.update", &json!({"to": "dana"})).unwrap();
    s.run("compose.checkNames", &json!({})).unwrap();
    assert!(s.compose.as_ref().unwrap().to.contains("dana@studio.example"), "{}", s.compose.as_ref().unwrap().to);
    // Why it couldn't answer goes by its name.
    s.look_up_directory("rey", false);
    let error = Some("no answer".to_string());
    s.apply(Event::Directory { account: id, query: "rey".into(), people: Vec::new(), error, consent: false });
    assert_eq!(s.directory_errors("rey"), ["Studio: no answer"]);
}

/// Beside an organisation's: both asked, each answering for itself.
#[test]
fn it_is_asked_with_the_organisations() {
    let mut s = sample_session("ldap-both");
    let exchange = exchange(&mut s, None);
    let id = studio(&mut s);
    s.look_up_directory("dana", false);
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::SearchDirectory { account, .. } if *account == exchange)), "{jobs:?}");
    assert!(jobs.iter().any(|j| matches!(j, Job::SearchLdap { directory, .. } if directory.id == id)), "{jobs:?}");
    answer(&mut s, &exchange, "dana", &[("Dana Reyes", "dana@contoso.example")]);
    answer(&mut s, &id, "dana", &[("Dana Reyes", "dana@studio.example"), ("Dana", "DANA@contoso.example")]);
    assert_eq!(s.directory_people("dana").len(), 2, "someone in both is listed once");
    // One's own address book asks it alone.
    s.address_book(&format!("directory:{id}"), "zoe");
    let jobs = s.take_jobs();
    assert!(!jobs.iter().any(|j| matches!(j, Job::SearchDirectory { .. })), "{jobs:?}");
    // Also when asked now (Enter in Select Names), which asked them all; and the organisation's.
    s.run("contact.searchDirectory", &json!({"query": "moreno", "source": format!("directory:{id}")})).unwrap();
    let jobs = s.take_jobs();
    assert!(matches!(jobs.as_slice(), [Job::SearchLdap { .. }]), "{jobs:?}");
    s.run("contact.searchDirectory", &json!({"query": "moreno", "source": "directory"})).unwrap();
    let jobs = s.take_jobs();
    assert!(matches!(jobs.as_slice(), [Job::SearchDirectory { .. }]), "{jobs:?}");
    assert!(s.run("contact.searchDirectory", &json!({"query": "moreno", "source": "directory:ldap-9"})).is_err());
    s.run("contact.defaultBook", &json!({"source": "directory"})).unwrap();
}

/// The password is the network layer's to keep: in no setting, no list and no log.
#[test]
fn its_password_is_kept_nowhere_here() {
    let mut s = sample_session("ldap-password");
    let new = json!({"host": "ldap.studio.example", "user": "uid=riley,dc=studio", "password": "hunter2"});
    let id = s.run("ldap.add", &new).unwrap()["directory"].as_str().unwrap().to_string();
    let jobs = s.take_jobs();
    assert!(jobs.iter().any(|j| matches!(j, Job::LdapPassword { password: Some(p), .. } if p.0 == "hunter2")));
    assert!(!format!("{jobs:?}").contains("hunter2"), "redacted");
    assert!(!serde_json::to_string(&s.prefs).unwrap().contains("hunter2"));
    assert!(!s.run("ldap.list", &json!({})).unwrap().to_string().contains("hunter2"));
    // A name or a port changed: the same password. The server, the user or the encryption
    // changed: typed again, the old one forgotten.
    s.run("ldap.update", &json!({"directory": id, "name": "Studio", "port": 1636, "security": "starttls"})).unwrap();
    assert_eq!(passwords(&mut s), []);
    for change in [json!({"host": "ldap.evil.example"}), json!({"user": "uid=zoe"}), json!({"security": "none"})] {
        let mut v = change.clone();
        v["directory"] = json!(id);
        let before = s.ldap_directories().to_vec();
        for command in ["ldap.update", "ldap.check"] {
            assert!(s.run(command, &v).unwrap_err().to_string().contains("type the directory's password"), "{command} {change}");
        }
        assert_eq!(s.ldap_directories(), before, "{change}");
        assert_eq!(passwords(&mut s), [], "{change}");
    }
    s.run("ldap.update", &json!({"directory": "studio", "host": "ldap2.studio.example", "password": "new"})).unwrap();
    let riley = "uid=riley,dc=studio".to_string();
    let (old, new) = ("ldap.studio.example".to_string(), "ldap2.studio.example".to_string());
    assert_eq!(passwords(&mut s), [(old, riley.clone(), String::new()), (new.clone(), riley.clone(), "new".into())]);
    // To no sign-in, and removed: forgotten.
    s.run("ldap.update", &json!({"directory": id, "user": ""})).unwrap();
    assert_eq!(passwords(&mut s), [(new.clone(), riley, String::new())]);
    s.run("ldap.remove", &json!({"directory": id})).unwrap();
    assert_eq!(passwords(&mut s), [(new, String::new(), String::new())]);
}

#[test]
fn a_directory_is_made_as_it_is_given() {
    let mut s = sample_session("ldap-given");
    s.run("ldap.add", &json!({"host": " ldap.studio.example "})).unwrap();
    let d = &s.ldap_directories()[0];
    assert_eq!((d.id.as_str(), d.name.as_str(), d.server.port, d.server.security), ("ldap-1", "ldap.studio.example", 636, Security::Tls));
    // The usual port goes with the encryption; one given stays.
    let ports = [
        (json!({"security": "starttls"}), 389),
        (json!({"port": 3890}), 3890),
        (json!({"name": "Studio"}), 3890),
        (json!({"security": "tls"}), 636),
        (json!({"security": "none", "port": 10389}), 10389),
    ];
    for (change, port) in ports {
        let mut v = change.clone();
        v["directory"] = json!("ldap-1");
        s.run("ldap.update", &v).unwrap();
        assert_eq!(s.ldap_directories()[0].server.port, port, "{change}");
    }
    for wrong in [
        json!({}),
        json!({"host": ""}),
        json!({"host": "ldaps://ldap.studio.example"}),
        json!({"host": "ldap.studio.example:636"}),
        json!({"host": "a b"}),
        json!({"host": "zoe:hun:ter2@ldap.studio.example"}),
        json!({"host": "a\nb"}),
        json!({"host": "h".repeat(300)}),
        json!({"host": "a.example", "port": 0}),
        json!({"host": "a.example", "port": 70_000}),
        json!({"host": "a.example", "security": "rot13"}),
        json!({"host": "a.example", "base": "dc=a\u{0}"}),
        json!({"host": "a.example", "user": "riley"}),
        json!({"host": "a|b.example"}),
        json!({"host": "a.example", "user": "u".repeat(600), "password": "pw"}),
    ] {
        assert!(s.run("ldap.add", &wrong).is_err(), "{wrong}");
    }
    for command in ["ldap.update", "ldap.remove", "ldap.check"] {
        assert!(s.run(command, &json!({"directory": "nobody"})).is_err(), "{command}");
    }
    // Named after its server: after the new one, once that changes.
    s.run("ldap.add", &json!({"host": "first.example"})).unwrap();
    s.run("ldap.update", &json!({"directory": "ldap-2", "host": "second.example"})).unwrap();
    assert_eq!(s.ldap_directories()[1].name, "second.example");
    for i in 0..8 {
        s.run("ldap.add", &json!({"host": format!("l{i}.example")})).unwrap();
    }
    assert!(s.run("ldap.add", &json!({"host": "more.example"})).is_err(), "no end of them");
    let ids: std::collections::HashSet<&str> = s.ldap_directories().iter().map(|d| d.id.as_str()).collect();
    assert_eq!(ids.len(), 10);
    // Kept with the settings, and read back.
    let back: crate::Prefs = serde_json::from_value(serde_json::to_value(&s.prefs).unwrap()).unwrap();
    assert_eq!(back.ldap_directories, s.prefs.ldap_directories);
}

/// Changed or removed: what it answered as it was, or answers yet, is no one's any more.
#[test]
fn a_changed_directory_is_asked_anew() {
    let mut s = sample_session("ldap-changed");
    let id = studio(&mut s);
    s.look_up_directory("dana", false);
    answer(&mut s, &id, "dana", &[("Dana", "dana@studio.example")]);
    assert_eq!(s.directory_people("dana").len(), 1);
    s.run("contact.defaultBook", &json!({"source": format!("directory:{id}")})).unwrap();
    let dana = DirectoryPerson { email: "dana@studio.example".into(), title: "Colourist".into(), ..Default::default() };
    s.look_up_directory("dana", true);
    s.apply(Event::Directory { account: id.clone(), query: "dana".into(), people: vec![dana], error: None, consent: false });
    assert!(s.directory_details("dana@studio.example").is_some());
    s.run("ldap.update", &json!({"directory": id, "base": "dc=other"})).unwrap();
    assert!(s.directory_people("dana").is_empty() && s.directory_details("dana@studio.example").is_none());
    s.take_jobs();
    s.look_up_directory("dana", false);
    let asked: Vec<LdapDirectory> =
        s.take_jobs().into_iter().filter_map(|j| if let Job::SearchLdap { directory, .. } = j { Some(directory) } else { None }).collect();
    assert_eq!(asked[0].base, "dc=other");
    s.run("ldap.remove", &json!({"directory": id})).unwrap();
    answer(&mut s, &id, "dana", &[("Dana", "dana@studio.example")]);
    assert!(s.directory_people("dana").is_empty() && !s.directory_pending("dana") && s.directories().is_empty());
    assert_eq!(s.prefs.address_book, "all", "the address book opens with everyone again");
    // Another added since is another: what the one removed still answers isn't its.
    let next = studio(&mut s);
    assert_ne!(next, id);
}

/// Refresh asks an LDAP directory again with no Exchange account.
#[test]
fn refresh_asks_it_again() {
    let mut s = sample_session("ldap-refresh");
    assert!(s.run("contact.refreshDirectory", &json!({})).is_err());
    let id = studio(&mut s);
    s.look_up_directory("dana", false);
    answer(&mut s, &id, "dana", &[("Dana", "dana@studio.example")]);
    s.take_jobs();
    s.run("contact.refreshDirectory", &json!({})).unwrap();
    s.look_up_directory("dana", false);
    assert_eq!(searched(&mut s), [(id, "dana".to_string())]);
}

#[test]
fn only_the_latest_check_is_heard() {
    let mut s = sample_session("ldap-check");
    let v = json!({"host": "ldap.studio.example", "user": "riley", "password": "pw"});
    let first = s.run("ldap.check", &v).unwrap()["check"].as_u64().unwrap();
    let jobs = s.take_jobs();
    assert!(matches!(jobs.as_slice(), [Job::CheckLdap { password: Some(p), .. }] if p.0 == "pw"), "{jobs:?}");
    assert!(s.ldap_directories().is_empty(), "nothing kept by a check");
    let second = s.run("ldap.check", &v).unwrap()["check"].as_u64().unwrap();
    s.apply(Event::LdapChecked { check: first, result: Checked::Ok, found: true, others: Vec::new() });
    assert_eq!(s.ldap_check().unwrap().result, None);
    let refused = Checked::Failed { error: "no".into(), at: CheckedAt::Password, certificate: None };
    s.apply(Event::LdapChecked { check: second, result: refused.clone(), found: false, others: Vec::new() });
    assert_eq!(s.ldap_check().unwrap().result, Some(refused));
}

/// An organisation that requires encryption: one without is neither added nor asked.
#[test]
fn an_organisation_that_requires_encryption_has_it() {
    let mut s = sample_session("ldap-org");
    s.run("ldap.add", &json!({"host": "old.example", "security": "none"})).unwrap();
    let id = s.run("ldap.add", &json!({"host": "ldap.studio.example"})).unwrap()["directory"].as_str().unwrap().to_string();
    s.org.require_encryption = true;
    assert!(s.run("ldap.add", &json!({"host": "new.example", "security": "none"})).unwrap_err().to_string().contains("requires encrypted"));
    assert!(s.run("ldap.check", &json!({"directory": "old.example"})).is_err());
    s.take_jobs();
    s.look_up_directory("dana", false);
    assert_eq!(searched(&mut s), [(id, "dana".to_string())]);
}

/// In a browser there are none, whatever the settings brought over hold.
#[test]
fn a_browser_has_none() {
    let mut s = sample_session("ldap-web");
    studio(&mut s);
    s.jmap_only = true;
    assert!(s.directories().is_empty() && s.ldap_books().is_empty());
    s.look_up_directory("dana", true);
    assert!(s.take_jobs().is_empty());
    assert!(s.run("ldap.add", &json!({"host": "a.example"})).is_err());
}
