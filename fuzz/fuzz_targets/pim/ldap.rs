//! An LDAP directory's side of a conversation: the input is a search filter as the user types
//! one, a line break, and everything the server sends, read by the client through its sign-ins,
//! its root entry and searches (the pages of one, and the servers it names). Each request reads
//! on after the last one failed.
#![no_main]

use std::io::{self, Read, Write};

use libfuzzer_sys::fuzz_target;
use mailcraft_model::LdapFilter;
use mailcraft_net::ldap::{Layered, Member, Session, Wanted};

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
    let at = data.iter().position(|b| *b == b'\n').unwrap_or(data.len());
    let filter = std::str::from_utf8(&data[..at]).ok().and_then(|f| LdapFilter::parse(f).ok());
    let data = data.get(at + 1..).unwrap_or_default();
    let base = "dc=studio,dc=example";
    // A Windows sign-in on its own: once it's sealed, nothing unsealed is read. By its address
    // the server has no Kerberos to ask.
    for channel in [None, Some(b"tls-server-end-point:x".as_slice())] {
        let mut s = Session::over(Layered::over(Server { data }));
        let _ = s.sign_in_domain(&Member { user: "STUDIO\\riley", password: "pw", host: "192.0.2.1", base, channel });
        let _ = s.base();
    }
    let mut s = Session::over(Server { data });
    let _ = s.start_tls();
    let _ = s.sign_in("uid=riley,dc=studio,dc=example", "pw");
    let _ = s.base();
    for query in [None, Some("morgan lee"), Some("*)(uid=*")] {
        let all = query.is_some();
        if let Ok(page) = s.people(&Wanted { base, query, filter: filter.as_ref(), all }) {
            // What reaches a message's header is one plain address each.
            assert!(page.people.len() <= if all { 1_000 } else { 100 });
            assert!(page.people.iter().all(|p| p.email.contains('@') && !p.email.contains(|c: char| c.is_control() || c.is_whitespace())));
        }
    }
});
