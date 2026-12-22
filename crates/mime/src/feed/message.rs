//! An item of a feed as a message: what the list, the reading pane, search and the cache take.

use mail_builder::MessageBuilder;
use mail_builder::headers::raw::Raw;
use mail_builder::mime::MimePart;
use mailcraft_model::feed::{FeedItem, host_of};

use crate::html::escaped;

/// The most of a link one header line holds (RFC 5322 2.1.1): a longer one is folded, which its
/// reader undoes ([`page_link`]).
const LINE_MAX: usize = 900;

/// `item`, of the feed whose id is `feed`, called `title`, as a message dated `date`. It's from
/// the item's author, else the feed, at the site's name: no address, for there's nobody to write
/// to. Its page is its `Content-Location` (RFC 2557) and a link under its text. The same item
/// gives the same message each time.
pub fn feed_message(item: &FeedItem, feed: &str, title: &str, site: &str, date: i64) -> Vec<u8> {
    let host = [item.link.as_str(), site].into_iter().map(host_of).find(|h| !h.is_empty()).unwrap_or("feed.invalid");
    let name = if item.author.is_empty() { title } else { &item.author };
    let mut html = item.html.clone();
    if !item.link.is_empty() {
        let link = escaped(&item.link);
        html.push_str(&format!("\n<p><a href=\"{link}\">{link}</a></p>"));
    }
    let mut b = MessageBuilder::new()
        .from((name.to_string(), host.to_string()))
        .subject(item.title.clone())
        .date(date.max(0))
        .message_id(message_id(&item.key, feed))
        .body(MimePart::new("text/html; charset=utf-8", html));
    if !item.link.is_empty() {
        b = b.header("Content-Location", Raw::new(header_link(&item.link)));
    }
    // Writing into memory doesn't fail.
    b.write_to_vec().unwrap_or_default()
}

/// `link` as a header holds it: on lines short enough, whatever isn't ASCII still in it (its
/// site's name) percent-encoded.
fn header_link(link: &str) -> String {
    let link: String = super::links::ascii(link).chars().filter(char::is_ascii_graphic).collect();
    let mut out = String::with_capacity(link.len());
    for (i, c) in link.chars().enumerate() {
        if i > 0 && i % LINE_MAX == 0 {
            out.push_str("\r\n ");
        }
        out.push(c);
    }
    out
}

/// The Message-ID of the item `key` of the feed whose id is `feed`.
pub fn message_id(key: &str, feed: &str) -> String {
    let id: String = format!("{key}.{feed}").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '.').collect();
    format!("{id}@feed.invalid")
}

/// The page on the web a feed's message is of ([`feed_message`]).
pub fn page_link(raw: &[u8]) -> Option<String> {
    // Its header alone: the text is the feed's to write.
    let head = raw.get(..crate::header_end(raw)?.start)?;
    let link: String = crate::header_field(head, "Content-Location")?.split_whitespace().collect();
    super::links::web("", &link)
}
