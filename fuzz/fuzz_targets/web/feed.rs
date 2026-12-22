//! News feeds (RSS, Atom) from a web server: read, and each item written as a message and read
//! back as mail is. The first byte says what the feed came as.
#![no_main]

use libfuzzer_sys::fuzz_target;
use mailcraft_mime as mime;
use mailcraft_model::feed;

fuzz_target!(|input: &[u8]| {
    let (kind, bytes) = input.split_first().unwrap_or((&0, &[]));
    let content_type = ["", "text/xml; charset=iso-8859-1", "text/xml; charset=shift_jis", "application/atom+xml; charset=utf-16"];
    let content_type = content_type.get(usize::from(kind % 4)).copied().unwrap_or("");
    let Ok(f) = mime::feed::read_feed(bytes, content_type, "https://news.example/feeds/all.xml") else { return };
    assert!(f.items.len() <= feed::MAX_ITEMS);
    for i in f.items.iter().take(16) {
        let raw = mime::feed::feed_message(i, "f1", &f.title, &f.site, i.date);
        assert!(mime::parse(&raw).is_some());
        let _ = mime::feed::page_link(&raw);
    }
});
