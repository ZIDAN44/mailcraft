//! A web page looked through for the feeds its site has.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_mime::feed::{Gave, read_address};
use mailcraft_model::feed::feed_link;

fuzz_target!(|bytes: &[u8]| {
    let Ok(Gave::Page(found)) = read_address(bytes, "text/html", "https://news.example/a/b?c") else { return };
    for f in found {
        // An address of the web's, as one typed is.
        assert!(feed_link(&f.url).is_some(), "{f:?}");
    }
});
