//! News feeds (RSS, Atom and JSON Feed, issue #543): a feed followed by its address, what one read of it
//! gave, and the limits both are kept within. Its items are kept as messages in a folder of the
//! local account that holds the feeds ([`crate::AccountConfig::feeds`]).

use serde::{Deserialize, Serialize};

use crate::hash::fnv1a;
pub use crate::organize::item_id;

/// The account the feeds are kept in, by its name in the folder pane.
pub const FEEDS_ACCOUNT: &str = "RSS feeds";
/// Feeds followed at once, at most.
pub const MAX_FEEDS: usize = 500;
/// Groups in groups a feed can be in.
pub const MAX_GROUPS_DEEP: usize = 4;
/// Items kept of one feed: the newest. Older ones go, but those flagged, pinned or in a category.
pub const MAX_ITEMS: usize = 1000;
/// The longest an item's text is read to, in bytes.
pub const MAX_TEXT: usize = 1 << 20;
/// The largest feed read.
pub const MAX_FEED_BYTES: usize = 10 << 20;
/// How often a feed is read when it doesn't say, and the least and most often it can ask for.
pub const FEED_EVERY: i64 = 3600;
pub const FEED_EVERY_MAX: i64 = 24 * 3600;
/// Files of one item that are listed, and the largest that's downloaded.
pub const MAX_FILES: usize = 10;
pub const MAX_FILE_BYTES: u64 = 4 << 30;
/// Items remembered as seen, beyond those the feed still lists.
pub const MAX_SEEN: usize = 5000;

/// A feed followed by its address.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSubscription {
    /// Its own id: its folder can be renamed, and its address changed.
    pub id: String,
    /// The address it's read from (`https://` or `http://`).
    pub url: String,
    /// The folder its items are in.
    pub folder: String,
    /// The site's page, when the feed gives one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub site: String,
    /// When it was last read, and last tried (Unix seconds; 0: never).
    #[serde(default)]
    pub fetched: i64,
    #[serde(default)]
    pub tried: i64,
    /// What the server named this version (`ETag`, `Last-Modified`), so an unchanged feed isn't
    /// sent again.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub etag: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub modified: String,
    /// How often the feed asks to be read, in seconds (0: it doesn't say).
    #[serde(default)]
    pub every: i64,
    /// Why the last read failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The user named its folder: the feed's own title doesn't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub named: bool,
    /// What it waits for from the user before it's read again.
    #[serde(default, skip_serializing_if = "FeedWait::is_nothing")]
    pub waits: FeedWait,
    /// The feeds the web page at `url` says its site has, for the user to choose one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub found: Vec<FoundFeed>,
    /// The web page it was found on. The user gave the page's address, and the page this one: on
    /// another server, it's read from the internet alone, as after a redirect.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub page: String,
    /// The user name it's signed in to with (its password is in the keychain); empty: none.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub user: String,
}

/// What a feed waits for: it isn't read again by itself until then.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum FeedWait {
    #[default]
    Nothing,
    /// Its address is a web page's: one of the feeds found there is to be chosen.
    Choice,
    /// A user name and password its server takes.
    SignIn,
}

impl FeedWait {
    pub fn is_nothing(&self) -> bool {
        *self == FeedWait::Nothing
    }
}

/// A feed a web page links to, with the name the page gives it (or none).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FoundFeed {
    pub url: String,
    pub title: String,
}

/// A feed in a list of them (an OPML file), with the groups it's in, the outermost first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListedFeed {
    pub url: String,
    pub name: String,
    /// The site's page, or nothing.
    pub site: String,
    pub groups: Vec<String>,
}

/// Where a feed is read from, and how: what a read of it or of a file of its items needs.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedSource {
    /// The feed's id.
    pub id: String,
    pub url: String,
    /// The page it was found on ([`FeedSubscription::page`]).
    pub page: String,
    /// The user name it's signed in to with, or nothing.
    pub user: String,
}

/// An item a feed listed: its key, and what it held then ([`FeedItem::content`]). Kept for each
/// feed, so one deleted doesn't come back, and one that changed is told from one that didn't.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeenItem {
    pub key: String,
    pub content: u64,
}

impl FeedSubscription {
    pub fn source(&self) -> FeedSource {
        FeedSource { id: self.id.clone(), url: self.url.clone(), page: self.page.clone(), user: self.user.clone() }
    }

    /// How long after one read the next is due.
    pub fn interval(&self) -> i64 {
        if self.every > 0 { self.every.clamp(FEED_EVERY, FEED_EVERY_MAX) } else { FEED_EVERY }
    }
}

/// What one read of a feed gave.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    pub title: String,
    /// The site's page.
    pub site: String,
    /// How often it asks to be read, in seconds (0: it doesn't say).
    pub every: i64,
    pub items: Vec<FeedItem>,
    /// It broke off or wasn't well formed: the items are those read whole before that.
    pub damaged: bool,
}

/// What asking for a feed came to.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "read", rename_all = "camelCase")]
pub enum FeedRead {
    /// The feed, with the version the server named.
    Read { feed: Box<Feed>, etag: String, modified: String },
    /// Not changed since the version asked about.
    Unchanged,
    /// A web page, and the feeds it says its site has (none, maybe).
    Page { found: Vec<FoundFeed> },
    /// The server wants a user name and password; `refused`: others than those it was given.
    SignIn { refused: bool },
    /// Why it couldn't be read. (A field of its own: serde's tagged enums take no bare text.)
    Failed { error: String },
}

impl FeedRead {
    /// What a server that answered HTTP `status` in place of a feed is said to have done.
    pub fn refusal(status: u16) -> String {
        match status {
            401 => "the feed's server wants a sign-in of a kind MailCraft doesn't have".into(),
            403 => "the feed's server doesn't let MailCraft read it".into(),
            404 | 410 => "there's no feed at that address".into(),
            429 | 503 => "the feed's server is busy: MailCraft tries again later".into(),
            s => format!("the feed's server answered HTTP {s}"),
        }
    }
}

/// An item of a feed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedItem {
    /// The same each time the item is read, made from what the feed names it by.
    pub key: String,
    pub title: String,
    pub author: String,
    /// Its page on the web (`http(s)`), or nothing.
    pub link: String,
    /// Its text, as HTML.
    pub html: String,
    /// The start of its text in words, as the list shows it.
    pub preview: String,
    /// When it was published (Unix seconds; 0: the feed doesn't say).
    pub date: i64,
    /// The files it comes with (a podcast's episode): their addresses, nothing of them read.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<FeedFile>,
}

/// A file an item comes with.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeedFile {
    pub url: String,
    /// What the feed says it is (`audio/mpeg`), or nothing.
    pub mime: String,
    /// How large the feed says it is, in bytes (0: it doesn't).
    pub size: u64,
}

impl FeedItem {
    /// What it holds, as a number: another once its title, text, author, link or files change. Not its
    /// date, which some feeds give as the time they're read.
    pub fn content(&self) -> u64 {
        let mut all = String::with_capacity(self.title.len() + self.html.len() + self.link.len() + self.author.len() + 3);
        for part in [&self.title, &self.author, &self.link, &self.html].into_iter().chain(self.files.iter().map(|f| &f.url)) {
            all.push_str(part);
            all.push('\0');
        }
        fnv1a(all.as_bytes())
    }
}

/// The key of the item a feed names `id`: 32 hex digits, whatever the feed's own name is.
pub fn item_key(id: &str) -> String {
    let salted = [id.as_bytes(), b"\0feed"].concat();
    format!("{:016x}{:016x}", fnv1a(id.as_bytes()), fnv1a(&salted))
}

/// A feed's address as it's read: `feed:` and `feed://` (how a browser hands one over) and an
/// address with no scheme as `https://`; `http://` and `https://` as given. `None` for anything
/// else (another scheme, no host, spaces, a user name and password in it).
pub fn feed_link(s: &str) -> Option<String> {
    let s = s.trim();
    let start = |p: &str| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)).then(|| s.get(p.len()..).unwrap_or(""));
    let web = |s: &str| ["https://", "http://"].iter().any(|p| s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)));
    let link = match start("feed:") {
        Some(rest) if web(rest) => rest.to_string(),
        Some(rest) => format!("https://{}", rest.trim_start_matches('/')),
        None if web(s) => s.to_string(),
        // `example.com/feed`: a name with a dot in it, and no scheme of its own.
        None => {
            let host = s.split(['/', '?', '#']).next().unwrap_or("");
            let name = host.split(':').next().unwrap_or("");
            let port = host.get(name.len()..).unwrap_or("");
            let whole =
                name.contains('.') && (port.is_empty() || port.get(1..).is_some_and(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit())));
            if !whole {
                return None;
            }
            format!("https://{s}")
        }
    };
    crate::pim::calendar_link(&link)
}

/// The host of a web address, without its port or a `www.` before it; nothing when it has a user
/// name in it (`https://bank.example@elsewhere.example/`) or what no host has.
pub fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |(_, r)| r);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host =
        if authority.starts_with('[') { authority.split_inclusive(']').next().unwrap_or("") } else { authority.split(':').next().unwrap_or("") };
    let whole = !authority.contains('@') && host.chars().all(|c| c.is_alphanumeric() || ".-_[]:%".contains(c));
    if whole { host.strip_prefix("www.").unwrap_or(host) } else { "" }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_taken_as_browsers_and_people_write_it() {
        for (given, read) in [
            ("https://news.example/feed.xml", Some("https://news.example/feed.xml")),
            (" http://news.example/rss ", Some("http://news.example/rss")),
            ("feed://news.example/rss", Some("https://news.example/rss")),
            ("feed:http://news.example/rss", Some("http://news.example/rss")),
            ("FEED:https://news.example/rss", Some("https://news.example/rss")),
            ("news.example/feed?a=1#top", Some("https://news.example/feed?a=1")),
            ("news.example:8080/feed", Some("https://news.example:8080/feed")),
            ("", None),
            ("news", None),
            ("feed:", None),
            ("file:///etc/passwd", None),
            ("javascript:alert(1.5)", None),
            ("ftp://news.example/feed", None),
            ("https://me:secret@news.example/feed", None),
            ("me@news.example", None),
            ("news.example/a b", None),
        ] {
            assert_eq!(feed_link(given).as_deref(), read, "{given}");
        }
    }

    #[test]
    fn a_host_is_named_without_its_port() {
        assert_eq!(host_of("https://www.news.example:8080/a?b"), "news.example");
        assert_eq!(host_of("http://[::1]:80/"), "[::1]");
        for none in ["nothing", "https://boss@bank.example/x", "https://a>,<evil@bank.example/", "https://a>b.example/"] {
            assert_eq!(host_of(none), "", "{none}");
        }
    }

    #[test]
    fn how_often_a_feed_is_read_stays_within_bounds() {
        let every = |every| FeedSubscription { every, ..Default::default() }.interval();
        assert_eq!((every(0), every(60), every(7200), every(i64::MAX), every(-5)), (3600, 3600, 7200, 86_400, 3600));
    }
}
