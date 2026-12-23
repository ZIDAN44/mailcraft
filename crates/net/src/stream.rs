//! Connections: TCP with timeouts, optionally wrapped in TLS.

use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, StreamOwned};

use crate::{NetError, Result};

pub(crate) mod binding;
pub mod legacy;
pub(crate) mod trust;
pub use trust::Trusted;
pub(crate) use trust::system_verifier;

pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
pub const IO_TIMEOUT: Duration = Duration::from_secs(60);
/// Per-address budget when more candidates remain. With a black-holed IPv6 route each AAAA
/// record used to cost the full [`CONNECT_TIMEOUT`] before any A record was tried.
const SHORT_TRY: Duration = Duration::from_secs(3);

/// Set the first time an IPv4 address connects after an IPv6 one of the same host didn't.
static V4_LEADS: AtomicBool = AtomicBool::new(false);

/// A stream whose read timeout can change (IDLE waits in short slices).
pub trait Timeouts {
    fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()>;
}

pub enum Stream {
    Plain(TcpStream),
    Tls(Box<StreamOwned<ClientConnection, TcpStream>>),
}

impl Stream {
    /// The TLS channel's binding (RFC 5929 `tls-server-end-point`, from the server's
    /// certificate), which a sign-in over it carries for a server that checks it (EWS, issue
    /// #249; Active Directory's LDAP); `None` in the clear.
    pub(crate) fn binding(&self) -> Option<Vec<u8>> {
        match self {
            Stream::Tls(t) => t.conn.peer_certificates()?.first().map(|c| binding::end_point(c)),
            Stream::Plain(_) => None,
        }
    }

    /// Whether the connection is open and silent, as one kept between requests is, without
    /// waiting: the other side has neither closed it nor said anything since (a goodbye, most
    /// likely). One it closed a moment ago can still look open.
    pub(crate) fn quiet(&mut self) -> bool {
        let sock = match self {
            Stream::Plain(s) => s,
            Stream::Tls(s) => {
                // TLS's own goodbye may have been read already, together with the last answer:
                // nothing is left on the socket then, which can stay open a while.
                if !s.conn.process_new_packets().is_ok_and(|io| !io.peer_has_closed() && io.plaintext_bytes_to_read() == 0) {
                    return false;
                }
                &mut s.sock
            }
        };
        if sock.set_nonblocking(true).is_err() {
            return false;
        }
        let quiet = matches!(sock.peek(&mut [0u8; 1]), Err(e) if e.kind() == io::ErrorKind::WouldBlock);
        sock.set_nonblocking(false).is_ok() && quiet
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.read(buf),
            Stream::Tls(s) => s.read(buf),
        }
    }
}

impl Write for Stream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match self {
            Stream::Plain(s) => s.write(buf),
            Stream::Tls(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match self {
            Stream::Plain(s) => s.flush(),
            Stream::Tls(s) => s.flush(),
        }
    }
}

impl Timeouts for Stream {
    fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        match self {
            Stream::Plain(s) => s.set_read_timeout(t),
            Stream::Tls(s) => s.sock.set_read_timeout(t),
        }
    }
}

impl Timeouts for TcpStream {
    fn set_read_timeout(&mut self, t: Option<Duration>) -> io::Result<()> {
        TcpStream::set_read_timeout(self, t)
    }
}

/// What every TLS connection trusts: the bundled Mozilla roots and the system's, less what the
/// system distrusts ([`trust`]).
fn tls_config() -> Result<Arc<ClientConfig>> {
    static CONFIG: OnceLock<std::result::Result<Arc<ClientConfig>, String>> = OnceLock::new();
    CONFIG.get_or_init(|| trust::system_verifier().and_then(|v| trust::client_config(v, None))).clone().map_err(NetError::Tls)
}

/// A certificate of the user's own, shown to a server that asks for one.
pub(crate) type Shown = Arc<dyn rustls::client::ResolvesClientCert>;

/// Interleave address families (RFC 8305 §4): sort by each address's rank among those of its
/// own family, ties going to the leading family, which is the resolver's first unless
/// `prefer_v4`. Order within a family is kept.
fn attempt_order(addrs: Vec<SocketAddr>, prefer_v4: bool) -> Vec<SocketAddr> {
    let lead_is_v6 = match addrs.first() {
        Some(a) => a.is_ipv6() && !prefer_v4,
        None => return addrs,
    };
    let mut count = [0usize; 2];
    let mut ranked: Vec<(usize, bool, SocketAddr)> = addrs
        .into_iter()
        .map(|a| {
            let fam = usize::from(a.is_ipv6());
            let rank = count[fam];
            count[fam] += 1;
            (rank, a.is_ipv6() != lead_is_v6, a)
        })
        .collect();
    ranked.sort_by_key(|(rank, trailing, _)| (*rank, *trailing));
    ranked.into_iter().map(|(_, _, a)| a).collect()
}

/// Open a TCP connection, trying each resolved address in turn.
pub fn tcp(host: &str, port: u16) -> Result<TcpStream> {
    connect(host, port, false)
}

/// [`tcp`] to the internet only: never this computer, its network, or a link-local address,
/// whatever the name resolves to. For what a message makes MailCraft fetch (its pictures): a
/// picture address must not reach a router's or printer's web page, or a service on this
/// computer. Checked on the addresses connected to, so a name that resolves to one is refused.
pub fn tcp_public(host: &str, port: u16) -> Result<TcpStream> {
    connect(host, port, true)
}

/// Whether an address is on the public internet: not loopback, private (RFC 1918, IPv6 unique
/// local), link-local, shared (100.64/10), unspecified, multicast or broadcast; an IPv4 address
/// written as IPv6 is judged as itself.
pub fn is_public(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let [first, second, third, _] = v4.octets();
            // What the standard library already knows how to recognise…
            let named = [
                v4.is_unspecified(),
                v4.is_loopback(),
                v4.is_private(),
                v4.is_link_local(),
                v4.is_broadcast(),
                v4.is_documentation(),
                v4.is_multicast(),
            ];
            // …and the blocks it doesn't: 0/8, shared 100.64/10, IETF 192.0.0/24, reserved 240/4.
            let shared = first == 100 && (second & 0xc0) == 0x40;
            let ietf = (first, second, third) == (192, 0, 0);
            !(named.contains(&true) || first == 0 || shared || ietf || first >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public(IpAddr::V4(v4));
            }
            let first = v6.segments()[0];
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (first & 0xfe00) == 0xfc00
                || (first & 0xffc0) == 0xfe80
                || (first & 0xffc0) == 0xfec0
                || first == 0x2001 && v6.segments()[1] == 0x0db8)
        }
    }
}

fn connect(host: &str, port: u16, public_only: bool) -> Result<TcpStream> {
    // A name that doesn't resolve is almost always a mistyped or guessed server name.
    let addrs = (host, port).to_socket_addrs().map_err(|e| {
        NetError::Io(io::Error::new(
            e.kind(),
            format!("no server called {host} could be found: check the server name in Server settings, and that this computer is online ({e})"),
        ))
    })?;
    let mut last = io::Error::new(io::ErrorKind::NotFound, format!("{host}: no address"));
    let found: Vec<SocketAddr> = addrs.take(64).collect();
    let reachable: Vec<SocketAddr> = if public_only { found.iter().copied().filter(|a| is_public(a.ip())).collect() } else { found.clone() };
    if reachable.is_empty() && !found.is_empty() {
        return Err(NetError::Protocol(format!("{host} is on this computer or its network: only addresses on the internet are fetched")));
    }
    let candidates = attempt_order(reachable, V4_LEADS.load(Ordering::Relaxed));
    let mut v6_missed = false;
    let mut left = candidates.len();
    for a in &candidates {
        left -= 1;
        let budget = if left == 0 { CONNECT_TIMEOUT } else { SHORT_TRY };
        match TcpStream::connect_timeout(a, budget) {
            Ok(s) => {
                if v6_missed && a.is_ipv4() {
                    V4_LEADS.store(true, Ordering::Relaxed);
                }
                s.set_read_timeout(Some(IO_TIMEOUT))?;
                s.set_write_timeout(Some(IO_TIMEOUT))?;
                let _ = s.set_nodelay(true);
                return Ok(s);
            }
            Err(e) => {
                v6_missed |= a.is_ipv6();
                last = e;
            }
        }
    }
    Err(NetError::Io(io::Error::new(last.kind(), format!("{host}:{port}: {last}"))))
}

/// Wrap a TCP connection in TLS, verifying the certificate against `host`.
pub fn tls(sock: TcpStream, host: &str) -> Result<Stream> {
    handshake(sock, host, None, false)
}

/// TLS over a connection that's over by its end ([`Until`]), however slowly the server answers.
/// The end is under the TLS, not over it: one read of a TLS connection waits for a whole record,
/// and a server sending it a byte now and then held that read, or the handshake, for good.
pub(crate) fn tls_until(sock: Until<TcpStream>, host: &str) -> Result<StreamOwned<ClientConnection, Until<TcpStream>>> {
    secure_until(sock, host, tls_config()?)
}

/// [`tls_until`], `config` checking the server's certificates.
pub(crate) fn secure_until(sock: Until<TcpStream>, host: &str, config: Arc<ClientConfig>) -> Result<StreamOwned<ClientConnection, Until<TcpStream>>> {
    let mut s = tls_begun(sock, host, config)?;
    while s.conn.is_handshaking() {
        // (With no address, it isn't asked again with older kinds of encryption: that takes longer.)
        s.conn.complete_io(&mut s.sock).map_err(|e| NetError::Tls(handshake_failed(host, &e, None)))?;
    }
    Ok(s)
}

/// A connection read and written until `end`, or till `stop` is set.
pub(crate) struct Until<S> {
    pub(crate) s: S,
    pub(crate) end: Instant,
    pub(crate) stop: Option<Arc<AtomicBool>>,
}

/// How long a read that can be stopped waits before it looks whether it is.
const LOOKS_UP: Duration = Duration::from_millis(250);

impl<S> Until<S> {
    fn left(&self) -> io::Result<Duration> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() { Err(io::Error::new(io::ErrorKind::TimedOut, "the server took too long to answer")) } else { Ok(left) }
    }
}

impl<S: Read + Timeouts> Read for Until<S> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let since = Instant::now();
        loop {
            let left = self.left()?;
            let wait = left.min(IO_TIMEOUT);
            self.s.set_read_timeout(Some(if self.stop.is_some() { wait.min(LOOKS_UP) } else { wait }))?;
            let e = match self.s.read(buf) {
                Ok(n) => return Ok(n),
                Err(e) => e,
            };
            let waited = matches!(e.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) && since.elapsed() < IO_TIMEOUT;
            match &self.stop {
                Some(stop) if stop.load(Ordering::Relaxed) => return Err(io::Error::other("stopped")),
                Some(_) if waited && self.left().is_ok() => {}
                // One that waited out its last read has run out of time, whatever the system calls it.
                _ => return Err(self.left().err().unwrap_or(e)),
            }
        }
    }
}

impl<S: Write> Write for Until<S> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.left()?;
        self.s.write(buf)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.s.flush()
    }
}

/// [`tls`], showing the server the user's own certificate when it asks (an LDAP directory signed
/// in to with one, issue #536).
pub(crate) fn tls_showing(sock: TcpStream, host: &str, shown: Option<Shown>) -> Result<Stream> {
    let Some(shown) = shown else { return tls(sock, host) };
    // A configuration of its own: no session signed in to with it is taken up by another.
    let config = trust::system_verifier().and_then(|v| trust::client_config(v, Some(shown))).map_err(NetError::Tls)?;
    secure(sock, host, config, None)
}

/// Whether a connection is to this computer itself (a loopback address, whatever name led there).
pub(crate) fn on_this_computer(ip: std::net::IpAddr) -> bool {
    ip.to_canonical().is_loopback()
}

/// [`tls`], for an account's own mail server: a certificate no authority vouches for is accepted
/// when the account trusts it (`trusted`, [`trust::Own`] says how far), and otherwise refused
/// saying which it was ([`NetError::Untrusted`]), so the user can be asked.
pub fn tls_trusting(sock: TcpStream, host: &str, trusted: Trusted<'_>) -> Result<Stream> {
    handshake(sock, host, Some(trusted), false)
}

/// A CalDAV or CardDAV TLS connection: the account may trust a server's exact certificate
/// fingerprint, including a certificate version this verifier cannot parse.
pub(crate) fn tls_dav_trusting(sock: TcpStream, host: &str, trusted: Trusted<'_>) -> Result<Stream> {
    handshake(sock, host, Some(trusted), true)
}

/// The STARTTLS upgrade (IMAP, POP's STLS, ManageSieve) once the server has agreed: `plain`'s
/// connection is wrapped in TLS as [`tls_trusting`] does. `unread` is how many bytes the client
/// had already read past the server's go-ahead: any is plain text slipped in before TLS, which
/// would be taken as if it came over TLS (RFC 3207 §4.2 analogue), so the connection is dropped.
pub fn starttls(plain: Stream, unread: usize, host: &str, trusted: Trusted<'_>) -> Result<Stream> {
    if unread != 0 {
        return Err(NetError::Tls("unexpected data before TLS negotiation".into()));
    }
    let Stream::Plain(sock) = plain else {
        return Err(NetError::Tls("connection already encrypted".into()));
    };
    tls_trusting(sock, host, trusted)
}

/// The handshake of [`tls`] (`trusted` is `None`: a web address, checked as ever, wherever it
/// is) and of [`tls_trusting`].
fn handshake(sock: TcpStream, host: &str, trusted: Option<Trusted<'_>>, allow_unsupported_version: bool) -> Result<Stream> {
    match trusted {
        Some(trusted) => tls_checked(sock, host, trust::system_verifier().map_err(NetError::Tls)?, trusted, allow_unsupported_version),
        None => secure(sock, host, tls_config()?, None),
    }
}

/// [`tls_trusting`], the usual check being `usual` (the system's, or a test's stand-in for it).
pub(crate) fn tls_checked(
    sock: TcpStream,
    host: &str,
    usual: Arc<trust::Distrusting>,
    trusted: Trusted<'_>,
    allow_unsupported_version: bool,
) -> Result<Stream> {
    let here = sock.peer_addr().is_ok_and(|a| on_this_computer(a.ip()));
    let check = trust::Own::new(usual, trusted, host, here, allow_unsupported_version);
    let config = trust::client_config(Arc::clone(&check), None).map_err(NetError::Tls)?;
    secure(sock, host, config, Some(check))
}

/// [`tls_showing`], with only the certificates `trusted` names by fingerprint: a test server's.
#[cfg(test)]
pub(crate) fn tls_showing_trusted(sock: TcpStream, host: &str, trusted: Trusted<'_>, shown: Option<Shown>) -> Result<Stream> {
    let check = trust::Own::new(trust::system_verifier().map_err(NetError::Tls)?, trusted, host, true, false);
    secure(sock, host, trust::client_config(check, shown).map_err(NetError::Tls)?, None)
}

/// The handshake itself, `config` checking the server's certificates; `local`, the account's
/// own check, says which certificate it refused, for the user to be asked.
fn secure(sock: TcpStream, host: &str, config: Arc<ClientConfig>, local: Option<Arc<trust::Own>>) -> Result<Stream> {
    let peer = sock.peer_addr().ok();
    let mut s = tls_begun(sock, host, config)?;
    // Finish the handshake now so certificate problems surface as TLS errors, not later I/O.
    while s.conn.is_handshaking() {
        if let Err(e) = s.conn.complete_io(&mut s.sock) {
            return Err(match local.as_ref().and_then(|l| l.refused()) {
                Some(shown) => NetError::Untrusted(Box::new(shown)),
                None => NetError::Tls(handshake_failed(host, &e, peer)),
            });
        }
    }
    Ok(Stream::Tls(Box::new(s)))
}

/// A TLS connection to `host` whose handshake is still to come.
fn tls_begun<S: Read + Write>(sock: S, host: &str, config: Arc<ClientConfig>) -> Result<StreamOwned<ClientConnection, S>> {
    let name = ServerName::try_from(host.to_string()).map_err(|e| NetError::Tls(format!("{host}: {e}")))?;
    let conn = ClientConnection::new(config, name).map_err(|e| NetError::Tls(e.to_string()))?;
    Ok(StreamOwned::new(conn, sock))
}

/// What a handshake that failed says. A server that hangs up on MailCraft's hello, or answers
/// that they have no encryption in common, most likely offers only what's older than MailCraft
/// uses (TLS 1.0 or 1.1, or TLS 1.2 with CBC ciphers alone): said so, with the server's name.
/// An Exchange 2013 server reset the connection, and all that was said was the system's "an
/// existing connection was forcibly closed", in its language (#153). The server at `peer` is
/// asked once more, offering the older kinds too ([`legacy`]), so the words say what it takes,
/// for its administrator: a POP server that takes only RSA key exchange or a short DHE key said
/// no more than "may offer only older encryption" while Outlook connected. (After STARTTLS the
/// second hello meets the server's plain greeting, which is nothing: the words stay as they were.)
fn handshake_failed(host: &str, e: &io::Error, peer: Option<SocketAddr>) -> String {
    use rustls::{AlertDescription as A, CertificateError, Error as E};
    let hung_up = matches!(e.kind(), io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionAborted | io::ErrorKind::UnexpectedEof);
    let inner = e.get_ref().and_then(|inner| inner.downcast_ref::<E>());
    if let Some(E::InvalidCertificate(CertificateError::NotValidForNameContext { presented, .. })) = inner {
        return not_for_this_name(host, presented);
    }
    let refused = inner
        .is_some_and(|r| matches!(r, E::AlertReceived(A::HandshakeFailure | A::ProtocolVersion | A::InsufficientSecurity) | E::PeerIncompatible(_)));
    if !(hung_up || refused) {
        return e.to_string();
    }
    log::warn!("{host}: the secure connection failed as it began: {e}");
    if let Some(what) = peer.and_then(|at| legacy::ask(at, host)).and_then(|c| legacy::said(&c)) {
        log::warn!("{host} takes {what}");
        return format!(
            "{host} offers only older encryption than MailCraft uses: asked again with older kinds offered too, it chose {what}. \
             MailCraft needs TLS 1.3, or TLS 1.2 with an ECDHE cipher and AES-GCM or ChaCha20, which the server's administrator can turn on"
        );
    }
    format!(
        "{host} ended the connection as it was being secured ({e}): it may offer only older encryption than MailCraft \
         uses (TLS 1.0 or 1.1, or TLS 1.2 without an ECDHE cipher with AES-GCM or ChaCha20), which the server's administrator can turn on"
    )
}

/// A certificate made out to other names than `host`, which names them as rustls gives them
/// (`DnsName("*.mailbox.org")`): said in plain words, with what to do. A domain's own `imap.`
/// name often points at its mail service's server, whose certificate has the service's names
/// (#402). Never an exception: a certificate for another name is what an attacker would show.
pub(crate) fn not_for_this_name(host: &str, presented: &[String]) -> String {
    /// Names said at most, and how long each: a certificate's are the server's to choose.
    const NAMES: usize = 6;
    const LONGEST: usize = 100;
    let plain = |n: &String| {
        let n = n.strip_prefix("DnsName(\"").and_then(|n| n.strip_suffix("\")")).unwrap_or(n);
        let n = n.strip_prefix("IpAddress(").and_then(|n| n.strip_suffix(')')).unwrap_or(n);
        n.chars().filter(|c| !c.is_control()).take(LONGEST).collect::<String>()
    };
    let mut names: Vec<String> = presented.iter().take(NAMES).map(plain).collect();
    if presented.len() > NAMES {
        names.push(format!("{} more", presented.len() - NAMES));
    }
    let named = match names.split_last() {
        None => {
            return format!(
                "The certificate {host} shows names no server, so it can't be checked: ask the server's administrator for one made out to {host}"
            );
        }
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
    };
    format!(
        "The certificate {host} shows is for {named}, not for {host}. Put the server name your mail service gives in \
         the account's server settings (it will be one of those), or ask {host}'s administrator for a certificate made out to it"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Found in review: a server saying goodbye in TLS with its last answer, its socket left
    /// open, had that connection taken for one that's open, and the next request failed on it.
    #[test]
    fn a_tls_goodbye_read_with_the_last_answer_is_seen() {
        for goodbye in [false, true] {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = listener.local_addr().unwrap().port();
            let (chain, key) = trust::test_certs::server_identity();
            let pinned = [trust::fingerprint(&chain[0])];
            let config = rustls::ServerConfig::builder_with_provider(trust::ring_provider())
                .with_safe_default_protocol_versions()
                .unwrap()
                .with_no_client_auth()
                .with_single_cert(chain, key)
                .unwrap();
            let server = std::thread::spawn(move || {
                let (mut sock, _) = listener.accept().unwrap();
                let mut tls = rustls::ServerConnection::new(Arc::new(config)).unwrap();
                while tls.is_handshaking() || tls.wants_write() {
                    tls.complete_io(&mut sock).unwrap();
                }
                tls.writer().write_all(b"ok").unwrap();
                if goodbye {
                    tls.send_close_notify();
                }
                let mut wire = Vec::new();
                while tls.wants_write() {
                    tls.write_tls(&mut wire).unwrap();
                }
                sock.write_all(&wire).unwrap();
                // Left open, whatever was said on it.
                sock
            });
            let mut s = tls_trusting(tcp("127.0.0.1", port).unwrap(), "127.0.0.1", Trusted::pinned(&pinned)).unwrap();
            let mut answer = [0u8; 2];
            s.read_exact(&mut answer).unwrap();
            let _open = server.join().unwrap();
            assert_eq!((&answer, s.quiet()), (b"ok", !goodbye));
        }
    }
    /// What a message's pictures may reach: the internet, never this computer or its network.
    #[test]
    fn only_internet_addresses_are_public() {
        for ip in ["93.184.216.34", "8.8.8.8", "2606:4700::1111", "1.1.1.1"] {
            assert!(super::is_public(ip.parse().unwrap()), "{ip}");
        }
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.1",
            "169.254.169.254",
            "0.0.0.0",
            "100.64.0.1",
            "224.0.0.1",
            "255.255.255.255",
            "::1",
            "::",
            "fe80::1",
            "fd00::1",
            "::ffff:192.168.1.1",
            "::ffff:127.0.0.1",
            "192.0.0.8",
            "240.0.0.1",
        ] {
            assert!(!super::is_public(ip.parse().unwrap()), "{ip}");
        }
    }

    /// A picture address on this computer is refused, even with a server listening there.
    #[test]
    fn a_picture_on_this_computer_is_not_fetched() {
        let local = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let address = local.local_addr().unwrap();
        let port = address.port();
        let why = |host: &str| match super::tcp_public(host, port) {
            Ok(_) => String::from("connected"),
            Err(e) => e.to_string(),
        };
        let by_address = why("127.0.0.1");
        assert!(by_address.contains("only addresses on the internet"), "{by_address}");
        let by_name = why("localhost");
        assert!(by_name.contains("only addresses on the internet"), "a name resolving to it too: {by_name}");
        assert!(super::tcp("127.0.0.1", port).is_ok(), "the account's own servers may be anywhere");
    }

    /// A server that hangs up on the hello (as Exchange 2013 on an older Windows Server did,
    /// #153) is said by name, with what's likely wrong; not only as the system's words for a
    /// connection closed.
    #[test]
    fn a_server_that_hangs_up_on_the_hello_says_why_it_may_have() {
        let server = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let hangs_up = std::thread::spawn(move || {
            // MailCraft's hello, then the one asking what else it takes: both hung up on.
            for _ in 0..2 {
                let (mut c, _) = server.accept().unwrap();
                // Some of the hello read, the rest left unread: closing then resets the connection.
                let mut first = [0u8; 5];
                let _ = std::io::Read::read_exact(&mut c, &mut first);
            }
        });
        let sock = super::tcp("127.0.0.1", port).unwrap();
        let e = super::tls(sock, "mail.example.com").err().map(|e| e.to_string()).unwrap_or_default();
        hangs_up.join().unwrap();
        assert!(e.contains("mail.example.com ended the connection as it was being secured") && e.contains("TLS 1.0"), "{e}");
    }

    /// A server that refuses MailCraft's hello but takes RSA key exchange when it's offered (as a
    /// host's POP server did while Outlook connected) says so, by the cipher's name; the hello
    /// asking for it is the second connection, and offers the older kinds.
    #[test]
    fn a_server_that_takes_only_older_encryption_says_which() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = server.local_addr().unwrap().port();
        let old = std::thread::spawn(move || {
            let hello = |c: &mut std::net::TcpStream| {
                let mut head = [0u8; 5];
                c.read_exact(&mut head).unwrap();
                let mut body = vec![0u8; usize::from(u16::from_be_bytes([head[3], head[4]]))];
                c.read_exact(&mut body).unwrap();
                body
            };
            // MailCraft's own hello: no cipher in common.
            let (mut first, _) = server.accept().unwrap();
            hello(&mut first);
            first.write_all(&[0x15, 3, 3, 0, 2, 2, 40]).unwrap();
            // The second: it offers TLS_RSA_WITH_AES_256_CBC_SHA, which is chosen.
            let (mut second, _) = server.accept().unwrap();
            let offered = hello(&mut second);
            assert!(offered.windows(2).any(|w| w == [0x00, 0x35]));
            let mut body = vec![3, 3];
            body.extend([7u8; 32]);
            body.extend([0, 0x00, 0x35, 0]);
            let mut message = vec![2, 0, 0, u8::try_from(body.len()).unwrap()];
            message.extend(body);
            let mut record = vec![0x16, 3, 3, 0, u8::try_from(message.len()).unwrap()];
            record.extend(message);
            second.write_all(&record).unwrap();
        });
        let sock = super::tcp("127.0.0.1", port).unwrap();
        let e = super::tls(sock, "pop.example.com").err().map(|e| e.to_string()).unwrap_or_default();
        old.join().unwrap();
        assert!(e.contains("pop.example.com offers only older encryption"), "{e}");
        assert!(e.contains("TLS 1.2 with RSA key exchange") && e.contains("TLS_RSA_WITH_AES_256_CBC_SHA"), "{e}");
    }

    /// A certificate for other names (a domain's own `imap.` name pointing at its mail service's
    /// server, #402) says which names it's for, in plain words, and what to do; not rustls's
    /// `DnsName("*.mailbox.org")`.
    #[test]
    fn a_certificate_for_another_name_says_which_names_it_is_for() {
        use rustls::{CertificateError, Error, pki_types::ServerName};
        let wrong = |presented: Vec<String>| {
            let e = Error::InvalidCertificate(CertificateError::NotValidForNameContext {
                expected: ServerName::try_from("imap.example.org").unwrap().to_owned(),
                presented,
            });
            super::handshake_failed("imap.example.org", &std::io::Error::new(std::io::ErrorKind::InvalidData, e), None)
        };
        let e = wrong(vec![r#"DnsName("*.mail.example")"#.into(), r#"DnsName("mail.example")"#.into()]);
        assert!(!e.contains("DnsName"), "{e}");
        assert!(e.contains("imap.example.org") && e.contains("*.mail.example") && e.contains("mail.example or") && e.contains("server name"), "{e}");
        assert!(wrong(Vec::new()).contains("imap.example.org"));
        // A hostile certificate's names: only so many, only so long.
        let e = wrong((0..100).map(|i| format!(r#"DnsName("{}{i}.example")"#, "a".repeat(500))).collect());
        assert!(e.len() < 2000, "{}", e.len());
    }

    #[test]
    fn a_server_name_that_does_not_exist_says_what_to_check() {
        // `.invalid` never resolves (RFC 2606).
        let e = super::tcp("mail.no-such-host.invalid", 995).err().map(|e| e.to_string()).unwrap_or_default();
        assert!(e.contains("no server called mail.no-such-host.invalid") && e.contains("Server settings"), "{e}");
    }
}

#[cfg(test)]
mod attempt_order_tests {
    use super::*;

    #[test]
    fn connection_attempts_alternate_ip_versions() {
        let p = |s: &str| -> SocketAddr { s.parse().unwrap() };
        let (x1, x2, x3) = (p("198.51.100.7:993"), p("198.51.100.8:993"), p("198.51.100.9:993"));
        let (y1, y2) = (p("[2001:db8:0:1::7]:993"), p("[2001:db8:0:1::8]:993"));
        // Resolver led with AAAA: v6, v4, v6, v4, then the spare v4.
        assert_eq!(attempt_order(vec![y1, y2, x1, x2, x3], false), vec![y1, x1, y2, x2, x3]);
        // After a v6 miss, A records lead.
        assert_eq!(attempt_order(vec![y1, y2, x1, x2, x3], true), vec![x1, y1, x2, y2, x3]);
        // Resolver led with A: unchanged lead.
        assert_eq!(attempt_order(vec![x1, y1, y2], false), vec![x1, y1, y2]);
        assert_eq!(attempt_order(vec![], true), Vec::<SocketAddr>::new());
    }
}
