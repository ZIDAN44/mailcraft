//! A server's answer to the hello that asks what older encryption it takes, after it refused
//! MailCraft's own: its records, its ServerHello, certificates and DHE key, read in small pieces
//! (as a socket hands them over), then said in words.
#![no_main]

use std::io::{self, Read};

use libfuzzer_sys::fuzz_target;
use mailcraft_net::stream::legacy;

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

fuzz_target!(|data: &[u8]| {
    if let Some(choice) = legacy::answer(&mut Server { data }) {
        let _ = legacy::said(&choice);
    }
    let _ = legacy::hello(&String::from_utf8_lossy(data));
});
