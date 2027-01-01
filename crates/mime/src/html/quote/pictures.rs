//! A quoted original's pictures, by the `cid:` each goes out under. An address is changed in the
//! attribute it's the value of, one tag at a time: replaced as text, one a sender wrote with part
//! of a tag in it (`url(x<b/title=y)`) took that from where it stood, and the rest was a tag.

use super::*;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Whether `c` stands for itself in a `cid:` wherever one is written: in a value with quotes or
/// without, and in a style's `url()`. (A space in a sender's ended a value without quotes, and
/// what followed it was an attribute of the tag.)
fn plain_in_cid(c: char) -> bool {
    c.is_ascii_graphic() && !matches!(c, '"' | '\'' | '`' | '<' | '>' | '(' | ')' | '&' | '%' | '\\')
}

/// Whether a picture can go under the `Content-ID` its sender gave it.
pub(crate) fn plain_cid(cid: &str) -> bool {
    !cid.is_empty() && cid.len() <= 200 && cid.chars().all(plain_in_cid)
}

/// What each picture's address becomes.
struct Given<'a> {
    by_address: HashMap<Cow<'a, str>, String>,
    trackers: HashSet<&'a str>,
}

/// A `cid:` address as the picture it names is found by it ([`picture_attachment`]), however it's
/// written (`CID:`, `%20`); `None` for another.
fn cid_named(address: &str) -> Option<String> {
    cid_of(address).map(|(_, id)| format!("cid:{}", id.to_ascii_lowercase()))
}

impl<'a> Given<'a> {
    /// (Of two given for one address, the first; one written as it is before one named so.)
    fn new(given: &'a [(String, String)], trackers: &'a [String]) -> Given<'a> {
        let mut by_address: HashMap<Cow<str>, String> = HashMap::new();
        let given = || given.iter().map(|(src, cid)| (src.trim(), cid)).filter(|(src, _)| !src.is_empty());
        let written = |cid: &str| format!("cid:{}", cid.chars().filter(|c| plain_in_cid(*c)).collect::<String>());
        for (src, cid) in given() {
            by_address.entry(src.into()).or_insert_with(|| written(cid));
        }
        for (named, cid) in given().filter_map(|(src, cid)| Some((cid_named(src)?, cid))) {
            by_address.entry(named.into()).or_insert_with(|| written(cid));
        }
        Given { by_address, trackers: trackers.iter().map(|t| t.trim()).collect() }
    }

    fn of(&self, address: &str) -> Option<&str> {
        let address = address.trim();
        let found = self.by_address.get(address).or_else(|| self.by_address.get(cid_named(address)?.as_str()));
        found.map(String::as_str)
    }

    /// An attribute's value (`src`, `background`) as it's to be written, when it's another.
    fn value(&self, written: &str) -> Option<&str> {
        self.of(&decode_refs(written.trim(), Refs::Value)).or_else(|| self.of(written))
    }

    fn tracks(&self, src: &str) -> bool {
        self.trackers.contains(src.trim()) || self.trackers.contains(decode_refs(src.trim(), Refs::Value).trim())
    }

    /// A style with each `url()` given another in it, when there's one.
    fn style(&self, css: &str) -> Option<String> {
        let mut out = String::new();
        let mut last = 0;
        let mut from = 0;
        while let Some(at) = crate::css::url_in(css, from) {
            from = at.end;
            if let Some(own) = css.get(at.clone()).and_then(|a| self.of(a)) {
                out.push_str(css.get(last..at.start).unwrap_or(""));
                out.push_str(own);
                last = at.end;
            }
        }
        (last > 0).then(|| out + css.get(last..).unwrap_or(""))
    }
}

/// `html` (cleaned: nothing in it runs) with each picture `given` another address by that one,
/// shown or behind a box, and without those `trackers` names.
pub(super) fn by_cid(html: &str, given: &[(String, String)], trackers: &[String]) -> String {
    if given.is_empty() && trackers.is_empty() {
        return html.to_string();
    }
    let given = Given::new(given, trackers);
    let mut out = String::with_capacity(html.len());
    let mut last = 0;
    deep::tags(html, |name, end, at| {
        let tag = html.get(at.clone()).unwrap_or("");
        if end || !tag.contains('=') {
            return true;
        }
        let (_, attrs) = attributes(tag);
        // (The first of a name is the one a browser takes.)
        let first = |name: &str| attrs.iter().find(|a| a.name == name);
        let value = |a: &Attribute| tag.get(a.value.clone()).unwrap_or("");
        let src = first("src").filter(|_| name == "img");
        if src.is_some_and(|a| given.tracks(value(a))) {
            out.push_str(html.get(last..at.start).unwrap_or(""));
            last = at.end;
            return true;
        }
        let mut changed: Vec<(std::ops::Range<usize>, Cow<str>)> = Vec::new();
        for a in [src, first("background")].into_iter().flatten() {
            changed.extend(given.value(value(a)).map(|own| (a.value.clone(), own.into())));
        }
        if let Some(a) = first("style")
            && let Some(css) = given.style(&decode_refs(value(a), Refs::Value))
        {
            // (Written again with its own quotes as references, in quotes when it had none.)
            let css = css.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
            let css = match tag.as_bytes().get(a.value.start.wrapping_sub(1)).filter(|_| a.quoted) {
                Some(b'\'') => css.replace('\'', "&#39;"),
                Some(_) => css.replace('"', "&quot;"),
                None => format!("\"{}\"", css.replace('"', "&quot;")),
            };
            changed.push((a.value.clone(), css.into()));
        }
        changed.sort_by_key(|(at, _)| at.start);
        for (value, own) in changed {
            out.push_str(html.get(last..at.start + value.start).unwrap_or(""));
            out.push_str(&own);
            last = at.start + value.end;
        }
        true
    });
    out.push_str(html.get(last..).unwrap_or(""));
    out
}
