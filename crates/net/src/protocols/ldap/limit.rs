//! How long a directory has to answer, in all: a server that sends a byte now and then never
//! meets a read's own time limit, inside TLS least of all, so the connection is ended for it.

use std::net::{Shutdown, TcpStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use crate::{NetError, Result};

/// The time a directory has.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// To be reached: its name looked up, each of its addresses tried.
    pub connect: Duration,
    /// To secure the connection and sign in, once connected.
    pub sign_in: Duration,
    /// To answer a search.
    pub answer: Duration,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits { connect: Duration::from_secs(30), sign_in: Duration::from_secs(20), answer: Duration::from_secs(15) }
    }
}

/// A connection to `host`, made within `limit`: a name with many addresses, none of which
/// answers, takes minutes to try. The attempt left behind ends by itself.
pub fn connected(host: &str, port: u16, limit: Duration) -> Result<TcpStream> {
    let (made, waiting) = mpsc::channel();
    let name = host.to_string();
    std::thread::Builder::new().name("ldap-connect".into()).spawn(move || {
        let _ = made.send(crate::stream::tcp(&name, port));
    })?;
    waiting.recv_timeout(limit).unwrap_or_else(|_| Err(too_slow(limit)))
}

/// `work`, a conversation on `sock`, ended when it isn't done within `limit`.
pub fn within<T>(sock: &TcpStream, limit: Duration, work: impl FnOnce() -> Result<T>) -> Result<T> {
    let late = Arc::new(AtomicBool::new(false));
    let (done, waiting) = mpsc::channel::<()>();
    let (watched, over) = (sock.try_clone()?, late.clone());
    std::thread::Builder::new().name("ldap-limit".into()).spawn(move || {
        if waiting.recv_timeout(limit) == Err(RecvTimeoutError::Timeout) {
            over.store(true, Ordering::Relaxed);
            let _ = watched.shutdown(Shutdown::Both);
        }
    })?;
    let r = work();
    drop(done);
    match r {
        Err(_) if late.load(Ordering::Relaxed) => Err(too_slow(limit)),
        // A read's own limit, met a moment before.
        Err(NetError::Io(e)) if matches!(e.kind(), std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock) => Err(too_slow(limit)),
        r => r,
    }
}

fn too_slow(limit: Duration) -> NetError {
    let secs = limit.as_secs().max(1);
    NetError::Io(std::io::Error::new(std::io::ErrorKind::TimedOut, format!("the directory didn't answer within {secs} seconds")))
}
