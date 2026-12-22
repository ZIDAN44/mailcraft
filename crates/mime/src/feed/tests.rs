//! Feeds made up for these tests, in each format, whole and damaged.

use super::*;
use mailcraft_model::feed::MAX_TEXT;
use mailcraft_model::{Flags, MessageKey};

const URL: &str = "https://news.example/feeds/all.xml";

fn read(xml: &str) -> Feed {
    read_feed(xml.as_bytes(), "", URL).unwrap()
}

fn titles(f: &Feed) -> Vec<&str> {
    f.items.iter().map(|i| i.title.as_str()).collect()
}

const RSS2: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<?xml-stylesheet type="text/xsl" href="look.xsl"?>
<rss version="2.0" xmlns:atom="http://www.w3.org/2005/Atom" xmlns:c="http://purl.org/rss/1.0/modules/content/" xmlns:dc="http://purl.org/dc/elements/1.1/">
<channel>
  <title>The Harbour &amp; Quay</title>
  <link>https://harbour.example/</link>
  <atom:link href="https://harbour.example/feed" rel="self" type="application/rss+xml"/>
  <description>News of the harbour</description>
  <ttl>120</ttl>
  <image><title>Logo</title><url>https://harbour.example/logo.png</url><link>https://logo.example/</link></image>
  <item>
    <title>Ferry back on Monday</title>
    <link>https://harbour.example/ferry?from=feed&amp;n=1</link>
    <description>The short of it</description>
    <c:encoded><![CDATA[<p>The <b>ferry</b> runs again. <a href="/times">Times</a> <img src="boat.png" alt="A boat"></p>]]></c:encoded>
    <author>desk@harbour.example (Ada Quill)</author>
    <guid isPermaLink="false">ferry-1</guid>
    <pubDate>Tue, 10 Jun 2003 04:00:00 GMT</pubDate>
    <enclosure url="https://harbour.example/ferry.mp3" length="1" type="audio/mpeg"/>
  </item>
  <item>
    <title><![CDATA[Fog &amp; gulls: <i>a photo essay</i>]]></title>
    <description>Pictures &lt;a href="https://harbour.example/fog"&gt;here&lt;/a&gt;</description>
    <dc:creator>Ben Oar</dc:creator>
    <guid>https://harbour.example/fog</guid>
    <pubDate>Wed, 11 Jun 2003 04:00:00 GMT</pubDate>
  </item>
</channel>
</rss>"#;

#[test]
fn rss_2_is_read() {
    let f = read(RSS2);
    assert_eq!((f.title.as_str(), f.site.as_str(), f.every, f.damaged), ("The Harbour & Quay", "https://harbour.example/", 7200, false));
    // Newest first, though the feed has it last.
    assert_eq!(titles(&f), ["Fog & gulls: a photo essay", "Ferry back on Monday"]);
    let (fog, ferry) = (&f.items[0], &f.items[1]);
    assert_eq!((fog.author.as_str(), fog.link.as_str()), ("Ben Oar", "https://harbour.example/fog"));
    assert_eq!(fog.html, "Pictures <a href=\"https://harbour.example/fog\">here</a>");
    assert_eq!((ferry.author.as_str(), ferry.link.as_str()), ("Ada Quill", "https://harbour.example/ferry?from=feed&n=1"));
    assert_eq!(ferry.date, 1_055_217_600);
    assert!(
        ferry.html.contains("<a href=\"https://harbour.example/times\">Times</a> <img src=\"https://harbour.example/boat.png\" alt=\"A boat\">"),
        "{}",
        ferry.html
    );
    assert!(ferry.html.ends_with("<p><a href=\"https://harbour.example/ferry.mp3\">https://harbour.example/ferry.mp3</a></p>"), "{}", ferry.html);
}

#[test]
fn rss_1_is_read() {
    let f = read(
        r#"<?xml version="1.0"?>
<rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#" xmlns="http://purl.org/rss/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:sy="http://purl.org/rss/1.0/modules/syndication/">
<channel rdf:about="https://garden.example/rss"><title>Garden notes</title><link>https://garden.example/</link>
<sy:updatePeriod>daily</sy:updatePeriod><sy:updateFrequency>4</sy:updateFrequency>
<items><rdf:Seq><rdf:li resource="https://garden.example/1"/></rdf:Seq></items></channel>
<image rdf:about="x"><title>Not this</title></image>
<item rdf:about="https://garden.example/1"><title>Beans</title><link>https://garden.example/1</link><description>Sow now.</description>
<dc:date>2003-06-10T04:00:00+00:00</dc:date><dc:creator>Cleo</dc:creator></item>
<item rdf:about="https://garden.example/2"><title>Peas</title><link>https://garden.example/2</link></item>
</rdf:RDF>"#,
    );
    assert_eq!((f.title.as_str(), f.site.as_str(), f.every), ("Garden notes", "https://garden.example/", 21_600));
    // Not all dated: in the feed's own order.
    assert_eq!(titles(&f), ["Beans", "Peas"]);
    assert_eq!((f.items[0].author.as_str(), f.items[0].date, f.items[0].html.as_str()), ("Cleo", 1_055_217_600, "Sow now."));
    assert_eq!(f.items[0].key, item_key("https://garden.example/1"));
}

#[test]
fn atom_is_read() {
    let f = read(
        r#"<a:feed xmlns:a="http://www.w3.org/2005/Atom" xml:base="https://blog.example/posts/">
<a:title type="html">Notes &amp;amp; &lt;b&gt;queries&lt;/b&gt;</a:title>
<a:link rel="self" href="feed.atom"/><a:link href="/"/>
<a:entry>
  <a:title>Is 1 &lt; 2 &amp; <!-- no -->3?</a:title>
  <a:id>tag:blog.example,2003:1</a:id>
  <a:link rel="enclosure" href="talk.ogg"/><a:link rel="alternate" type="text/html" href="one"/>
  <a:published>2003-06-10T04:00:00Z</a:published><a:updated>2004-06-10T04:00:00Z</a:updated>
  <a:author><a:name>Dee</a:name><a:email>dee@blog.example</a:email></a:author><a:author><a:name>Eli</a:name></a:author>
  <a:source><a:title>Another feed</a:title><a:id>other</a:id></a:source>
  <a:summary>Not this</a:summary>
  <a:content type="xhtml"><div xmlns="http://www.w3.org/1999/xhtml"><p class="x">One &lt;tag&gt;<br/><a href="two">two</a></p></div></a:content>
</a:entry>
<a:entry><a:title type="xhtml"><div>An <em>odd</em> one</div></a:title><a:id>2</a:id><a:updated>2003-06-09T04:00:00Z</a:updated><a:summary>Line one
line &lt;two></a:summary></a:entry>
</a:feed>"#,
    );
    assert_eq!((f.title.as_str(), f.site.as_str()), ("Notes & queries", "https://blog.example/"));
    assert_eq!(titles(&f), ["Is 1 < 2 & 3?", "An odd one"]);
    let one = &f.items[0];
    assert_eq!((one.author.as_str(), one.link.as_str(), one.date), ("Dee, Eli", "https://blog.example/posts/one", 1_055_217_600));
    assert!(
        one.html.starts_with("<div><p class=\"x\">One &lt;tag&gt;<br><a href=\"https://blog.example/posts/two\">two</a></p></div>"),
        "{}",
        one.html
    );
    assert!(one.html.contains("https://blog.example/posts/talk.ogg"));
    assert_eq!(f.items[1].html, "Line one<br>\nline &lt;two&gt;");
}

#[test]
fn a_feed_is_read_in_its_character_set() {
    let xml =
        |label: &str| format!("<?xml version=\"1.0\" encoding=\"{label}\"?><rss><channel><item><title>caf\u{e9}</title></item></channel></rss>");
    let latin = |s: &str| s.chars().map(|c| c as u8).collect::<Vec<_>>();
    let title = |bytes: &[u8], ct: &str| read_feed(bytes, ct, URL).unwrap().items[0].title.clone();
    assert_eq!(title(&latin(&xml("ISO-8859-1")), "text/xml"), "café");
    assert_eq!(title(&latin(&xml("utf-8")), "text/xml; charset=\"windows-1252\""), "café");
    // UTF-8 whatever the server says it is.
    assert_eq!(title(xml("utf-8").as_bytes(), "text/xml; charset=iso-8859-1"), "café");
    let utf16: Vec<u8> = xml("utf-16").encode_utf16().flat_map(u16::to_le_bytes).collect();
    assert_eq!(title(&utf16, ""), "café");
    assert_eq!(title(&[&[0xff, 0xfe], utf16.as_slice()].concat(), ""), "café");
    let big: Vec<u8> = xml("utf-16").encode_utf16().flat_map(u16::to_be_bytes).collect();
    assert_eq!(title(&[&[0xfe, 0xff], big.as_slice()].concat(), ""), "café");
    assert_eq!(title(&[&[0xef, 0xbb, 0xbf], xml("utf-8").as_bytes()].concat(), ""), "café");
    // A character set nobody knows: what can be read of it.
    assert_eq!(title(&latin(&xml("klingon")), ""), "caf\u{fffd}");
    // Shift_JIS: 日本.
    let sjis = [
        b"<?xml version='1.0' encoding='Shift_JIS'?><rss><channel><item><title>".as_slice(),
        &[0x93, 0xfa, 0x96, 0x7b],
        b"</title></item></channel></rss>",
    ]
    .concat();
    assert_eq!(title(&sjis, ""), "日本");
}

/// An item with no id is known by its page, and one without that by what it says; a feed that
/// gives them all one id has them told apart.
#[test]
fn items_without_ids_keep_their_keys() {
    let rss = |items: &str| read(&format!("<rss><channel>{items}</channel></rss>"));
    let f = rss(
        "<item><link>https://n.example/1</link><title>One</title></item><item><title>Two</title><description>x</description></item><item><description>Only this, and <b>no</b> title</description></item>",
    );
    assert_eq!(titles(&f), ["One", "Two", "Only this, and no title"]);
    // Its words changed, it's the same item.
    let again =
        rss("<item><link>https://n.example/1</link><title>One, corrected</title></item><item><title>Two</title><description>y</description></item>");
    assert_eq!((&f.items[0].key, &f.items[1].key), (&again.items[0].key, &again.items[1].key));
    assert_ne!(f.items[0].content(), again.items[0].content());
    let alike =
        rss("<item><guid>1</guid><title>A</title></item><item><guid>1</guid><title>B</title></item><item><guid>1</guid><title>B</title></item>");
    assert_eq!(titles(&alike), ["A", "B"], "the same item twice is one");
    assert_ne!(alike.items[0].key, alike.items[1].key);
    // One listed twice now leaves the others who they were: none comes back as new.
    let (a, b) = ("<item><guid>a</guid><title>A</title></item>", "<item><guid>b</guid><title>B</title></item>");
    let (once, twice) = (rss(&format!("{a}{b}")), rss(&format!("{a}{b}{a}")));
    let from = |host: &str| {
        let xml = "<rss><channel><item><link>/1</link><title>One</title></item></channel></rss>";
        read_feed(xml.as_bytes(), "", &format!("https://{host}.example/feed")).unwrap().items[0].key.clone()
    };
    assert_eq!(from("one"), from("two"), "whichever server a redirect led to");
    let keys = |f: &Feed| f.items.iter().map(|i| i.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(&once), keys(&twice));
}

#[test]
fn titles_are_words_on_one_line() {
    for (xml, title) in [
        ("Vec&lt;T&gt; explained", "Vec<T> explained"),
        ("<![CDATA[AT&amp;T <b>and</b> co]]>", "AT&T and co"),
        ("a\n   b", "a b"),
        ("caf&eacute;", "café"),
        ("Fish & chips", "Fish & chips"),
        ("Q&A; more", "Q&A; more"),
    ] {
        assert_eq!(titles(&read(&format!("<rss><channel><item><title>{xml}</title></item></channel></rss>"))), [title], "{xml}");
    }
}

#[test]
fn what_is_not_a_feed_says_so() {
    let err = |s: &str| read_feed(s.as_bytes(), "", URL).unwrap_err();
    assert_eq!(err("<!DOCTYPE html><html><head><title>x</title>"), NotAFeed::WebPage);
    assert_eq!(err("<html><body><item>"), NotAFeed::WebPage);
    for s in ["", "  ", "hello", "{\"version\":\"https://jsonfeed.org\"}", "<svg/>", "<?xml version='1.0'?>", "<opml><body/></opml>", "\0\0\0"] {
        assert_eq!(err(s), NotAFeed::Unknown, "{s:?}");
    }
    assert_eq!(err("<rss><channel><title>Cut sho"), NotAFeed::Damaged);
    // One with nothing in it yet is a feed.
    assert!(read("<rss><channel><title>New</title></channel></rss>").items.is_empty());
    assert!(!read("<feed/>").damaged);
}

/// A feed that breaks off keeps the items read whole; a tag left open in one item's text, and
/// one closed that was never opened, cost nothing after it.
#[test]
fn a_damaged_feed_gives_what_it_can() {
    let cut = &RSS2[..RSS2.find("Fog").unwrap()];
    let f = read(cut);
    assert_eq!((titles(&f), f.damaged), (vec!["Ferry back on Monday"], true));
    let f = read(
        "<rss><channel><item><title>A</title><description>one<br>two</i><p>three</description><pubDate>Tue, 10 Jun 2003 04:00:00 GMT</pubDate></item><item><title>B</title></item></channel></rss>",
    );
    assert_eq!((titles(&f), f.damaged), (vec!["A", "B"], false));
    assert_eq!((f.items[0].html.as_str(), f.items[0].date), ("one<br>two<p>three</p>", 1_055_217_600));
}

/// Entities a feed declares are never expanded: a few lines that would be gigabytes stay a few
/// lines, and no file of this computer's is read.
#[test]
fn declared_entities_are_not_expanded() {
    let mut xml = String::from("<?xml version=\"1.0\"?><!DOCTYPE rss [<!ENTITY a \"lol\"><!ENTITY f SYSTEM \"file:///etc/passwd\">");
    for i in 0..30 {
        let before = if i == 0 { "a".to_string() } else { format!("e{}", i - 1) };
        xml.push_str(&format!("<!ENTITY e{i} \"{}\">", format!("&{before};").repeat(10)));
    }
    xml.push_str("]><rss><channel><item><title>T &e29; &f;</title><description>&e29;&f;</description></item></channel></rss>");
    let f = read(&xml);
    assert!(f.items[0].title.len() < 60, "{}", f.items[0].title);
    assert_eq!(f.items[0].html, "&e29;&f;");
}

#[test]
fn a_hostile_feed_stays_within_its_limits() {
    let start = std::time::Instant::now();
    // Items past the most, the newest of them last.
    let many: String = (0..4000).map(|i| format!("<item><title>{i}</title><pubDate>{} Jun 2003 04:00:00 GMT</pubDate></item>", i % 28 + 1)).collect();
    let f = read(&format!("<rss><channel>{many}</channel></rss>"));
    assert_eq!((f.items.len(), f.items[0].title.as_str()), (MAX_ITEMS, "27"));
    // A text past the most, cut between characters.
    let f = read(&format!("<rss><channel><item><title>{0}</title><description>a{0}</description></item></channel></rss>", "é".repeat(MAX_TEXT)));
    assert!(f.items[0].html.len() <= MAX_TEXT + 1 && f.items[0].title.chars().count() <= 300);
    // Depth: what's deeper is left out, and what follows isn't.
    let deep = format!(
        "<rss><channel><item><description>{}x{}</description><title>After</title></item></channel></rss>",
        "<div>".repeat(200_000),
        "</div>".repeat(200_000)
    );
    let f = read(&deep);
    assert_eq!(titles(&f), ["After"]);
    assert!(f.items[0].html.len() < 10_000);
    // Never closed, all at once, and an element with attributes past counting.
    let _ = read_feed(format!("<rss><channel>{}", "<item><title>".repeat(300_000)).as_bytes(), "", URL);
    let _ = read_feed(format!("<rss {}><channel/></rss>", "xmlns:a='http://purl.org/dc/elements/1.1/' ".repeat(100_000)).as_bytes(), "", URL);
    let _ =
        read_feed(format!("<rss><channel><item><description>{}</description></item></channel></rss>", "&nbsp;".repeat(500_000)).as_bytes(), "", URL);
    let _ = read_feed(
        format!("<rss><channel><item><description><![CDATA[{}]]></description></item></channel></rss>", "<a href=x>".repeat(100_000)).as_bytes(),
        "",
        URL,
    );
    assert!(start.elapsed().as_secs() < 60, "{:?}", start.elapsed());
}

/// Links that aren't to the web are no links, wherever the feed puts them.
#[test]
fn an_item_links_to_the_web_alone() {
    for link in ["javascript:alert(1)", "file:///C:/Windows/win.ini", "data:text/html,x"] {
        let f = read(&format!(
            "<rss><channel><link>{link}</link><item><title>x</title><link>{link}</link><guid>{link}</guid><enclosure url='{link}'/></item></channel></rss>"
        ));
        assert_eq!((f.site.as_str(), f.items[0].link.as_str(), f.items[0].html.as_str()), ("", "", ""), "{link}");
    }
}

#[test]
fn an_item_is_a_message_to_the_rest_of_mailcraft() {
    let f = read(RSS2);
    let ferry = &f.items[1];
    let raw = feed_message(ferry, "f1", &f.title, &f.site, ferry.date);
    assert_eq!(raw, feed_message(ferry, "f1", &f.title, &f.site, ferry.date), "the same each time");
    let key = MessageKey { account: "feeds".into(), folder: "The Harbour".into(), validity: 1, uid: 1 };
    let s = crate::summary_from_full(&raw, key, Flags::default(), raw.len() as u32, 0);
    assert_eq!(
        (s.subject.as_str(), s.from.name.as_str(), s.from.email.as_str(), s.date),
        ("Ferry back on Monday", "Ada Quill", "harbour.example", 1_055_217_600)
    );
    assert!(s.preview.starts_with("The ferry runs again."), "{}", s.preview);
    assert_eq!(s.message_id, format!("{}.f1@feed.invalid", ferry.key));
    assert!(!s.has_attachments && s.to.is_empty());
    assert_eq!(page_link(&raw).as_deref(), Some("https://harbour.example/ferry?from=feed&n=1"));
    let p = crate::parse(&raw).unwrap();
    assert!(crate::html_links(&crate::html_body(&raw).unwrap()).iter().any(|l| l == "https://harbour.example/ferry?from=feed&n=1"));
    assert!(p.text.contains("Times"), "{}", p.text);
}

/// A page's link is kept whole however long it is and whatever its letters, and never read from
/// the item's own text.
#[test]
fn an_items_page_is_found_again() {
    let path = "fähre/".repeat(150);
    let f = read(&format!("<rss><channel><item><title>x</title><link>https://häfen.example/{path}</link></item></channel></rss>"));
    let mut item = f.items[0].clone();
    let raw = feed_message(&item, "f1", "Feed", "", 1);
    assert_eq!(page_link(&raw), Some(format!("https://h%C3%A4fen.example/{}", path.replace('ä', "%C3%A4"))));
    assert!(raw.split(|b| *b == b'\n').all(|l| l.len() <= 1000));
    item.link.clear();
    item.html = "\nContent-Location: https://evil.example/\n".into();
    assert_eq!(page_link(&feed_message(&item, "f1", "Feed", "", 1)), None);
}

/// A link never puts an address of someone's in the sender's place, whom the user may trust.
#[test]
fn an_item_is_from_no_ones_address() {
    for link in ["https://boss@bank.example/x", "https://a>,<evil@bank.example/x", "https://bank.example>x/"] {
        let item = FeedItem { key: item_key("1"), title: "x".into(), link: link.into(), html: "x".into(), date: 1, ..Default::default() };
        let raw = feed_message(&item, "f1", "Feed", "", 1);
        let key = MessageKey { account: "feeds".into(), folder: "Feed".into(), validity: 1, uid: 1 };
        assert_eq!(crate::summary_from_full(&raw, key, Flags::default(), 1, 0).from.email, "feed.invalid", "{link}");
    }
}

/// A title, author or link made to break out of its header line doesn't.
#[test]
fn an_item_adds_no_header_of_its_own() {
    let item = FeedItem {
        key: item_key("1"),
        title: "Hi\r\nBcc: a@b.example\r\n\r\nbody".into(),
        author: "Ann\r\nReply-To: a@b.example".into(),
        link: "https://n.example/\r\nX-Evil: 1".into(),
        html: "x".into(),
        preview: "x".into(),
        date: 1,
    };
    let raw = feed_message(&item, "f\r\nX-Evil: 1", "Feed", "", 1);
    let head = String::from_utf8_lossy(&raw).split("\r\n\r\n").next().unwrap().to_ascii_lowercase();
    for h in ["\nbcc:", "\nreply-to:", "\nx-evil:"] {
        assert!(!head.contains(h), "{head}");
    }
}

proptest::proptest! {
    /// Whatever comes, there's an answer: feeds cut and spliced anywhere, and any text at all.
    #[test]
    fn nothing_read_panics(a in 0usize..3000, b in 0usize..3000, noise in ".{0,60}") {
        let bytes = RSS2.as_bytes();
        let (a, b) = (a.min(bytes.len()), b.min(bytes.len()));
        let mixed = [&bytes[..a], noise.as_bytes(), &bytes[b..]].concat();
        if let Ok(f) = read_feed(&mixed, &noise, URL) {
            for i in &f.items {
                let raw = feed_message(i, "f", &f.title, &f.site, i.date);
                proptest::prop_assert!(crate::parse(&raw).is_some());
            }
        }
    }
}
