//! An LDAP directory for the tests, on this computer: a few people, the sign-ins it takes, and
//! what it does wrong when a test asks it to. It answers a search by evaluating the filter it's
//! sent, so what the client asks is checked too, not only what it reads.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use rustls::{ServerConfig, ServerConnection, StreamOwned};

use crate::ldap::ber::{self, ENUMERATED, INTEGER, OCTETS, SEQUENCE};
use crate::ldap::{Layered, spnego};
use crate::ntlm;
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
    /// Takes a Windows sign-in, but won't seal what follows it.
    Unsealed,
    /// Seals its answers with the wrong keys.
    Forged,
    /// Someone on the way takes the sealing out of a Windows sign-in, and puts it back for
    /// MailCraft to see, without the challenge's time.
    Relayed,
    /// Takes a Windows sign-in without proving it was checked.
    Unproved,
    /// Refuses every sign-in, whoever's it is.
    Unwilling,
    /// Gives the first page of a search, and refuses the next.
    OnePage,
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
    /// Who signs in with Windows (NTLM): name, domain and password.
    pub member: (&'static str, &'static str, &'static str),
    /// TLS asks for the client's certificate, and takes any.
    pub asks_certificate: bool,
    /// Only one whose key is RSA.
    pub rsa_alone: bool,
    /// As Active Directory: the certificate alone signs in, and asking for it again is refused.
    pub certificate_signs_in: bool,
    /// The other servers it names after each search's people.
    pub elsewhere: Vec<String>,
    /// It has no one itself: it only names those.
    pub only_elsewhere: bool,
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
            member: ("riley", "CORP", "pw"),
            asks_certificate: false,
            rsa_alone: false,
            certificate_signs_in: false,
            elsewhere: vec!["ldap://elsewhere.example/dc=other".into()],
            only_elsewhere: false,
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
            ..Default::default()
        }
    }
}

/// Takes any certificate a client shows, once it proves its key.
#[derive(Debug)]
struct AnyClient(Arc<rustls::crypto::CryptoProvider>, bool);

impl rustls::server::danger::ClientCertVerifier for AnyClient {
    fn root_hint_subjects(&self) -> &[rustls::DistinguishedName] {
        &[]
    }
    fn client_auth_mandatory(&self) -> bool {
        false
    }
    fn verify_client_cert(
        &self,
        _: &rustls::pki_types::CertificateDer<'_>,
        _: &[rustls::pki_types::CertificateDer<'_>],
        _: rustls::pki_types::UnixTime,
    ) -> Result<rustls::server::danger::ClientCertVerified, rustls::Error> {
        Ok(rustls::server::danger::ClientCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &rustls::pki_types::CertificateDer<'_>,
        dss: &rustls::DigitallySignedStruct,
    ) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(message, cert, dss, &self.0.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        let all = self.0.signature_verification_algorithms.supported_schemes();
        all.into_iter().filter(|s| !self.1 || *s == rustls::SignatureScheme::RSA_PSS_SHA256).collect()
    }
}

fn encrypted(sock: TcpStream, state: &Mutex<State>) -> Option<StreamOwned<ServerConnection, TcpStream>> {
    let (chain, key) = test_certs::server_identity();
    let config = ServerConfig::builder_with_provider(ring_provider()).with_safe_default_protocol_versions().unwrap();
    let (asks, rsa_alone) = {
        let st = state.lock().unwrap();
        (st.asks_certificate, st.rsa_alone)
    };
    let config = if asks { config.with_client_cert_verifier(Arc::new(AnyClient(ring_provider(), rsa_alone))) } else { config.with_no_client_auth() };
    let config = config.with_single_cert(chain, key).unwrap();
    let mut tls = StreamOwned::new(ServerConnection::new(Arc::new(config)).unwrap(), sock);
    while tls.conn.is_handshaking() {
        tls.conn.complete_io(&mut tls.sock).ok()?;
    }
    Some(tls)
}

fn serve(mut sock: TcpStream, tls: bool, state: &Mutex<State>) {
    state.lock().unwrap().log.push("connect".into());
    if tls {
        if let Some(mut s) = encrypted(sock, state) {
            let shown = shown(&s);
            talk(&mut s, Some(shown), state);
        }
    } else if talk(&mut sock, None, state)
        && let Some(mut s) = encrypted(sock, state)
    {
        let shown = shown(&s);
        talk(&mut s, Some(shown), state);
    }
}

/// Whose certificate the client showed, empty for none.
fn shown(s: &StreamOwned<ServerConnection, TcpStream>) -> String {
    let cert = s.conn.peer_certificates().and_then(|c| c.first());
    cert.and_then(|c| mailcraft_smime::cert::info(c).ok()).map(|i| i.name).unwrap_or_default()
}

/// The next message: its number, its operation's tag and contents, and where the page it asks for
/// starts, if it asks for one.
fn message(s: &mut impl Read) -> Option<(i32, u8, Vec<u8>, Option<usize>)> {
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
    // The paging control's value: how many, and from where.
    let page = r.take(0xa0).map(|controls| {
        let mut control = ber::Reader::new(ber::Reader::new(controls).take(SEQUENCE).unwrap());
        assert_eq!(control.take(OCTETS), Some(&b"1.2.840.113556.1.4.319"[..]));
        let mut value = ber::Reader::new(ber::Reader::new(control.take(OCTETS).unwrap()).take(SEQUENCE).unwrap());
        assert_eq!(value.number(INTEGER), Some(100));
        std::str::from_utf8(value.take(OCTETS).unwrap()).unwrap().parse().unwrap_or(0)
    });
    Some((id, tag, contents.to_vec(), page))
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

/// A step of a sign-in answered: how it went, and what the client goes on with.
fn step(id: i32, code: i32, token: &[u8]) -> Vec<u8> {
    let parts = [ber::number(ENUMERATED, code), ber::element(OCTETS, b""), ber::element(OCTETS, b""), ber::element(0x87, token)];
    answer(id, ber::group(0x61, &parts))
}

/// Answer what's asked until the client leaves; whether TLS starts next. `shown`: over TLS, whose
/// certificate the client showed.
fn talk(s: &mut (impl Read + Write), shown: Option<String>, state: &Mutex<State>) -> bool {
    let encrypted = shown.is_some();
    let shown = shown.unwrap_or_default();
    let mut signed_in = !shown.is_empty() && state.lock().unwrap().certificate_signs_in;
    let log = |what: String| state.lock().unwrap().log.push(what);
    let s = &mut Layered::over(s);
    let mut challenge = None;
    // A Windows sign-in's first two messages, as they came and went.
    let (mut hello, mut sent) = (Vec::new(), Vec::new());
    while let Some((id, tag, contents, page)) = message(s) {
        let mut r = ber::Reader::new(&contents);
        let out = match tag {
            0x77 if ber::Reader::new(&contents).take(0x80) == Some(b"1.3.6.1.4.1.4203.1.11.3") => {
                log("whoami".into());
                let who = if signed_in { format!("u:{shown}") } else { "dn:".into() };
                let parts = [ber::number(ENUMERATED, 0), ber::element(OCTETS, b""), ber::element(OCTETS, b""), ber::element(0x8b, who.as_bytes())];
                answer(id, ber::group(0x78, &parts))
            }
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
                let (how, contents) = r.next().unwrap();
                if how == 0xa3 {
                    let mut r = ber::Reader::new(contents);
                    let mechanism = String::from_utf8(r.take(OCTETS).unwrap().to_vec()).unwrap();
                    let token = r.take(OCTETS);
                    log(format!("sign in {mechanism}"));
                    if mechanism == "EXTERNAL" {
                        // As OpenLDAP answers when no name was given: asked for one.
                        if token != Some(b"".as_slice()) {
                            let _ = s.write_all(&step(id, 14, b""));
                            continue;
                        }
                        let already = state.lock().unwrap().certificate_signs_in;
                        signed_in = !already && !shown.is_empty();
                        log(format!("bind {shown} encrypted"));
                        let _ = s.write_all(&step(id, if signed_in { 0 } else { 49 }, b""));
                        continue;
                    }
                    let (wrong, (user, domain, password)) = {
                        let st = state.lock().unwrap();
                        (st.wrong, st.member)
                    };
                    let token = token.unwrap();
                    let Some(asked) = challenge.take() else {
                        // The first step's wrapping holds the hello at its end.
                        let at = token.windows(8).position(|w| w == b"NTLMSSP\0").expect("only NTLM is taken here");
                        hello = token[at..].to_vec();
                        let c = if encrypted || wrong == Wrong::Unsealed {
                            ntlm::make_challenge([9; 8], &[])
                        } else {
                            ntlm::make_sealing_challenge([9; 8])
                        };
                        challenge = ntlm::challenge(&c).ok();
                        let seen = if wrong == Wrong::Relayed {
                            (hello, sent) = (ntlm::with_sealing(&hello, false), ntlm::with_sealing(&c, false));
                            ntlm::with_sealing(&ntlm::make_challenge([9; 8], &[]), true)
                        } else {
                            sent = c.clone();
                            c
                        };
                        let _ = s.write_all(&step(id, 14, &spnego::next(&seen)));
                        continue;
                    };
                    let m = spnego::token(token).unwrap();
                    signed_in = ntlm::verify(&asked, m, user, domain, password);
                    // As a domain controller: without TLS the messages have to be as they were sent.
                    let mut sealed = None;
                    let mut proof = Vec::new();
                    if signed_in && !encrypted {
                        let kinds = spnego::kinds(spnego::NTLM);
                        sealed = ntlm::sealed_by(&hello, &sent, m, user, domain, password)
                            .and_then(|mut s| s.signed_kinds(&kinds, spnego::signature(token)?).then_some(s));
                        signed_in = sealed.is_some();
                        if let Some(s) = sealed.as_mut().filter(|_| wrong != Wrong::Unproved) {
                            proof = spnego::last(b"", &s.sign_kinds(&kinds).unwrap());
                        }
                    }
                    log(format!("bind {domain}\\{user} {}", if encrypted { "encrypted" } else { "sealed" }));
                    let _ = s.write_all(&step(id, if signed_in { 0 } else { 49 }, &proof));
                    if let Some(sealed) = sealed {
                        s.seal(if wrong == Wrong::Forged { sealed.turned() } else { sealed });
                    }
                    continue;
                }
                assert_eq!(how, 0x80);
                let password = String::from_utf8(contents.to_vec()).unwrap();
                log(format!("bind {user} {}", if encrypted { "encrypted" } else { "in clear" }));
                // As OpenLDAP: only a whole name can be one.
                let whole = user.is_empty() || user.contains('=');
                signed_in = state.lock().unwrap().users.contains(&(user, password));
                let code = if state.lock().unwrap().wrong == Wrong::Unwilling {
                    53
                } else if signed_in {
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
                        Wrong::OnePage if page.is_some_and(|from| from > 0) => answer(id, result(0x65, 53, "")),
                        Wrong::OnePage
                        | Wrong::Unwilling
                        | Wrong::Nothing
                        | Wrong::Injects
                        | Wrong::TooLong
                        | Wrong::Unsealed
                        | Wrong::Forged
                        | Wrong::Relayed
                        | Wrong::Unproved => found(id, &base, (most, page), filter, signed_in, &state.lock().unwrap()),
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
fn found(id: i32, base: &str, (most, page): (i32, Option<usize>), filter: (u8, &[u8]), signed_in: bool, st: &State) -> Vec<u8> {
    if !base.ends_with("dc=studio,dc=example") {
        return answer(id, result(0x65, 32, "no such object"));
    }
    if !signed_in && !st.open {
        return answer(id, result(0x65, 50, ""));
    }
    let elsewhere: Vec<Vec<u8>> = st.elsewhere.iter().map(|url| ber::element(OCTETS, url.as_bytes())).collect();
    if st.only_elsewhere {
        let parts = [ber::number(ENUMERATED, 10), ber::element(OCTETS, b""), ber::element(OCTETS, b""), ber::group(0xa3, &elsewhere)];
        return answer(id, ber::group(0x65, &parts));
    }
    let all: Vec<&Entry> = st.entries.iter().filter(|e| matches(filter, e)).collect();
    let from = page.unwrap_or(0);
    // A page at a time, or as many as one search may have.
    let most = if page.is_some() { 100 } else { st.most.min(usize::try_from(most).unwrap()) };
    let left = all.len().saturating_sub(from + most);
    let mut out: Vec<u8> = all.iter().skip(from).take(most).flat_map(|e| answer(id, entry(e))).collect();
    // The other servers to ask, as a directory in several parts says.
    out.extend(elsewhere.into_iter().flat_map(|url| answer(id, ber::group(0x73, &[url]))));
    if page.is_none() {
        out.extend(answer(id, result(0x65, if left > 0 { 4 } else { 0 }, "")));
        return out;
    }
    let next = if left > 0 { (from + most).to_string() } else { String::new() };
    let value = ber::group(SEQUENCE, &[ber::number(INTEGER, 0), ber::element(OCTETS, next.as_bytes())]);
    let control = ber::group(SEQUENCE, &[ber::element(OCTETS, b"1.2.840.113556.1.4.319"), ber::element(OCTETS, &value)]);
    out.extend(ber::group(SEQUENCE, &[ber::number(INTEGER, id), result(0x65, 0, ""), ber::group(0xa0, &[control])]));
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
        0xa2 => !matches(parts(contents)[0], e),
        0xa3 => {
            let (field, value) = (parts(contents)[0].1, parts(contents)[1].1);
            e.fields.iter().any(|(n, v)| n.as_bytes() == field && v.iter().any(|v| v.as_bytes().eq_ignore_ascii_case(value)))
        }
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
        0xa2 => format!("(!{})", each()),
        0xa3 => format!("({}={})", String::from_utf8_lossy(parts(contents)[0].1), String::from_utf8_lossy(parts(contents)[1].1)),
        0x87 => format!("({}=*)", String::from_utf8_lossy(contents)),
        0xa4 => {
            let (field, start) = starts(contents);
            let start = start.replace('\\', "\\5c").replace('*', "\\2a").replace('(', "\\28").replace(')', "\\29");
            format!("({field}={start}*)")
        }
        _ => panic!("a filter of {tag:#x}"),
    }
}
