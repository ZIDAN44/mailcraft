//! Directories an organisation's profile adds, and a signature's details from a directory.

use super::*;
use crate::policy::Organisation;

fn org(v: Value) -> Organisation {
    Organisation::from_sources(vec![("test".into(), v, true)])
}

/// Asked as the user's own are, by whoever uses MailCraft; the password is theirs to type.
#[test]
fn a_profile_adds_directories() {
    let mut s = sample_session("ldap-given-org");
    s.accounts[0].config.email = "riley+1@studio.example".into();
    s.set_organisation(org(json!({
        "directories": [
            {"name": "Staff", "server": "ldap.studio.example", "base": "ou=people,dc=studio", "filter": "(!(title=Guest))",
             "others": ["dc2.studio.example", "old.example:389:none"]},
            {"name": "Everyone", "server": "ldap.studio.example:389", "user": "uid={user},ou=people", "password": "pw"},
            {"server": "dc1.studio.example", "signIn": "domain"},
            {"server": "asks.studio.example", "signIn": "password"},
        ],
        "profiles": [{"domains": ["fabrikam.example"], "directories": [{"server": "ldap.fabrikam.example"}]}],
    })));
    let ignored = s.organisation.ignored.join("\n");
    assert!(ignored.contains("directories[1].password") && ignored.contains("others[1]"), "{ignored}");
    let given = s.ldap_given().to_vec();
    let ids: Vec<&str> = given.iter().map(|d| d.id.as_str()).collect();
    assert_eq!(
        ids,
        ["ldap-org-ldap.studio.example", "ldap-org-ldap.studio.example-2", "ldap-org-dc1.studio.example", "ldap-org-asks.studio.example"]
    );
    assert_eq!((given[0].others.len(), given[0].filter.as_str(), given[0].server.port), (1, "(!(title=Guest))", 636));
    assert_eq!((given[1].user.as_str(), given[1].server.security), ("uid=riley\\+1,ou=people", Security::StartTls));
    assert!(s.ldap_directories().is_empty(), "not the user's own");
    s.take_jobs();
    s.look_up_directory("dana", false);
    let searched_now = |s: &mut Session| searched(s).into_iter().map(|(id, _)| id).collect::<Vec<_>>();
    assert_eq!(searched_now(&mut s), [ids[0]], "the others wait for a sign-in");
    // Signed in to, and nothing else of it changed.
    assert!(s.run("ldap.update", &json!({"directory": ids[1]})).unwrap_err().to_string().contains("password"));
    for change in [json!({"base": "dc=other"}), json!({"user": "uid=zoe"}), json!({"filter": "(title=Guest)"}), json!({"host": "evil.example"})] {
        let mut v = change.clone();
        (v["directory"], v["password"]) = (json!(ids[1]), json!("pw"));
        assert!(s.run("ldap.update", &v).unwrap_err().to_string().contains("Set by your organisation"), "{change}");
    }
    s.run("ldap.update", &json!({"directory": ids[1], "password": "pw"})).unwrap();
    assert!(s.run("ldap.update", &json!({"directory": ids[2], "password": "pw"})).unwrap_err().to_string().contains("user name"));
    s.run("ldap.update", &json!({"directory": ids[2], "user": "STUDIO\\riley", "password": "pw"})).unwrap();
    assert_eq!(passwords(&mut s).len(), 2);
    s.look_up_directory("zoe", false);
    assert_eq!(searched_now(&mut s), ids[..3], "one that says it's signed in to isn't asked without");
    let without = s.run("ldap.update", &json!({"directory": ids[3], "password": "pw"})).unwrap_err().to_string();
    assert!(without.contains("user name"), "{without}");
    // Nor is one asked without a sign-in given one.
    assert!(s.run("ldap.update", &json!({"directory": ids[0], "user": "uid=riley", "password": "pw"})).is_err());
    // As MailCraft starts again: signed in still.
    s.set_organisation(s.organisation.as_ref().clone());
    assert_eq!(s.ldap_given()[2].user, "STUDIO\\riley");
    assert!(s.ldap_signed_in(ids[2]) && !s.ldap_needs_password(&s.ldap_given()[2]));
    // Signed out of, not removed.
    s.take_jobs();
    s.run("ldap.remove", &json!({"directory": ids[2]})).unwrap();
    assert_eq!(passwords(&mut s), [("dc1.studio.example".to_string(), "STUDIO\\riley".to_string(), String::new())]);
    assert!(s.ldap_given().len() == 4 && s.ldap_given()[2].user.is_empty());
    assert!(s.run("ldap.remove", &json!({"directory": ids[0]})).unwrap_err().to_string().contains("Set by your organisation"));
    // Gone from the profile, its password goes; a profile that can't be read forgets nothing.
    s.set_organisation(Organisation::default());
    assert!(s.ldap_given().is_empty() && passwords(&mut s).is_empty() && !s.prefs.ldap_signed_in.is_empty());
    s.set_organisation(org(json!({"organisation": "Studio"})));
    assert_eq!(passwords(&mut s).len(), 1);
    assert!(s.prefs.ldap_signed_in.is_empty());
}

/// The other servers are reached as the first is, unless said; each directory has an id of its own.
#[test]
fn a_profiles_other_servers_and_ids() {
    let o = org(json!({"directories": [
        {"server": "ldap.example:389", "others": ["ldap2.example", "ldap3.example:636"]}, {"server": "ldap"}, {"server": "ldap"}, {"server": "ldap-2"},
    ]}));
    let others = |o: &Organisation| o.top.directories[0].others.iter().map(|s| (s.port, s.security)).collect::<Vec<_>>();
    assert_eq!(others(&o), [(389, Security::StartTls), (636, Security::Tls)]);
    // The usual ports as `ldap://dc2.example` is read (net's servers.rs), with its port or not.
    use Security::{None as Clear, StartTls, Tls};
    for (server, plain, own) in [
        ("ldap.example", (636, Tls), (1389, Tls)),
        ("ldap.example:1636", (636, Tls), (1389, Tls)),
        ("ldap.example:389", (389, StartTls), (1389, StartTls)),
        ("ldap.example:389:none", (389, Clear), (1389, Clear)),
    ] {
        let more = json!(["dc2.example", "dc2.example:389", {"host": "dc2.example", "port": 389}, "dc2.example:1389", "dc2.example:636"]);
        let o = org(json!({"directories": [{"server": server, "others": more}]}));
        assert_eq!(others(&o), [plain, plain, plain, own, (636, Tls)], "{server}");
        // One that says keeps it, but never less than the first has.
        let o = org(json!({"directories": [{"server": server, "others": ["dc2.example:389:starttls", "dc2.example:389:none"]}]}));
        let kept = if plain.1 == Clear { vec![(389, StartTls), (389, Clear)] } else { vec![(389, StartTls)] };
        assert_eq!(others(&o), kept, "{server}");
    }
    let mut ids: Vec<&str> = o.top.directories.iter().map(|d| d.id.as_str()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 4, "{ids:?}");
}

/// An agent isn't given the address of an account kept from agents.
#[test]
fn a_directorys_list_keeps_a_hidden_address() {
    let mut s = sample_session("ldap-given-agent");
    s.accounts[0].config.email = "riley@studio.example".into();
    s.set_organisation(org(json!({"directories": [{"server": "ldap.studio.example", "user": "{email}"}]})));
    let user = |s: &mut Session| s.run("ldap.list", &json!({})).unwrap()[0]["user"].clone();
    assert_eq!(user(&mut s), "riley@studio.example");
    let account = s.accounts[0].config.id.clone();
    s.run("options.agents", &json!({"on": true})).unwrap();
    s.run("options.agentsAccount", &json!({"account": account, "on": false})).unwrap();
    s.run("ldap.update", &json!({"directory": "ldap-org-ldap.studio.example", "password": "pw"})).unwrap();
    let listed = s.run_for_agent("ldap.list", &json!({})).unwrap();
    assert_eq!((&listed[0]["user"], &listed[0]["signedIn"]), (&json!("{email}"), &json!(true)));
}

/// One that can't be read whole is left out, not asked some other way.
#[test]
fn a_directory_that_cannot_be_read_is_left_out() {
    let o = org(json!({"directories": [
        1, {}, {"server": "a b"}, {"server": "a.example:389:rot13"}, {"server": "a.example", "filter": "(a=b"}, {"server": "a.example", "filter": 3},
        {"server": "a.example", "signIn": "magic"}, {"server": "a.example:389:none", "signIn": "certificate"}, {"server": "b.example", "colour": "red"},
    ]}));
    assert_eq!(o.top.directories.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["b.example"], "{:?}", o.ignored);
    assert!(o.ignored.len() >= 9, "{:?}", o.ignored);
    assert_eq!(org(json!({"directories": {}})).ignored.len(), 1);
}

/// An LDAP directory fills in what the organisation's signature names, of the user's own address
/// alone; not one asked without encryption, which anyone on the way could answer for.
#[test]
fn a_directory_fills_in_the_signature() {
    let add = json!({"email": "ana@studio.example", "password": "pw", "name": "Ana", "imapHost": "mail.studio.example"});
    let (mut s, account) = server_account("ldap-signature", add, &[("INBOX", FolderRole::Inbox)]);
    s.run("ldap.add", &json!({"host": "clear.example", "security": "none"})).unwrap();
    let text = "{name}\n{title}, {department}\n{phone} {mobile}\n{office}, {company}";
    s.set_organisation(org(json!({"signature": {"name": "Studio", "text": text}})));
    s.apply(Event::Status { account: account.clone(), status: mailcraft_model::SyncStatus::Online { at: NOW } });
    assert_eq!(searched(&mut s), []);
    let id = studio_added(&mut s);
    assert_eq!(searched(&mut s), [(id.clone(), "ana@studio.example".to_string())], "asked as it's added");
    let ana = DirectoryPerson {
        name: "Ana Silva".into(),
        email: "ANA@studio.example".into(),
        title: "Sound editor".into(),
        department: "Post production".into(),
        phone: "+47 1".into(),
        mobile: "+47 2".into(),
        office: "Room 4".into(),
        company: "Studio AS".into(),
    };
    let zoe = DirectoryPerson { email: "zoe@studio.example".into(), title: "Boss".into(), ..Default::default() };
    let said = |s: &Session| s.account(&account).and_then(|a| a.config.signature_named("Studio")).map(|g| g.text.clone()).unwrap();
    let before = said(&s);
    let found = |d: &str| Event::Directory {
        account: d.into(),
        query: "ana@studio.example".into(),
        people: vec![zoe.clone(), ana.clone()],
        error: None,
        consent: false,
    };
    s.apply(found("ldap-1"));
    assert_eq!(said(&s), before, "asked in clear: not believed");
    s.apply(found("ldap-9"));
    assert_eq!(said(&s), before, "one removed since: nor that");
    s.apply(found(&id));
    assert_eq!(said(&s), "Ana Silva\nSound editor, Post production\n+47 1 +47 2\nRoom 4, Studio AS");
    s.apply(Event::Status { account: account.clone(), status: mailcraft_model::SyncStatus::Online { at: NOW } });
    assert_eq!(searched(&mut s), [], "answered: not asked again");
}

fn studio_added(s: &mut Session) -> String {
    let r = s.run("ldap.add", &json!({"host": "ldap.studio.example", "name": "Studio"})).unwrap();
    r["directory"].as_str().unwrap().to_string()
}
