//! A feed's XML read from its start to its end.

use mailcraft_model::feed::{Feed, FeedFile, FeedItem, MAX_FILES, MAX_TEXT};
use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event as X};

use super::text::{Kind, author, html, kind_of, title};
use super::{NotAFeed, dates, links};
use crate::html::{escaped, html_to_words, void};

/// How deep elements go (the HTML inside one among them); what's deeper is left out.
const MAX_DEPTH: usize = 256;
/// Items read, before the newest are kept.
pub(super) const MAX_READ: usize = 5000;
/// The longest title, name, link or date read.
pub(super) const MAX_LINE: usize = 4 << 10;
/// How much of an item's HTML its preview is taken from.
const MAX_PREVIEWED: usize = 16 << 10;
/// Authors named of one item.
pub(super) const MAX_AUTHORS: usize = 3;
/// Namespaces a feed gives prefixes to, and attributes read of one element.
const MAX_SPACES: usize = 64;
const MAX_ATTRIBUTES: usize = 64;

/// The vocabularies feeds are written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Space {
    /// RSS's and Atom's own.
    Core,
    /// RSS's `content:encoded`.
    Content,
    /// Dublin Core: RSS 1.0's authors and dates.
    Dc,
    /// How often a feed is brought up to date (RSS 1.0's Syndication).
    Sy,
    /// Media RSS: a video's description.
    Media,
    Other,
}

impl Space {
    fn of_uri(uri: &str) -> Space {
        let uri = uri.trim().trim_end_matches(['/', '#']).to_ascii_lowercase();
        match uri.split_once("://").map_or("", |(_, r)| r) {
            "www.w3.org/2005/atom" | "purl.org/atom/ns" | "purl.org/rss/1.0" | "my.netscape.com/rdf/simple/0.9" => Space::Core,
            "purl.org/rss/1.0/modules/content" => Space::Content,
            "purl.org/dc/elements/1.1" | "purl.org/dc/terms" => Space::Dc,
            "purl.org/rss/1.0/modules/syndication" => Space::Sy,
            "search.yahoo.com/mrss" => Space::Media,
            _ => Space::Other,
        }
    }

    /// By the prefix it's usually given, for a feed that uses it undeclared.
    fn of_prefix(prefix: &str) -> Space {
        match prefix {
            "" | "atom" | "rss" => Space::Core,
            "content" => Space::Content,
            "dc" | "dcterms" => Space::Dc,
            "sy" => Space::Sy,
            "media" => Space::Media,
            _ => Space::Other,
        }
    }
}

/// What a text read is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    // The feed's.
    Name,
    Site,
    Minutes,
    Period,
    Frequency,
    // An item's.
    Title,
    Link,
    Id,
    Content,
    Summary,
    About,
    Author,
    Published,
    Updated,
}

struct Taking {
    field: Field,
    kind: Kind,
    /// How many elements were open with the one it's the text of.
    depth: usize,
    text: String,
    max: usize,
    /// For an item's id: it says it's no link.
    not_link: bool,
}

impl Taking {
    /// `s` onto the text, up to its most.
    fn push(&mut self, s: &str) {
        let room = self.max.saturating_sub(self.text.len());
        if s.len() <= room {
            self.text.push_str(s);
            return;
        }
        let cut = (0..=room).rev().find(|i| s.is_char_boundary(*i)).unwrap_or(0);
        self.text.push_str(s.get(..cut).unwrap_or(""));
        // Full: nothing more, not even what would fit.
        self.max = 0;
    }
}

/// An item being read.
#[derive(Default)]
pub(super) struct Item {
    pub(super) title: String,
    pub(super) link: String,
    /// The link as the feed wrote it: what an item with no id is known by, whichever of a site's
    /// servers the feed came from.
    pub(super) written: String,
    /// Its id, when that may be a link.
    pub(super) id_link: String,
    pub(super) id: String,
    pub(super) content: String,
    pub(super) summary: String,
    pub(super) about: String,
    pub(super) authors: Vec<String>,
    pub(super) published: i64,
    pub(super) updated: i64,
    pub(super) files: Vec<FeedFile>,
}

impl Item {
    /// A file it comes with, at `href` under `base`, said to be a `kind` and `size` bytes long.
    pub(super) fn file(&mut self, base: &str, href: &str, kind: Option<&str>, size: Option<&str>) {
        if self.files.len() >= MAX_FILES || href.trim().is_empty() {
            return;
        }
        let Some(url) = links::web(base, href).filter(|u| !self.files.iter().any(|f| f.url == *u)) else { return };
        let kind = kind.unwrap_or("").split(';').next().unwrap_or("").trim().to_ascii_lowercase();
        let said = kind.len() <= 100 && kind.contains('/') && kind.bytes().all(|b| b.is_ascii_alphanumeric() || b"/+-._".contains(&b));
        self.files.push(FeedFile { url, mime: if said { kind } else { String::new() }, size: size.and_then(|s| s.trim().parse().ok()).unwrap_or(0) });
    }
}

/// The most a feed's text grows by as its links are made whole ([`links::absolute`]).
const MAX_GROWN: usize = 4 << 20;

pub(super) struct Read {
    pub(super) feed: Feed,
    pub(super) url: String,
    /// What the items' text may still grow by, their links made whole.
    room: usize,
    spaces: Vec<(String, Space)>,
    /// The elements open: their namespace and name.
    open: Vec<(Space, String)>,
    /// What links are under (`xml:base`), and how many elements were open where it was said.
    bases: Vec<(usize, String)>,
    /// Elements left out and not ended yet.
    skipped: usize,
    /// The item being read, and how many elements were open with its own.
    item: Option<(usize, Item)>,
    taking: Option<Taking>,
    period: i64,
    frequency: i64,
}

/// Whether XML 1.0 allows a character; some feeds hold the controls it doesn't all the same.
fn allowed(c: char) -> bool {
    c >= ' ' || matches!(c, '\t' | '\n' | '\r')
}

impl Read {
    pub(super) fn new(url: &str) -> Read {
        Read {
            feed: Feed::default(),
            url: url.to_string(),
            room: MAX_GROWN,
            spaces: Vec::new(),
            open: Vec::new(),
            bases: Vec::new(),
            skipped: 0,
            item: None,
            taking: None,
            period: 0,
            frequency: 1,
        }
    }

    pub(super) fn all(&mut self, xml: &str) -> Result<(), NotAFeed> {
        let mut r = Reader::from_str(xml.trim_start());
        let c = r.config_mut();
        // Ends are matched here, as a browser would: one tag left open in an item's text would
        // stop the reader at the first item.
        c.check_end_names = false;
        c.allow_unmatched_ends = true;
        c.allow_dangling_amp = true;
        let mut rooted = false;
        while self.feed.items.len() < MAX_READ {
            let Ok(ev) = r.read_event() else {
                self.feed.damaged = true;
                break;
            };
            match ev {
                X::Eof => {
                    self.feed.damaged = !self.open.is_empty();
                    break;
                }
                X::DocType(d) if !rooted && d.trim_start().get(..4).is_some_and(|d| d.eq_ignore_ascii_case("html")) => return Err(NotAFeed::WebPage),
                X::Start(ref e) | X::Empty(ref e) => {
                    if !rooted {
                        let name = e.name();
                        let name: &str = name.as_ref();
                        match name.rsplit(':').next().unwrap_or("") {
                            "rss" | "RDF" | "feed" => rooted = true,
                            n if n.eq_ignore_ascii_case("html") => return Err(NotAFeed::WebPage),
                            _ => return Err(NotAFeed::Unknown),
                        }
                    }
                    let skipped = self.skipped;
                    self.start(e);
                    if matches!(ev, X::Empty(_)) {
                        if self.skipped > skipped { self.skipped = skipped } else { self.close() }
                    }
                }
                X::End(e) => self.end(e.name().as_ref()),
                X::Text(t) => self.text(&t, false),
                X::CData(t) => self.text(&t, true),
                X::GeneralRef(g) => self.reference(&g),
                _ => {}
            }
        }
        if !rooted {
            return Err(NotAFeed::Unknown);
        }
        if self.feed.every == 0 {
            self.feed.every = self.period / self.frequency.max(1);
        }
        Ok(())
    }

    /// What links are under here: the nearest `xml:base`, else the feed's own address.
    fn base(&self) -> &str {
        self.bases.last().map_or(&self.url, |(_, b)| b)
    }

    fn space(&self, prefix: &str) -> Space {
        self.spaces.iter().rev().find(|(p, _)| p == prefix).map_or_else(|| Space::of_prefix(prefix), |(_, s)| *s)
    }

    fn start(&mut self, e: &BytesStart<'_>) {
        if self.skipped > 0 || self.open.len() >= MAX_DEPTH {
            self.skipped += 1;
            return;
        }
        let whole = e.name();
        let whole: &str = whole.as_ref();
        let (prefix, name) = whole.split_once(':').unwrap_or(("", whole));
        let mut attrs: Vec<(String, String)> = Vec::new();
        let mut each = e.attributes();
        each.with_checks(false);
        for a in each.flatten().take(MAX_ATTRIBUTES) {
            let key: &str = a.key.as_ref();
            let value = crate::decode_xml_refs(&a.value).into_owned();
            if let Some(p) = key.strip_prefix("xmlns:") {
                if self.spaces.len() < MAX_SPACES && p.len() <= 64 {
                    self.spaces.push((p.to_string(), Space::of_uri(&value)));
                }
            } else if key == "xml:base" && self.taking.is_none() {
                if let Some(base) = links::web(self.base(), &value) {
                    self.bases.push((self.open.len() + 1, base));
                }
            } else if key != "xmlns" {
                attrs.push((key.to_string(), value));
            }
        }
        let space = self.space(prefix);
        if let Some(t) = &mut self.taking {
            if t.kind != Kind::Plain {
                let mut tag = format!("<{name}");
                for (k, v) in &attrs {
                    tag.push_str(&format!(" {k}=\"{}\"", escaped(v)));
                }
                tag.push('>');
                t.push(&tag);
            }
        } else if self.item.is_some() {
            self.item_field(space, name, &attrs);
        } else {
            self.feed_field(space, name, &attrs);
        }
        self.open.push((space, name.to_string()));
    }

    /// Start reading the text of the element about to open.
    fn take_text(&mut self, field: Field, kind: Kind, max: usize) {
        self.taking = Some(Taking { field, kind, depth: self.open.len() + 1, text: String::new(), max, not_link: false });
    }

    /// An element outside the items: an item's start, or something about the feed.
    fn feed_field(&mut self, space: Space, name: &str, attrs: &[(String, String)]) {
        let attr = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
        let depth = self.open.len() + 1;
        if space == Space::Core && matches!(name, "item" | "entry") && depth <= 3 {
            // RSS 1.0 names an item by its address there.
            let about = attrs.iter().find(|(k, _)| k.ends_with(":about")).map(|(_, v)| v.trim().to_string()).unwrap_or_default();
            self.item = Some((depth, Item { id: about, ..Default::default() }));
            return;
        }
        if !self.open.last().is_some_and(|(s, n)| *s == Space::Core && matches!(n.as_str(), "channel" | "feed")) {
            return;
        }
        match (space, name) {
            (Space::Core, "title") => self.take_text(Field::Name, kind_of(attr("type"), Kind::Html), MAX_LINE),
            (Space::Core, "link") => match attr("href") {
                None => self.take_text(Field::Site, Kind::Plain, MAX_LINE),
                Some(href) if matches!(attr("rel"), None | Some("alternate")) && self.feed.site.is_empty() => {
                    self.feed.site = links::web(self.base(), href).unwrap_or_default();
                }
                Some(_) => {}
            },
            (Space::Core, "ttl") => self.take_text(Field::Minutes, Kind::Plain, MAX_LINE),
            (Space::Sy, "updatePeriod") => self.take_text(Field::Period, Kind::Plain, MAX_LINE),
            (Space::Sy, "updateFrequency") => self.take_text(Field::Frequency, Kind::Plain, MAX_LINE),
            _ => {}
        }
    }

    /// An element of the item being read.
    fn item_field(&mut self, space: Space, name: &str, attrs: &[(String, String)]) {
        let attr = |n: &str| attrs.iter().find(|(k, _)| k == n).map(|(_, v)| v.as_str());
        let depth = self.open.len() + 1;
        let base = self.bases.last().map_or(self.url.as_str(), |(_, b)| b);
        let atom = self.open.first().is_some_and(|(_, root)| root == "feed");
        let Some((item_depth, item)) = &mut self.item else { return };
        let direct = depth == *item_depth + 1;
        let inside = |s: Space, n: &str| depth == *item_depth + 2 && self.open.last().is_some_and(|(o, name)| *o == s && name == n);
        match (space, name) {
            (Space::Core, "name") if inside(Space::Core, "author") => self.take_text(Field::Author, Kind::Plain, MAX_LINE),
            (Space::Media, "description") if direct || inside(Space::Media, "group") => self.take_text(Field::About, Kind::Plain, MAX_TEXT),
            _ if !direct => {}
            (Space::Core, "title") => self.take_text(Field::Title, kind_of(attr("type"), if atom { Kind::Plain } else { Kind::Html }), MAX_LINE),
            (Space::Core, "link") => match (attr("href"), attr("rel")) {
                (None, _) => self.take_text(Field::Link, Kind::Plain, MAX_LINE),
                (Some(href), None | Some("alternate")) if item.link.is_empty() => {
                    item.link = links::web(base, href).unwrap_or_default();
                    item.written = href.to_string();
                }
                (Some(href), Some("enclosure")) => item.file(base, href, attr("type"), attr("length")),
                _ => {}
            },
            (Space::Core, "enclosure") => item.file(base, attr("url").unwrap_or(""), attr("type"), attr("length")),
            (Space::Core, "guid" | "id") => {
                let not_link = name == "id" || attr("isPermaLink").is_some_and(|v| v.eq_ignore_ascii_case("false"));
                self.take_text(Field::Id, Kind::Plain, MAX_LINE);
                if let Some(t) = &mut self.taking {
                    t.not_link = not_link;
                }
            }
            (Space::Core, "description") => self.take_text(Field::Summary, Kind::Html, MAX_TEXT),
            // Its text is elsewhere: that's its page.
            (Space::Core, "content") if attr("src").is_some() => {
                if item.link.is_empty() {
                    item.link = attr("src").and_then(|s| links::web(base, s)).unwrap_or_default();
                }
            }
            (Space::Core, "content" | "summary") => {
                let field = if name == "content" { Field::Content } else { Field::Summary };
                self.take_text(field, kind_of(attr("type"), Kind::Plain), MAX_TEXT);
            }
            (Space::Content, "encoded") => self.take_text(Field::Content, Kind::Html, MAX_TEXT),
            // RSS's is a text, Atom's an element with the name in it.
            (Space::Core, "author") if !atom => self.take_text(Field::Author, Kind::Plain, MAX_LINE),
            (Space::Dc, "creator") => self.take_text(Field::Author, Kind::Plain, MAX_LINE),
            (Space::Core, "pubDate" | "published" | "issued" | "created") | (Space::Dc, "date" | "created" | "issued") => {
                self.take_text(Field::Published, Kind::Plain, MAX_LINE);
            }
            (Space::Core, "updated" | "modified") | (Space::Dc, "modified") => self.take_text(Field::Updated, Kind::Plain, MAX_LINE),
            _ => {}
        }
    }

    /// The end of an element: of the nearest one open by that name, and those left open in it.
    fn end(&mut self, whole: &str) {
        if self.skipped > 0 {
            self.skipped -= 1;
            return;
        }
        let name = whole.split_once(':').map_or(whole, |(_, n)| n);
        let Some(at) = self.open.iter().rposition(|(_, n)| n == name) else { return };
        while self.open.len() > at {
            self.close();
        }
    }

    /// The innermost element ends.
    fn close(&mut self) {
        let depth = self.open.len();
        let Some((_, name)) = self.open.pop() else { return };
        if let Some(t) = self.taking.take_if(|t| t.depth == depth) {
            self.taken(t);
        } else if let Some(t) = self.taking.as_mut().filter(|t| t.kind != Kind::Plain && !void(&name)) {
            t.push(&format!("</{name}>"));
        }
        if let Some((_, item)) = self.item.take_if(|(d, _)| *d == depth) {
            let item = self.finish(item);
            self.feed.items.push(item);
        }
        self.bases.retain(|(d, _)| *d < depth);
    }

    fn text(&mut self, s: &str, cdata: bool) {
        let Some(t) = self.taking.as_mut().filter(|_| self.skipped == 0) else { return };
        let clean: String = s.chars().filter(|c| allowed(*c)).collect();
        // XHTML's text is text: a `<` in it (in `CDATA`) is no tag.
        if t.kind == Kind::Markup && cdata { t.push(&escaped(&clean)) } else { t.push(&clean) }
    }

    /// A character reference. An entity a `DOCTYPE` declares is never looked up.
    fn reference(&mut self, name: &str) {
        let Some(t) = self.taking.as_mut().filter(|t| self.skipped == 0 && t.max > 0) else { return };
        let word = name.len() <= 32 && !name.is_empty() && name.bytes().all(|b| b.is_ascii_alphanumeric());
        match (crate::xml_ref_char(name).filter(|c| allowed(*c)), t.kind) {
            (Some(c), Kind::Markup) => t.push(&escaped(c.encode_utf8(&mut [0; 4]))),
            (Some(c), _) => t.push(c.encode_utf8(&mut [0; 4])),
            // HTML's own names (`&eacute;`), as many feeds write them undeclared.
            (None, Kind::Plain) if word => match html_to_words(&format!("&{name};")).trim() {
                "" => t.push(" "),
                c => t.push(c),
            },
            (None, _) => t.push(&format!("&{name};")),
        }
    }

    /// A text read whole.
    fn taken(&mut self, t: Taking) {
        let text = t.text.trim();
        let base = self.bases.last().map_or(self.url.as_str(), |(_, b)| b);
        let based = (!self.bases.is_empty()).then_some(base);
        let Some((_, item)) = &mut self.item else {
            match t.field {
                Field::Name if self.feed.title.is_empty() => self.feed.title = title(text, t.kind),
                Field::Site if self.feed.site.is_empty() => self.feed.site = links::web(base, text).unwrap_or_default(),
                Field::Minutes => self.feed.every = text.parse::<i64>().ok().filter(|m| (1..=100_000).contains(m)).unwrap_or(0) * 60,
                Field::Period => {
                    self.period = match text {
                        "hourly" => 3600,
                        "daily" => 86_400,
                        "weekly" => 7 * 86_400,
                        "monthly" => 30 * 86_400,
                        "yearly" => 365 * 86_400,
                        _ => 0,
                    }
                }
                Field::Frequency => self.frequency = text.parse::<i64>().ok().filter(|n| (1..=100_000).contains(n)).unwrap_or(1),
                _ => {}
            }
            return;
        };
        match t.field {
            Field::Title if item.title.is_empty() => item.title = title(text, t.kind),
            Field::Link if item.link.is_empty() && !text.is_empty() => {
                item.link = links::web(base, text).unwrap_or_default();
                item.written = text.to_string();
            }
            Field::Id if !text.is_empty() => {
                if !t.not_link {
                    item.id_link = links::web("", text).unwrap_or_default();
                }
                item.id = text.to_string();
            }
            Field::Content if item.content.is_empty() => item.content = html(text, t.kind, based, &mut self.room),
            Field::Summary if item.summary.is_empty() => item.summary = html(text, t.kind, based, &mut self.room),
            Field::About if item.about.is_empty() => item.about = html(text, t.kind, based, &mut self.room),
            Field::Author if item.authors.len() < MAX_AUTHORS => {
                let name = author(text);
                if !name.is_empty() && !item.authors.contains(&name) {
                    item.authors.push(name);
                }
            }
            Field::Published if item.published == 0 => item.published = dates::parse(text).unwrap_or(0),
            Field::Updated if item.updated == 0 => item.updated = dates::parse(text).unwrap_or(0),
            _ => {}
        }
    }

    /// An item read whole.
    pub(super) fn finish(&mut self, item: Item) -> FeedItem {
        let link = if item.link.is_empty() { item.id_link } else { item.link };
        let html = [item.content, item.summary, item.about].into_iter().find(|h| !h.is_empty()).unwrap_or_default();
        // Where nothing says what its links are under: the item's page, as on the site. (Those a
        // `xml:base` spoke for are whole already.)
        let base = [&link, &self.feed.site, &self.url].into_iter().find(|b| !b.is_empty()).map_or("", |b| b.as_str());
        let html = links::absolute(&html, base, &mut self.room);
        // Made here, where the feed is read, and not as it's filed: a thousand of them take a
        // third of a second, and the window waits for the filing.
        let preview = crate::preview(&html_to_words(crate::capped(&html, MAX_PREVIEWED)));
        let mut title = item.title;
        if title.is_empty() {
            title = preview.chars().take(80).collect();
        }
        // What names it: its id, else its page, else what it says.
        let written = if link.is_empty() { "" } else { item.written.trim() };
        let key = [item.id.as_str(), written, &link].into_iter().find(|k| !k.is_empty()).map(str::to_string).unwrap_or_else(|| {
            let said = if title.is_empty() { &html } else { &title };
            format!("{said}\0{}", item.published)
        });
        let date = if item.published > 0 { item.published } else { item.updated };
        FeedItem { key, title, author: item.authors.join(", "), link, html, preview, date, files: item.files }
    }
}
