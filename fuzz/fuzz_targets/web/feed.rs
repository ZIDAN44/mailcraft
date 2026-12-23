//! News feeds (RSS, Atom) from a web server: read, and each item written as a message and read
//! back as mail is. The first byte says what the feed came as.
#![no_main]

use libfuzzer_sys::fuzz_target;

#[path = "items.rs"]
mod items;

fuzz_target!(|input: &[u8]| {
    let (kind, bytes) = input.split_first().unwrap_or((&0, &[]));
    let content_type = ["", "text/xml; charset=iso-8859-1", "text/xml; charset=shift_jis", "application/atom+xml; charset=utf-16"];
    items::read(bytes, content_type.get(usize::from(kind % 4)).copied().unwrap_or(""));
});
