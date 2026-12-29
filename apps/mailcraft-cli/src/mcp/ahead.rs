//! The client's messages read as they come, on a thread of its own (issue #255): a command waits
//! for the user's answer in MailCraft's window, and meanwhile the client may take its call back
//! (`notifications/cancelled`) or close. The server reads a message once it's done with the one
//! before, so it learnt neither until the user had answered, ten minutes later at the most.

use std::io::{BufRead, Read};
use std::sync::mpsc::{Receiver, sync_channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::client::Lines;

/// How long a command still goes on once the client closed its side: one that's run without a
/// question (a line of a script, piped in) is answered by then.
const AFTER_CLOSED: Duration = Duration::from_secs(2);
/// The most calls taken back that are kept: those not reached yet.
const CANCELLED_MAX: usize = 256;
/// The most read ahead: pieces of [`PIECE`] bytes.
const PIECES: usize = 256;
const PIECE: usize = 16 << 10;

#[derive(Default)]
struct Told {
    /// The call the server is at, by its request's id.
    at: Option<Value>,
    cancelled: Vec<Value>,
    closed: Option<Instant>,
}

/// What the client said since the call that's on.
#[derive(Clone, Default)]
pub(super) struct Client(Arc<Mutex<Told>>);

impl Client {
    fn told(&self) -> MutexGuard<'_, Told> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The server is at the request `id` (none: a batch's, or one that has none).
    pub(super) fn at(&self, id: Option<Value>) {
        self.told().at = id;
    }

    /// Whether the client took the call that's on back.
    pub(super) fn cancelled(&self) -> bool {
        let t = self.told();
        t.at.as_ref().is_some_and(|id| t.cancelled.contains(id))
    }

    /// Whether the client no longer waits for the call that's on: taken back, or it closed.
    pub(super) fn gone(&self) -> bool {
        self.cancelled() || self.told().closed.is_some_and(|at| at.elapsed() >= AFTER_CLOSED)
    }

    fn heard(&self, line: &[u8]) {
        let Ok(said) = serde_json::from_slice::<Value>(line) else { return };
        if said.get("method").and_then(Value::as_str) != Some("notifications/cancelled") {
            return;
        }
        if let Some(id) = said.get("params").and_then(|p| p.get("requestId")) {
            let mut t = self.told();
            if t.cancelled.len() >= CANCELLED_MAX {
                t.cancelled.remove(0);
            }
            t.cancelled.push(id.clone());
        }
    }
}

/// What the client sends, for the server to read when it comes to it.
pub(super) struct Ahead {
    pieces: Receiver<std::io::Result<Vec<u8>>>,
    piece: Vec<u8>,
    read: usize,
}

impl Ahead {
    /// Read `from` ahead, on a thread that ends with it (or with the program).
    pub(super) fn of(mut from: impl Read + Send + 'static, client: Client) -> std::io::Result<Ahead> {
        let (tx, pieces) = sync_channel(PIECES);
        std::thread::Builder::new().name("client".into()).spawn(move || {
            let mut lines = Lines::default();
            let mut piece = vec![0; PIECE];
            loop {
                let n = match from.read(&mut piece) {
                    Ok(0) => break,
                    Ok(n) => n,
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => {
                        let _ = tx.send(Err(e));
                        break;
                    }
                };
                let read = piece.get(..n).unwrap_or_default();
                lines.heard(read, |line| client.heard(line));
                if tx.send(Ok(read.to_vec())).is_err() {
                    break;
                }
            }
            client.told().closed = Some(Instant::now());
        })?;
        Ok(Ahead { pieces, piece: Vec::new(), read: 0 })
    }
}

impl Read for Ahead {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let n = self.fill_buf()?.read(into)?;
        self.consume(n);
        Ok(n)
    }
}

impl BufRead for Ahead {
    fn fill_buf(&mut self) -> std::io::Result<&[u8]> {
        if self.read >= self.piece.len() {
            // (None left to come: the client closed.)
            self.piece = self.pieces.recv().unwrap_or_else(|_| Ok(Vec::new()))?;
            self.read = 0;
        }
        Ok(self.piece.get(self.read..).unwrap_or_default())
    }

    fn consume(&mut self, n: usize) {
        self.read = self.read.saturating_add(n).min(self.piece.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What a client sends, piece by piece, as a pipe gives it.
    struct Pipe(Receiver<Vec<u8>>);

    impl Read for Pipe {
        fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
            let piece = self.0.recv().unwrap_or_default();
            into[..piece.len()].copy_from_slice(&piece);
            Ok(piece.len())
        }
    }

    fn until(what: &str, done: impl Fn() -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done() {
            assert!(Instant::now() < end, "{what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// A call taken back is known of while the server is still at it, whatever its id is and
    /// however the line comes; and so is a client that closed, a moment after. The server reads
    /// all of it as it was sent.
    #[test]
    fn what_a_client_says_is_heard_during_a_call() {
        let (tx, rx) = sync_channel(16);
        let client = Client::default();
        let mut ahead = Ahead::of(Pipe(rx), client.clone()).unwrap();
        let cancel = |id: &str| format!("{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{{\"requestId\":{id}}}}}\n");
        let sent = [cancel("7"), "not json\n".into(), cancel("\"a\""), "{\"method\":\"ping\",\"id\":3}\n".into()].concat();
        client.at(Some(Value::from(7)));
        assert!(!client.gone());
        let (first, rest) = sent.split_at(20);
        tx.send(first.into()).unwrap();
        tx.send(rest.into()).unwrap();
        until("taken back", || client.cancelled());
        client.at(Some(Value::from("7")));
        assert!(!client.gone(), "another call");
        client.at(Some(Value::from("a")));
        until("by a name", || client.gone());
        client.at(None);
        assert!(!client.gone());
        drop(tx);
        let mut read = String::new();
        ahead.read_to_string(&mut read).unwrap();
        assert_eq!(read, sent);
        until("closed", || client.gone());
        assert!(!client.cancelled());
    }
}
