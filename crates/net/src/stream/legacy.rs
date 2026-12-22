//! What a server that refused MailCraft's secure connection takes instead: asked once more with
//! a hello that offers the older kinds of encryption too (RFC 5246's), its answer says which
//! version and cipher it chose, and for a DHE key exchange how long its key is. Only to say so
//! in the error, for the user to pass on to the server's administrator: nothing is sent over
//! it, and it ends at the server's first messages, before any key is agreed.

use std::io::{Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::time::{Duration, Instant};

/// How long the second hello waits, to connect and then for the whole answer (a server sending a
/// byte now and then held it for hours): it only adds to a failure.
const PATIENCE: Duration = Duration::from_secs(8);
/// How much of the server's answer is read at most: its hello, certificates and key.
const MOST: usize = 128 * 1024;
/// A record's body at most (RFC 5246 §6.2.3: 2^14 and what compression and a MAC add).
const RECORD: usize = 16384 + 2048;

/// What the server chose from the older kinds offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    /// The protocol version it answered with (`0x0303` is TLS 1.2).
    pub version: u16,
    /// The cipher suite it chose (one of those offered).
    pub suite: u16,
    /// For a DHE key exchange, its key's length in bits, when its key message was read.
    pub dh_bits: Option<usize>,
}

/// The cipher suites offered, with their names (RFC 5246, 5288, 5289, 4492, 7905): those
/// MailCraft uses first, so a server that has one of them chooses it, then the older ones.
const SUITES: &[(u16, &str)] = &[
    (0xc02b, "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256"),
    (0xc02f, "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256"),
    (0xc02c, "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384"),
    (0xc030, "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384"),
    (0xcca9, "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256"),
    (0xcca8, "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256"),
    (0xc023, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256"),
    (0xc027, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256"),
    (0xc024, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384"),
    (0xc028, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384"),
    (0xc009, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA"),
    (0xc013, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA"),
    (0xc00a, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA"),
    (0xc014, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA"),
    (0x009e, "TLS_DHE_RSA_WITH_AES_128_GCM_SHA256"),
    (0x009f, "TLS_DHE_RSA_WITH_AES_256_GCM_SHA384"),
    (0x0067, "TLS_DHE_RSA_WITH_AES_128_CBC_SHA256"),
    (0x006b, "TLS_DHE_RSA_WITH_AES_256_CBC_SHA256"),
    (0x0033, "TLS_DHE_RSA_WITH_AES_128_CBC_SHA"),
    (0x0039, "TLS_DHE_RSA_WITH_AES_256_CBC_SHA"),
    (0x009c, "TLS_RSA_WITH_AES_128_GCM_SHA256"),
    (0x009d, "TLS_RSA_WITH_AES_256_GCM_SHA384"),
    (0x003c, "TLS_RSA_WITH_AES_128_CBC_SHA256"),
    (0x003d, "TLS_RSA_WITH_AES_256_CBC_SHA256"),
    (0x002f, "TLS_RSA_WITH_AES_128_CBC_SHA"),
    (0x0035, "TLS_RSA_WITH_AES_256_CBC_SHA"),
    (0xc012, "TLS_ECDHE_RSA_WITH_3DES_EDE_CBC_SHA"),
    (0x0016, "TLS_DHE_RSA_WITH_3DES_EDE_CBC_SHA"),
    (0x000a, "TLS_RSA_WITH_3DES_EDE_CBC_SHA"),
    (0xc011, "TLS_ECDHE_RSA_WITH_RC4_128_SHA"),
    (0x0005, "TLS_RSA_WITH_RC4_128_SHA"),
    (0x0004, "TLS_RSA_WITH_RC4_128_MD5"),
];

/// Ask the server at `at` (`host`, as the account names it) what it takes. `None` when it
/// can't be reached, refuses this hello too, or answers with something that isn't a hello.
pub(crate) fn ask(at: SocketAddr, host: &str) -> Option<Choice> {
    let mut sock = TcpStream::connect_timeout(&at, PATIENCE).ok()?;
    sock.set_read_timeout(Some(PATIENCE)).ok()?;
    sock.set_write_timeout(Some(PATIENCE)).ok()?;
    sock.write_all(&hello(host)).ok()?;
    answer(&mut Until { sock, end: Instant::now() + PATIENCE })
}

/// A server's bytes until `end`: each read has only the time that's left.
struct Until {
    sock: TcpStream,
    end: Instant,
}

impl Read for Until {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.sock.set_read_timeout(Some(left))?;
        self.sock.read(buf)
    }
}

/// The ClientHello (RFC 5246 §7.4.1.2), in a record: TLS 1.2 at most, every suite of
/// [`SUITES`], the server's name when it is one (RFC 6066 §3), and the curves and signatures an
/// ECDHE suite needs (RFC 4492, RFC 5246 §7.4.1.4.1).
pub fn hello(host: &str) -> Vec<u8> {
    let mut ext = Vec::new();
    let named = host.parse::<IpAddr>().is_err() && host.is_ascii() && !host.is_empty() && host.len() <= 253;
    if named {
        let name = host.trim_end_matches('.').as_bytes();
        let mut list = vec![0];
        put16(&mut list, name);
        extension(&mut ext, 0x0000, &with_length(&list));
    }
    let groups: Vec<u8> = [0x001du16, 0x0017, 0x0018, 0x0019].iter().flat_map(|g| g.to_be_bytes()).collect();
    extension(&mut ext, 0x000a, &with_length(&groups));
    extension(&mut ext, 0x000b, &[1, 0]);
    let signatures: Vec<u8> =
        [0x0403u16, 0x0804, 0x0401, 0x0503, 0x0805, 0x0501, 0x0806, 0x0601, 0x0203, 0x0201].iter().flat_map(|s| s.to_be_bytes()).collect();
    extension(&mut ext, 0x000d, &with_length(&signatures));
    extension(&mut ext, 0xff01, &[0]);

    let mut body = vec![3, 3];
    // The random needn't be: no key comes of this hello.
    body.extend((0u8..32).map(|i| i.wrapping_mul(37) ^ 0x5a));
    body.push(0);
    let suites: Vec<u8> = SUITES.iter().flat_map(|(s, _)| s.to_be_bytes()).collect();
    put16(&mut body, &suites);
    body.extend([1, 0]);
    put16(&mut body, &ext);

    let mut message = vec![1];
    put24(&mut message, &body);
    let mut record = vec![0x16, 3, 1];
    put16(&mut record, &message);
    record
}

/// The server's answer to [`hello`], read from its records: what its ServerHello chose, and for
/// DHE the length of the prime in its ServerKeyExchange (RFC 5246 §7.4.3). `None` for an alert,
/// a suite or version that wasn't offered, or anything malformed.
pub fn answer(from: &mut impl Read) -> Option<Choice> {
    let mut messages = Vec::new();
    let mut read = 0usize;
    let mut chosen: Option<Choice> = None;
    loop {
        let mut header = [0u8; 5];
        if from.read_exact(&mut header).is_err() {
            // What was read is all there is: the hello's choice stands without the key's length.
            return chosen;
        }
        let length = usize::from(u16::from_be_bytes([header[3], header[4]]));
        read = read.saturating_add(5 + length);
        if header[0] != 0x16 || header[1] != 3 || length > RECORD || read > MOST {
            return chosen;
        }
        let mut body = vec![0u8; length];
        if from.read_exact(&mut body).is_err() {
            return chosen;
        }
        messages.extend_from_slice(&body);
        // Each whole handshake message so far, in order.
        let mut at = 0usize;
        while let Some((kind, body)) = message(&messages, at) {
            at = at.saturating_add(4 + body.len());
            match (kind, &mut chosen) {
                (2, None) => {
                    let c = server_hello(body)?;
                    if !is_dhe(c.suite) {
                        return Some(c);
                    }
                    chosen = Some(c);
                }
                (12, Some(c)) => {
                    c.dh_bits = prime_bits(body);
                    return chosen;
                }
                (14, Some(_)) => return chosen,
                (_, None) => return None,
                _ => {}
            }
        }
        messages.drain(..at.min(messages.len()));
    }
}

/// The handshake message starting at `at` in `bytes`, when it's all there: its type and body.
fn message(bytes: &[u8], at: usize) -> Option<(u8, &[u8])> {
    let head = bytes.get(at..at.checked_add(4)?)?;
    let length = usize::from(head[1]) << 16 | usize::from(head[2]) << 8 | usize::from(head[3]);
    let start = at + 4;
    Some((head[0], bytes.get(start..start.checked_add(length)?)?))
}

/// A ServerHello's version and suite, when both are among those offered.
fn server_hello(body: &[u8]) -> Option<Choice> {
    let version = u16::from_be_bytes([*body.first()?, *body.get(1)?]);
    let session = usize::from(*body.get(34)?);
    let at = 35usize.checked_add(session)?;
    let suite = u16::from_be_bytes([*body.get(at)?, *body.get(at + 1)?]);
    (version_name(version).is_some() && name(suite).is_some()).then_some(Choice { version, suite, dh_bits: None })
}

/// A DHE ServerKeyExchange's prime, `dh_p`, in bits (its leading zeros not counted).
fn prime_bits(body: &[u8]) -> Option<usize> {
    let length = usize::from(u16::from_be_bytes([*body.first()?, *body.get(1)?]));
    let prime = body.get(2..2 + length)?;
    let first = prime.iter().position(|b| *b != 0)?;
    let lead = prime.get(first)?.leading_zeros() as usize;
    Some((prime.len() - first) * 8 - lead)
}

fn is_dhe(suite: u16) -> bool {
    name(suite).is_some_and(|n| n.starts_with("TLS_DHE_"))
}

/// A suite's name, when it was offered.
pub fn name(suite: u16) -> Option<&'static str> {
    SUITES.iter().find(|(s, _)| *s == suite).map(|(_, n)| *n)
}

fn version_name(version: u16) -> Option<&'static str> {
    match version {
        0x0300 => Some("SSL 3.0"),
        0x0301 => Some("TLS 1.0"),
        0x0302 => Some("TLS 1.1"),
        0x0303 => Some("TLS 1.2"),
        _ => None,
    }
}

/// What the server chose, in words, when it's older than MailCraft uses: "TLS 1.2 with RSA key
/// exchange, which keeps no forward secrecy (TLS_RSA_WITH_AES_256_CBC_SHA)". `None` when it's
/// what MailCraft uses (TLS 1.2 with ECDHE and AES-GCM or ChaCha20): then the refusal was about
/// something else.
pub fn said(c: &Choice) -> Option<String> {
    let version = version_name(c.version)?;
    let suite = name(c.suite)?;
    let modern = suite.starts_with("TLS_ECDHE_") && (suite.contains("_GCM_") || suite.contains("CHACHA20"));
    if c.version == 0x0303 && modern {
        return None;
    }
    let what = if c.version < 0x0303 {
        String::new()
    } else if suite.starts_with("TLS_RSA_") {
        " with RSA key exchange, which keeps no forward secrecy".into()
    } else if suite.starts_with("TLS_DHE_") {
        match c.dh_bits {
            Some(bits) => format!(" with DHE key exchange and a {bits}-bit key"),
            None => " with DHE key exchange".into(),
        }
    } else {
        " with an older cipher".into()
    };
    Some(format!("{version}{what} ({suite})"))
}

fn put16(to: &mut Vec<u8>, bytes: &[u8]) {
    let length = u16::try_from(bytes.len()).unwrap_or(u16::MAX);
    to.extend(length.to_be_bytes());
    to.extend(bytes.get(..usize::from(length)).unwrap_or(bytes));
}

fn put24(to: &mut Vec<u8>, bytes: &[u8]) {
    let length = bytes.len().min(0xff_ffff);
    to.extend([(length >> 16) as u8, (length >> 8) as u8, length as u8]);
    to.extend(bytes.get(..length).unwrap_or(bytes));
}

fn with_length(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put16(&mut out, bytes);
    out
}

fn extension(to: &mut Vec<u8>, kind: u16, body: &[u8]) {
    to.extend(kind.to_be_bytes());
    put16(to, body);
}

#[cfg(test)]
mod tests;
