//! OPML 2.0, the list of feeds every reader imports and exports: outlines, a feed's with its
//! address (`xmlUrl`), a group's around those in it. Hostile input as a feed is: read as events,
//! no entity expanded, depth and count capped.

use mailcraft_model::feed::{ListedFeed, MAX_GROUPS_DEEP};
use quick_xml::Reader;
use quick_xml::events::Event as X;

use super::links;
use super::text::{Kind, title};
use crate::html::escaped;

/// The largest list read, and the feeds taken from one.
pub const MAX_OPML: usize = 4 << 20;
const MAX_LISTED: usize = 5000;
/// Outlines in outlines read; what's deeper is left out.
const MAX_DEPTH: usize = 256;
/// The longest name or address read, its references among it.
const MAX_VALUE: usize = 16 << 10;

/// Why a file gives no feeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotAList {
    /// It isn't OPML, or it breaks off before its first feed.
    Unknown,
    /// It lists none.
    Empty,
}

impl NotAList {
    /// Why, to tell the user.
    pub fn why(self) -> &'static str {
        match self {
            NotAList::Unknown => "that file isn't a list of feeds (OPML)",
            NotAList::Empty => "that file lists no feeds",
        }
    }
}

/// A feed's or a group's name, on one line.
fn name_of(s: &str) -> String {
    let s: String = s.chars().filter(|c| c.is_whitespace() || !c.is_control()).collect();
    title(&s, Kind::Plain).trim().to_string()
}

/// The feeds the OPML file `bytes` lists, in its order, each once, with the groups they're in.
pub fn read_opml(bytes: &[u8]) -> Result<Vec<ListedFeed>, NotAList> {
    let text = super::decoded(bytes, "");
    let mut r = Reader::from_str(text.trim_start());
    let c = r.config_mut();
    c.check_end_names = false;
    c.allow_unmatched_ends = true;
    c.allow_dangling_amp = true;
    let (mut out, mut known) = (Vec::<ListedFeed>::new(), std::collections::HashSet::new());
    // The outlines open: a group's name, or nothing for a feed's and one with no name.
    let mut open: Vec<Option<String>> = Vec::new();
    let (mut rooted, mut skipped) = (false, 0usize);
    while out.len() < MAX_LISTED {
        let Ok(ev) = r.read_event() else {
            if out.is_empty() {
                return Err(NotAList::Unknown);
            }
            break;
        };
        match ev {
            X::Eof => break,
            X::Start(ref e) | X::Empty(ref e) => {
                let name = e.name();
                let name: &str = name.as_ref();
                if !rooted {
                    if !name.eq_ignore_ascii_case("opml") {
                        return Err(NotAList::Unknown);
                    }
                    rooted = true;
                    continue;
                }
                if !name.eq_ignore_ascii_case("outline") {
                    continue;
                }
                let empty = matches!(ev, X::Empty(_));
                if open.len() >= MAX_DEPTH {
                    skipped += usize::from(!empty);
                    continue;
                }
                let (mut text, mut called, mut url, mut site) = (String::new(), String::new(), String::new(), String::new());
                let mut each = e.attributes();
                each.with_checks(false);
                for a in each.flatten().take(64) {
                    let key: &str = a.key.as_ref();
                    let value = || crate::decode_xml_refs(crate::capped(&a.value, MAX_VALUE)).trim().to_string();
                    match key.to_ascii_lowercase().as_str() {
                        "text" => text = name_of(&value()),
                        "title" => called = name_of(&value()),
                        "xmlurl" => url = value(),
                        "htmlurl" => site = links::web("", &value()).unwrap_or_default(),
                        _ => {}
                    }
                }
                let name = if text.is_empty() { called } else { text };
                if url.is_empty() {
                    if !empty {
                        open.push(Some(name).filter(|n| !n.is_empty()));
                    }
                    continue;
                }
                if !empty {
                    open.push(None);
                }
                // One address listed in two groups is followed once, in the first.
                if let Some(url) = mailcraft_model::feed::feed_link(&url)
                    && known.insert(url.clone())
                {
                    let groups = open.iter().flatten().take(MAX_GROUPS_DEEP).cloned().collect();
                    out.push(ListedFeed { url, name, site, groups });
                }
            }
            X::End(e) if e.name().as_ref().eq_ignore_ascii_case("outline") => {
                if skipped > 0 {
                    skipped -= 1;
                } else {
                    open.pop();
                }
            }
            _ => {}
        }
    }
    match (rooted, out.is_empty()) {
        (false, _) => Err(NotAList::Unknown),
        (true, true) => Err(NotAList::Empty),
        _ => Ok(out),
    }
}

/// `s` as an attribute of XML holds it: without the controls XML can't say.
fn value(s: &str) -> String {
    escaped(&s.chars().filter(|c| !c.is_control()).collect::<String>())
}

/// `feeds` as an OPML file, those of a group together where they follow one another.
pub fn write_opml(name: &str, feeds: &[ListedFeed]) -> String {
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<opml version=\"2.0\">\n  <head>\n    <title>{}</title>\n  </head>\n  <body>\n",
        value(name)
    );
    let mut open: Vec<&String> = Vec::new();
    let indent = |n: usize| "  ".repeat(n + 2);
    let close = |out: &mut String, open: &mut Vec<&String>, to: usize| {
        while open.len() > to {
            open.pop();
            out.push_str(&format!("{}</outline>\n", indent(open.len())));
        }
    };
    for f in feeds {
        let same = open.iter().zip(&f.groups).take_while(|(a, b)| **a == *b).count();
        close(&mut out, &mut open, same);
        for g in f.groups.iter().skip(same) {
            out.push_str(&format!("{}<outline text=\"{}\">\n", indent(open.len()), value(g)));
            open.push(g);
        }
        let (name, url) = (value(&f.name), value(&f.url));
        out.push_str(&format!("{}<outline type=\"rss\" text=\"{name}\" title=\"{name}\" xmlUrl=\"{url}\"", indent(open.len())));
        if !f.site.is_empty() {
            out.push_str(&format!(" htmlUrl=\"{}\"", value(&f.site)));
        }
        out.push_str("/>\n");
    }
    close(&mut out, &mut open, 0);
    out.push_str("  </body>\n</opml>\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(url: &str, name: &str, groups: &[&str]) -> ListedFeed {
        ListedFeed { url: url.into(), name: name.into(), site: String::new(), groups: groups.iter().map(|g| g.to_string()).collect() }
    }

    #[test]
    fn a_list_from_another_reader_is_read_with_its_groups() {
        let file = r#"<?xml version="1.0"?><opml version="1.1"><head><title>Mine</title></head><body>
            <outline text="Plain" xmlUrl="https://a.example/feed" htmlUrl="https://a.example/"/>
            <outline title="Sea &amp; harbour"><outline text="Boats" type="rss" xmlUrl="feed://b.example/rss"></outline>
              <outline text="Deep"><outline text="" title="Below" xmlurl="c.example/atom"/></outline></outline>
            <outline text="Again" xmlUrl="https://a.example/feed"/>
            <outline text="A note with no feed"/>
            <outline text="Bad" xmlUrl="javascript:alert(1)"/></body></opml>"#;
        let mut a = feed("https://a.example/feed", "Plain", &[]);
        a.site = "https://a.example/".into();
        assert_eq!(
            read_opml(file.as_bytes()).unwrap(),
            [a, feed("https://b.example/rss", "Boats", &["Sea & harbour"]), feed("https://c.example/atom", "Below", &["Sea & harbour", "Deep"])]
        );
    }

    #[test]
    fn a_list_written_reads_back_the_same() {
        let all = [
            feed("https://a.example/?a=1&b=\"2\"", "A <b> & \"c\" 'd'", &[]),
            feed("https://b.example/", "é 日本", &["One", "Two"]),
            feed("https://c.example/", "C", &["One"]),
            feed("https://d.example/", "D", &["One", "Three", "Four"]),
            feed("https://e.example/", "E", &[]),
        ];
        let file = write_opml("Mine & yours", &all);
        assert_eq!(read_opml(file.as_bytes()).unwrap(), all, "{file}");
        assert_eq!(file.matches("<outline text=\"One\">").count(), 1, "a group's feeds are together: {file}");
        assert_eq!(read_opml(write_opml("", &[]).as_bytes()), Err(NotAList::Empty));
    }

    #[test]
    fn what_is_no_list_says_so_and_a_hostile_one_is_capped() {
        for no in ["", "hello", "<rss><channel/></rss>", "<html><outline xmlUrl='https://a.example/'/></html>", "\0\u{1}<"] {
            assert_eq!(read_opml(no.as_bytes()), Err(NotAList::Unknown), "{no}");
        }
        let deep = format!("<opml>{}<outline text='x' xmlUrl='https://a.example/'/>", "<outline text='g'>".repeat(200));
        assert_eq!(read_opml(deep.as_bytes()).unwrap()[0].groups.len(), MAX_GROUPS_DEEP);
        let deeper = format!("<opml>{}", "<outline text='g'>".repeat(100_000));
        assert_eq!(read_opml(deeper.as_bytes()), Err(NotAList::Empty));
        let many: String = (0..MAX_LISTED + 50).map(|i| format!("<outline xmlUrl='https://a.example/{i}'/>")).collect();
        assert_eq!(read_opml(format!("<opml>{many}").as_bytes()).unwrap().len(), MAX_LISTED);
        // An entity of the file's own is never made anything of.
        let entity = "<!DOCTYPE opml [<!ENTITY a \"aaaa\">]><opml><outline text='&a;&a;' xmlUrl='https://a.example/'/></opml>";
        assert_eq!(read_opml(entity.as_bytes()).unwrap()[0].name, "&a;&a;");
    }
}
