//! Issue #536: an LDAP directory, on real servers (OpenLDAP; a Samba domain for how Active
//! Directory answers). Run by hand:
//!
//! ```text
//! SSL_CERT_FILE=<ca.pem> MAILCRAFT_REAL_LDAP="38389 38636 38390 38637 mc-ldap-closed" \
//!   cargo test -p mailcraft-cli --test real_ldap -- --ignored --nocapture --test-threads 1
//! ```
//!
//! `<ca.pem>` holds the authorities the servers' certificates (for `localhost`) are from; the
//! ports, on 127.0.0.1, are two servers' LDAP and LDAPS, each `dc=studio,dc=example` with
//! `ou=people` (each person's password `pw`): Riley Moreno and Dana Whitfield (each with a title
//! and `ou`), Zoë Müller, `Star (*) \\ Man`, `Dana Nomail` with no address, and 400 `Crowd
//! Person`s. The first lets anyone read, up to 500 entries a search; the second, which runs in
//! the Docker container named last, only who signs in, up to 20. The first has a referral to the
//! second under `ou=people`, over LDAPS, and only the second has Farah Holm. Both ask for a
//! client certificate and take `CN=riley` as Riley: `MAILCRAFT_REAL_LDAP_CERTS` is the folder
//! with `riley.p12` (its password `pw`).
//!
//! `MAILCRAFT_REAL_LDAP_NAMED="<LDAP port> <LDAPS port>"` is a third as the first is, but referring
//! to `ldap://localhost/ou=people,dc=studio,dc=example`, no port given: the second is then on
//! ports 389 and 636 too.
//!
//! The domain's tests take `MAILCRAFT_REAL_AD="<LDAP port> <LDAPS port> <user> <password>"`, its
//! people `Dana Whitfield <dana@studio.example>` and 250 `Crowd Person`s among them, and for
//! Kerberos `MAILCRAFT_KDC`, with `ldap/localhost` one of the server's names.
//!
//! `MAILCRAFT_REAL_LDAP_KERBEROS="<LDAP port> <LDAPS port> <user> <password>"` is a directory as
//! the first is, but signed in to with MIT's Kerberos alone (SASL's GSSAPI, with GSS-SPNEGO
//! beside it or not): run `only_kerberos` by itself, `MAILCRAFT_KDC` being its domain's.
//!
//! `MAILCRAFT_REAL_AD_LDS="<LDAP port> <LDAPS port> <COMPUTER\user> <password> <name> <password>"`
//! is Microsoft's own directory server without a domain (Active Directory Lightweight Directory
//! Services), `DC=studio,DC=example`, with Dana and 1200 `Crowd Person`s: a Windows account of its
//! computer, and one of its own people, whose password it takes only encrypted.

mod ad_lds;
mod sign_ins;

#[path = "../support/servers.rs"]
mod servers;

mod profile;

use std::process::Command;
use std::time::{Duration, Instant};

use mailcraft_engine::model::{Checked, CheckedAt, Event};
use serde_json::{Value, json};
use servers::App;

const RILEY: &str = "uid=riley,ou=people,dc=studio,dc=example";

struct Setup {
    open: (u16, u16),
    closed: (u16, u16),
    container: String,
}

fn setup() -> Option<Setup> {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_LDAP") else {
        eprintln!("MAILCRAFT_REAL_LDAP isn't set: skipped");
        return None;
    };
    let mut words = v.split_whitespace();
    let mut pair = || Some((words.next()?.parse().ok()?, words.next()?.parse().ok()?));
    // One that can't be read fails, rather than pass with nothing tried.
    let (open, closed) = (pair().expect("two ports"), pair().expect("two more ports"));
    Some(Setup { open, closed, container: words.next().expect("the container's name").to_string() })
}

/// How a check with these params goes, and whether someone was found.
fn check(app: &mut App, params: &Value) -> (Checked, bool) {
    let n = app.s.run("ldap.check", params).unwrap()["check"].as_u64().unwrap();
    app.pump(60, "checked", |_, e| matches!(e, Event::LdapChecked { check, .. } if *check == n));
    let c = app.s.ldap_check().unwrap();
    let mut shown = params.clone();
    shown["password"] = json!("...");
    println!("{shown}: {c:?}");
    (c.result.clone().unwrap(), c.found)
}

fn failed(c: &Checked) -> (CheckedAt, String) {
    match c {
        Checked::Failed { at, error, .. } => (*at, error.clone()),
        c => panic!("{c:?}"),
    }
}

/// Who a search finds, and why it couldn't.
fn look(app: &mut App, query: &str) -> (Vec<String>, Vec<String>) {
    app.s.look_up_directory(query, true);
    app.pump(60, query, |_, e| matches!(e, Event::Directory { query: q, .. } if *q == query.to_lowercase()));
    let found = app.s.directory_people(query).into_iter().map(|a| a.email).collect();
    let errors = app.s.directory_errors(query);
    println!("{query}: {found:?} {errors:?}");
    (found, errors)
}

#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn real_people_are_found() {
    let Some(s) = setup() else { return };
    for (security, port) in [("none", s.open.0), ("starttls", s.open.0), ("tls", s.open.1)] {
        let mut app = App::open(&format!("ldap-open-{security}"), "pw");
        let new = json!({"host": "localhost", "port": port, "security": security, "name": "Studio"});
        // With no search base: where the server says.
        assert_eq!(check(&mut app, &new), (Checked::Ok, true), "{security}");
        app.s.run("ldap.add", &new).unwrap();
        // One with no address isn't anyone to write to.
        assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"]);
        assert_eq!(app.s.directory_details("dana@studio.example"), Some(("Colourist", "Post-production")));
        // By a family name, two words in either order, an address, and past ASCII.
        for (query, who) in [("moreno", "riley"), ("moreno riley", "riley"), ("riley@studio", "riley"), ("zoë", "zoe"), ("müll", "zoe")] {
            assert_eq!(look(&mut app, query).0, [format!("{who}@studio.example")], "{query}");
        }
        // What's typed is only ever text: a filter's own letters find who has them, no one else.
        assert_eq!(look(&mut app, "star (*)").0, ["star@studio.example"]);
        for query in ["*", "dan*", "*)(uid=*", "a)(|(mail=*", "\\2a\\2a", "\u{0}\u{0}\u{0}"] {
            assert!(look(&mut app, query).0.is_empty(), "{query}");
        }
        // Far more than are asked for: the first hundred, and the next search goes on as usual.
        let (crowd, errors) = look(&mut app, "crowd");
        assert!((50..=100).contains(&crowd.len()) && errors.is_empty(), "{} {errors:?}", crowd.len());
        assert_eq!(look(&mut app, "whitfield").0, ["dana@studio.example"]);
    }
}

#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn real_sign_ins_and_mistakes_say_what_to_fix() {
    let Some(s) = setup() else { return };
    let mut app = App::open("ldap-closed", "pw");
    let base = "ou=people,dc=studio,dc=example";
    let with = |more: Value| {
        let mut p = json!({"host": "localhost", "port": s.closed.1, "security": "tls", "base": base, "user": RILEY, "password": "pw"});
        if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
            p.extend(more);
        }
        p
    };
    for (security, port) in [("tls", s.closed.1), ("starttls", s.closed.0), ("none", s.closed.0)] {
        assert_eq!(check(&mut app, &with(json!({"security": security, "port": port}))), (Checked::Ok, true), "{security}");
    }
    let wrong = [
        (json!({"password": "wrong"}), CheckedAt::Password),
        (json!({"user": "uid=nobody,dc=studio,dc=example"}), CheckedAt::Password),
        (json!({"user": "riley"}), CheckedAt::Password),
        (json!({"base": "ou=nowhere,dc=studio,dc=example"}), CheckedAt::SearchBase),
        (json!({"base": "not a base"}), CheckedAt::SearchBase),
        // Its certificate is for `localhost`, not this address: said, never asked about.
        (json!({"host": "127.0.0.1"}), CheckedAt::Security),
        // Nothing there; TLS where there's none, and none where there's TLS.
        (json!({"port": 1}), CheckedAt::Port),
        (json!({"port": s.closed.0}), CheckedAt::Security),
        (json!({"host": "ldap.studio.invalid"}), CheckedAt::Server),
    ];
    for (more, at) in wrong {
        let (c, found) = check(&mut app, &with(more.clone()));
        assert_eq!((failed(&c).0, found), (at, false), "{more}: {c:?}");
    }
    let (c, _) = check(&mut app, &with(json!({"port": s.closed.0})));
    assert!(failed(&c).1.contains("SSL/TLS is usually on port 636"), "{c:?}");
    // LDAPS spoken to without encryption: hung up on, or no LDAP.
    let (c, _) = check(&mut app, &with(json!({"security": "none"})));
    assert!(!c.passed(), "{c:?}");

    // Twenty at most a search: those are given.
    app.s.run("ldap.add", &with(json!({"name": "Closed"}))).unwrap();
    let (crowd, errors) = look(&mut app, "crowd");
    assert!(!crowd.is_empty() && crowd.len() <= 20 && errors.is_empty(), "{} {errors:?}", crowd.len());
}

/// A server that stops answering, one restarted, and one that's gone: said in good time, never
/// holding the rest up, and found again once it's back.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn a_real_server_that_stops_is_left_and_found_again() {
    let Some(s) = setup() else { return };
    let docker = |does: &str| assert!(Command::new("docker").args([does, &s.container]).status().unwrap().success(), "docker {does}");
    let mut app = App::open("ldap-slow", "pw");
    let new = json!({"host": "localhost", "port": s.closed.1, "user": RILEY, "password": "pw", "name": "Closed"});
    app.s.run("ldap.add", &new).unwrap();
    assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"]);
    // Silent, on the connection kept and on a new one.
    docker("pause");
    let start = Instant::now();
    let (found, errors) = look(&mut app, "riley");
    docker("unpause");
    assert!(found.is_empty() && errors.len() == 1 && start.elapsed() < Duration::from_secs(45), "{errors:?} {:?}", start.elapsed());
    assert_eq!(look(&mut app, "riley").0, ["riley@studio.example"], "back");
    // Restarted under the connection kept: the next search doesn't notice.
    docker("restart");
    std::thread::sleep(Duration::from_secs(8));
    assert_eq!(look(&mut app, "moreno").0, ["riley@studio.example"]);
    docker("stop");
    let (_, errors) = look(&mut app, "dana w");
    docker("start");
    std::thread::sleep(Duration::from_secs(8));
    assert_eq!(errors.len(), 1, "{errors:?}");
}

/// Samba's domain controller, which answers as Active Directory does: signed in to by the
/// user's name in the domain, only encrypted, its people under the domain it names itself.
#[test]
#[ignore = "needs the domain in MAILCRAFT_REAL_AD"]
fn a_real_domains_people_are_found() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_AD") else {
        eprintln!("MAILCRAFT_REAL_AD isn't set: skipped");
        return;
    };
    let words: Vec<&str> = v.split_whitespace().collect();
    let [ldap, ldaps, user, password] = words.as_slice() else { panic!("{v}") };
    let (ldap, ldaps): (u16, u16) = (ldap.parse().unwrap(), ldaps.parse().unwrap());
    let mut app = App::open("ldap-domain", "pw");
    let params = |port: u16, security: &str| json!({"host": "localhost", "port": port, "security": security, "user": user, "password": password});
    assert_eq!(check(&mut app, &params(ldaps, "tls")), (Checked::Ok, true));
    assert_eq!(check(&mut app, &params(ldap, "starttls")), (Checked::Ok, true));
    assert_eq!(failed(&check(&mut app, &params(ldap, "none")).0).0, CheckedAt::Security, "a password in clear is refused");
    let nobody = json!({"host": "localhost", "port": ldaps});
    assert!(!check(&mut app, &nobody).0.passed(), "no one looks anyone up without signing in");
    app.s.run("ldap.add", &params(ldaps, "tls")).unwrap();
    assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"]);
    assert_eq!(app.s.directory_details("dana@studio.example"), Some(("Colourist", "Post-production")));
}
