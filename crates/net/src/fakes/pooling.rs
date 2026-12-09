//! A proxy in front of an HTTP server on this computer that passes each request on over any of
//! its kept connections to the server, as Envoy does by default (issue #342): the one freed last,
//! or a new one when all are at work. A client's connection is not kept to one of the server's,
//! so what the server holds per connection (an NTLM sign-in, begun or done) serves whichever
//! request comes next on it. Or, as Envoy can be set to, each client connection with its own;
//! and either closing a connection after an NTLM challenge, as one that closes them after so
//! many requests does; or passing an answer to another server than its challenge's, as one that
//! balances each request across Exchange's servers does (issue #372).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::http;

/// How the proxy behaves; by default it passes everything at once.
#[derive(Clone, Default)]
pub(crate) struct Pooling {
    /// How long each answer is held at the server: a busy Exchange's time, so requests overlap.
    pub slow: Duration,
    /// The NTLM challenge (counted from 1, on any connection) after which the proxy closes its
    /// connection to the server, as one that closes them after so many requests does: the
    /// answer to it goes to the server on another.
    pub close_after_challenge: Option<usize>,
    /// The NTLM challenge (counted the same) after which the proxy closes the client's
    /// connection, saying so (`Connection: close`), as one that closes them after so many
    /// requests does: the answer comes on a new one.
    pub close_client_after_challenge: Option<usize>,
    /// Each client connection has connections to the server of its own (Envoy's
    /// `connection_pool_per_downstream_connection`): what it signed in serves it alone.
    pub per_client: bool,
    /// How many NTLM answers (counted on any connection) go to another of the servers than the
    /// one that gave their challenge, as from a proxy balancing each request across Exchange's
    /// servers: a connection of its own to the server, which never gave it a challenge. Each
    /// answer then names the server that gave it, as Exchange's do (`X-FEServer`: `EX01`, the
    /// other `EX02`).
    pub split_answers: usize,
    /// The answers split so far, of all the proxy's connections.
    pub split: Arc<AtomicUsize>,
}

/// A connection to the server, kept for the next request.
struct Upstream {
    to: TcpStream,
    from: BufReader<TcpStream>,
}

impl Pooling {
    /// The proxy started in front of the server at `port` on this computer: its port.
    pub(crate) fn to(self, port: u16) -> u16 {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = listener.local_addr().unwrap().port();
        let idle: Arc<Mutex<Vec<Upstream>>> = Arc::default();
        let challenges = Arc::new(AtomicUsize::new(0));
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                let (idle, challenges, how) = (idle.clone(), challenges.clone(), self.clone());
                std::thread::spawn(move || how.serve(client, port, &idle, &challenges));
            }
        });
        at
    }

    /// A client's requests, each on the server connection freed last.
    fn serve(&self, client: TcpStream, port: u16, shared: &Mutex<Vec<Upstream>>, challenges: &AtomicUsize) {
        let own: Mutex<Vec<Upstream>> = Mutex::default();
        let idle = if self.per_client { &own } else { shared };
        let mut reader = BufReader::new(client.try_clone().unwrap());
        let mut client = client;
        let mut after_challenge = false;
        while let Some(r) = http::read_request(&mut reader) {
            let elsewhere = after_challenge && self.split.fetch_add(1, Ordering::SeqCst) < self.split_answers;
            let taken = if elsewhere { None } else { idle.lock().unwrap().pop() };
            let mut up = match taken {
                Some(up) => up,
                None => {
                    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
                    Upstream { from: BufReader::new(s.try_clone().unwrap()), to: s }
                }
            };
            let mut head = format!("{} {} HTTP/1.1\r\n", r.method, r.target);
            for (k, v) in &r.headers {
                head.push_str(&format!("{k}: {v}\r\n"));
            }
            head.push_str("\r\n");
            if up.to.write_all(head.as_bytes()).and_then(|()| up.to.write_all(&r.body)).is_err() {
                return;
            }
            std::thread::sleep(self.slow);
            let Some((mut answer, challenge)) = read_answer(&mut up.from) else { return };
            after_challenge = challenge;
            let n = if challenge { challenges.fetch_add(1, Ordering::SeqCst) + 1 } else { 0 };
            // Free again as soon as the server has answered, before the client has the answer.
            if !elsewhere && (!challenge || self.close_after_challenge != Some(n)) {
                idle.lock().unwrap().push(up);
            }
            if self.split_answers > 0 {
                let named = format!("X-FEServer: {}\r\n", if elsewhere { "EX02" } else { "EX01" });
                if let Some(at) = answer.windows(4).position(|w| w == b"\r\n\r\n") {
                    answer.splice(at + 2..at + 2, named.bytes());
                }
            }
            let ending = challenge && self.close_client_after_challenge == Some(n);
            if ending {
                // `Connection: close` among the answer's headers (before the blank line).
                if let Some(at) = answer.windows(4).position(|w| w == b"\r\n\r\n") {
                    answer.splice(at + 2..at + 2, b"Connection: close\r\n".iter().copied());
                }
            }
            if client.write_all(&answer).is_err() || ending {
                return;
            }
        }
    }
}

/// One answer off a server connection, whole (its length is in `Content-Length`), and whether it
/// carries an NTLM challenge.
fn read_answer(from: &mut BufReader<TcpStream>) -> Option<(Vec<u8>, bool)> {
    let mut out = Vec::new();
    let (mut length, mut challenge) = (0usize, false);
    loop {
        let mut line = String::new();
        if from.read_line(&mut line).ok()? == 0 {
            return None;
        }
        out.extend_from_slice(line.as_bytes());
        if line == "\r\n" {
            break;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        if k.trim().eq_ignore_ascii_case("content-length") {
            length = v.trim().parse().ok()?;
        }
        let v = v.trim();
        challenge |= k.trim().eq_ignore_ascii_case("www-authenticate") && v.len() > 5 && v.get(..5).is_some_and(|p| p.eq_ignore_ascii_case("ntlm "));
    }
    let mut body = vec![0u8; length];
    from.read_exact(&mut body).ok()?;
    out.extend_from_slice(&body);
    Some((out, challenge))
}
