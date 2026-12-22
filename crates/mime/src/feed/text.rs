//! A feed's texts as they're shown: a title on one line, an item's text as HTML, an author's name.

use super::links;
use crate::html::{escaped, html_to_words};

/// The longest title kept, in characters, and the longest name.
const TITLE_CHARS: usize = 300;
const NAME_CHARS: usize = 100;

/// How an element's text is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    /// As it is.
    Plain,
    /// HTML as text (escaped, or in `CDATA`), or its elements left unescaped.
    Html,
    /// XHTML: the elements themselves, and their text.
    Markup,
}

/// How a text whose element says `type` is written; `usual` when it doesn't.
pub(super) fn kind_of(given: Option<&str>, usual: Kind) -> Kind {
    match given.map(|t| t.trim().to_ascii_lowercase()).as_deref() {
        Some("html" | "text/html") => Kind::Html,
        Some("xhtml" | "application/xhtml+xml") => Kind::Markup,
        Some("text" | "text/plain") => Kind::Plain,
        _ => usual,
    }
}

fn one_line(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether a title is written in HTML: an inline element's tag in it, not any `<` (`Vec<T>` is a
/// title too).
fn marked(s: &str) -> bool {
    const INLINE: [&str; 18] =
        ["a", "abbr", "b", "br", "cite", "code", "del", "em", "font", "i", "img", "p", "q", "small", "span", "strong", "sub", "sup"];
    s.match_indices('<').any(|(i, _)| {
        let rest = s.get(i + 1..).unwrap_or("");
        let name = rest.trim_start_matches('/').split(|c: char| !c.is_ascii_alphanumeric()).next().unwrap_or("");
        rest.contains('>') && INLINE.iter().any(|t| t.eq_ignore_ascii_case(name))
    })
}

/// Whether it has a character reference (`&amp;`) in it.
fn referring(s: &str) -> bool {
    s.split('&').skip(1).any(|r| r.split_once(';').is_some_and(|(n, _)| !n.is_empty() && n.len() <= 10 && !n.contains(char::is_whitespace)))
}

/// A title on one line. RSS doesn't say whether one is HTML: it's read as HTML where it is.
pub(super) fn title(text: &str, kind: Kind) -> String {
    let words = match kind {
        Kind::Plain => text.to_string(),
        Kind::Html if marked(text) => html_to_words(text),
        Kind::Html if referring(text) => html_to_words(&text.replace('<', "&lt;")),
        Kind::Html => text.to_string(),
        Kind::Markup => html_to_words(text),
    };
    one_line(&words).chars().take(TITLE_CHARS).collect()
}

/// An item's text as HTML; its links made whole when it says what they're under (`base`), as far
/// as there's `room` ([`links::absolute`]).
pub(super) fn html(text: &str, kind: Kind, base: Option<&str>, room: &mut usize) -> String {
    match (kind, base) {
        (Kind::Plain, _) => escaped(text).replace("\r\n", "\n").replace('\n', "<br>\n"),
        (_, Some(base)) => links::absolute(text, base, room),
        (_, None) => text.to_string(),
    }
}

/// An author's name. RSS gives an address with the name after it (`a@news.example (Ann)`); an
/// address alone is nobody's name, and isn't shown as one to write to.
pub(super) fn author(text: &str) -> String {
    let text = one_line(text);
    let named = text.split_once('(').filter(|(before, _)| before.contains('@')).map(|(_, rest)| rest.trim_end_matches(')').trim().to_string());
    let name = named.unwrap_or_else(|| {
        let before = text.split('<').next().unwrap_or("").trim();
        if before.contains('@') { String::new() } else { before.to_string() }
    });
    name.chars().take(NAME_CHARS).collect()
}
