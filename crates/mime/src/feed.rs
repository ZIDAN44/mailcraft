//! News feeds read (issue #543): RSS 2.0 (and 0.9x), RSS 1.0, Atom (1.0 and 0.3) and JSON Feed,
//! into the items they list, and an item written as a message to keep among the mail; the feeds
//! a web page links to; and lists of feeds (OPML).
//!
//! All of it is hostile input. A feed is read once, from its start to its end, and never as a
//! tree; the entities a `DOCTYPE` declares are never expanded; depth, items and the length of
//! every text are capped; and what isn't well formed is read as far as it goes.

mod dates;
mod json;
mod links;
mod message;
mod opml;
mod page;
mod read;
mod text;

pub use message::{feed_files, feed_message, file_name, page_link};
pub use opml::{MAX_OPML, NotAList, read_opml, write_opml};

use mailcraft_model::feed::{Feed, FeedItem, FoundFeed, MAX_ITEMS, item_key};
use read::Read;

/// Why something read isn't a feed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAFeed {
    /// A web page: the site's own address, most likely.
    WebPage,
    /// Something else, or nothing.
    Unknown,
    /// A feed that breaks off or isn't well formed before its first item.
    Damaged,
}

impl NotAFeed {
    /// Why, to tell the user.
    pub fn why(self) -> &'static str {
        match self {
            NotAFeed::WebPage => "that address gives a web page that names no feed: look on it for a link called RSS, Atom or feed",
            NotAFeed::Unknown => "that address doesn't give a feed",
            NotAFeed::Damaged => "the feed is damaged: it can't be read",
        }
    }
}

/// What an address gave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gave {
    Feed(Box<Feed>),
    /// A web page, and the feeds it links to (none, maybe).
    Page(Vec<FoundFeed>),
}

/// [`read_feed`], or the feeds linked to where the address gives a web page.
pub fn read_address(bytes: &[u8], content_type: &str, url: &str) -> Result<Gave, NotAFeed> {
    match read_feed(bytes, content_type, url) {
        Err(NotAFeed::WebPage) => Ok(Gave::Page(page::feeds_on(&decoded(bytes, content_type), url))),
        r => r.map(|f| Gave::Feed(Box::new(f))),
    }
}

/// Read a feed from what its address gave: `bytes`, with the `Content-Type` they came with
/// (empty: none) and the address they came from, which its relative links are under.
pub fn read_feed(bytes: &[u8], content_type: &str, url: &str) -> Result<Feed, NotAFeed> {
    let text = decoded(bytes, content_type);
    let mut read = Read::new(url);
    if json::is_json(&text) {
        json::read(&text, &mut read)?;
    } else {
        read.all(&text).map_err(|e| if e == NotAFeed::Unknown && page::is_page(&text, content_type) { NotAFeed::WebPage } else { e })?;
    }
    let mut feed = read.feed;
    if feed.damaged && feed.items.is_empty() {
        return Err(NotAFeed::Damaged);
    }
    keyed(&mut feed.items);
    // The newest, wherever the feed puts them; as it puts them when it doesn't date them all.
    if feed.items.iter().all(|i| i.date != 0) {
        feed.items.sort_by_key(|i| std::cmp::Reverse(i.date));
    }
    feed.items.truncate(MAX_ITEMS);
    Ok(feed)
}

/// The items' names made keys. Those a feed names alike (one `guid` for all of them) are told
/// apart by their links and titles too; one listed twice is one item. The others keep their
/// names: with all of them renamed, an item listed twice once brought the whole feed back as new
/// (found in review).
fn keyed(items: &mut Vec<FeedItem>) {
    let mut listed = std::collections::HashSet::new();
    items.retain(|i| listed.insert(format!("{}\0{}\0{}", i.key, i.link, i.title)));
    let mut names: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for i in items.iter() {
        *names.entry(i.key.clone()).or_default() += 1;
    }
    for i in items.iter_mut() {
        let alike = names.get(&i.key).is_some_and(|n| *n > 1);
        i.key = item_key(&if alike { format!("{}\0{}\0{}", i.key, i.link, i.title) } else { std::mem::take(&mut i.key) });
    }
    let mut keys = std::collections::HashSet::new();
    items.retain(|i| keys.insert(i.key.clone()));
}

/// The feed's text, in the character set it says: its byte order mark first, then what it came
/// with, then its XML declaration. One that's UTF-8 all through, with letters past ASCII, is
/// UTF-8 whatever it says: a server naming another for every file is common, text that reads as
/// UTF-8 by chance isn't.
fn decoded(bytes: &[u8], content_type: &str) -> String {
    let utf16 = |label: &str, b: &[u8]| crate::decode_in(label, b).unwrap_or_default();
    match bytes {
        [0xef, 0xbb, 0xbf, rest @ ..] => return String::from_utf8_lossy(rest).into_owned(),
        [0xff, 0xfe, rest @ ..] => return utf16("utf-16le", rest),
        [0xfe, 0xff, rest @ ..] => return utf16("utf-16be", rest),
        [b'<', 0, ..] => return utf16("utf-16le", bytes),
        [0, b'<', ..] => return utf16("utf-16be", bytes),
        _ => {}
    }
    if !bytes.is_ascii()
        && let Ok(s) = std::str::from_utf8(bytes)
    {
        return s.to_string();
    }
    let label = |s: &str, name: &str| {
        let lower = s.to_ascii_lowercase();
        let (_, value) = lower.split_once(name)?;
        let value = value.trim_start().strip_prefix('=')?.trim_start();
        let label: String = value.trim_start_matches(['"', '\'']).chars().take_while(|c| c.is_ascii_alphanumeric() || "-_.:".contains(*c)).collect();
        // Read already, for what it is.
        (!label.is_empty() && !label.starts_with("utf-16")).then_some(label)
    };
    let head = String::from_utf8_lossy(bytes.get(..bytes.len().min(256)).unwrap_or_default()).into_owned();
    let declared = head.trim_start().strip_prefix("<?xml").and_then(|h| h.split("?>").next()).and_then(|d| label(d, "encoding"));
    [label(content_type, "charset"), declared]
        .into_iter()
        .flatten()
        .find_map(|l| crate::decode_in(&l, bytes))
        .unwrap_or_else(|| String::from_utf8_lossy(bytes).into_owned())
}

#[cfg(test)]
mod tests;
