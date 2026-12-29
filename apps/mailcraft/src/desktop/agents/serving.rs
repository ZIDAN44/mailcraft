//! The connections agents make to the window (issue #255), each served by `craft-control` with a
//! channel of its own for what it asks: when the connection ends, its channel does, and the window
//! takes back what it still asks the user for it ([`super::Channel`]). `craft-control`'s own
//! listener hands every connection's requests over as one, and tells no one that a client left.

use std::io::Write;
use std::net::{Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use craft_control::ControlRequest;
use craft_control::server::{Hub, MAX_CONNECTIONS};

/// An agent's connection: its number, and what it asks. The receiver is disconnected once the
/// connection ended.
pub(super) struct Client {
    pub(super) id: u64,
    pub(super) requests: Receiver<ControlRequest>,
}

/// The connections open now, to close them when the listener stops.
#[derive(Default)]
struct Open {
    stopped: AtomicBool,
    streams: Mutex<Vec<(u64, TcpStream)>>,
}

impl Open {
    fn streams(&self) -> MutexGuard<'_, Vec<(u64, TcpStream)>> {
        self.streams.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Its connection ended here. It's shut down, not only let go of: on Windows a program started
    /// meanwhile (the browser, for a link) has a copy of a cloned socket, and would keep the
    /// agent's side waiting for as long as it's open.
    fn close(&self, id: u64) {
        let mut streams = self.streams();
        if let Some(i) = streams.iter().position(|(n, _)| *n == id) {
            let _ = streams.remove(i).1.shutdown(Shutdown::Both);
        }
    }

    fn close_all(&self) {
        for (_, stream) in self.streams().drain(..) {
            let _ = stream.shutdown(Shutdown::Both);
        }
    }
}

/// The listener, until it's stopped.
pub(super) struct Serving {
    addr: SocketAddr,
    open: Arc<Open>,
    closed: Receiver<()>,
    pub(super) clients: Receiver<Client>,
}

impl Serving {
    /// Serve `listener` (on loopback) for whoever shows `token`, on threads of its own, at most
    /// [`MAX_CONNECTIONS`] at once; `wake` has the window look when a connection ended.
    pub(super) fn start(listener: TcpListener, hub: Hub, token: String, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<Serving> {
        let addr = listener.local_addr()?;
        if !addr.ip().is_loopback() {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidInput, "agents are let in on loopback only"));
        }
        let open = Arc::new(Open::default());
        let (clients_tx, clients) = channel();
        let (closed_tx, closed) = channel::<()>();
        let shared = Arc::clone(&open);
        let served = Arc::new((hub, token, wake));
        std::thread::Builder::new().name("agents-listen".into()).spawn(move || {
            // Dropped as this thread ends, after the listener: `Serving::stop` waits for that.
            let _closed = closed_tx;
            let listener = listener;
            for (id, stream) in (0u64..).zip(listener.incoming()) {
                if shared.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    // Out of sockets, say: not tried again without end at full speed.
                    std::thread::sleep(Duration::from_millis(50));
                    continue;
                };
                // One that can't be closed with the rest isn't served.
                let Ok(copy) = stream.try_clone() else { continue };
                {
                    let mut streams = shared.streams();
                    if streams.len() >= MAX_CONNECTIONS {
                        drop(streams);
                        let _ = stream.write_all(b"{\"ok\":false,\"error\":\"too many connections\"}\n");
                        continue;
                    }
                    streams.push((id, copy));
                }
                // Stopped while this one was being accepted: it's closed with the rest.
                if shared.stopped.load(Ordering::SeqCst) {
                    shared.close_all();
                    break;
                }
                let (tx, requests) = channel();
                if clients_tx.send(Client { id, requests }).is_err() {
                    break;
                }
                let (served, ended) = (Arc::clone(&served), Arc::clone(&shared));
                let thread = std::thread::Builder::new().name("agents-client".into()).spawn(move || {
                    let (hub, token, wake) = &*served;
                    // Not patient: a command alone may wait for a person (`Summary::long`).
                    hub.serve(stream, token, tx, false);
                    ended.close(id);
                    wake();
                });
                if thread.is_err() {
                    shared.streams().retain(|(i, _)| *i != id);
                }
            }
        })?;
        Ok(Serving { addr, open, closed, clients })
    }

    pub(super) fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Stop listening, and end every connection. Returns once the port is closed (at most a couple
    /// of seconds): answers just given go out meanwhile.
    pub(super) fn stop(self) {
        self.open.stopped.store(true, Ordering::SeqCst);
        // The listener waits for a connection: one of our own has it look.
        let _ = TcpStream::connect_timeout(&self.addr, Duration::from_secs(1));
        let _ = self.closed.recv_timeout(Duration::from_secs(2));
        self.open.close_all();
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use std::io::Read;

    /// Found as a test of another part started a program: a connection the window ended stayed
    /// open to the agent until that program closed.
    #[test]
    fn a_connection_ended_here_ends_whatever_was_started_meanwhile() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let hub = Hub::new(super::super::Mail, || {}, 1 << 20);
        let serving = Serving::start(listener, hub, "the token".into(), || {}).unwrap();
        let mut agent = TcpStream::connect(serving.addr).unwrap();
        // Served by now, its socket's copies made.
        let _client = serving.clients.recv_timeout(Duration::from_secs(10)).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        let waits = std::process::Stdio::piped();
        let mut program = std::process::Command::new("cmd").args(["/C", "pause"]).stdin(waits).stdout(std::process::Stdio::null()).spawn().unwrap();
        // Let in, then ended for saying nothing that can be read.
        let lines = "{\"id\":1,\"method\":\"control.running\",\"token\":\"the token\"}\n".to_string() + &"x\n".repeat(100);
        agent.write_all(lines.as_bytes()).unwrap();
        agent.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        // (Reset or read to its end: either way it's told.)
        let ended = loop {
            match agent.read(&mut [0; 4096]) {
                Ok(0) => break true,
                Ok(_) => {}
                Err(e) => break !matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock),
            }
        };
        let _ = program.kill();
        let _ = program.wait();
        assert!(ended, "still open");
        serving.stop();
    }
}
