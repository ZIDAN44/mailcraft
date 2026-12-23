//! How a directory is signed in to, whom it's narrowed to, the other servers it's kept on, all of
//! its people, and a portable copy's password.

use mailcraft_model::{CertificateKey, LdapSignIn, ServerConfig};

use super::*;

fn path(name: &str) -> String {
    format!("{}/../smime/testdata/{name}", env!("CARGO_MANIFEST_DIR"))
}

fn kept(s: &mut Session) -> Vec<(LdapDirectory, Option<String>, Option<bool>)> {
    let jobs = s.take_jobs().into_iter();
    jobs.filter_map(|j| match j {
        Job::LdapPassword { directory, password, remember } => Some((directory, password.map(|p| p.0), remember)),
        _ => None,
    })
    .collect()
}

/// A Windows account's password isn't one given to be sent, nor the other way about.
#[test]
fn a_windows_account_has_its_own_password() {
    let mut s = sample_session("ldap-domain");
    let v = json!({"host": "dc1.corp.example", "security": "none", "signIn": "domain"});
    assert!(s.run("ldap.add", &v).unwrap_err().to_string().contains("Windows account"), "whose?");
    let v = json!({"host": "dc1.corp.example", "security": "none", "signIn": "domain", "user": "CORP\\riley", "password": "pw"});
    let id = s.run("ldap.add", &v).unwrap()["directory"].as_str().unwrap().to_string();
    assert_eq!(kept(&mut s)[0].1.as_deref(), Some("pw"));
    assert!(!s.directory_in_clear(&id), "sealed: who it names is believed");
    // To a password that's sent, in clear: typed again.
    assert!(s.run("ldap.update", &json!({"directory": id, "signIn": "password"})).unwrap_err().to_string().contains("password"));
    // Encrypted since: the same one still does.
    s.run("ldap.update", &json!({"directory": id, "security": "tls"})).unwrap();
    assert!(kept(&mut s).is_empty());
    assert!(s.run("ldap.update", &json!({"directory": id, "signIn": "magic"})).is_err());
}

#[test]
fn a_certificate_is_chosen_then_kept() {
    let mut s = sample_session("ldap-certificate");
    let add = |s: &mut Session, more: Value| {
        let mut v = json!({"host": "ldap.studio.example", "signIn": "certificate"});
        for (k, x) in more.as_object().unwrap() {
            v[k] = x.clone();
        }
        s.run("ldap.add", &v)
    };
    assert!(add(&mut s, json!({})).unwrap_err().to_string().contains("choose the certificate"));
    assert!(s.run("ldap.certificate", &json!({"path": path("signs-in.p12"), "password": "wrong"})).is_err());
    let e = s.run("ldap.certificate", &json!({"path": path("riley-aes.p12"), "password": "secret"})).unwrap_err().to_string();
    assert!(e.contains("isn't one for signing in"), "{e}");
    let chosen = s.run("ldap.certificate", &json!({"path": path("signs-in.p12"), "password": "secret"})).unwrap();
    assert_eq!(chosen["name"], "Riley Berg");
    let print = chosen["certificate"].clone();
    assert!(add(&mut s, json!({"certificate": print, "security": "none"})).unwrap_err().to_string().contains("encrypted connection"));
    assert!(add(&mut s, json!({"certificate": "AB:CD"})).is_err(), "not the one chosen");
    let id = add(&mut s, json!({"certificate": print, "user": "riley"})).unwrap()["directory"].as_str().unwrap().to_string();
    let jobs = kept(&mut s);
    let (d, Some(key), None) = &jobs[0] else { panic!("{jobs:?}") };
    assert_eq!((d.certificate.as_ref().unwrap().name.as_str(), d.user.as_str()), ("Riley Berg", ""));
    let key: CertificateKey = serde_json::from_str(key).unwrap();
    assert!(!key.key.is_empty() && key.chain.len() == 1);
    // The key is in no setting, no list and no log.
    let said = format!("{} {} {:?}", serde_json::to_string(&s.prefs).unwrap(), s.run("ldap.list", &json!({})).unwrap(), s.directory);
    assert!(!said.contains(&key.key));
    // Kept, it isn't held here any longer: another directory asks for it again.
    assert!(s.ldap_chosen().is_none() && add(&mut s, json!({"certificate": print})).is_err());
    // Changed later without choosing it again.
    s.run("ldap.update", &json!({"directory": id, "name": "Studio"})).unwrap();
    // A card's: where its key is, and the PIN it was found with.
    let cert = std::fs::read(path("signs-in.der")).unwrap();
    s.run("security.findKeys", &json!({"module": "card.dll", "pin": "123456", "signIn": true})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::FindHeldKeys { sign_in: true, .. })));
    let at = r#"{"kind":"card","module":"card.dll","token":"1","id":"01"}"#.to_string();
    s.apply(Event::HeldKeys { keys: vec![mailcraft_model::HeldKey { label: "Riley".into(), cert, at }], error: None });
    assert!(s.run("ldap.certificate", &json!({"held": 4})).is_err());
    let both = s.run("ldap.certificate", &json!({"held": 0, "path": path("signs-in.p12"), "password": "secret"})).unwrap_err();
    assert!(both.to_string().contains("not both"), "{both}");
    // Found for signing in, it isn't taken for mail.
    assert!(s.run("security.useKey", &json!({"index": 0})).is_err());
    let print = s.run("ldap.certificate", &json!({"held": 0})).unwrap()["certificate"].clone();
    s.run("ldap.check", &json!({"directory": id, "certificate": print})).unwrap();
    let jobs = s.take_jobs();
    let Some(Job::CheckLdap { password: Some(p), .. }) = jobs.first() else { panic!("{jobs:?}") };
    let key: CertificateKey = serde_json::from_str(&p.0).unwrap();
    assert!(key.key.is_empty() && key.held.unwrap()["token"] == "1" && key.pin.unwrap().0 == "123456");
}

#[test]
fn a_filter_is_read_before_it_is_kept() {
    let mut s = sample_session("ldap-filter");
    let id = studio(&mut s);
    for wrong in ["(a=b", "(a=b))", "a", &"(&".repeat(40), &format!("(a={})", "b".repeat(2_000))] {
        assert!(s.run("ldap.update", &json!({"directory": id, "filter": wrong})).is_err(), "{wrong}");
    }
    s.run("ldap.update", &json!({"directory": id, "filter": " (!(title=Guest)) "})).unwrap();
    assert_eq!(s.ldap_directories()[0].filter, "(!(title=Guest))");
    s.run("ldap.update", &json!({"directory": id, "filter": ""})).unwrap();
    assert_eq!(s.ldap_directories()[0].filter, "");
}

/// The servers a directory names are only told of; those allowed go with it, never with less
/// encryption, and not to another server put in its place.
#[test]
fn other_servers_are_the_users_to_allow() {
    let mut s = sample_session("ldap-others");
    let id = studio(&mut s);
    let dc2 = ServerConfig { host: "dc2.studio.example".into(), port: 636, security: Security::Tls };
    s.look_up_directory("dana", false);
    s.apply(Event::LdapFound {
        directory: id.clone(),
        query: "dana".into(),
        more: false,
        others: vec![dc2.clone(), dc2.clone()],
        unreached: vec!["dc3.studio.example: it didn't answer".into()],
    });
    answer(&mut s, &id, "dana", &[("Dana", "dana@studio.example")]);
    assert_eq!((s.ldap_named(&id), s.directory_people("dana").len()), ([dc2.clone()].as_slice(), 1));
    assert_eq!(s.directory_errors("dana"), ["Studio: dc3.studio.example: it didn't answer"]);
    assert!(s.ldap_directories()[0].others.is_empty());
    s.run("ldap.update", &json!({"directory": id, "others": [dc2, {"host": "old.example", "port": 389, "security": "none"}]})).unwrap();
    assert_eq!(s.ldap_directories()[0].others, [dc2], "the one without encryption left out");
    assert!(s.ldap_named(&id).is_empty());
    for wrong in [json!("dc2"), json!([{"host": "a/b", "port": 1, "security": "tls"}]), json!([{"host": "a", "port": 0, "security": "tls"}])] {
        assert!(s.run("ldap.update", &json!({"directory": id, "others": wrong})).is_err(), "{wrong}");
    }
    s.run("ldap.update", &json!({"directory": id, "host": "other.example"})).unwrap();
    assert!(s.ldap_directories()[0].others.is_empty());
}

#[test]
fn everyone_is_asked_for_only_when_wanted() {
    let mut s = sample_session("ldap-all");
    let id = studio(&mut s);
    let all = |s: &mut Session| s.take_jobs().into_iter().find_map(|j| if let Job::SearchLdap { all, .. } = j { Some(all) } else { None });
    let found = |s: &mut Session, more| {
        s.apply(Event::LdapFound { directory: id.clone(), query: "dana".into(), more, others: vec![], unreached: vec![] });
        answer(s, &id, "dana", &[("Dana", "dana@studio.example")]);
    };
    s.look_up_directory("dana", false);
    assert_eq!((all(&mut s), s.address_book_more("all", "dana")), (Some(false), None));
    found(&mut s, true);
    assert_eq!(s.address_book_more("all", "dana"), Some(true));
    assert_eq!(s.run("contact.searchDirectory", &json!({"query": "dana", "all": true})).unwrap()["more"], false, "being asked");
    assert_eq!(all(&mut s), Some(true));
    found(&mut s, true);
    assert_eq!(s.address_book_more("all", "dana"), Some(false), "as many as there can be");
    s.look_up_directory("dana", true);
    assert_eq!(all(&mut s), Some(true), "still all of them");
}

/// A portable copy's password stays in memory unless asked; an installed one's is in the
/// keychain, with nothing to choose.
#[test]
fn a_portable_copy_keeps_the_password_when_asked() {
    let mut s = sample_session("ldap-portable");
    let new = json!({"host": "ldap.studio.example", "user": "riley", "password": "pw", "remember": true});
    let id = s.run("ldap.add", &new).unwrap()["directory"].as_str().unwrap().to_string();
    assert_eq!(kept(&mut s)[0].2, None);
    s.portable = true;
    s.run("ldap.update", &json!({"directory": id, "remember": true})).unwrap();
    let jobs = kept(&mut s);
    assert_eq!((jobs.len(), &jobs[0].1, jobs[0].2, s.remembered.contains(&id)), (1, &None, Some(true), true), "the one it has");
    s.run("ldap.update", &json!({"directory": id, "remember": false})).unwrap();
    assert_eq!((kept(&mut s)[0].2, s.remembered.contains(&id)), (Some(false), false));
    s.apply(Event::Remembered { account: id.clone() });
    assert!(s.remembered.contains(&id), "found in this computer's keychain");
    s.run("ldap.remove", &json!({"directory": id})).unwrap();
    assert!(!s.remembered.contains(&id));
    assert_eq!((kept(&mut s)[0].1.as_deref(), kept(&mut s).len()), (Some(""), 0));
}

/// Signed out of or removed, a portable copy keeps nothing of it, nor the next password given
/// unless it's asked to again.
#[test]
fn a_portable_copy_asks_again_after_signing_out() {
    let mut s = sample_session("ldap-portable-out");
    s.portable = true;
    let new = json!({"host": "ldap.studio.example", "user": "riley", "password": "pw", "remember": true});
    let id = s.run("ldap.add", &new).unwrap()["directory"].as_str().unwrap().to_string();
    assert_eq!(kept(&mut s)[0].2, Some(true));
    s.run("ldap.remove", &json!({"directory": id})).unwrap();
    assert_eq!(kept(&mut s)[0].2, Some(false));
}

#[test]
fn a_change_of_sign_in_forgets_the_last() {
    let mut s = sample_session("ldap-change");
    let new = json!({"host": "ldap.studio.example", "user": "riley", "password": "pw"});
    s.run("ldap.add", &new).unwrap();
    s.take_jobs();
    s.run("ldap.update", &json!({"directory": "ldap-1", "signIn": "domain", "password": "pw"})).unwrap();
    let jobs = kept(&mut s);
    assert_eq!((jobs[0].0.sign_in, jobs[0].1.as_deref()), (LdapSignIn::Password, Some("")));
    assert_eq!((jobs[1].0.sign_in, jobs[1].1.as_deref()), (LdapSignIn::Domain, Some("pw")));
}
