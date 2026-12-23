//! The feeds a web page says its site has (`<link rel="alternate" type="application/rss+xml">`),
//! for an address that turned out to be a page's.

use mailcraft_model::feed::FoundFeed;

use super::links;
use super::text::{Kind, title};
use crate::html::{Refs, attributes, decode_refs, tag_end};

/// How much of a page is looked through, and the tags of it.
const MAX_PAGE: usize = 2 << 20;
const MAX_TAGS: usize = 50_000;
/// Feeds a page is taken to have, at most.
const MAX_FOUND: usize = 30;
/// The longest name read.
const MAX_NAME: usize = 4 << 10;

/// What a link's `type` says is a feed. JSON of no kind in particular is one only by its
/// address: a site's own interface (WordPress's) is linked to the same way.
fn is_feed(kind: &str, href: &str) -> bool {
    let kind = kind.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    match kind.as_str() {
        "application/rss+xml" | "application/atom+xml" | "application/feed+json" => true,
        "application/json" => href.split(['?', '#']).next().unwrap_or("").to_ascii_lowercase().ends_with("feed.json"),
        _ => false,
    }
}

/// Whether `text`, no XML with a root that's known, is a web page all the same: said to be one,
/// or starting as one does (with no `<html>`, which HTML lets a page leave out).
pub(super) fn is_page(text: &str, content_type: &str) -> bool {
    let kind = content_type.split(';').next().unwrap_or("").trim();
    let start = text.trim_start().trim_start_matches('\u{feff}');
    let begins = |t: &str| start.get(..t.len()).is_some_and(|s| s.eq_ignore_ascii_case(t));
    ["text/html", "application/xhtml+xml"].iter().any(|k| kind.eq_ignore_ascii_case(k))
        || ["<!doctype html", "<html", "<head", "<meta", "<title", "<body", "<link", "<!--"].into_iter().any(begins)
}

/// The feeds the page `text`, from `url`, links to, in its order: each once, with the name the
/// page gives it.
pub(super) fn feeds_on(text: &str, url: &str) -> Vec<FoundFeed> {
    let text = crate::capped(text, MAX_PAGE);
    let (mut out, mut at, mut base) = (Vec::<FoundFeed>::new(), 0, url.to_string());
    let mut based = false;
    for _ in 0..MAX_TAGS {
        let Some(lt) = text.get(at..).and_then(|r| r.find('<')).map(|i| at + i) else { break };
        let rest = text.get(lt..).unwrap_or("");
        if rest.starts_with("<!--") {
            // What's in a comment isn't on the page.
            let Some(end) = rest.find("-->") else { break };
            at = lt + end + 3;
            continue;
        }
        let Some(end) = tag_end(text.as_bytes(), lt + 1) else { break };
        at = end + 1;
        let tag = text.get(lt..end).unwrap_or("");
        let (name_end, attrs) = attributes(tag);
        let name = tag.get(1..name_end).unwrap_or("").to_ascii_lowercase();
        let attr = |n: &str| {
            let value = attrs.iter().find(|a| a.name == n).and_then(|a| tag.get(a.value.clone())).unwrap_or("");
            decode_refs(crate::capped(value, MAX_NAME), Refs::Value).trim().to_string()
        };
        match name.as_str() {
            // Not the page's words: a script writes tags as text.
            "script" | "style" | "template" | "noscript" | "textarea" => {
                let close = format!("</{name}");
                let Some(end) = find_ci(text.get(at..).unwrap_or(""), &close) else { break };
                at += end;
            }
            // The first alone counts, as in a browser.
            "base" if !based && !attr("href").is_empty() => {
                based = true;
                base = links::web(url, &attr("href")).unwrap_or(base);
            }
            "link" if attr("rel").split_whitespace().any(|r| r.eq_ignore_ascii_case("alternate")) => {
                let href = attr("href");
                if !is_feed(&attr("type"), &href) {
                    continue;
                }
                if let Some(url) = links::web(&base, &href)
                    && !out.iter().any(|f| f.url == url)
                {
                    out.push(FoundFeed { url, title: title(&attr("title"), Kind::Plain) });
                }
                if out.len() >= MAX_FOUND {
                    break;
                }
            }
            _ => {}
        }
    }
    out
}

/// Where ASCII `what` (lower-case) first is in `s`, in any case.
fn find_ci(s: &str, what: &str) -> Option<usize> {
    s.as_bytes().windows(what.len()).position(|w| w.eq_ignore_ascii_case(what.as_bytes()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(page: &str) -> Vec<(String, String)> {
        feeds_on(page, "https://news.example/blog/post?x=1").into_iter().map(|f| (f.url, f.title)).collect()
    }

    #[test]
    fn a_pages_feeds_are_found_where_it_says() {
        let page = r#"<!doctype html><head><title>Harbour</title>
            <!-- <link rel=alternate type="application/rss+xml" href="/old"> -->
            <script>var s = '<link rel="alternate" type="application/rss+xml" href="/script">'</script>
            <LINK REL="alternate home" TYPE="application/rss+xml; charset=utf-8" HREF="/feed" title="Harbour &amp; Sea">
            <link rel="alternate" type="application/atom+xml" href="comments.xml" title="Comments">
            <link rel="alternate" type="application/feed+json" href="//cdn.example/feed.json">
            <link rel="alternate" type="application/json" href="/wp-json/posts/1">
            <link rel="alternate" type="application/json" href="/v1/feed.json?a">
            <link rel="alternate" type="application/rss+xml" href="/feed">
            <link rel="alternate" hreflang="de" href="/de">
            <link rel="stylesheet" type="text/css" href="/x.css">
            <link rel="alternate" type="application/rss+xml" href="javascript:alert(1)">"#;
        assert_eq!(
            found(page),
            [
                ("https://news.example/feed", "Harbour & Sea"),
                ("https://news.example/blog/comments.xml", "Comments"),
                ("https://cdn.example/feed.json", ""),
                ("https://news.example/v1/feed.json?a", ""),
            ]
            .map(|(u, t)| (u.to_string(), t.to_string()))
        );
    }

    #[test]
    fn a_pages_base_is_what_its_links_are_under() {
        let page = r#"<base target=_top><base href="/a/"><base href="/b/"><link rel=alternate type=application/rss+xml href=feed>"#;
        assert_eq!(found(page), [("https://news.example/a/feed".to_string(), String::new())]);
    }

    #[test]
    fn a_hostile_page_is_read_in_a_moment() {
        let start = std::time::Instant::now();
        let link = |i: usize| format!("<link rel=alternate type=application/rss+xml href=/{i}>");
        assert_eq!(found(&(0..5000).map(link).collect::<String>()).len(), MAX_FOUND);
        for page in ["<".repeat(3 << 20), "<script>".repeat(1 << 18), "<!--".repeat(1 << 19), "<a b=\"".repeat(1 << 19), "é<".repeat(1 << 20)] {
            assert!(found(&page).is_empty());
        }
        assert!(start.elapsed().as_secs() < 20, "{:?}", start.elapsed());
    }
}
