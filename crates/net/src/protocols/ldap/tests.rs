use std::io::Cursor;
use std::time::{Duration, Instant};

use super::*;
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
fn vouched(sock: TcpStream, host: &str) -> Result<Stream> {
    let (chain, _) = test_certs::server_identity();
    let prints = [fingerprint(&chain[0])];
    stream::tls_trusting(sock, host, Trusted::pinned(&prints))
}

fn open(d: &LdapDirectory, password: Option<&str>) -> Result<Client> {
    Client::open_with(d, password, Limits::default(), vouched)
}

fn found(c: &mut Client, query: &str) -> Vec<String> {
    let mut names: Vec<String> = c.search(Some(query)).unwrap().into_iter().map(|p| p.email).collect();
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
    let morgan = &c.search(Some("morgan lee")).unwrap()[0];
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
    let e = open(&d, None).unwrap().search(Some("zoe")).unwrap_err();
    assert!(matches!(&e, NetError::Refused(w) if w.contains("fill in the search base")), "{e}");
}

#[test]
fn a_wrong_search_base_says_so() {
    let server = FakeLdap::start(people(), false);
    let mut d = server.directory();
    d.base = "dc=elsewhere".into();
    let e = open(&d, None).unwrap().search(Some("zoe")).unwrap_err();
    assert!(matches!(&e, NetError::Refused(w) if w.contains("nothing at that search base")), "{e}");
}

#[test]
fn a_sign_in_is_taken_or_refused() {
    let server = FakeLdap::start(people(), true);
    server.state().open = false;
    let mut d = server.directory();
    d.server.security = Security::Tls;
    // Without one, this directory shows no one.
    let e = open(&d, None).unwrap().search(Some("zoe")).unwrap_err();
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
        let e = Client::open(&d, Some("pw")).err().unwrap();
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
            let mut c = Client::open_with(&d, None, SHORT, vouched).unwrap();
            let began = Instant::now();
            let e = c.search(Some("zoe")).unwrap_err();
            assert!(e.to_string().contains("didn't answer within"), "{wrong:?}: {e}");
            assert!(began.elapsed() < Duration::from_secs(20), "{wrong:?}: {:?}", began.elapsed());
            assert!(!c.usable(), "{wrong:?}");
        }
        server.state().wrong = Wrong::Floods;
        let mut c = open(&d, None).unwrap();
        assert_eq!(c.search(Some("flood")).unwrap().len(), search::PEOPLE_MAX);
        assert!(!c.usable(), "the rest of the flood isn't read as the next answer");
        server.state().wrong = Wrong::HangsUp;
        let e = open(&d, None).unwrap().search(Some("zoe")).unwrap_err();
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
        let e = Client::open_with(&d, None, Limits { answer, ..SHORT }, stream::tls).err().unwrap();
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
    std::thread::spawn(move || done.send(Client::open(&d, None).is_err()));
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
    assert_eq!(c.search(Some("sam")).unwrap().len(), search::PEOPLE_MAX);
    server.state().most = 20;
    assert_eq!(c.search(Some("sam")).unwrap().len(), 20, "the server's own limit");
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
    let people = open(&server.directory(), None).unwrap().search(Some("ana")).unwrap();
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
    assert_eq!(open(&server.directory(), None).unwrap().search(Some("ana")).unwrap()[0].name, "Ana Lee");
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
    Session::over(Said(Cursor::new(bytes))).people("dc=x", Some("ana"))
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
    }
}
