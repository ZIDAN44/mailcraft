//! The fake letting go of connections as a server does: those open when it hangs up, not the
//! next one to say something.

use std::io::{Read, Write};
use std::net::TcpStream;

use super::*;

/// What a connection reads until the server stops or a second passes.
fn read_all(c: &mut TcpStream) -> String {
    let _ = c.set_read_timeout(Some(Duration::from_secs(1)));
    let mut got = Vec::new();
    let mut buf = [0u8; 512];
    while let Ok(n) = c.read(&mut buf) {
        if n == 0 {
            break;
        }
        got.extend_from_slice(buf.get(..n).unwrap_or_default());
        if got.ends_with(b"\r\n") && got.windows(4).any(|w| w == b"a OK") {
            break;
        }
    }
    String::from_utf8_lossy(&got).into_owned()
}

/// A connection made after the hang-up is answered: only the one open then is dropped (found
/// as a worker test failed once in a busy run, the hang-up falling on the new connection).
#[test]
fn a_hang_up_drops_the_connections_open_then_only() {
    let st = State::new();
    let port = serve_tcp(&st);
    let mut quiet = TcpStream::connect(("127.0.0.1", port)).unwrap();
    assert!(read_all(&mut quiet).starts_with("* OK"));
    // Its server's thread has it counted before the hang-up.
    eventually("the connection counted", || !st.lock().unwrap().open.is_empty());
    st.lock().unwrap().hang_up();
    let mut fresh = TcpStream::connect(("127.0.0.1", port)).unwrap();
    assert!(read_all(&mut fresh).starts_with("* OK"));
    fresh.write_all(b"a NOOP\r\n").unwrap();
    assert!(read_all(&mut fresh).contains("a OK"), "the new connection was dropped");
    let _ = quiet.write_all(b"b NOOP\r\n");
    assert_eq!(read_all(&mut quiet), "", "the quiet one was answered");
}
