//! The client's messages read as they come, on a thread of its own (issue #255): a call waits for
//! the user's answer in MailCraft's window, or for mail being read, and meanwhile the client may
//! take it back (`notifications/cancelled`) or close. The server reads a message once it's done
//! with the one before, so it learnt neither until the user had answered, ten minutes later at
//! the most.

use std::collections::VecDeque;
use std::io::{BufRead, Read};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::client::Lines;

/// How long a command still goes on once the client closed its side, before it's taken back: one
/// that runs without a question (a line of a script, piped in) has been run by then.
const AFTER_CLOSED: Duration = Duration::from_secs(2);
/// The most calls taken back that are kept: those not reached yet.
const CANCELLED_MAX: usize = 1024;
/// The most read ahead, in bytes: past that, nothing more is heard until the server has read some.
/// More than a few of the longest lines it takes, however small the pieces they come in.
const AHEAD_MAX: usize = 4 * super::INFO.max_line;
const PIECE: usize = 16 << 10;

/// A call of a tool the server is to make, as its message has it.
struct Call {
    id: Value,
    name: String,
    args: Value,
}

#[derive(Default)]
struct Told {
    /// The calls of the message the server is at, in order: one, or a batch's.
    calls: VecDeque<Call>,
    /// The call it's at.
    at: Option<Value>,
    cancelled: VecDeque<Value>,
    closed: Option<Instant>,
}

/// What the client said since the call that's on.
#[derive(Clone, Default)]
pub(super) struct Client(Arc<Mutex<Told>>);

impl Client {
    fn told(&self) -> MutexGuard<'_, Told> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The server is at the message `said`: a request, or a batch of them.
    pub(super) fn at(&self, said: &Value) {
        let mut t = self.told();
        t.at = None;
        t.calls = each(said).filter_map(call_of).collect();
    }

    /// The server calls `name` with `args` now: which of the message's calls it is. Those before
    /// it were refused without being made.
    pub(super) fn calling(&self, name: &str, args: &Value) {
        let mut t = self.told();
        t.at = None;
        while let Some(call) = t.calls.pop_front() {
            if call.name == name && call.args == *args {
                t.at = Some(call.id);
                break;
            }
        }
    }

    /// Whether the client took the call that's on back.
    pub(super) fn cancelled(&self) -> bool {
        let t = self.told();
        t.at.as_ref().is_some_and(|id| t.cancelled.contains(id))
    }

    /// Whether the client closed its side: it may still read what's left to answer (a script's
    /// calls, piped in), or be gone.
    pub(super) fn closed(&self) -> bool {
        self.told().closed.is_some()
    }

    /// Whether it closed a while ago ([`AFTER_CLOSED`]).
    pub(super) fn gone(&self) -> bool {
        self.told().closed.is_some_and(|at| at.elapsed() >= AFTER_CLOSED)
    }

    fn heard(&self, line: &[u8]) {
        let Ok(said) = serde_json::from_slice::<Value>(line) else { return };
        for one in each(&said).filter(|m| m.get("method").and_then(Value::as_str) == Some("notifications/cancelled")) {
            if let Some(id) = one.get("params").and_then(|p| p.get("requestId")) {
                let mut t = self.told();
                if t.cancelled.len() >= CANCELLED_MAX {
                    t.cancelled.pop_front();
                }
                t.cancelled.push_back(id.clone());
            }
        }
    }
}

/// The messages of a line: itself, or a batch's.
fn each(said: &Value) -> impl Iterator<Item = &Value> {
    said.as_array().map_or(std::slice::from_ref(said), Vec::as_slice).iter()
}

/// The tool call a message is, when it's one, its arguments as the server hands them on.
fn call_of(said: &Value) -> Option<Call> {
    if said.get("method").and_then(Value::as_str) != Some("tools/call") {
        return None;
    }
    let params = said.get("params")?;
    let args = params.get("arguments").filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
    Some(Call { id: said.get("id")?.clone(), name: params.get("name")?.as_str()?.to_string(), args })
}

/// What was read and the server hasn't come to.
#[derive(Default)]
struct Kept {
    bytes: Vec<u8>,
    ended: Option<std::io::Result<()>>,
    /// The server reads no more.
    left: bool,
}

#[derive(Default)]
struct Shared {
    kept: Mutex<Kept>,
    changed: Condvar,
}

impl Shared {
    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Wait until `ready`.
    fn when(&self, ready: impl Fn(&Kept) -> bool) -> MutexGuard<'_, Kept> {
        self.changed.wait_while(self.kept(), |k| !ready(k)).unwrap_or_else(PoisonError::into_inner)
    }
}

/// What the client sends, for the server to read when it comes to it.
pub(super) struct Ahead {
    shared: Arc<Shared>,
    piece: Vec<u8>,
    read: usize,
}

impl Ahead {
    /// Read `from` ahead, on a thread that ends with it (or with the program).
    pub(super) fn of(mut from: impl Read + Send + 'static, client: Client) -> std::io::Result<Ahead> {
        let shared = Arc::<Shared>::default();
        let kept = Arc::clone(&shared);
        std::thread::Builder::new().name("client".into()).spawn(move || {
            let mut lines = Lines::default();
            let mut piece = vec![0; PIECE];
            let ended = loop {
                let read = match from.read(&mut piece) {
                    Ok(0) => break Ok(()),
                    Ok(n) => piece.get(..n).unwrap_or_default(),
                    Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(e) => break Err(e),
                };
                lines.heard(read, |line| client.heard(line));
                let mut k = kept.when(|k| k.left || k.bytes.len() < AHEAD_MAX);
                if k.left {
                    break Ok(());
                }
                k.bytes.extend_from_slice(read);
                drop(k);
                kept.changed.notify_all();
            };
            client.told().closed = Some(Instant::now());
            kept.kept().ended = Some(ended);
            kept.changed.notify_all();
        })?;
        Ok(Ahead { shared, piece: Vec::new(), read: 0 })
    }
}

impl Drop for Ahead {
    fn drop(&mut self) {
        self.shared.kept().left = true;
        self.shared.changed.notify_all();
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
            let mut k = self.shared.when(|k| !k.bytes.is_empty() || k.ended.is_some());
            self.piece = std::mem::take(&mut k.bytes);
            self.read = 0;
            // (Its end, said once: nothing comes after it.)
            if self.piece.is_empty()
                && let Some(Err(e)) = k.ended.replace(Ok(()))
            {
                return Err(e);
            }
            drop(k);
            self.shared.changed.notify_all();
        }
        Ok(self.piece.get(self.read..).unwrap_or_default())
    }

    fn consume(&mut self, n: usize) {
        self.read = self.read.saturating_add(n).min(self.piece.len());
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, sync_channel};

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

    fn tool(id: impl Into<Value>, args: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id.into(), "method": "tools/call", "params": {"name": "x", "arguments": args}})
    }

    /// The server at a call of its own message, by its id.
    fn calls(client: &Client, id: impl Into<Value>) {
        client.at(&tool(id, json!({})));
        client.calling("x", &json!({}));
    }

    fn cancel(id: &str) -> String {
        format!("{{\"jsonrpc\":\"2.0\",\"method\":\"notifications/cancelled\",\"params\":{{\"requestId\":{id}}}}}\n")
    }

    /// A call taken back is known of while the server is still at it, whatever its id is and
    /// however the line comes; and so is a client that closed, a moment after. The server reads
    /// all of it as it was sent.
    #[test]
    fn what_a_client_says_is_heard_during_a_call() {
        let (tx, rx) = sync_channel(16);
        let client = Client::default();
        let mut ahead = Ahead::of(Pipe(rx), client.clone()).unwrap();
        let sent = [cancel("7"), "not json\n".into(), cancel("\"a\""), "{\"method\":\"ping\",\"id\":3}\n".into()].concat();
        calls(&client, 7);
        assert!(!client.cancelled());
        let (first, rest) = sent.split_at(20);
        tx.send(first.into()).unwrap();
        tx.send(rest.into()).unwrap();
        until("taken back", || client.cancelled());
        calls(&client, "7");
        assert!(!client.cancelled(), "another call");
        calls(&client, "a");
        until("by a name", || client.cancelled());
        client.at(&json!({"method": "ping", "id": "a"}));
        assert!(!client.cancelled() && !client.closed());
        drop(tx);
        let mut read = String::new();
        ahead.read_to_string(&mut read).unwrap();
        assert_eq!(read, sent);
        assert!(client.closed());
        until("closed", || client.gone());
        assert!(!client.cancelled());
    }

    /// Found in the review of #255: what's read ahead was counted by its pieces, and a few
    /// hundred small messages sent during a call (pings) kept a cancel after them, or the client's
    /// end, from being heard.
    #[test]
    fn a_cancel_is_heard_however_many_messages_come_before_it() {
        let (tx, rx) = sync_channel(16);
        let client = Client::default();
        let ahead = Ahead::of(Pipe(rx), client.clone()).unwrap();
        calls(&client, 7);
        let sends = std::thread::spawn(move || {
            for _ in 0..2_000 {
                tx.send(b"{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"ping\"}\n".to_vec()).unwrap();
            }
            tx.send(cancel("7").into_bytes()).unwrap();
        });
        until("taken back", || client.cancelled());
        until("closed", || client.closed());
        sends.join().unwrap();
        drop(ahead);
    }

    /// Nor does a client that sends without end have more kept of it than [`AHEAD_MAX`]; and the
    /// thread reading it ends with the server.
    #[test]
    fn what_is_read_ahead_has_an_end() {
        let (tx, rx) = sync_channel(0);
        let ahead = Ahead::of(Pipe(rx), Client::default()).unwrap();
        let sends = std::thread::spawn(move || (0..).take_while(|_| tx.send(vec![b'x'; PIECE]).is_ok()).count());
        let shared = Arc::clone(&ahead.shared);
        until("full", || shared.kept().bytes.len() >= AHEAD_MAX);
        std::thread::sleep(Duration::from_millis(50));
        assert!(shared.kept().bytes.len() < AHEAD_MAX + PIECE);
        drop(ahead);
        assert!(sends.join().unwrap() < AHEAD_MAX / PIECE + 4);
    }

    /// Found in the review of #255: a cancel in a batch, or for a call in one, was never heard.
    /// Each call of a batch goes by its own id, and one refused before it's made is passed over.
    #[test]
    fn a_batch_s_calls_and_cancels_are_heard() {
        let client = Client::default();
        client.at(&json!([tool(1, json!({"a": 1})), tool(2, Value::Null), {"method": "ping", "id": 3}, tool(4, json!({"a": 1})), "junk"]));
        client.heard(format!("[{},{}]\n", cancel("2").trim(), cancel("4").trim()).as_bytes());
        assert!(!client.cancelled(), "none is on yet");
        client.calling("x", &json!({"a": 1}));
        assert!(!client.cancelled());
        client.calling("x", &json!({}));
        assert!(client.cancelled());
        client.calling("x", &json!({"a": 1}));
        assert!(client.cancelled());
        // The first refused by the server, unmade: the next is itself.
        client.at(&json!([tool(5, json!({"wrong": 1})), tool(4, json!({}))]));
        client.calling("x", &json!({}));
        assert!(client.cancelled());
    }
}
