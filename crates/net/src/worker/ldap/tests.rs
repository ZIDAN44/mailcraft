use std::time::Duration;

use mailcraft_model::Security;

use super::routing::NO_THREADS;
use super::*;
use crate::fakes::fake_ldap::{FakeLdap, Wrong, person};
use crate::waiting::{events_until, eventually, until};

const USER: &str = "uid=riley,ou=people,dc=studio,dc=example";

fn pool() -> Pool {
    Pool::new(Store::memory(), Arc::new(MemoryCredentials::default()))
}

fn studio() -> FakeLdap {
    FakeLdap::start(vec![person("Morgan", "Lee", "morgan@studio.example"), person("Zoe", "Park", "zoe@studio.example")], false)
}

/// What directory `id` answers `query` with: the addresses, or why not.
fn answered(events: &[Event], id: &str, query: &str) -> Option<std::result::Result<Vec<String>, String>> {
    events.iter().find_map(|e| match e {
        Event::Directory { account, query: q, people, error, .. } if account == id && q == query => Some(match error {
            Some(e) => Err(e.clone()),
            None => Ok(people.iter().map(|p| p.email.clone()).collect()),
        }),
        _ => None,
    })
}

fn search(pool: &mut Pool, d: &LdapDirectory, query: &str) -> std::result::Result<Vec<String>, String> {
    pool.submit(Job::SearchLdap { directory: d.clone(), query: query.into(), all: false });
    let seen = until(pool, "the directory's answer", |e| matches!(e, Event::Directory { account, query: q, .. } if *account == d.id && q == query));
    answered(&seen, &d.id, query).unwrap()
}

fn check(pool: &mut Pool, d: &LdapDirectory, password: Option<&str>) -> (Checked, bool) {
    pool.submit(Job::CheckLdap { check: 3, directory: d.clone(), password: password.map(|p| Secret(p.into())) });
    let seen = until(pool, "the check", |e| matches!(e, Event::LdapChecked { .. }));
    match seen.last() {
        Some(Event::LdapChecked { check: 3, result, found, .. }) => (result.clone(), *found),
        e => panic!("{e:?}"),
    }
}

fn at(c: &Checked) -> Option<CheckedAt> {
    match c {
        Checked::Failed { at, .. } => Some(*at),
        _ => None,
    }
}

/// Searches share a connection; one the server closed meanwhile is made again, unseen.
#[test]
fn searches_share_a_connection() {
    let server = studio();
    let mut pool = pool();
    let d = server.directory();
    assert_eq!(search(&mut pool, &d, "mor"), Ok(vec!["morgan@studio.example".into()]));
    assert_eq!(search(&mut pool, &d, "zoe"), Ok(vec!["zoe@studio.example".into()]));
    assert_eq!(server.count("connect"), 1);
    server.state().wrong = Wrong::HangsUp;
    assert!(search(&mut pool, &d, "mo").unwrap_err().contains("closed the connection"));
    assert_eq!(server.count("connect"), 2, "tried once more, and no further");
    server.state().wrong = Wrong::Nothing;
    assert_eq!(search(&mut pool, &d, "mor"), Ok(vec!["morgan@studio.example".into()]));
}

/// The password goes through the keychain, to the server and user it was given for alone.
#[test]
fn a_kept_password_goes_where_it_was_given() {
    let (server, other) = (studio(), studio());
    server.state().open = false;
    let mut pool = pool();
    let mut d = server.directory();
    d.user = USER.into();
    let e = search(&mut pool, &d, "zoe").unwrap_err();
    assert!(e.contains("password isn't kept"), "{e}");
    assert_eq!(server.count("connect"), 0, "nothing to sign in with: not connected");
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret("pw".into())), remember: None });
    assert_eq!(search(&mut pool, &d, "zoe"), Ok(vec!["zoe@studio.example".into()]));
    // Another server put in its place: it isn't sent there.
    let mut moved = other.directory();
    (moved.user, moved.server.host) = (USER.into(), "localhost".into());
    assert!(search(&mut pool, &moved, "zoe").unwrap_err().contains("password isn't kept"));
    assert_eq!(other.count("bind"), 0);
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret(String::new())), remember: None });
    assert!(search(&mut pool, &d, "zoe").unwrap_err().contains("password isn't kept"), "forgotten");
}

/// Every search is answered: those waiting behind one that failed, with why, at once.
#[test]
fn a_directory_that_is_down_answers_all_that_wait() {
    let mut pool = pool();
    let mut d = studio().directory();
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    d.server.port = closed.local_addr().unwrap().port();
    drop(closed);
    let typed = ["mor", "morg", "morga", "morgan"];
    for q in typed {
        pool.submit(Job::SearchLdap { directory: d.clone(), query: q.into(), all: false });
    }
    let seen = events_until(&pool, "each answered", |seen| typed.iter().all(|q| answered(seen, "ldap-1", q).is_some()));
    assert!(typed.iter().all(|q| answered(&seen, "ldap-1", q).unwrap().is_err()));
}

/// A slow directory holds up no other, and answers what was typed last first.
#[test]
fn a_slow_directory_holds_up_no_other() {
    let (slow, quick) = (studio(), studio());
    slow.state().held = true;
    let mut pool = pool();
    let (a, mut b) = (slow.directory(), quick.directory());
    b.id = "ldap-2".into();
    let ask = |pool: &mut Pool, q: &str| pool.submit(Job::SearchLdap { directory: a.clone(), query: q.into(), all: false });
    ask(&mut pool, "zo");
    eventually("it's being asked", || slow.count("search") == 1);
    ask(&mut pool, "zoe");
    ask(&mut pool, "zoe p");
    assert!(search(&mut pool, &b, "morgan").is_ok());
    slow.state().held = false;
    let seen = events_until(&pool, "the slow one's", |seen| ["zo", "zoe", "zoe p"].iter().all(|q| answered(seen, "ldap-1", q).is_some()));
    let order: Vec<&str> = seen.iter().filter_map(|e| if let Event::Directory { query, .. } = e { Some(query.as_str()) } else { None }).collect();
    assert_eq!(order, ["zo", "zoe p", "zoe"]);
}

/// Changed while it's being asked: only what it is now answers.
#[test]
fn a_changed_directory_forgets_what_it_was_asked() {
    let (before, after) = (studio(), studio());
    before.state().held = true;
    after.state().entries = vec![person("Zoe", "Quinn", "quinn@studio.example")];
    let mut pool = pool();
    pool.submit(Job::SearchLdap { directory: before.directory(), query: "zoe".into(), all: false });
    eventually("it's being asked", || before.count("search") == 1);
    assert_eq!(search(&mut pool, &after.directory(), "zoe"), Ok(vec!["quinn@studio.example".into()]));
    before.state().held = false;
    // Its thread has read the answer, and left.
    eventually("the connection closed", || before.count("unbind") == 1);
    std::thread::sleep(Duration::from_millis(50));
    assert!(answered(&pool.poll(), "ldap-1", "zoe").is_none());
}

#[test]
fn working_offline_asks_nothing() {
    let server = studio();
    let mut pool = pool();
    pool.submit(Job::WorkOffline { on: true });
    assert!(search(&mut pool, &server.directory(), "zoe").unwrap_err().contains("offline"));
    assert!(matches!(check(&mut pool, &server.directory(), None).0, Checked::Failed { error, .. } if error.contains("offline")));
    assert_eq!(server.count("connect"), 0);
    pool.submit(Job::WorkOffline { on: false });
    assert!(search(&mut pool, &server.directory(), "zoe").is_ok());
}

/// Found in review: what waited as MailCraft went offline was still asked, and an answer left
/// over from before could come after the directory was changed.
#[test]
fn going_offline_asks_nothing_more() {
    let (server, after) = (studio(), studio());
    server.state().held = true;
    let mut pool = pool();
    let d = server.directory();
    for q in ["zo", "zoe", "zoe p"] {
        pool.submit(Job::SearchLdap { directory: d.clone(), query: q.into(), all: false });
        eventually("it's being asked", || server.count("search") == 1);
    }
    pool.submit(Job::WorkOffline { on: true });
    server.state().held = false;
    let seen = events_until(&pool, "each answered", |seen| ["zo", "zoe", "zoe p"].iter().all(|q| answered(seen, "ldap-1", q).is_some()));
    assert!(["zoe", "zoe p"].iter().all(|q| answered(&seen, "ldap-1", q).unwrap().unwrap_err().contains("offline")));
    assert_eq!(server.count("search"), 1);
    // Offline and back while one is being asked, then changed: its answer isn't the new one's.
    pool.submit(Job::WorkOffline { on: false });
    server.state().held = true;
    pool.submit(Job::SearchLdap { directory: d.clone(), query: "zoe".into(), all: false });
    eventually("it's being asked", || server.count("search") == 2);
    pool.submit(Job::WorkOffline { on: true });
    pool.submit(Job::WorkOffline { on: false });
    after.state().entries.clear();
    assert_eq!(search(&mut pool, &after.directory(), "zoe"), Ok(Vec::new()));
    let left = server.count("unbind");
    server.state().held = false;
    eventually("the connection closed", || server.count("unbind") > left);
    std::thread::sleep(Duration::from_millis(50));
    assert!(answered(&pool.poll(), "ldap-1", "zoe").is_none());
}

/// Found in review: one search the directory couldn't do was the answer to all that waited.
#[test]
fn one_searchs_failure_is_its_own() {
    let server = studio();
    server.state().held = true;
    server.state().wrong = Wrong::TooLong;
    let mut pool = pool();
    let d = server.directory();
    for q in ["zoe", "morgan", "slow"] {
        pool.submit(Job::SearchLdap { directory: d.clone(), query: q.into(), all: false });
        eventually("it's being asked", || server.count("search") == 1);
    }
    server.state().held = false;
    let seen = events_until(&pool, "each answered", |seen| ["zoe", "morgan", "slow"].iter().all(|q| answered(seen, "ldap-1", q).is_some()));
    assert!(answered(&seen, "ldap-1", "slow").unwrap().unwrap_err().contains("took longer"));
    assert_eq!(answered(&seen, "ldap-1", "morgan"), Some(Ok(vec!["morgan@studio.example".into()])));
}

/// A keychain that asks the user first, as macOS' may.
#[derive(Default)]
struct Slow(MemoryCredentials);

impl Credentials for Slow {
    fn get(&self, _: &AccountConfig) -> Option<String> {
        None
    }
    fn set(&self, _: &AccountConfig, _: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    fn delete(&self, _: &AccountConfig) {}
    fn get_smtp(&self, _: &AccountConfig) -> Option<String> {
        None
    }
    fn set_smtp(&self, _: &AccountConfig, _: &str) -> std::result::Result<(), String> {
        Ok(())
    }
    fn delete_smtp(&self, _: &AccountConfig) {}
    fn get_secret(&self, account: &AccountConfig, what: &str) -> Option<String> {
        self.0.get_secret(account, what)
    }
    fn set_secret(&self, account: &AccountConfig, what: &str, secret: &str) -> std::result::Result<(), String> {
        std::thread::sleep(Duration::from_millis(400));
        self.0.set_secret(account, what, secret)
    }
    fn delete_secret(&self, account: &AccountConfig, what: &str) {
        std::thread::sleep(Duration::from_millis(400));
        self.0.delete_secret(account, what);
    }
}

/// Found in review: the window stood still while the keychain asked the user. What's searched
/// next waits for the password instead, and so does closing MailCraft.
#[test]
fn a_slow_keychain_holds_up_only_its_directory() {
    let server = studio();
    server.state().open = false;
    let creds = Arc::new(Slow::default());
    let mut pool = Pool::new(Store::memory(), creds.clone());
    let mut d = server.directory();
    d.user = USER.into();
    let asked = Instant::now();
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret("pw".into())), remember: None });
    assert!(asked.elapsed() < Duration::from_millis(200), "{:?}", asked.elapsed());
    assert_eq!(search(&mut pool, &d, "mor"), Ok(vec!["morgan@studio.example".into()]));
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret("new".into())), remember: None });
    drop(pool);
    assert_eq!(creds.get_secret(&keeper(&d), &d.secret_name()), Some("new".into()));
}

/// Found in review: on a Mac, and after a lost graphics device, MailCraft ends once the pool is
/// shut down, with nothing dropped.
#[test]
fn a_slow_keychain_is_waited_for_at_shutdown() {
    let creds = Arc::new(Slow::default());
    let mut pool = Pool::new(Store::memory(), creds.clone());
    let mut d = studio().directory();
    d.user = USER.into();
    let kept = || creds.get_secret(&keeper(&d), &d.secret_name());
    for (given, after) in [("pw", Some("pw")), ("", None)] {
        pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret(given.into())), remember: None });
        pool.shutdown();
        assert_eq!(kept().as_deref(), after);
    }
}

/// Riley's certificate, on a card that refuses every PIN.
fn refusing_card() -> CertificateKey {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../smime/testdata/riley.pem");
    let pem = std::fs::read_to_string(path).unwrap();
    let pem = pem.split("-----BEGIN CERTIFICATE-----").nth(1).unwrap().split("-----END").next().unwrap();
    let cert = crate::hex(&mailcraft_mime::decode_base64(pem).unwrap());
    let held = serde_json::json!({ "kind": "card", "module": "test: a card that refuses every PIN", "token": "t", "id": "01" });
    CertificateKey { chain: vec![cert], held: Some(held), pin: Some(Secret("1234".into())), ..Default::default() }
}

/// Signed in to with a certificate, its key from the keychain; one whose card refuses the PIN kept
/// forgets it at once.
#[test]
fn a_certificate_is_kept_and_its_wrong_pin_forgotten() {
    let creds = Arc::new(MemoryCredentials::default());
    let mut pool = Pool::new(Store::memory(), creds.clone());
    let server = FakeLdap::start(vec![person("Zoe", "Park", "zoe@studio.example")], true);
    server.state().asks_certificate = true;
    let mut d = server.directory();
    d.server.security = Security::Tls;
    d.sign_in = LdapSignIn::Certificate;
    d.certificate = Some(mailcraft_model::LdapCertificate { name: "Riley".into(), fingerprint: "AB".into() });
    assert!(search(&mut pool, &d, "zoe").unwrap_err().contains("choose it again"));
    let key = refusing_card();
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret(serde_json::to_string(&key).unwrap())), remember: None });
    // The test server's certificate isn't this computer's to trust, so it's the proof that's asked.
    let keychain = pool.ldap_keychain();
    let Ok(Proof::Certificate(me)) = proof(&d, None, &keychain) else { panic!("no certificate") };
    let e = (me.sign)(mailcraft_smime::key::Signing::Sha256, &[0; 32]).unwrap_err();
    assert!(e.contains("refused its PIN"), "{e}");
    // Not tried again with it, by this connection or the next.
    assert_eq!((me.sign)(mailcraft_smime::key::Signing::Sha256, &[0; 32]).unwrap_err(), e);
    let kept: CertificateKey = serde_json::from_str(&keychain.kept(&d).unwrap()).unwrap();
    assert!(kept.pin.is_none() && kept.held.is_some());
}

/// A wrong PIN of a certificate only being tried isn't tried again, nor kept once it's saved.
#[test]
fn a_wrong_pin_being_tried_is_not_kept() {
    let mut pool = pool();
    let mut d = studio().directory();
    d.sign_in = LdapSignIn::Certificate;
    d.certificate = Some(mailcraft_model::LdapCertificate { name: "Riley".into(), fingerprint: "AB".into() });
    let key = serde_json::to_string(&refusing_card()).unwrap();
    let keychain = pool.ldap_keychain();
    let sign = |given: Option<String>| {
        let Ok(Proof::Certificate(me)) = proof(&d, given, &keychain) else { panic!("no certificate") };
        (me.sign)(mailcraft_smime::key::Signing::Sha256, &[0; 32]).unwrap_err()
    };
    assert!(sign(Some(key.clone())).contains("refused its PIN"));
    assert!(!sign(Some(key.clone())).contains("refused its PIN"), "asked for, not tried again");
    // Typed again, it's the user's to try; another PIN isn't that one.
    pool.pin_typed(&Secret("9".into()));
    assert!(!sign(Some(key.clone())).contains("refused its PIN"));
    pool.pin_typed(&Secret("1234".into()));
    assert!(sign(Some(key.clone())).contains("refused its PIN"));
    assert_eq!(keychain.kept(&d), None, "a try keeps nothing");
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret(key)), remember: None });
    let kept: CertificateKey = serde_json::from_str(&keychain.kept(&d).unwrap()).unwrap();
    assert!(kept.pin.is_none() && kept.held.is_some());
}

/// A wrong password isn't tried again with each letter typed, until it's given again.
#[test]
fn a_refused_password_waits_for_another() {
    let server = studio();
    server.state().users.clear();
    let mut pool = pool();
    let mut d = server.directory();
    d.user = USER.into();
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret("pw".into())), remember: None });
    for typed in ["zo", "zoe", "zoe p"] {
        assert!(search(&mut pool, &d, typed).unwrap_err().contains("refused"));
    }
    assert_eq!(server.count("bind"), 1);
    server.state().users.push((USER.into(), "new".into()));
    // Another password tried and not saved says nothing of the one kept.
    assert_eq!(check(&mut pool, &d, Some("new")).0, Checked::Ok);
    assert!(search(&mut pool, &d, "zoe").is_err());
    assert_eq!(server.count("bind"), 2);
    pool.submit(Job::LdapPassword { directory: d.clone(), password: Some(Secret("new".into())), remember: None });
    assert_eq!(search(&mut pool, &d, "zoe").unwrap().len(), 1);
}

/// More people than were shown, and the servers left out, are told before the answer.
#[test]
fn what_was_left_out_is_told() {
    let server = studio();
    server.state().most = 1;
    let mut pool = pool();
    let mut d = server.directory();
    server.state().entries.push(person("Zoe", "Quinn", "quinn@studio.example"));
    let told = |pool: &mut Pool, d: &LdapDirectory, all| {
        pool.submit(Job::SearchLdap { directory: d.clone(), query: "zoe".into(), all });
        let seen = until(pool, "the answer", |e| matches!(e, Event::Directory { .. }));
        let n = answered(&seen, "ldap-1", "zoe").unwrap().unwrap().len();
        seen.into_iter().find_map(|e| if let Event::LdapFound { more, others, .. } = e { Some((n, more, others.len())) } else { None }).unwrap()
    };
    assert_eq!(told(&mut pool, &d, false), (1, true, 1));
    assert_eq!(told(&mut pool, &d, true), (2, false, 1));
    // A change to what it finds is asked anew.
    d.filter = "(sn=Quinn)".into();
    assert_eq!(told(&mut pool, &d, false), (1, false, 1));
    assert_eq!(server.count("connect"), 2);
}

/// No thread to be had: answered all the same.
#[test]
fn without_a_thread_it_is_said() {
    let server = studio();
    let mut pool = pool();
    NO_THREADS.with(|n| n.set(true));
    let e = search(&mut pool, &server.directory(), "zoe").unwrap_err();
    let (checked, _) = check(&mut pool, &server.directory(), None);
    NO_THREADS.with(|n| n.set(false));
    assert!(e.contains("no thread could be started") && at(&checked).is_some(), "{e}");
}

/// A check says where the fix is.
#[test]
fn a_check_says_what_to_fix() {
    let server = studio();
    let mut pool = pool();
    let d = server.directory();
    assert_eq!(check(&mut pool, &d, None), (Checked::Ok, true));
    server.state().entries.clear();
    assert_eq!(check(&mut pool, &d, None), (Checked::Ok, false), "no one there");
    let with = |f: &dyn Fn(&mut LdapDirectory)| {
        let mut d = d.clone();
        f(&mut d);
        d
    };
    let mut says = |d: &LdapDirectory, password: Option<&str>| at(&check(&mut pool, d, password).0);
    assert_eq!(says(&with(&|d| d.base = "dc=elsewhere".into()), None), Some(CheckedAt::SearchBase));
    assert_eq!(says(&with(&|d| d.user = USER.into()), Some("wrong")), Some(CheckedAt::Password));
    assert_eq!(says(&with(&|d| d.user = USER.into()), None), Some(CheckedAt::Password), "none typed, none kept");
    assert_eq!(says(&with(&|d| d.user = USER.into()), Some("pw")), None);
    assert_eq!(says(&with(&|d| d.server.host = "nowhere.invalid".into()), None), Some(CheckedAt::Server));
    server.state().starttls = false;
    assert_eq!(says(&with(&|d| d.server.security = Security::StartTls), None), Some(CheckedAt::Security));
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = closed.local_addr().unwrap().port();
    drop(closed);
    assert_eq!(says(&with(&|d| d.server.port = port), None), Some(CheckedAt::Port));
}
