//! Lists of feeds other readers export (OPML): read, and written again as they were read.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_mime::feed::{read_opml, write_opml};

fuzz_target!(|bytes: &[u8]| {
    let Ok(feeds) = read_opml(bytes) else { return };
    let again = read_opml(write_opml("Feeds", &feeds).as_bytes());
    assert_eq!(again.as_deref(), Ok(feeds.as_slice()));
});
