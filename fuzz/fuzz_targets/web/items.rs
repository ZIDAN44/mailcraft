//! What every feed comes to, whichever format it's in.

use mailcraft_mime as mime;
use mailcraft_model::feed;

/// `bytes` read as a feed, and each item written as a message and read back.
pub fn read(bytes: &[u8], content_type: &str) {
    let Ok(f) = mime::feed::read_feed(bytes, content_type, "https://news.example/feeds/all.xml") else { return };
    assert!(f.items.len() <= feed::MAX_ITEMS);
    for i in f.items.iter().take(16) {
        let raw = mime::feed::feed_message(i, "f1", &f.title, &f.site, i.date);
        assert!(mime::parse(&raw).is_some());
        let _ = mime::feed::page_link(&raw);
        // The files it comes with, as they were read.
        assert_eq!(mime::feed::feed_files(&raw), i.files);
        for file in &i.files {
            assert_eq!(mime::sanitize_filename(&mime::feed::file_name(file)), mime::feed::file_name(file));
        }
    }
}
