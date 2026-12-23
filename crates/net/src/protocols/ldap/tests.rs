use std::io::Cursor;
use std::time::{Duration, Instant};

use super::*;

mod sign_ins;
use crate::fakes::fake_ldap::{Entry, FakeLdap, Wrong, person};
use crate::stream::Trusted;
use crate::stream::trust::{fingerprint, test_certs};

const USER: &str = "uid=riley,ou=people,dc=studio,dc=example";

/// Limits a test can wait out.
const SHORT: Limits = Limits { connect: Duration::from_secs(10), sign_in: Duration::from_millis(800), answer: Duration::from_millis(800) };

fn people() -> Vec<Entry> {
    vec![
        person("Morgan", "Lee", "morgan@studio.example"),
        person("Ana", "Morgenstern", "ana@studio.example"),
        person("Zoe", "Park", "zoe@studio.example"),
        Entry { dn: "cn=Printer,dc=studio,dc=example".into(), fields: vec![("cn", vec!["Morgan's printer".into()])] },
    ]
}

/// The test server's certificate taken, as the computer's own authorities would vouch for it.
fn vouched(sock: TcpStream, host: &str, shown: Option<stream::Shown>) -> Result<Stream> {
    let (chain, _) = test_certs::server_identity();
    let prints = [fingerprint(&chain[0])];
    stream::tls_showing_trusted(sock, host, Trusted::pinned(&prints), shown)
}

fn open(d: &LdapDirectory, password: Option<&str>) -> Result<Directory> {
    Directory::open_with(d, password.map_or(Proof::None, |p| Proof::Password(p.into())), &Watch::default(), Limits::default(), vouched)
}

fn found(c: &mut Directory, query: &str) -> Vec<String> {
    let mut names: Vec<String> = c.search(Some(query), false).unwrap().people.into_iter().map(|p| p.email).collect();
    names.sort();
    names
}

#[test]
fn people_are_found_by_the_start_of_a_name_or_an_address() {
    let server = FakeLdap::start(people(), false);
    let mut c = open(&server.directory(), None).unwrap();
    // A first name, a family name; never what has no address (the printer).
    assert_eq!(found(&mut c, "morg"), ["ana@studio.example", "morgan@studio.example"]);
    assert_eq!(found(&mut c, "Lee, Morgan"), ["morgan@studio.example"], "the family name first");
    assert_eq!(found(&mut c, "morgan le"), ["morgan@studio.example"]);
    assert_eq!(found(&mut c, "zoe@"), ["zoe@studio.example"]);
    assert_eq!(found(&mut c, "nobody"), [""; 0]);
    assert_eq!(found(&mut c, " , ; "), [""; 0]);
    let morgan = &c.search(Some("morgan lee"), false).unwrap().people[0];
    assert_eq!((morgan.name.as_str(), morgan.title.as_str(), morgan.department.as_str()), ("Morgan Lee", "Sound editor", "Post-production"));
    assert!(c.usable());
    drop(c);
    assert_eq!((server.count("connect"), server.count("bind")), (1, 0), "one connection, and no sign-in where there's no user name");
}

/// What's typed is looked for as it is: nothing in it is a filter's (RFC 4515).
#[test]
fn nothing_typed_changes_what_is_asked() {
    let server = FakeLdap::start(people(), false);
    let mut c = open(&server.directory(), None).unwrap();
    for typed in ["*", "*)(uid=*", "a*b", "\\2a", ")(|(cn=*", "\u{0}morgan*"] {
        assert_eq!(found(&mut c, typed), [""; 0], "{typed:?}");
    }
    server.state().entries.push(person("(Star*)", "Lee", "star@studio.example"));
    assert_eq!(found(&mut c, "(star*)"), ["star@studio.example"]);
    let log = server.state().log.clone();
    let asked = log.iter().find(|l| l.contains("uid=")).unwrap();
    assert!(asked.contains("(cn=\\2a\\29\\28uid=\\2a*)"), "{asked}");
}

#[test]
fn a_directory_without_a_search_base_is_asked_for_its_own() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    d.base = String::new();
    let mut c = open(&d, None).unwrap();
    assert_eq!(found(&mut c, "zoe"), ["zoe@studio.example"]);
    assert_eq!(found(&mut c, "ana"), ["ana@studio.example"]);
    assert_eq!(server.count("search :"), 1, "asked once, and not its settings' (cn=config): {:?}", server.state().log);
    server.state().contexts = vec!["cn=config"];
    let e = open(&d, None).unwrap().search(Some("zoe"), false).unwrap_err();
    assert!(matches!(&e, NetError::Refused(w) if w.contains("fill in the search base")), "{e}");
}

#[test]
fn a_wrong_search_base_says_so() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    d.base = "dc=elsewhere".into();
    let e = open(&d, None).unwrap().search(Some("zoe"), false).unwrap_err();
    assert!(matches!(&e, NetError::Refused(w) if w.contains("nothing at that search base")), "{e}");
}

#[test]
fn a_sign_in_is_taken_or_refused() {
    let server = FakeLdap::start(people(), true);
    server.state().open = false;
    let mut d = server.directory();
    d.server.security = Security::Tls;
    // Without one, this directory shows no one.
    let e = open(&d, None).unwrap().search(Some("zoe"), false).unwrap_err();
    assert!(matches!(e, NetError::Auth(_)), "{e}");
    d.user = USER.into();
    assert_eq!(found(&mut open(&d, Some("pw")).unwrap(), "zoe"), ["zoe@studio.example"]);
    let e = open(&d, Some("wrong")).err().unwrap();
    assert!(matches!(&e, NetError::Auth(w) if w.contains("refused the user name or password")), "{e}");
    // Not a name the directory can read: the user name's fault, never the search base's.
    d.user = "riley".into();
    let e = open(&d, Some("pw")).err().unwrap();
    assert!(matches!(&e, NetError::Auth(w) if w.contains("can't read that user name")), "{e}");
    d.user = USER.into();
    // An empty password would be no sign-in at all, taken by some servers for one that went well.
    let before = server.count("bind");
    for none in [None, Some("")] {
        assert!(matches!(open(&d, none), Err(NetError::Auth(_))));
    }
    assert_eq!(server.count("bind"), before, "never sent");
}

/// Microsoft's servers refuse with a wrong password's code what isn't one, and say so in their
/// words (these are AD LDS's own): never said to be the password, nor remembered as a wrong one.
#[test]
fn what_microsoft_refuses_is_told_from_a_wrong_password() {
    let of = |words: &str| refused(&Outcome { code: 49, words: words.into(), named: Vec::new(), value: Vec::new() });
    let (error, end) = ("AcceptSecurityContext error, data", "v65f4");
    let clear = of(&format!("8009030C: LdapErr: DSID-0C0905B4, comment: {error} 202d, {end}"));
    assert!(matches!(&clear, NetError::Tls(w) if w.contains("asks for an encrypted connection")), "{clear}");
    let other = of(&format!("80090346: LdapErr: DSID-0C09079C, comment: {error} 80090346, {end}"));
    assert!(matches!(&other, NetError::Tls(w) if w.contains("isn't the one MailCraft made")), "{other}");
    assert!(!wrong_password(&clear) && !wrong_password(&other));
    assert!(wrong_password(&of(&format!("8009030C: LdapErr: DSID-0C09079C, comment: {error} 52e, {end}"))));
}

/// STARTTLS: the sign-in only once encrypted; without it, or with something slipped in before it,
/// no sign-in at all, rather than one in clear.
#[test]
fn starttls_comes_before_the_sign_in() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    (d.server.security, d.user) = (Security::StartTls, USER.into());
    assert_eq!(found(&mut open(&d, Some("pw")).unwrap(), "zoe"), ["zoe@studio.example"]);
    assert_eq!((server.count(&format!("bind {USER} encrypted")), server.count("bind")), (1, 1));
    server.state().wrong = Wrong::Injects;
    assert!(matches!(open(&d, Some("pw")), Err(NetError::Tls(_))));
    server.state().starttls = false;
    let e = open(&d, Some("pw")).err().unwrap();
    assert!(matches!(&e, NetError::Tls(w) if w.contains("doesn't offer STARTTLS")), "{e}");
    assert_eq!(server.count("bind"), 1);
}

/// A certificate no authority vouches for ends it, before the sign-in: a directory has none of
/// a mail account's exceptions.
#[test]
fn the_certificate_is_checked() {
    let tls = FakeLdap::start(people(), true);
    let plain = FakeLdap::start(people(), false);
    for (server, security) in [(&tls, Security::Tls), (&plain, Security::StartTls)] {
        let mut d = server.directory();
        (d.server.security, d.user) = (security, USER.into());
        let e = Directory::open(&d, Proof::Password("pw".into()), &Watch::default()).err().unwrap();
        assert!(matches!(&e, NetError::Tls(w) if w.contains("an authority this computer doesn't trust")), "{e}");
        assert_eq!(server.count("bind"), 0);
    }
}

/// SSL/TLS asked of the port STARTTLS is on: the server hangs up, and what's said is which port.
#[test]
fn ssl_on_the_wrong_port_says_which_it_is() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    d.server.security = Security::Tls;
    let e = open(&d, None).err().unwrap();
    assert!(matches!(&e, NetError::Tls(w) if w.contains("SSL/TLS is usually on port 636")), "{e}");
}

/// The words a certificate for other names is refused with are for a directory, not for a mail
/// account's settings.
#[test]
fn a_certificate_for_other_names_is_said_for_a_directory() {
    let words = stream::not_for_this_name("ldap.studio.example", &["DnsName(\"dc1.studio.example\")".into()]);
    let e = in_a_directorys_words(NetError::Tls(words), "ldap.studio.example").to_string();
    assert!(e.contains("is for dc1.studio.example, not for ldap.studio.example"), "{e}");
    assert!(!e.contains("mail") && !e.contains("account"), "{e}");
}

/// Silent, trickling, flooding or hanging up: each ends in the time it has, with what's wrong.
#[test]
fn a_directory_that_misbehaves_is_left() {
    for encrypted in [false, true] {
        let server = FakeLdap::start(people(), encrypted);
        let mut d = server.directory();
        d.server.security = if encrypted { Security::Tls } else { Security::None };
        for wrong in [Wrong::Silent, Wrong::Trickles] {
            server.state().wrong = wrong;
            let mut c = Directory::open_with(&d, Proof::None, &Watch::default(), SHORT, vouched).unwrap();
            let began = Instant::now();
            let e = c.search(Some("zoe"), false).unwrap_err();
            assert!(e.to_string().contains("didn't answer within"), "{wrong:?}: {e}");
            assert!(began.elapsed() < Duration::from_secs(20), "{wrong:?}: {:?}", began.elapsed());
            assert!(!c.usable(), "{wrong:?}");
        }
        server.state().wrong = Wrong::Floods;
        let mut c = open(&d, None).unwrap();
        assert_eq!(c.search(Some("flood"), false).unwrap().people.len(), search::PEOPLE_MAX);
        assert!(!c.usable(), "the rest of the flood isn't read as the next answer");
        server.state().wrong = Wrong::HangsUp;
        let e = open(&d, None).unwrap().search(Some("zoe"), false).unwrap_err();
        assert!(matches!(e, NetError::Closed(_)), "{e}");
    }
}

/// A server that takes the connection and says nothing as TLS begins.
#[test]
fn a_server_that_never_begins_is_left() {
    let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let server = FakeLdap::start(Vec::new(), false);
    let mut d = server.directory();
    (d.server.port, d.server.security) = (silent.local_addr().unwrap().port(), Security::Tls);
    // Also where a search's time is shorter than the sign-in's: it isn't the one that counts here.
    for answer in [SHORT.answer, Duration::from_millis(100)] {
        let e = Directory::open_with(&d, Proof::None, &Watch::default(), Limits { answer, ..SHORT }, stream::tls_showing).err().unwrap();
        assert!(matches!(&e, NetError::Io(w) if w.to_string().contains("didn't answer within")), "{e}");
    }
}

/// Found in review: a server that hangs up as TLS begins is asked once more what it takes, and
/// one that answered that a byte at a time held the search for hours, past every limit.
#[test]
fn a_server_that_hangs_up_then_trickles_is_left() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut d = FakeLdap::start(Vec::new(), false).directory();
    (d.server.port, d.server.security) = (listener.local_addr().unwrap().port(), Security::Tls);
    std::thread::spawn(move || {
        let (mut first, _) = listener.accept().unwrap();
        let _ = first.read(&mut [0u8; 1024]);
        drop(first);
        let (mut second, _) = listener.accept().unwrap();
        let _ = second.write_all(&[0x16, 3, 3, 0x40, 0]);
        while second.write_all(&[0]).is_ok() {
            std::thread::sleep(Duration::from_millis(500));
        }
    });
    let (done, waiting) = std::sync::mpsc::channel();
    std::thread::spawn(move || done.send(Directory::open(&d, Proof::None, &Watch::default()).is_err()));
    assert_eq!(waiting.recv_timeout(Duration::from_secs(30)), Ok(true));
}

/// A name that can't be reached in time: said so.
#[test]
fn connecting_has_its_time_too() {
    let e = limit::connected("nowhere.invalid", 389, Duration::ZERO).err().unwrap();
    assert!(e.to_string().contains("didn't answer within"), "{e}");
}

/// More people than one search gives: those that came are shown.
#[test]
fn too_many_people_are_as_many_as_come() {
    let many = (0..300).map(|i| person("Sam", &format!("No{i}"), &format!("sam{i}@studio.example"))).collect();
    let server = FakeLdap::start(many, false);
    let mut c = open(&server.directory(), None).unwrap();
    let first = c.search(Some("sam"), false).unwrap();
    assert_eq!((first.people.len(), first.more), (search::PEOPLE_MAX, true));
    server.state().most = 20;
    let first = c.search(Some("sam"), false).unwrap();
    assert_eq!((first.people.len(), first.more), (20, true), "the server's own limit");
    let one = c.search(Some("sam no299"), false).unwrap();
    assert_eq!((one.people.len(), one.more), (1, false));
    // All of them, on request: a page at a time, whatever one search may have.
    let all = c.search(Some("sam"), true).unwrap();
    assert_eq!((all.people.len(), all.more), (300, false));
    assert!(c.usable());
    let more = (0..1_200).map(|i| person("Kim", &format!("No{i}"), &format!("kim{i}@studio.example")));
    server.state().entries.extend(more);
    let all = c.search(Some("kim"), true).unwrap();
    assert_eq!((all.people.len(), all.more), (search::PEOPLE_ALL, true), "capped");
    assert_eq!(server.count("connect"), 1);
}

/// The user's own filter narrows who's found, whatever is typed; one that can't be read finds no
/// one, rather than those it was to leave out.
#[test]
fn a_filter_narrows_who_is_found() {
    let mut boss = person("Morgan", "Ames", "ames@studio.example");
    boss.fields[5].1 = vec!["Producer".into()];
    let server = FakeLdap::start([people(), vec![boss]].concat(), false);
    let mut d = server.directory();
    d.filter = "(!(title=Producer))".into();
    let mut c = open(&d, None).unwrap();
    assert_eq!(found(&mut c, "morgan"), ["morgan@studio.example"]);
    assert_eq!(found(&mut c, ")(title=*"), [""; 0]);
    assert!(server.state().log.iter().any(|l| l.contains("(&(mail=*)(!(title=Producer))(|(cn=morgan*)")), "{:?}", server.state().log);
    d.filter = "title=Producer".into();
    assert_eq!(found(&mut open(&d, None).unwrap(), "morgan"), ["ames@studio.example"]);
    d.filter = "(title=Producer".into();
    let e = open(&d, None).err().unwrap();
    assert!(matches!(&e, NetError::Refused(w) if w.starts_with("The search filter's brackets")), "{e}");
}

/// Another server the directory names is asked, and signed in to, only once the user allows it.
#[test]
fn another_server_is_asked_only_when_allowed() {
    let (server, other) = (FakeLdap::start(people(), false), FakeLdap::start(vec![person("Morgan", "Oslo", "oslo@studio.example")], false));
    let at = |port: u16| mailcraft_model::ServerConfig { host: "127.0.0.1".into(), port, security: Security::None };
    let mut d = server.directory();
    d.user = USER.into();
    // The other one names this one back, and itself.
    let url = |port: u16| format!("ldap://127.0.0.1:{port}/dc=studio,dc=example??sub");
    server.state().elsewhere = vec![url(other.port), "ldap://ForestDnsZones.studio.example/DC=ForestDnsZones,DC=studio".into()];
    other.state().elsewhere = vec![url(server.port), url(other.port)];
    let mut c = open(&d, Some("pw")).unwrap();
    let a = c.search(Some("morgan"), false).unwrap();
    assert_eq!((a.people.len(), a.others.as_slice()), (1, [at(other.port)].as_slice()));
    assert_eq!(other.count("connect"), 0, "never without the user's say");
    d.others = vec![at(other.port)];
    let mut c = open(&d, Some("pw")).unwrap();
    for _ in 0..2 {
        let a = c.search(Some("morgan"), false).unwrap();
        let emails: Vec<&str> = a.people.iter().map(|p| p.email.as_str()).collect();
        assert_eq!((emails.as_slice(), a.others.len(), a.unreached.len()), (["morgan@studio.example", "oslo@studio.example"].as_slice(), 0, 0));
    }
    assert_eq!((other.count("connect"), other.count(&format!("bind {USER}"))), (1, 1), "its connection is kept too");
    // One with no one itself.
    server.state().only_elsewhere = true;
    let a = c.search(Some("morgan"), false).unwrap();
    assert!(a.refused.is_none() && a.people.len() == 1, "{a:?}");
    d.others.clear();
    let a = open(&d, Some("pw")).unwrap().search(Some("morgan"), false).unwrap();
    assert!(matches!(&a.refused, Some(NetError::Refused(w)) if w.contains("another server")) && a.others == [at(other.port)], "{a:?}");
    // One that's down: the others' people are shown, and which wasn't asked is said.
    server.state().only_elsewhere = false;
    d.others = vec![at(other.port)];
    other.state().users.clear();
    let a = open(&d, Some("pw")).unwrap().search(Some("morgan"), false).unwrap();
    assert_eq!((a.people.len(), a.unreached.len()), (1, 1));
    assert!(a.unreached[0].starts_with("127.0.0.1: "), "{:?}", a.unreached);
}

/// A server named without a place in it is searched where the directory itself is: where the
/// directory said, when the user gave no search base.
#[test]
fn another_server_is_searched_in_the_same_place() {
    let (server, other) = (FakeLdap::start(people(), false), FakeLdap::start(vec![person("Morgan", "Oslo", "oslo@studio.example")], false));
    let mut d = server.directory();
    d.base.clear();
    d.others = vec![mailcraft_model::ServerConfig { host: "127.0.0.1".into(), port: other.port, security: Security::None }];
    server.state().elsewhere = vec![format!("ldap://127.0.0.1:{}/", other.port)];
    let a = open(&d, None).unwrap().search(Some("morgan"), false).unwrap();
    assert_eq!((a.people.len(), a.unreached.len()), (2, 0), "{a:?}");
    assert_eq!(other.count("search dc=studio,dc=example:"), 1, "{:?}", other.state().log);
}

/// A password a server refused isn't sent to it again, by this search or the next: it could lock
/// the account.
#[test]
fn a_refused_password_is_sent_once() {
    let (server, other) = (FakeLdap::start(people(), false), FakeLdap::start(Vec::new(), false));
    let mut d = server.directory();
    d.user = USER.into();
    d.others = vec![mailcraft_model::ServerConfig { host: "127.0.0.1".into(), port: other.port, security: Security::None }];
    server.state().elsewhere = (0..4).map(|i| format!("ldap://127.0.0.1:{}/ou=part{i},dc=studio,dc=example", other.port)).collect();
    other.state().users.clear();
    let watch = Watch::default();
    let again = || Directory::open_with(&d, Proof::Password("pw".into()), &watch, Limits::default(), vouched);
    for _ in 0..2 {
        let a = again().unwrap().search(Some("morgan"), false).unwrap();
        assert_eq!((a.people.len(), a.unreached.len()), (1, 4), "each part left out is said");
    }
    assert_eq!(other.count("bind"), 1);
    // Nor to the directory's own server; tried in its settings and taken, it's asked again.
    server.state().users.clear();
    let e = again().err().unwrap().to_string();
    assert_eq!(again().err().unwrap().to_string(), e);
    assert_eq!(server.count("bind"), 3);
    server.state().users.push((USER.into(), "pw".into()));
    watch.tried_again(&Watch::default());
    assert!(again().is_ok());
}

/// A refusal of another kind passes, and says nothing of the password: it's tried again.
#[test]
fn a_server_unwilling_for_a_moment_is_asked_again() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    d.user = USER.into();
    server.state().wrong = Wrong::Unwilling;
    let watch = Watch::default();
    let again = || Directory::open_with(&d, Proof::Password("pw".into()), &watch, Limits::default(), vouched);
    assert!(matches!(again().err(), Some(NetError::Auth(_))));
    server.state().wrong = Wrong::Nothing;
    assert!(again().is_ok());
}

/// Once it's changed, removed, or MailCraft works offline, no other server is asked.
#[test]
fn a_directory_given_up_on_asks_no_other_server() {
    let (server, other) = (FakeLdap::start(people(), false), FakeLdap::start(people(), false));
    let mut d = server.directory();
    d.others = vec![mailcraft_model::ServerConfig { host: "127.0.0.1".into(), port: other.port, security: Security::None }];
    server.state().elsewhere = vec![format!("ldap://127.0.0.1:{}/dc=studio,dc=example", other.port)];
    for how in [|w: &Watch| w.offline.clone(), |w: &Watch| w.over.clone()] {
        let watch = Watch::default();
        let mut c = Directory::open_with(&d, Proof::None, &watch, Limits::default(), vouched).unwrap();
        how(&watch).store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(c.search(Some("morgan"), false).unwrap().people.len(), 1);
    }
    assert_eq!(other.count("connect"), 0);
}

/// A later page refused doesn't lose the people of the ones before it.
#[test]
fn the_pages_that_came_are_shown() {
    let many = (0..300).map(|i| person("Sam", &format!("No{i}"), &format!("sam{i}@studio.example"))).collect();
    let server = FakeLdap::start(many, false);
    server.state().wrong = Wrong::OnePage;
    let all = open(&server.directory(), None).unwrap().search(Some("sam"), true).unwrap();
    assert_eq!((all.people.len(), all.more), (100, true));
}

/// What a signature takes of its own person.
#[test]
fn a_persons_numbers_and_office_are_read() {
    let mut e = person("Ana", "Lee", "ana@studio.example");
    let more = [("telephoneNumber", "+47 1"), ("mobile", "+47 2"), ("physicalDeliveryOfficeName", "Room 4"), ("o", "Studio AS")];
    e.fields.extend(more.map(|(n, v)| (n, vec![v.to_string()])));
    let server = FakeLdap::start(vec![e], false);
    let p = open(&server.directory(), None).unwrap().search(Some("ana"), false).unwrap().people.remove(0);
    assert_eq!([p.phone, p.mobile, p.office, p.company], ["+47 1", "+47 2", "Room 4", "Studio AS"]);
}

/// What a directory holds goes into messages: only plain addresses, words on one line, and no
/// more of either than fits.
#[test]
fn an_entrys_fields_are_kept_plain() {
    let mut odd = person("Ana", "Lee", "ana@studio.example");
    odd.fields[1].1 = vec!["Ana\r\nBcc: all@studio.example\u{0}\u{202E}\u{2028}".into()];
    odd.fields[4].1 = [
        "ana@studio.example",
        "ANA@studio.example",
        "x@y.example>\r\nBcc: z@y.example",
        "a@b@c",
        "no address",
        "@studio.example",
        "a@x.example,b@x.example",
        "team:a@x.example",
        "a\u{202E}b@x.example",
        "a\u{200B}b@x.example",
        "second@studio.example",
    ]
    .map(String::from)
    .to_vec();
    odd.fields[4].1.push(format!("{}@studio.example", "l".repeat(400)));
    odd.fields[5].1 = vec!["t".repeat(5_000)];
    let server = FakeLdap::start(vec![odd], false);
    let people = open(&server.directory(), None).unwrap().search(Some("ana"), false).unwrap().people;
    let addresses: Vec<&str> = people.iter().map(|p| p.email.as_str()).collect();
    assert_eq!(addresses, ["ana@studio.example", "second@studio.example"]);
    assert_eq!(people[0].name, "AnaBcc: all@studio.example");
    assert_eq!(people[0].title.len(), 256);
}

/// A name in an entry's parts, where it has no whole one.
#[test]
fn a_name_is_made_of_its_parts() {
    let mut e = person("Ana", "Lee", "ana@studio.example");
    e.fields.remove(1);
    let server = FakeLdap::start(vec![e], false);
    assert_eq!(open(&server.directory(), None).unwrap().search(Some("ana"), false).unwrap().people[0].name, "Ana Lee");
}

/// A stream of a server's bytes, what the client says left.
struct Said(Cursor<Vec<u8>>);

impl Read for Said {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for Said {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn hears(bytes: Vec<u8>) -> Result<(Vec<DirectoryPerson>, bool)> {
    let wanted = Wanted { base: "dc=x", query: Some("ana"), filter: None, all: false };
    Session::over(Said(Cursor::new(bytes))).people(&wanted).map(|p| (p.people, p.whole))
}

#[test]
fn malformed_answers_are_errors() {
    let done = |id: i32, code: i32, words: &[u8]| {
        let o = ber::group(op::DONE, &[ber::number(ber::ENUMERATED, code), ber::element(ber::OCTETS, b""), ber::element(ber::OCTETS, words)]);
        ber::group(ber::SEQUENCE, &[ber::number(ber::INTEGER, id), o])
    };
    assert_eq!(hears(done(1, 0, b"")).unwrap(), (Vec::new(), true));
    // An answer to a search given up on is left; the one asked for is taken.
    assert_eq!(hears([done(7, 49, b""), done(1, 0, b"")].concat()).unwrap(), (Vec::new(), true));
    assert!(matches!(hears(done(0, 52, b"shutting down")), Err(NetError::Closed(w)) if w == "shutting down"));
    for (what, bytes) in [
        ("another protocol", b"HTTP/1.1 400 Bad Request\r\n\r\n".to_vec()),
        ("no length", vec![0x30, 0x80, 0, 0]),
        ("four gigabytes", vec![0x30, 0x84, 0xff, 0xff, 0xff, 0xff]),
        ("an empty message", vec![0x30, 0]),
        ("a number alone", vec![0x30, 3, 2, 1, 1]),
        ("an answer cut short", vec![0x30, 5, 2, 1, 1, 0x65, 0]),
    ] {
        assert!(matches!(hears(bytes), Err(NetError::Protocol(_))), "{what}");
    }
    assert!(matches!(hears(vec![0x30, 0x20, 2, 1]), Err(NetError::Closed(_))), "ended in the middle");
    // Entries nested deep in one another are one entry that can't be read.
    let mut nested = Vec::new();
    for _ in 0..2_000 {
        nested = ber::element(ber::SEQUENCE, &nested);
    }
    let entry = ber::group(ber::SEQUENCE, &[ber::number(ber::INTEGER, 1), ber::element(op::ENTRY, &nested)]);
    assert_eq!(hears([entry, done(1, 0, b"")].concat()).unwrap(), (Vec::new(), true));
}

proptest::proptest! {
    /// Any bytes at all end in an answer or an error.
    #[test]
    fn any_answer_ends(bytes in proptest::collection::vec(proptest::prelude::any::<u8>(), 0..400)) {
        let _ = hears(bytes.clone());
        let mut s = Session::over(Said(Cursor::new([ber::element(ber::SEQUENCE, &bytes), bytes].concat())));
        let _ = s.sign_in("me", "pw");
        let _ = s.base();
        let _ = s.people(&Wanted { base: "dc=x", query: Some("ana"), filter: None, all: true });
    }
}
