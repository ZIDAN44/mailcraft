//! An LDAP directory's side of a conversation: the input is everything it sends, read by the
//! client through a sign-in, its root entry and searches. Each request reads on after the last
//! one failed.
#![no_main]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use mailcraft_net::ldap::Session;

/// The directory: its bytes read in small pieces (as a socket hands them over), writes dropped.
struct Server<'a> {
    data: &'a [u8],
}

impl Read for Server<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = buf.len().min(self.data.len()).min(97);
        let (now, rest) = self.data.split_at(n);
        buf[..n].copy_from_slice(now);
        self.data = rest;
        Ok(n)
    }
}

impl Write for Server<'_> {
    fn write(&mut self, sent: &[u8]) -> io::Result<usize> {
        Ok(sent.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fuzz_target!(|data: &[u8]| {
    let mut s = Session::over(Server { data });
    let _ = s.start_tls();
    let _ = s.sign_in("uid=riley,dc=studio,dc=example", "pw");
    let _ = s.base();
    for query in [None, Some("morgan lee"), Some("*)(uid=*")] {
        if let Ok((people, _)) = s.people("dc=studio,dc=example", query) {
            // What reaches a message's header is one plain address each.
            assert!(people.len() <= 100);
            assert!(people.iter().all(|p| p.email.contains('@') && !p.email.contains(|c: char| c.is_control() || c.is_whitespace())));
        }
    }
});
