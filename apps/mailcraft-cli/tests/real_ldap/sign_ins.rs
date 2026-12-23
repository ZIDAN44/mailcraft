//! The other ways to sign in (a certificate, a Windows account by Kerberos or NTLM, with TLS and
//! without), a filter, more people than one answer's, and a directory kept on two servers.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use super::*;

fn domain() -> Option<(u16, u16, String, String)> {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_AD") else {
        eprintln!("MAILCRAFT_REAL_AD isn't set: skipped");
        return None;
    };
    let words: Vec<&str> = v.split_whitespace().collect();
    let [ldap, ldaps, user, password] = words.as_slice() else { panic!("{v}") };
    Some((ldap.parse().unwrap(), ldaps.parse().unwrap(), user.to_string(), password.to_string()))
}

/// Everyone found for `query`, past the first answer.
pub(super) fn all_of(app: &mut App, query: &str) -> (usize, Value) {
    let more = app.s.run("contact.searchDirectory", &json!({"query": query, "all": true})).unwrap();
    app.pump(60, query, |_, e| matches!(e, Event::Directory { query: q, .. } if q == query));
    println!("{query}: {} of all, {more}, {:?}", app.s.directory_people(query).len(), app.s.directory_errors(query));
    (app.s.directory_people(query).len(), more)
}

/// Riley's certificate signs in as Riley; one from an authority the directory doesn't know
/// doesn't, nor any without encryption.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn a_real_certificate_signs_in() {
    let Some(s) = setup() else { return };
    let certs = std::env::var("MAILCRAFT_REAL_LDAP_CERTS").expect("the folder with riley.p12");
    let mut app = App::open("ldap-certificate", "pw");
    let take = |app: &mut App, path: &str, password: &str| {
        app.s.run("ldap.certificate", &json!({"path": path, "password": password})).unwrap()["certificate"].clone()
    };
    let base = "ou=people,dc=studio,dc=example";
    for (security, port) in [("tls", s.closed.1), ("starttls", s.closed.0)] {
        let with =
            |c: &Value| json!({"host": "localhost", "port": port, "security": security, "base": base, "signIn": "certificate", "certificate": c});
        let riley = take(&mut app, &format!("{certs}/riley.p12"), "pw");
        assert_eq!(check(&mut app, &with(&riley)), (Checked::Ok, true), "{security}");
        app.s.run("ldap.add", &with(&riley)).unwrap();
        assert_eq!(look(&mut app, "farah").0, ["farah@studio.example"], "{security}");
        app.s.run("ldap.remove", &json!({"directory": app.s.ldap_directories()[0].id.clone()})).unwrap();
        let stranger = take(&mut app, concat!(env!("CARGO_MANIFEST_DIR"), "/../../crates/smime/testdata/signs-in.p12"), "secret");
        let (c, _) = check(&mut app, &with(&stranger));
        assert_eq!(failed(&c).0, CheckedAt::Password, "{security}: {c:?}");
    }
    let clear = json!({"host": "localhost", "port": s.closed.0, "security": "none", "signIn": "certificate"});
    assert!(app.s.run("ldap.check", &clear).is_err(), "only over an encrypted connection");
}

/// The filter narrows who's found, and what's typed can't widen it again.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn a_real_filter_narrows_who_is_found() {
    let Some(s) = setup() else { return };
    let mut app = App::open("ldap-filter", "pw");
    let with = |filter: &str| json!({"host": "localhost", "port": s.open.1, "base": "ou=people,dc=studio,dc=example", "filter": filter});
    app.s.run("ldap.add", &with("(|(title=Colourist)(&(sn=M*)(!(title=Producer))))")).unwrap();
    assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"]);
    assert_eq!(look(&mut app, "zo\u{eb}").0, ["zoe@studio.example"]);
    for query in ["riley", "riley)(title=Producer", "crowd"] {
        assert!(look(&mut app, query).0.is_empty(), "{query}");
    }
    assert_eq!(check(&mut app, &with("(title=Nobody)")), (Checked::Ok, false));
}

/// The first hundred, then everyone, by pages; and where the server gives fewer, those.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn real_people_past_the_first_hundred_are_found() {
    let Some(s) = setup() else { return };
    let mut app = App::open("ldap-pages", "pw");
    app.s.run("ldap.add", &json!({"host": "localhost", "port": s.open.1, "base": "ou=people,dc=studio,dc=example"})).unwrap();
    assert_eq!(look(&mut app, "crowd").0.len(), 100);
    assert_eq!(app.s.address_book_more("all", "crowd"), Some(true));
    assert_eq!(all_of(&mut app, "crowd").0, 400);
    assert_eq!(app.s.address_book_more("all", "crowd"), None, "there are no more");
    app.s.run("ldap.remove", &json!({"directory": "ldap-1"})).unwrap();
    let closed = json!({"host": "localhost", "port": s.closed.1, "user": RILEY, "password": "pw", "base": "ou=people,dc=studio,dc=example"});
    app.s.run("ldap.add", &closed).unwrap();
    let (n, _) = all_of(&mut app, "crowd");
    // That's as many as it gives anyone, and it says there are more.
    assert_eq!(app.s.address_book_more("all", "crowd"), Some(false));
    assert!((1..=20).contains(&n) && app.s.directory_errors("crowd").is_empty(), "{n}");
    if let Some((_, ldaps, user, password)) = domain() {
        let mut app = App::open("ldap-pages-domain", "pw");
        app.s.run("ldap.add", &json!({"host": "localhost", "port": ldaps, "user": user, "password": password})).unwrap();
        assert_eq!(look(&mut app, "crowd").0.len(), 100);
        assert_eq!(all_of(&mut app, "crowd").0, 250);
    }
}

/// Part of the directory is on another server: named, not asked; once allowed, asked and signed
/// in to as the first is.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP"]
fn a_real_referral_waits_for_the_user() {
    let Some(s) = setup() else { return };
    let mut app = App::open("ldap-referral", "pw");
    let new = json!({"host": "localhost", "port": s.open.1, "base": "ou=people,dc=studio,dc=example", "user": RILEY, "password": "pw"});
    assert_eq!(check(&mut app, &new), (Checked::Ok, true));
    let named = app.s.ldap_check().unwrap().others.clone();
    assert_eq!(named.iter().map(|o| (o.host.as_str(), o.port)).collect::<Vec<_>>(), [("localhost", s.closed.1)]);
    app.s.run("ldap.add", &new).unwrap();
    assert!(look(&mut app, "farah").0.is_empty(), "the other server isn't asked");
    app.s.run("ldap.update", &json!({"directory": "ldap-1", "others": named})).unwrap();
    assert_eq!(look(&mut app, "farah").0, ["farah@studio.example"]);
    assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"], "on both, listed once");
}

/// An organisation's other server, named with no port, is asked on the usual port its profile
/// gives, whichever the first server's encryption would have it read as.
#[test]
#[ignore = "needs the LDAP servers in MAILCRAFT_REAL_LDAP_NAMED"]
fn a_real_profiles_other_server_is_asked_as_it_was_allowed() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_LDAP_NAMED") else {
        eprintln!("MAILCRAFT_REAL_LDAP_NAMED isn't set: skipped");
        return;
    };
    let (ldap, ldaps) = v.split_once(' ').expect("two ports");
    for (server, other) in [
        (format!("localhost:{ldaps}:tls"), "localhost:389:starttls"),
        (format!("localhost:{ldap}:starttls"), "localhost:636"),
        (format!("localhost:{ldaps}:tls"), "localhost:389"),
        (format!("localhost:{ldap}:starttls"), "localhost"),
    ] {
        let mut app = App::open("ldap-profile", "pw");
        let directory = json!({"server": server, "others": [other], "base": "ou=people,dc=studio,dc=example", "user": RILEY});
        app.s.set_organisation(mailcraft_engine::policy::Organisation::from_sources(vec![(
            "test".into(),
            json!({"directories": [directory]}),
            true,
        )]));
        let id = app.s.ldap_given()[0].id.clone();
        app.s.run("ldap.update", &json!({"directory": id, "password": "pw"})).unwrap();
        // Only the other one has her.
        assert_eq!(look(&mut app, "farah"), (vec!["farah@studio.example".into()], vec![]), "{server} {other}");
    }
}

/// A Windows account: with TLS, tied to its channel, and without, signed and sealed, which this
/// domain insists on. Kerberos where `MAILCRAFT_KDC` says who to ask, else NTLM.
#[test]
#[ignore = "needs the domain in MAILCRAFT_REAL_AD"]
fn a_real_domain_signs_in_a_windows_account() {
    let Some((ldap, ldaps, user, password)) = domain() else { return };
    let name = user.split('@').next().unwrap();
    // By its address, and the older way, which only NTLM reads.
    for user in [user.clone(), format!("STUDIO\\{name}")] {
        for (security, port) in [("tls", ldaps), ("starttls", ldap), ("none", ldap)] {
            let mut app = App::open(&format!("ldap-windows-{security}"), "pw");
            let new = json!({"host": "localhost", "port": port, "security": security, "signIn": "domain", "user": user, "password": password});
            assert_eq!(check(&mut app, &new), (Checked::Ok, true), "{user} {security}");
            app.s.run("ldap.add", &new).unwrap();
            assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"], "{user} {security}");
            // Several searches, and long answers, on the one sealed connection.
            assert_eq!(all_of(&mut app, "crowd").0, 250, "{user} {security}");
            let mut wrong = new.clone();
            wrong["password"] = json!("wrong");
            assert_eq!(failed(&check(&mut app, &wrong).0).0, CheckedAt::Password, "{user} {security}");
        }
    }
}

/// A directory outside a Windows domain that signs in with Kerberos alone (SASL's GSSAPI, not
/// Windows' own wrapping of it): with TLS and without, where what follows is sealed.
#[test]
#[ignore = "needs the server in MAILCRAFT_REAL_LDAP_KERBEROS"]
fn a_real_server_that_takes_only_kerberos_signs_in() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_LDAP_KERBEROS") else {
        eprintln!("MAILCRAFT_REAL_LDAP_KERBEROS isn't set: skipped");
        return;
    };
    let words: Vec<&str> = v.split_whitespace().collect();
    let [ldap, ldaps, user, password] = words.as_slice() else { panic!("{v}") };
    for (security, port) in [("none", ldap), ("starttls", ldap), ("tls", ldaps)] {
        let mut app = App::open(&format!("ldap-kerberos-{security}"), "pw");
        let port: u16 = port.parse().unwrap();
        let new = json!({"host": "localhost", "port": port, "security": security, "signIn": "domain", "user": user, "password": password});
        assert_eq!(check(&mut app, &new), (Checked::Ok, true), "{security}");
        app.s.run("ldap.add", &new).unwrap();
        assert_eq!(look(&mut app, "dana").0, ["dana@studio.example"], "{security}");
        assert_eq!(all_of(&mut app, "crowd").0, 400, "{security}");
        let mut wrong = new.clone();
        wrong["password"] = json!("wrong");
        assert_eq!(failed(&check(&mut app, &wrong).0).0, CheckedAt::Password, "{security}");
    }
}

/// What someone between MailCraft and the domain does to a sign-in without TLS.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Between {
    /// Takes NTLM's sealing out for the server and puts it back for MailCraft, to go on as the
    /// user on their own.
    Unseal,
    /// Drops the first sealed message after the sign-in, and passes on those after it.
    Drop,
}

/// The offset of NTLM's message of this `kind` in `bytes`.
fn ntlm_at(bytes: &[u8], kind: u8) -> Option<usize> {
    bytes.windows(9).position(|w| w == [b"NTLMSSP\0".as_slice(), &[kind]].concat())
}

/// A connection to `to` with someone on it, and how the server answered each last step of a
/// sign-in (RFC 4511's result code).
pub(super) fn between(to: u16, what: Between) -> (u16, Arc<Mutex<Vec<u8>>>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let codes = Arc::new(Mutex::new(Vec::new()));
    let seen = codes.clone();
    std::thread::spawn(move || {
        for client in listener.incoming().map_while(Result::ok) {
            let (mut client, mut server) = (client, TcpStream::connect(("127.0.0.1", to)).unwrap());
            let (mut from, mut on) = (client.try_clone().unwrap(), server.try_clone().unwrap());
            std::thread::spawn(move || {
                let mut b = [0u8; 65536];
                while let Ok(n @ 1..) = from.read(&mut b) {
                    if let (Between::Unseal, Some(at)) = (what, ntlm_at(&b[..n], 1)) {
                        b[at + 12] &= !0x30;
                    }
                    if on.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
                let _ = on.shutdown(std::net::Shutdown::Both);
            });
            let seen = seen.clone();
            std::thread::spawn(move || {
                let mut b = [0u8; 65536];
                let mut signed_in = false;
                loop {
                    if signed_in && what == Between::Drop {
                        signed_in = false;
                        let mut length = [0u8; 4];
                        if server.read_exact(&mut length).is_err() {
                            break;
                        }
                        let _ = server.read_exact(&mut vec![0u8; u32::from_be_bytes(length).try_into().unwrap()]);
                    }
                    let Ok(n @ 1..) = server.read(&mut b) else { break };
                    if let (Between::Unseal, Some(at)) = (what, ntlm_at(&b[..n], 2)) {
                        b[at + 20] |= 0x30;
                    }
                    // A bind's answer starts with its code; 14 asks for the next step.
                    if let Some(at) = b[..n].windows(2).position(|w| w == [0x0a, 1]).filter(|_| b[0] == 0x30) {
                        if b[at + 2] != 14 {
                            seen.lock().unwrap().push(b[at + 2]);
                        }
                        signed_in = b[at + 2] == 0;
                    }
                    if client.write_all(&b[..n]).is_err() {
                        break;
                    }
                }
                let _ = client.shutdown(std::net::Shutdown::Both);
            });
        }
    });
    (port, codes)
}

/// Without TLS, whoever is between the two gains nothing: an NTLM sign-in changed on its way is
/// refused by the domain itself, and an answer dropped after a sign-in with Kerberos is missed.
#[test]
#[ignore = "needs the domain in MAILCRAFT_REAL_AD"]
fn a_real_sign_in_without_tls_cant_be_tampered_with() {
    let Some((ldap, _, user, password)) = domain() else { return };
    let name = user.split('@').next().unwrap();
    let mut app = App::open("ldap-between", "pw");
    let at = |port: u16, user: &str| json!({"host": "localhost", "port": port, "security": "none", "signIn": "domain", "user": user, "password": password});
    let (port, codes) = between(ldap, Between::Unseal);
    failed(&check(&mut app, &at(port, &format!("STUDIO\\{name}"))).0);
    assert_eq!(*codes.lock().unwrap(), [49], "refused for the changed messages (invalidCredentials)");
    let (port, codes) = between(ldap, Between::Drop);
    let mut d = at(port, &user);
    d["base"] = json!("CN=Users,DC=studio,DC=test");
    app.s.run("ldap.add", &d).unwrap();
    let (found, errors) = look(&mut app, "dana");
    assert_eq!((found.len(), errors.len()), (0, 1), "one who's missed is said to be");
    assert_eq!(codes.lock().unwrap().first(), Some(&0), "and it was signed in to");
}
