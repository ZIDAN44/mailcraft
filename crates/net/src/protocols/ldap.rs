//! People looked up in an LDAP directory (issue #536): a small client of MailCraft's own for
//! LDAPv3 (RFC 4511), of only what that takes: a sign-in with a password, a Windows account or a
//! certificate, or none ([`sign_in`]); TLS from the first byte or by STARTTLS; and one search for
//! people by the start of their names or address, read in pages when all are wanted. It never
//! writes to a directory, and asks another server it names only when the user has allowed that one
//! ([`servers`]).
//!
//! What a server sends is hostile: each message, what one search takes in all, the entries, their
//! fields and the time it has to answer are capped, and nothing it nests is walked into by
//! recursion ([`ber`]). What the user types goes into a search as a value of its own, never as a
//! filter's text (RFC 4515), so nothing in it can change what's asked.

use std::io::{self, Read, Write};
use std::net::TcpStream;

use mailcraft_model::{DirectoryPerson, LdapDirectory, LdapFilter, LdapSignIn, Security};

use crate::stream::{self, Stream};
use crate::{NetError, Result};

pub(crate) mod ber;
mod certificate;
mod layer;
mod limit;
mod search;
mod servers;
mod sign_in;
pub(crate) mod spnego;
#[cfg(test)]
mod tests;

pub use certificate::Identity;
pub use layer::Layered;
#[cfg(test)]
pub(crate) use layer::Seal;
pub use limit::Limits;
use search::Found;
pub use search::Wanted;
pub use servers::{Answered, Directory, Watch};
pub use sign_in::Member;

/// The longest message taken from a server: people's names, addresses and jobs are asked for,
/// never their pictures.
const MESSAGE_MAX: usize = 256 * 1024;
/// The most one search takes from a server, in bytes and in messages.
const SEARCH_MAX: usize = 4 * 1024 * 1024;
const MESSAGES_MAX: usize = 2_000;
/// The most of a server's own words that are said.
const WORDS_MAX: usize = 200;

/// Protocol operations' tags (RFC 4511 §4.2 to §4.12).
mod op {
    pub const BIND: u8 = 0x60;
    pub const BIND_ANSWER: u8 = 0x61;
    pub const UNBIND: u8 = 0x42;
    pub const SEARCH: u8 = 0x63;
    pub const ENTRY: u8 = 0x64;
    pub const DONE: u8 = 0x65;
    /// Other servers to go on asking.
    pub const ELSEWHERE: u8 = 0x73;
    pub const EXTENDED: u8 = 0x77;
    pub const EXTENDED_ANSWER: u8 = 0x78;
}

/// STARTTLS's name (RFC 4511 §4.14.1).
const STARTTLS: &[u8] = b"1.3.6.1.4.1.1466.20037";

/// How a request ended, as the server says (RFC 4511 §4.1.9).
struct Outcome {
    code: i32,
    words: String,
    /// The other servers it names to ask instead.
    named: Vec<String>,
    /// What an extended request was answered with, or a sign-in's next step.
    value: Vec<u8>,
}

/// A message, by its parts.
struct Message {
    id: i32,
    tag: u8,
    contents: Vec<u8>,
    /// What came beside it (RFC 4511 §4.1.11), unread.
    controls: Vec<u8>,
}

/// How a search ended.
#[derive(Default)]
struct Ended {
    /// It was read to its end.
    whole: bool,
    /// The server stopped at a limit: there's more than it gave.
    more: bool,
    /// Where the next page starts; empty for no more.
    next: Vec<u8>,
    /// The other servers it named.
    named: Vec<String>,
    /// It had nothing itself, only other servers to name.
    elsewhere: Option<NetError>,
}

/// What a search found on one server.
#[derive(Default)]
pub struct Page {
    pub people: Vec<DirectoryPerson>,
    pub more: bool,
    /// The addresses of other servers it named to go on asking.
    pub named: Vec<String>,
    /// It has no one there itself, as an error to tell when no other server is asked.
    pub elsewhere: Option<NetError>,
    /// The conversation can go on: not when the server went past what it was asked for.
    whole: bool,
}

/// An LDAP conversation over any stream (a connection, or a test's or a fuzzer's bytes).
pub struct Session<S> {
    stream: S,
    /// The last request's number.
    last: i32,
}

impl<S: Read + Write> Session<S> {
    pub fn over(stream: S) -> Session<S> {
        Session { stream, last: 0 }
    }

    /// Send a request, and the number its answers come with.
    fn send(&mut self, request: Vec<u8>) -> Result<i32> {
        self.send_with(request, Vec::new())
    }

    /// [`Session::send`], with `control` beside it when there's one.
    fn send_with(&mut self, request: Vec<u8>, control: Vec<u8>) -> Result<i32> {
        self.last = self.last.checked_add(1).unwrap_or(1);
        let message = ber::group(ber::SEQUENCE, &[ber::number(ber::INTEGER, self.last), request, control]);
        self.stream.write_all(&message)?;
        self.stream.flush()?;
        Ok(self.last)
    }

    /// The next message, whole. No byte past it is read, so nothing a network slipped in before TLS is taken for the server's after it.
    fn message(&mut self) -> Result<Message> {
        let odd = |what: &str| NetError::Protocol(format!("the directory sent {what}"));
        let mut head = [0u8; 2];
        self.exact(&mut head)?;
        let [tag, first] = head;
        if tag != ber::SEQUENCE {
            return Err(odd("something that isn't LDAP"));
        }
        let (more, short) = ber::length_bytes(first).ok_or_else(|| odd("a message without a length"))?;
        let mut long = vec![0u8; more];
        self.exact(&mut long)?;
        let n = if more == 0 { short } else { ber::length(&long).unwrap_or(usize::MAX) };
        if n > MESSAGE_MAX {
            return Err(odd("a message too long to take"));
        }
        let mut body = vec![0u8; n];
        self.exact(&mut body)?;
        let mut r = ber::Reader::new(&body);
        let id = r.number(ber::INTEGER).ok_or_else(|| odd("a message without a number"))?;
        let (tag, contents) = r.next().ok_or_else(|| odd("a message it didn't finish"))?;
        // A notice under no request's number: the server is about to hang up (RFC 4511 §4.4.1).
        if id == 0 {
            let said = outcome(contents).map(|o| o.words).unwrap_or_default();
            return Err(NetError::Closed(if said.is_empty() { "no reason given".into() } else { said }));
        }
        Ok(Message { id, tag, contents: contents.to_vec(), controls: r.take(0xa0).unwrap_or_default().to_vec() })
    }

    fn exact(&mut self, buf: &mut [u8]) -> Result<()> {
        self.stream.read_exact(buf).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => NetError::Closed("the directory hung up".into()),
            _ => NetError::Io(e),
        })
    }

    /// The one answer to request `id`, an `answer`; answers to others (one given up on) are left.
    fn answer(&mut self, id: i32, answer: u8) -> Result<Outcome> {
        for _ in 0..MESSAGES_MAX {
            let m = self.message()?;
            if m.id == id && m.tag == answer {
                return outcome(&m.contents);
            }
        }
        Err(NetError::Protocol("the directory didn't answer what it was asked".into()))
    }

    /// Ask for TLS; once this returns, the connection is to be wrapped in it.
    pub fn start_tls(&mut self) -> Result<()> {
        let id = self.send(ber::group(op::EXTENDED, &[ber::element(0x80, STARTTLS)]))?;
        let o = self.answer(id, op::EXTENDED_ANSWER)?;
        if o.code == 0 { Ok(()) } else { Err(NetError::Tls(said("the directory doesn't offer STARTTLS", &o))) }
    }

    /// Sign in with a user name and a password. Never with an empty one: a server may take that
    /// for no sign-in at all and say it went well (RFC 4513 §5.1.2).
    pub fn sign_in(&mut self, user: &str, password: &str) -> Result<()> {
        if password.is_empty() {
            return Err(NetError::Auth("there's no password for it".into()));
        }
        let id = self.send(ber::group(
            op::BIND,
            &[ber::number(ber::INTEGER, 3), ber::element(ber::OCTETS, user.as_bytes()), ber::element(0x80, password.as_bytes())],
        ))?;
        let o = self.answer(id, op::BIND_ANSWER)?;
        match o.code {
            0 => Ok(()),
            // The name it was signed in to with, not a search base (OpenLDAP takes only a whole one).
            34 => Err(NetError::Auth(said(
                "the directory can't read that user name: it may ask for the whole one, such as uid=riley,dc=example,dc=org",
                &o,
            ))),
            _ => Err(refused(&o)),
        }
    }

    /// Where the server says its entries are, for a directory given no search base.
    pub fn base(&mut self) -> Result<String> {
        let id = self.send(search::root())?;
        let mut found = search::Bases::default();
        self.entries(id, |entry| {
            found.take(entry);
            true
        })?;
        found.best().ok_or_else(|| NetError::Refused("The directory doesn't say where its people are: fill in the search base".into()))
    }

    /// The people wanted, up to [`search::PEOPLE_MAX`], or all up to [`search::PEOPLE_ALL`], read
    /// in pages (RFC 2696) so a server that gives only so many at once gives them.
    pub fn people(&mut self, wanted: &Wanted<'_>) -> Result<Page> {
        let mut page = Page { whole: true, ..Page::default() };
        let Some(request) = wanted.request() else { return Ok(page) };
        let mut found = Found::up_to(wanted.most());
        let mut next = Vec::new();
        for _ in 0..search::PAGES_MAX {
            let first = next.is_empty();
            let asked = self.send_with(request.clone(), if wanted.all { search::page(&next) } else { Vec::new() });
            let ended = match asked.and_then(|id| self.entries(id, |entry| found.take(entry))) {
                Ok(e) => e,
                Err(e) if first => return Err(e),
                // A later page refused, or not come in time: those found before it stay found.
                Err(e) => {
                    log::info!("LDAP: a page wasn't given ({})", e.to_string().split(" (").next().unwrap_or_default());
                    (page.more, page.whole) = (true, false);
                    break;
                }
            };
            page.named.extend(ended.named.into_iter().take(search::NAMED_MAX.saturating_sub(page.named.len())));
            page.whole = ended.whole;
            page.more = ended.more || !ended.next.is_empty() || !ended.whole;
            page.elsewhere = ended.elsewhere;
            next = ended.next;
            if !wanted.all || next.is_empty() || !page.whole || found.full() {
                break;
            }
        }
        page.people = found.people();
        Ok(page)
    }

    /// Request `id`'s entries, each given to `take`, which says whether it wants more, and how
    /// that ended. A search the server stopped at a limit gave what it had.
    fn entries(&mut self, id: i32, mut take: impl FnMut(&[u8]) -> bool) -> Result<Ended> {
        let (mut bytes, mut any) = (0usize, false);
        let mut ended = Ended::default();
        for _ in 0..MESSAGES_MAX {
            let Message { id: n, tag, contents, controls } = self.message()?;
            bytes = bytes.saturating_add(contents.len());
            if bytes > SEARCH_MAX {
                break;
            }
            match tag {
                _ if n != id => {}
                op::ENTRY => {
                    any = true;
                    if !take(&contents) {
                        return Ok(ended);
                    }
                }
                op::ELSEWHERE => ended.named.extend(search::addresses(&contents, ended.named.len())),
                op::DONE => {
                    let o = outcome(&contents)?;
                    ended.whole = true;
                    // 4, 3, 11: more than the size, the time or the administrator allow.
                    ended.more = matches!(o.code, 3 | 4 | 11);
                    ended.next = search::next_page(&controls);
                    if o.code == 10 {
                        ended.elsewhere = Some(refused(&o));
                        ended.named.extend(o.named);
                        return Ok(ended);
                    }
                    return if o.code == 0 || o.code == 4 || any && ended.more { Ok(ended) } else { Err(refused(&o)) };
                }
                _ => {}
            }
        }
        if any { Ok(ended) } else { Err(NetError::Protocol("the directory sent far more than it was asked for".into())) }
    }

    /// Say goodbye (nothing answers it).
    pub fn leave(&mut self) {
        let _ = self.send(ber::element(op::UNBIND, b""));
    }
}

/// How a request ended, from its answer's contents.
fn outcome(contents: &[u8]) -> Result<Outcome> {
    let mut r = ber::Reader::new(contents);
    let read = r.number(ber::ENUMERATED).and_then(|code| {
        r.take(ber::OCTETS)?;
        let mut o = Outcome { code, words: plain(r.take(ber::OCTETS)?, WORDS_MAX), named: Vec::new(), value: Vec::new() };
        while let Some((tag, contents)) = r.next() {
            match tag {
                0xa3 => o.named = search::addresses(contents, 0),
                // A sign-in's, or an extended answer's.
                0x87 | 0x8b => o.value = contents.to_vec(),
                _ => {}
            }
        }
        Some(o)
    });
    read.ok_or_else(|| NetError::Protocol("the directory's answer couldn't be read".into()))
}

/// Text from a server on one line: its control characters out, and those that aren't seen but
/// change how the rest reads; at most `max` characters.
fn plain(bytes: &[u8], max: usize) -> String {
    // Four bytes a character at most, so nothing past that is looked at.
    let bytes = bytes.get(..max.saturating_mul(4)).unwrap_or(bytes);
    let text: String = String::from_utf8_lossy(bytes).chars().filter(|c| !c.is_control() && !mailcraft_mime::disguises(*c)).take(max).collect();
    text.trim().to_string()
}

/// `what`, with the server's own words after it where it gave some.
fn said(what: &str, o: &Outcome) -> String {
    if o.words.is_empty() { format!("{what} (error {})", o.code) } else { format!("{what} ({})", o.words) }
}

/// What the refusal of a user name or password begins with.
const WRONG: &str = "the directory refused the user name or password";

/// Whether `e` refuses the password itself, which counts against the account, and not only the
/// kind of sign-in or the moment.
fn wrong_password(e: &NetError) -> bool {
    use crate::exchange::kerberos::{WRONG_PASSWORD, WRONG_USER};
    matches!(e, NetError::Auth(words) if [WRONG, WRONG_PASSWORD, WRONG_USER].iter().any(|w| words.starts_with(w)))
}

/// Why the server refused (RFC 4511 appendix A), by where the fix is.
fn refused(o: &Outcome) -> NetError {
    match o.code {
        // Microsoft's servers refuse these as they do a wrong password, and say which it is in
        // their words alone: a password in clear (`ERROR_DS_CONFIDENTIALITY_REQUIRED`), and a
        // sign-in tied to another connection (`SEC_E_BAD_BINDINGS`).
        49 if o.words.contains("data 202d,") => NetError::Tls(said("the directory asks for an encrypted connection", o)),
        49 if o.words.starts_with("80090346:") => NetError::Tls(said(
            "the directory's encrypted connection isn't the one MailCraft made: something between them, such as a proxy or a security program, opens it",
            o,
        )),
        49 => NetError::Auth(said(WRONG, o)),
        sign_in::NOT_TAKEN => NetError::Auth(said("the directory doesn't take this kind of sign-in", o)),
        1 | 48 | 50 | 53 => NetError::Auth(said("the directory asks for another sign-in, or lets this one look no one up", o)),
        8 | 13 => NetError::Tls(said("the directory asks for an encrypted connection", o)),
        10 => NetError::Refused(said(
            "The directory has no one there: it names another server to ask. Allow that one in the directory's settings, or give it as the server",
            o,
        )),
        32 => NetError::Refused(said("The directory has nothing at that search base", o)),
        34 => NetError::Refused(said("The directory can't read that search base", o)),
        3 | 11 => NetError::No(said("the search took longer than the directory allows", o)),
        51 | 52 => NetError::Later(said("the directory is busy", o)),
        _ => NetError::No(said("the directory couldn't do it", o)),
    }
}

/// What proves who signs in to a directory.
#[derive(Clone)]
pub enum Proof {
    /// Nothing: it's asked without a sign-in.
    None,
    Password(String),
    Certificate(Identity),
}

/// How a connection is encrypted: a server's name checked, and the user's certificate shown.
pub(crate) type Secure = fn(TcpStream, &str, Option<stream::Shown>) -> Result<Stream>;

/// A connection to one of a directory's servers, signed in to.
struct Client {
    session: Session<Layered<Stream>>,
    /// The same connection, to end it when the server takes too long.
    sock: TcpStream,
    /// Where it's searched, and which of its people for.
    base: String,
    filter: Option<LdapFilter>,
    limits: Limits,
    /// A search wasn't answered to its end: it isn't asked another.
    spent: bool,
}

impl Client {
    /// Connect to `d`'s server, as it says, and sign in, within `limits`; the connection encrypted
    /// by `secure`.
    fn open_with(d: &LdapDirectory, proof: &Proof, limits: Limits, secure: Secure) -> Result<Client> {
        let host = d.server.host.trim();
        if host.is_empty() {
            return Err(NetError::Io(io::Error::new(io::ErrorKind::InvalidInput, "no server called \u{201c}\u{201d} could be found")));
        }
        // One that can't be read isn't left out: it would find people the user asked not to see.
        let filter = Some(d.filter.trim()).filter(|f| !f.is_empty()).map(LdapFilter::parse).transpose();
        let filter = filter.map_err(|e| NetError::Refused(e.replacen("the search", "The search", 1)))?;
        let plain = limit::connected(host, d.server.port, limits.connect).map_err(|e| in_a_directorys_words(e, host))?;
        // Longer than either limit: `within` ends what's late, and says so.
        // A card's PIN pad, or the system's question whether its key may be used, waits for the user.
        let sign_in = if matches!(proof, Proof::Certificate(_)) { limits.sign_in.saturating_mul(4) } else { limits.sign_in };
        let longest = sign_in.max(limits.answer).saturating_add(std::time::Duration::from_secs(2));
        plain.set_read_timeout(Some(longest))?;
        plain.set_write_timeout(Some(longest))?;
        let sock = plain.try_clone()?;
        let (shown, asked) = match proof {
            Proof::Certificate(me) => {
                let (shown, asked) = me.shown();
                (Some(shown), asked)
            }
            _ => (None, std::sync::Arc::default()),
        };
        let signed_in = limit::within(&sock, sign_in, || {
            let secure = |s: TcpStream| secure(s, host, shown).map_err(|e| in_a_directorys_words(e, host));
            let stream = match d.server.security {
                // SSL/TLS asked of the port that takes STARTTLS: nothing there says so but its hanging up.
                Security::Tls => secure(plain).map_err(|e| match e {
                    NetError::Tls(w) if w.contains("ended the connection as it was being secured") && d.server.port != 636 => NetError::Tls(format!(
                        "{host} didn't encrypt the connection on port {}: SSL/TLS is usually on port 636, and STARTTLS on 389. Or it offers only encryption older than TLS 1.2",
                        d.server.port
                    )),
                    e => e,
                })?,
                Security::None => Stream::Plain(plain),
                Security::StartTls => {
                    let mut s = Session::over(plain);
                    s.start_tls()?;
                    secure(s.stream)?
                }
            };
            let channel = stream.binding();
            let mut session = Session::over(Layered::over(stream));
            match (d.sign_in, proof) {
                (LdapSignIn::Password, _) if d.anonymous() => {}
                (LdapSignIn::Password, Proof::Password(p)) => session.sign_in(d.user.trim(), p)?,
                (LdapSignIn::Domain, Proof::Password(p)) => {
                    session.sign_in_domain(&Member { user: d.user.trim(), password: p, host, base: &d.base, channel: channel.as_deref() })?;
                }
                (LdapSignIn::Certificate, Proof::Certificate(_)) if channel.is_none() => {
                    return Err(NetError::Tls("a certificate signs in only over an encrypted connection: use SSL/TLS or STARTTLS".into()));
                }
                (LdapSignIn::Certificate, Proof::Certificate(_)) => session.sign_in_certificate(d.server.security == Security::Tls, &asked)?,
                _ => return Err(NetError::Auth("there's nothing kept to sign in to it with".into())),
            }
            Ok(session)
        });
        let session = signed_in.map_err(|e| certificate::said(e, &asked))?;
        Ok(Client { session, sock, base: d.base.trim().to_string(), filter, limits, spent: false })
    }

    /// Who's found for `query` (`None`: anyone at all, for a check) under `at`, or where the
    /// directory says; `all`, as many as MailCraft shows.
    fn search(&mut self, at: Option<&str>, query: Option<&str>, all: bool) -> Result<Page> {
        // Until it's answered to the end: what's late would come as the next one's answer.
        self.spent = true;
        let (session, base, filter) = (&mut self.session, &mut self.base, self.filter.as_ref());
        // Every page has its turn.
        let limit = if all { self.limits.answer.saturating_mul(3) } else { self.limits.answer };
        let page = limit::within(&self.sock, limit, || {
            if at.is_none() && base.is_empty() {
                *base = session.base()?;
            }
            session.people(&Wanted { base: at.unwrap_or(base), query, filter, all })
        })?;
        self.spent = !page.whole;
        Ok(page)
    }

    /// Whether another search can be asked on this connection.
    fn usable(&mut self) -> bool {
        !self.spent && self.session.stream.quiet()
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        // Goodbye, without waiting on a server that has stopped reading.
        let _ = self.sock.set_write_timeout(Some(std::time::Duration::from_secs(1)));
        self.session.leave();
    }
}

/// A connection's failure as a directory's: `stream`'s words are for a mail account, with what to
/// do in its settings.
fn in_a_directorys_words(e: NetError, host: &str) -> NetError {
    match e {
        NetError::Io(e) if e.to_string().starts_with("no server called") => NetError::Io(io::Error::new(
            e.kind(),
            format!("no server called {host} could be found: check its name, and that this computer is online"),
        )),
        NetError::Tls(words) => NetError::Tls(match words.split_once(". Put the server name your mail service gives") {
            Some((names, _)) => format!("{names}. Use a name it's for, or ask the directory's administrator"),
            None if words.contains("UnknownIssuer") => {
                format!("the certificate {host} shows is from an authority this computer doesn't trust: ask the directory's administrator")
            }
            None => words,
        }),
        e => e,
    }
}
