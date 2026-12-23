//! An item of a feed as a message: what the list, the reading pane, search and the cache take.

use mail_builder::MessageBuilder;
use mail_builder::headers::raw::Raw;
use mail_builder::mime::MimePart;
use mailcraft_model::feed::{FeedFile, FeedItem, MAX_FILES, host_of, item_id};
use mailcraft_model::mailto::percent_decode;

use crate::html::escaped;

/// The most of a link one header line holds (RFC 5322 2.1.1): a longer one is folded, which its
/// reader undoes ([`page_link`]).
const LINE_MAX: usize = 900;

/// The field a file of an item is named in: its size, what it is, and its address.
const FILE_FIELD: &str = "X-MailCraft-Feed-File";

/// `item`, of the feed whose id is `feed`, called `title`, as a message dated `date`. It's from
/// the item's author, else the feed, at the site's name: no address, for there's nobody to write
/// to. Its page is its `Content-Location` (RFC 2557) and a link under its text; the files it comes
/// with are named in its header ([`feed_files`]). The same item gives the same message each time.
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
        .message_id(item_id(&item.key, feed))
        .body(MimePart::new("text/html; charset=utf-8", html));
    if !item.link.is_empty() {
        b = b.header("Content-Location", Raw::new(header_link(&item.link)));
    }
    for f in item.files.iter().take(MAX_FILES) {
        let said: String = f.mime.chars().filter(char::is_ascii_graphic).take(100).collect();
        let kind = if said.is_empty() { "-" } else { &said };
        b = b.header(FILE_FIELD, Raw::new(format!("{} {kind}\r\n {}", f.size, header_link(&f.url))));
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

/// A link as it was before [`header_link`]: its site's name in its own letters.
fn from_header(link: &str) -> String {
    let start = link.find("://").map_or(0, |i| i + 3);
    let end = link.get(start..).and_then(|r| r.find(['/', '?', '#'])).map_or(link.len(), |i| start + i);
    let (scheme, site, rest) = (link.get(..start).unwrap_or(""), link.get(start..end).unwrap_or(""), link.get(end..).unwrap_or(""));
    // (An address in brackets has a `%` of its own.)
    if site.starts_with('[') || !site.contains('%') { link.to_string() } else { format!("{scheme}{}{rest}", percent_decode(site)) }
}

/// The header of a message alone: the text is the feed's to write.
fn head(raw: &[u8]) -> Option<&[u8]> {
    raw.get(..crate::header_end(raw)?.start)
}

/// The page on the web a feed's message is of ([`feed_message`]).
pub fn page_link(raw: &[u8]) -> Option<String> {
    let head = head(raw)?;
    let link: String = crate::header_field(head, "Content-Location")?.split_whitespace().collect();
    super::links::web("", &from_header(&link))
}

/// The files a feed's message comes with ([`feed_message`]): their addresses, on the web alone.
pub fn feed_files(raw: &[u8]) -> Vec<FeedFile> {
    let file = |v: String| {
        let mut parts = v.split_whitespace();
        let (size, mime) = (parts.next()?.parse().ok()?, parts.next().filter(|m| *m != "-").unwrap_or("").to_string());
        Some(FeedFile { url: super::links::web("", &from_header(&parts.collect::<String>()))?, mime, size })
    };
    crate::header_fields(head(raw).unwrap_or_default(), FILE_FIELD).filter_map(file).take(MAX_FILES).collect()
}

/// Whether `name` ends as a kind of file does, and not with a number or a word after a dot
/// (`Episode.12`), which no program opens.
fn has_ending(name: &str) -> bool {
    let sound = ["aac", "epub", "flac", "m4a", "m4b", "m4v", "mkv", "oga", "ogg", "ogv", "opus", "webm", "wma"];
    let ending = name.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase());
    sound.contains(&ending.as_str()) || crate::runs_code(name) || crate::mime_from_name(name) != "application/octet-stream"
}

/// What a file of an item is saved as: the name its address ends with, with the ending of what
/// it's said to be where that has none.
pub fn file_name(f: &FeedFile) -> String {
    let path = f.url.split_once("://").map_or("", |(_, r)| r).split(['?', '#']).next().unwrap_or("");
    let last = path.split_once('/').and_then(|(_, p)| p.rsplit('/').next()).unwrap_or("");
    let name = crate::sanitize_filename(&crate::title_filename(&percent_decode(last)));
    if has_ending(&name) || last.is_empty() && f.mime.is_empty() {
        return name;
    }
    let ending = match f.mime.as_str() {
        "audio/mpeg" | "audio/mp3" => ".mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" | "audio/aac" => ".m4a",
        "audio/ogg" | "audio/opus" => ".ogg",
        "audio/wav" | "audio/x-wav" => ".wav",
        "audio/flac" => ".flac",
        "video/mp4" | "video/x-m4v" => ".mp4",
        "video/webm" => ".webm",
        "application/pdf" => ".pdf",
        "application/epub+zip" => ".epub",
        "image/jpeg" => ".jpg",
        "image/png" => ".png",
        _ => "",
    };
    crate::files::with_ending(&name, ending)
}
