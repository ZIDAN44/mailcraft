//! An LDAP directory for the tests, on this computer: a few people, the sign-ins it takes, and
//! what it does wrong when a test asks it to. It answers a search by evaluating the filter it's
//! sent, so what the client asks is checked too, not only what it reads.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::ldap::ber::{self, ENUMERATED, INTEGER, OCTETS, SEQUENCE};
use crate::stream::trust::{ring_provider, test_certs};

/// Someone (or something) in the directory: its name there, and its fields.
#[derive(Clone, Debug, Default)]
pub struct Entry {
    pub dn: String,
    pub fields: Vec<(&'static str, Vec<String>)>,
}

/// A person under `ou=people`.
pub fn person(given: &str, family: &str, mail: &str) -> Entry {
    let one = |s: &str| vec![s.to_string()];
    Entry {
        dn: format!("uid={given},ou=people,dc=studio,dc=example"),
        fields: vec![
            ("objectClass", one("inetOrgPerson")),
            ("cn", one(&format!("{given} {family}"))),
            ("givenName", one(given)),
            ("sn", one(family)),
            ("mail", one(mail)),
            ("title", one("Sound editor")),
            ("ou", one("Post-production")),
        ],
    }
}

/// What it does wrong.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrong {
    #[default]
    Nothing,
    /// Takes a search and never answers it.
    Silent,
    /// Answers a search a byte at a time, for ever.
    Trickles,
    /// Answers a search with entries for ever, whatever limit was asked for.
    Floods,
    /// Hangs up instead of answering a search.
    HangsUp,
    /// Says a search for "slow" took longer than it allows.
    TooLong,
    /// Slips something in after agreeing to STARTTLS, before TLS.
    Injects,
}

pub struct State {
    pub entries: Vec<Entry>,
    /// The user names and passwords it takes.
    pub users: Vec<(String, String)>,
    /// People are found without signing in.
    pub open: bool,
    /// What its root entry says of where its entries are.
    pub contexts: Vec<&'static str>,
    /// Most entries it gives one search, whatever is asked for.
    pub most: usize,
    pub wrong: Wrong,
    /// Searches wait unanswered until the test lets them go (a slow server).
    pub held: bool,
    /// STARTTLS is offered.
    pub starttls: bool,
    /// Each connection and request, in words.
    pub log: Vec<String>,
}

/// The directory, listening.
#[derive(Clone)]
pub struct FakeLdap {
    state: Arc<Mutex<State>>,
    pub port: u16,
}

impl FakeLdap {
    /// One with `entries`, open to anyone; `tls`, encrypted from the first byte.
    pub fn start(entries: Vec<Entry>, tls: bool) -> FakeLdap {
        let state = Arc::new(Mutex::new(State {
            entries,
            users: vec![("uid=riley,ou=people,dc=studio,dc=example".into(), "pw".into())],
            open: true,
            contexts: vec!["cn=config", "dc=studio,dc=example"],
            most: 500,
            wrong: Wrong::Nothing,
            held: false,
            starttls: true,
            log: Vec::new(),
        }));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let shared = state.clone();
        std::thread::spawn(move || {
            for sock in listener.incoming().flatten() {
                let state = shared.clone();
                std::thread::spawn(move || serve(sock, tls, &state));
            }
        });
        FakeLdap { state, port }
    }

    pub fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    /// How many times `what` was done.
    pub fn count(&self, what: &str) -> usize {
        self.state().log.iter().filter(|l| l.starts_with(what)).count()
    }

    /// This directory as the user would add it, asked without a sign-in or encryption.
    pub fn directory(&self) -> mailcraft_model::LdapDirectory {
        mailcraft_model::LdapDirectory {
            id: "ldap-1".into(),
            name: "Studio".into(),
            server: mailcraft_model::ServerConfig { host: "127.0.0.1".into(), port: self.port, security: mailcraft_model::Security::None },
            base: "dc=studio,dc=example".into(),
            user: String::new(),
        }
    }
}

fn encrypted(sock: TcpStream) -> Option<StreamOwned<ServerConnection, TcpStream>> {
    let (chain, key) = test_certs::server_identity();
    let config = ServerConfig::builder_with_provider(ring_provider()).with_safe_default_protocol_versions().unwrap();
    let config = config.with_no_client_auth().with_single_cert(chain, key).unwrap();
    let mut tls = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), sock);
    while tls.conn.is_handshaking() {
        tls.conn.complete_io(&mut tls.sock).ok()?;
    }
    Some(tls)
}

fn serve(mut sock: TcpStream, tls: bool, state: &Mutex<State>) {
    state.lock().unwrap().log.push("connect".into());
    if tls {
        if let Some(mut s) = encrypted(sock) {
            talk(&mut s, true, state);
        }
    } else if talk(&mut sock, false, state)
        && let Some(mut s) = encrypted(sock)
    {
        talk(&mut s, true, state);
    }
}

/// The next message: its number, its operation's tag and contents.
fn message(s: &mut impl Read) -> Option<(i32, u8, Vec<u8>)> {
    let mut head = [0u8; 2];
    s.read_exact(&mut head).ok()?;
    let (more, short) = ber::length_bytes(head[1])?;
    let mut long = vec![0u8; more];
    s.read_exact(&mut long).ok()?;
    let mut body = vec![0u8; if more == 0 { short } else { ber::length(&long)? }];
    s.read_exact(&mut body).ok()?;
    let mut r = ber::Reader::new(&body);
    let id = r.number(INTEGER)?;
    let (tag, contents) = r.next()?;
    Some((id, tag, contents.to_vec()))
}

fn answer(id: i32, op: Vec<u8>) -> Vec<u8> {
    ber::group(SEQUENCE, &[ber::number(INTEGER, id), op])
}

fn result(tag: u8, code: i32, words: &str) -> Vec<u8> {
    ber::group(tag, &[ber::number(ENUMERATED, code), ber::element(OCTETS, b""), ber::element(OCTETS, words.as_bytes())])
}

fn entry(e: &Entry) -> Vec<u8> {
    let fields: Vec<Vec<u8>> = e
        .fields
        .iter()
        .map(|(name, values)| {
            let values: Vec<Vec<u8>> = values.iter().map(|v| ber::element(OCTETS, v.as_bytes())).collect();
            ber::group(SEQUENCE, &[ber::element(OCTETS, name.as_bytes()), ber::group(0x31, &values)])
        })
        .collect();
    ber::group(0x64, &[ber::element(OCTETS, e.dn.as_bytes()), ber::group(SEQUENCE, &fields)])
}

/// Answer what's asked until the client leaves; whether TLS starts next.
fn talk(s: &mut (impl Read + Write), encrypted: bool, state: &Mutex<State>) -> bool {
    let mut signed_in = false;
    let log = |what: String| state.lock().unwrap().log.push(what);
    while let Some((id, tag, contents)) = message(s) {
        let mut r = ber::Reader::new(&contents);
        let out = match tag {
            0x77 => {
                log("starttls".into());
                let (offered, wrong) = {
                    let st = state.lock().unwrap();
                    (st.starttls, st.wrong)
                };
                if !offered {
                    let _ = s.write_all(&answer(id, result(0x78, 2, "unsupported extended operation")));
                    continue;
                }
                let mut out = answer(id, result(0x78, 0, ""));
                if wrong == Wrong::Injects {
                    out.extend(answer(id + 1, result(0x61, 0, "")));
                }
                let _ = s.write_all(&out);
                return true;
            }
            0x60 => {
                let _ = r.number(INTEGER);
                let user = String::from_utf8(r.take(OCTETS).unwrap().to_vec()).unwrap();
                let password = String::from_utf8(r.take(0x80).unwrap().to_vec()).unwrap();
                log(format!("bind {user} {}", if encrypted { "encrypted" } else { "in clear" }));
                // As OpenLDAP: only a whole name can be one.
                let whole = user.is_empty() || user.contains('=');
                signed_in = state.lock().unwrap().users.contains(&(user, password));
                let code = if signed_in {
                    0
                } else if whole {
                    49
                } else {
                    34
                };
                answer(id, result(0x61, code, ""))
            }
            0x63 => {
                let base = String::from_utf8(r.take(OCTETS).unwrap().to_vec()).unwrap();
                let _scope = r.number(ENUMERATED);
                let _aliases = r.number(ENUMERATED);
                let most = r.number(INTEGER).unwrap();
                let _seconds = r.number(INTEGER);
                let _types_only = r.take(ber::BOOLEAN);
                let filter = r.next().unwrap();
                log(format!("search {base}: {}", words(filter)));
                if base.is_empty() {
                    let contexts = state.lock().unwrap().contexts.iter().map(ToString::to_string).collect();
                    let root = Entry { dn: String::new(), fields: vec![("namingContexts", contexts)] };
                    [answer(id, entry(&root)), answer(id, result(0x65, 0, ""))].concat()
                } else {
                    while state.lock().unwrap().held {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let wrong = state.lock().unwrap().wrong;
                    match wrong {
                        Wrong::Silent => continue,
                        Wrong::HangsUp => return false,
                        Wrong::TooLong if words(filter).contains("slow") => answer(id, result(0x65, 3, "")),
                        Wrong::Trickles => {
                            let long = entry(&person(&"n".repeat(2_000), "x", "n@studio.example"));
                            for b in answer(id, long) {
                                if s.write_all(&[b]).and_then(|()| s.flush()).is_err() {
                                    return false;
                                }
                                std::thread::sleep(Duration::from_millis(50));
                            }
                            continue;
                        }
                        Wrong::Floods => {
                            for i in 0u64.. {
                                if s.write_all(&answer(id, entry(&person("Flood", "x", &format!("f{i}@studio.example"))))).is_err() {
                                    return false;
                                }
                            }
                            continue;
                        }
                        Wrong::Nothing | Wrong::Injects | Wrong::TooLong => found(id, &base, most, filter, signed_in, &state.lock().unwrap()),
                    }
                }
            }
            0x42 => {
                log("unbind".into());
                return false;
            }
            _ => return false,
        };
        if s.write_all(&out).and_then(|()| s.flush()).is_err() {
            return false;
        }
    }
    false
}

/// The answer to a search under `base`.
fn found(id: i32, base: &str, most: i32, filter: (u8, &[u8]), signed_in: bool, st: &State) -> Vec<u8> {
    if !base.ends_with("dc=studio,dc=example") {
        return answer(id, result(0x65, 32, "no such object"));
    }
    if !signed_in && !st.open {
        return answer(id, result(0x65, 50, ""));
    }
    let most = st.most.min(usize::try_from(most).unwrap());
    let all: Vec<&Entry> = st.entries.iter().filter(|e| matches(filter, e)).collect();
    let mut out: Vec<u8> = all.iter().take(most).flat_map(|e| answer(id, entry(e))).collect();
    // Another server to ask, as a directory in several parts says.
    out.extend(answer(id, ber::group(0x73, &[ber::element(OCTETS, b"ldap://elsewhere.example/dc=other")])));
    out.extend(answer(id, result(0x65, if all.len() > most { 4 } else { 0 }, "")));
    out
}

/// A filter's elements, in order.
fn parts(contents: &[u8]) -> Vec<(u8, &[u8])> {
    let mut r = ber::Reader::new(contents);
    std::iter::from_fn(|| r.next()).collect()
}

/// A substring filter's field and what it starts with.
fn starts(contents: &[u8]) -> (String, String) {
    let text = |b: &[u8]| String::from_utf8(b.to_vec()).unwrap();
    let mut r = ber::Reader::new(contents);
    let field = text(r.take(OCTETS).unwrap());
    let mut r = ber::Reader::new(r.take(SEQUENCE).unwrap());
    let start = text(r.take(0x80).unwrap());
    assert!(r.next().is_none(), "only a start");
    (field, start)
}

fn matches((tag, contents): (u8, &[u8]), e: &Entry) -> bool {
    match tag {
        0xa0 => parts(contents).into_iter().all(|p| matches(p, e)),
        0xa1 => parts(contents).into_iter().any(|p| matches(p, e)),
        0x87 => e.fields.iter().any(|(n, _)| n.as_bytes() == contents),
        0xa4 => {
            let (field, start) = starts(contents);
            let start = start.to_lowercase();
            e.fields.iter().any(|(n, v)| *n == field && v.iter().any(|v| v.to_lowercase().starts_with(&start)))
        }
        _ => panic!("a filter of {tag:#x}"),
    }
}

/// A filter as text (RFC 4515), for the log.
fn words((tag, contents): (u8, &[u8])) -> String {
    let each = || parts(contents).into_iter().map(words).collect::<String>();
    match tag {
        0xa0 => format!("(&{})", each()),
        0xa1 => format!("(|{})", each()),
        0x87 => format!("({}=*)", String::from_utf8_lossy(contents)),
        0xa4 => {
            let (field, start) = starts(contents);
            let start = start.replace('\\', "\\5c").replace('*', "\\2a").replace('(', "\\28").replace(')', "\\29");
            format!("({field}={start}*)")
        }
        _ => panic!("a filter of {tag:#x}"),
    }
}
