//! A feed's links made whole: those written relative to the page or feed they're in.

use mailcraft_model::pim::MAX_CALENDAR_LINK as MAX_LINK;

/// The `scheme:` an address starts with, if it has one.
fn scheme(s: &str) -> Option<&str> {
    let (name, _) = s.split_once(':')?;
    (name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))).then_some(name)
}

/// `href` as it leads from the page at `base` (RFC 3986 5.2). One with a scheme of its own is as
/// it was; so is any when `base` isn't a web address.
pub(super) fn resolve(base: &str, href: &str) -> String {
    let href = href.trim();
    let Some((web, rest)) = base.split_once("://").filter(|(s, _)| s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http")) else {
        return href.to_string();
    };
    if href.is_empty() || href.starts_with('#') || scheme(href).is_some() {
        return href.to_string();
    }
    if href.starts_with("//") {
        return format!("{web}:{href}");
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (host, page) = rest.split_at(end);
    let page = page.split('#').next().unwrap_or("");
    if href.starts_with('?') {
        let path = page.split('?').next().unwrap_or("");
        return format!("{web}://{host}{}{href}", if path.is_empty() { "/" } else { path });
    }
    let (path, tail) = href.split_at(href.find(['?', '#']).unwrap_or(href.len()));
    let folder = page.split('?').next().unwrap_or("").rsplit_once('/').map_or("", |(d, _)| d);
    let whole = if path.starts_with('/') { path.to_string() } else { format!("{folder}/{path}") };
    let mut parts: Vec<&str> = Vec::new();
    for part in whole.split('/').skip(1) {
        match part {
            "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    let slash = if whole.ends_with("/.") || whole.ends_with("/..") { "/" } else { "" };
    format!("{web}://{host}/{}{slash}{tail}", parts.join("/"))
}

/// A link to a page on the web, whole: `None` for anything else (`javascript:`, a file), and for
/// one too long or with a space or control in it. What isn't ASCII in it is percent-encoded, as
/// browsers send it (RFC 3987 3.1), so a header can hold it; the site's own name stays as it is.
pub(super) fn web(base: &str, href: &str) -> Option<String> {
    let link = resolve(base, href);
    let page = link.split_once("://").map_or(link.len(), |(s, r)| s.len() + 3 + r.find(['/', '?', '#']).unwrap_or(r.len()));
    let (site, page) = link.split_at(page);
    if page.contains(|c: char| c.is_whitespace() || c.is_control()) || page.len() > MAX_LINK {
        return None;
    }
    let link = format!("{site}{}", ascii(page));
    let ok = link.split_once("://").is_some_and(|(s, _)| s.eq_ignore_ascii_case("https") || s.eq_ignore_ascii_case("http"))
        && link.len() <= MAX_LINK
        && !link.contains(|c: char| c.is_whitespace() || c.is_control())
        // (A `%` is in no site's name but an address's in brackets.)
        && (!site.contains('%') || site.split_once("://").is_some_and(|(_, host)| host.starts_with('[')))
        && !mailcraft_model::feed::host_of(&link).is_empty();
    ok.then_some(link)
}

/// `s` with each byte that isn't ASCII percent-encoded.
pub(super) fn ascii(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        if c.is_ascii() {
            out.push(c);
        } else {
            c.encode_utf8(&mut [0; 4]).bytes().for_each(|b| out.push_str(&format!("%{b:02X}")));
        }
    }
    out
}

/// An item's HTML with its relative links and pictures made whole, for they're read away from
/// the page they're under.
///
/// Each grows by `base`, taken from `room`, what the whole feed may still grow by: 10 MB of short
/// links under a long address became 65. Past it they stay as they are, and lead nowhere.
pub(super) fn absolute(html: &str, base: &str, room: &mut usize) -> String {
    let mut out = String::with_capacity(html.len());
    // What's written so far, and where to look for the next tag.
    let (mut done, mut at) = (0, 0);
    while let Some(lt) = html.get(at..).and_then(|r| r.find('<')).map(|i| at + i) {
        let Some(end) = crate::html::tag_end(html.as_bytes(), lt + 1) else { break };
        at = end + 1;
        let tag = html.get(lt..end).unwrap_or("");
        for a in crate::html::attributes(tag).1 {
            if !matches!(a.name.as_str(), "href" | "src" | "background") {
                continue;
            }
            let value = tag.get(a.value.clone()).unwrap_or("");
            let written = value.trim();
            if written.is_empty() || written.starts_with('#') || scheme(written).is_some() || *room < base.len() {
                continue;
            }
            let whole = crate::html::escaped(&resolve(base, &crate::html::decode_refs(written, crate::html::Refs::Value)));
            *room = room.saturating_sub(whole.len().saturating_sub(written.len()));
            out.push_str(html.get(done..lt + a.name_end).unwrap_or(""));
            out.push_str("=\"");
            out.push_str(&whole);
            out.push('"');
            done = lt + a.span.end;
        }
    }
    out.push_str(html.get(done..).unwrap_or(""));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_leads_from_the_page_it_is_on() {
        for (base, href, whole) in [
            ("https://news.example/a/b?c#d", "e", "https://news.example/a/e"),
            ("https://news.example/a/b", "/e", "https://news.example/e"),
            ("https://news.example/a/b", "../e/./f?g=../h", "https://news.example/e/f?g=../h"),
            ("https://news.example/a/b", "../../../e", "https://news.example/e"),
            ("https://news.example/a/b/", "..", "https://news.example/a/"),
            ("https://news.example", "e", "https://news.example/e"),
            ("http://news.example/a", "//cdn.example/x", "http://cdn.example/x"),
            ("https://news.example/a?b", "?c", "https://news.example/a?c"),
            ("https://news.example/a", "#top", "#top"),
            ("https://news.example/a", "mailto:a@news.example", "mailto:a@news.example"),
            ("news", "e", "e"),
        ] {
            assert_eq!(resolve(base, href), whole, "{href} from {base}");
        }
    }

    #[test]
    fn only_a_page_on_the_web_is_a_link() {
        assert_eq!(web("https://news.example/feed", "a").as_deref(), Some("https://news.example/a"));
        assert_eq!(web("https://bücher.example/feed", "ä?ß=1").as_deref(), Some("https://bücher.example/%C3%A4?%C3%9F=1"));
        for href in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "https://",
            "https://news.example/a b",
            "https://boss@bank.example/x",
            // Found by fuzzing: no address, though it has the start of one and one in it.
            "https:)ttps://bank.example",
            // Read back, it would be a page of the bank's.
            "https://bank.example%2F[x/",
            &format!("/{}", "a".repeat(3000)),
        ] {
            assert_eq!(web("https://news.example/feed", href), None, "{href}");
        }
    }

    #[test]
    fn links_made_whole_stay_within_the_feeds_room() {
        let (base, mut room) = (format!("https://news.example/{}/", "a".repeat(1900)), 100_000);
        let many = "<a href=b>".repeat(100_000);
        assert!(absolute(&many, &base, &mut room).len() < many.len() + 110_000);
        assert!(absolute(&many, &base, &mut room).len() < many.len() + 3000, "and the next item has what's left");
    }

    #[test]
    fn an_items_html_has_its_links_made_whole() {
        assert_eq!(
            absolute(
                "<p>1 < 2 <a class=x href=b?c=1&amp;d=2>é</a><img alt='a > b' src='/p.png'/><img src=\"https://x.example/y\"><a href=\"#n\">n</a>",
                "https://news.example/a/",
                &mut 1000
            ),
            "<p>1 < 2 <a class=x href=\"https://news.example/a/b?c=1&amp;d=2\">é</a><img alt='a > b' src=\"https://news.example/p.png\"/><img src=\"https://x.example/y\"><a href=\"#n\">n</a>"
        );
    }
}
