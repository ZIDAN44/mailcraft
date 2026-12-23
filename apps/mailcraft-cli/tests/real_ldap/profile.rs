//! An organisation's LDAP directory kept on several servers (issue #536), from its profile's
//! entry to the server the first one refers to being asked. It needs no real server, so it runs
//! with the other tests.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

use mailcraft_engine::model::Event;
use mailcraft_engine::policy::Organisation;
use serde_json::json;

use super::App;

/// Answers each search on this connection with `url` as where to go on (RFC 4511 §4.5.3), and no
/// one of its own.
fn refers(mut s: TcpStream, url: &str) {
    let element = |tag: u8, contents: &[u8]| [&[tag, u8::try_from(contents.len()).unwrap()], contents].concat();
    let mut b = [0u8; 4096];
    while let Ok(n @ 1..) = s.read(&mut b) {
        // The request's number, whole in one read here: after its length, of one byte or more.
        let at = 2 + if b[1] & 0x80 == 0 { 0 } else { usize::from(b[1] & 0x7f) };
        let id = element(2, &b[at + 2..at + 2 + usize::from(b[at + 1])]);
        let kind = b[at + id.len()];
        if kind != 0x63 {
            continue;
        }
        assert!(n > at);
        let done = element(0x65, &[0x0a, 1, 0, 4, 0, 4, 0]);
        for op in [element(0x73, &element(4, url.as_bytes())), done] {
            s.write_all(&element(0x30, &[id.clone(), op].concat())).unwrap();
        }
    }
}

/// `dc2`, allowed on port 636, is asked there when the first server names it with no port, which
/// reads as 389 where that one is; allowed on a port of its own, it isn't.
#[test]
fn a_profiles_other_server_is_asked_where_it_was_allowed() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let first = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for s in listener.incoming().map_while(Result::ok) {
            std::thread::spawn(move || refers(s, "ldap://127.0.0.1/ou=people,dc=studio"));
        }
    });
    let asked = |other: &str| {
        let profile =
            json!({"directories": [{"name": "Staff", "server": format!("127.0.0.1:{first}:none"), "base": "dc=studio", "others": [other]}]});
        let mut app = App::open("directories", "pw");
        let o = Organisation::from_sources(vec![("test".into(), profile, true)]);
        assert!(o.ignored.is_empty(), "{:?}", o.ignored);
        app.s.set_organisation(o);
        app.s.look_up_directory("dana", true);
        let mut found = None;
        app.pump(60, "dana", |_, e| match e {
            Event::LdapFound { others, unreached, .. } => {
                found = Some((others.clone(), unreached.clone()));
                false
            }
            Event::Directory { query, .. } => query == "dana",
            _ => false,
        });
        found.unwrap()
    };
    // Nothing answers there, or a directory of this computer's own that isn't trusted: said.
    let (others, unreached) = asked("127.0.0.1:636");
    assert!(others.is_empty() && matches!(unreached.as_slice(), [e] if e.contains("127.0.0.1")), "{others:?} {unreached:?}");
    let (others, unreached) = asked("127.0.0.1:1636");
    assert!(others.len() == 1 && unreached.is_empty(), "{others:?} {unreached:?}");
}
