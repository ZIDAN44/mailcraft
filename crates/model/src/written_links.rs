//! Web and mail addresses written out in a message's text (`https://…`, `www.…`,
//! `zoe@example.org`), for the reading pane to make links of.

use std::ops::Range;

use crate::work::steps;

mod mail;

/// An address in a text: where it's written (bytes), and what it opens.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WrittenLink {
    pub at: Range<usize>,
    pub url: String,
}

/// The addresses written out in `text`, in order: web ones after `http://` or `https://`, or from
/// `www.` (opened as `http://`), and mail ones (`mailto:`). A sentence's closing punctuation isn't
/// part of one, nor a bracket it didn't open. Read in one pass, whatever the text: it's a
/// message's, looked through as it's drawn.
pub fn written_links(text: &str) -> Vec<WrittenLink> {
    let bytes = text.as_bytes();
    let starts = |at: usize, what: &str| bytes.get(at..at.saturating_add(what.len())).is_some_and(|b| b.eq_ignore_ascii_case(what.as_bytes()));
    let mut out = Vec::new();
    let mut at = 0;
    // Where a mail address may start from: after the link or the `@` before it.
    let mut floor = 0;
    while let Some(b) = bytes.get(at) {
        steps(1);
        if *b == b'@' {
            match mail::around(text, floor, at) {
                Some(link) => {
                    at = link.at.end;
                    out.push(link);
                }
                None => at += 1,
            }
            floor = at;
            continue;
        }
        let scheme = match b {
            b'h' | b'H' => ["https://", "http://"].into_iter().find(|s| starts(at, s)),
            b'w' | b'W' => Some("www.").filter(|s| starts(at, s) && www_starts_here(text, at)),
            _ => None,
        };
        let Some(scheme) = scheme else {
            at += 1;
            continue;
        };
        let host_at = at + scheme.len();
        let rest = text.get(host_at..).unwrap_or("");
        if !rest.starts_with(char::is_alphanumeric) {
            at = host_at;
            continue;
        }
        let www = scheme == "www.";
        let all = rest.find(|c| !in_host(c) || (www && c == '@')).unwrap_or(rest.len());
        steps(all);
        let host = without_next_words(rest.get(..all).unwrap_or(""));
        // `www.` alone is no address: a name and its ending follow (`www.example.com`). Before an
        // `@`, it's a mail address's.
        let named = rest.get(..host).is_some_and(|h| h.trim_end_matches(CLOSING).contains('.'));
        if www && (!named || rest.get(host..).is_some_and(|r| r.starts_with('@'))) {
            at = host_at + host;
            continue;
        }
        let path = rest.get(host..).filter(|p| p.starts_with(['/', '?', '#'])).map_or(0, path_len);
        let end = host_at + host + path;
        let written = text.get(at..end).unwrap_or("").trim_end_matches(CLOSING);
        out.push(WrittenLink { at: at..at + written.len(), url: if www { format!("http://{written}") } else { written.to_string() } });
        at = end;
        floor = end;
    }
    out
}

/// How much of a server's name is its own: words written straight after its ending, as Chinese,
/// Japanese and Thai write them (`example.comをご覧`), aren't. An ending is in one script.
fn without_next_words(host: &str) -> usize {
    steps(host.len());
    let ending = host.rfind('.').map_or(0, |dot| dot + 1);
    let last = host.get(ending..).unwrap_or("");
    let cut = if ending > 0 && last.starts_with(|c: char| c.is_ascii()) { last.find(|c: char| !c.is_ascii()) } else { None };
    cut.map_or(host.len(), |cut| ending + cut)
}

/// What closes a sentence, or opens a bracket after an address, at an address's end.
const CLOSING: &[char] = &['.', ',', ';', ':', '!', '?', '\'', '*', '(', '[', '…'];

/// Whether a `www.` at `at` starts an address: not the middle of a word, a path or a mail address.
fn www_starts_here(text: &str, at: usize) -> bool {
    !text.get(..at).and_then(|t| t.chars().next_back()).is_some_and(|c| c.is_alphanumeric() || matches!(c, '.' | '/' | '\\' | '-' | '_' | '@'))
}

/// A letter of a server's name, its port or who signs in to it.
fn in_host(c: char) -> bool {
    if c.is_ascii() { c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | ':' | '@' | '%') } else { !ends(c) }
}

/// How long what follows the server's name is: to a space, a quote or a bracket it didn't open.
fn path_len(path: &str) -> usize {
    let (mut round, mut square) = (0usize, 0usize);
    let end = path.find(|c| {
        let open = match c {
            '(' | ')' => &mut round,
            '[' | ']' => &mut square,
            _ => return ends(c),
        };
        if matches!(c, '(' | '[') {
            *open += 1;
            return false;
        }
        let unopened = *open == 0;
        *open = open.saturating_sub(1);
        unopened
    });
    let len = end.unwrap_or(path.len());
    steps(len);
    len
}

/// What no address goes past: spaces, quotes, the full-width punctuation Chinese and Japanese
/// write straight after one, and characters that aren't seen (one that turns the direction
/// could make an address read as another).
fn ends(c: char) -> bool {
    c.is_whitespace()
        || c.is_control()
        || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '`' | '\\' | '«' | '»')
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2018}'..='\u{201f}' | '\u{202a}'..='\u{202e}' | '\u{2039}' | '\u{203a}')
        || matches!(c, '\u{2060}'..='\u{206f}' | '\u{3000}'..='\u{3003}' | '\u{3008}'..='\u{3011}' | '\u{3014}'..='\u{301f}')
        || matches!(c, '\u{feff}' | '\u{fffc}' | '\u{ff01}' | '\u{ff08}' | '\u{ff09}' | '\u{ff0c}' | '\u{ff1a}' | '\u{ff1b}' | '\u{ff1f}')
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What's written and what it opens, for each address in `text`.
    pub(super) fn found(text: &str) -> Vec<(&str, String)> {
        written_links(text).into_iter().map(|w| (text.get(w.at).unwrap(), w.url)).collect()
    }

    /// `text` has the one address `written`, opened as it's written.
    fn one(text: &str, written: &str) {
        assert_eq!(found(text), [(written, written.to_string())], "{text:?}");
    }

    #[test]
    fn addresses_written_out_are_found_without_the_sentence_around_them() {
        one("See https://studio.example/plan.", "https://studio.example/plan");
        one("(at https://studio.example/plan)", "https://studio.example/plan");
        one("https://studio.example/Plan_(draft), then", "https://studio.example/Plan_(draft)");
        one("https://studio.example/?a[0]=1&b=2!", "https://studio.example/?a[0]=1&b=2");
        one("[https://studio.example/logo.png]Hello", "https://studio.example/logo.png");
        one("<https://studio.example/a>", "https://studio.example/a");
        one("'https://studio.example/it's'", "https://studio.example/it's");
        one("HTTPS://Studio.example:8443/x?", "HTTPS://Studio.example:8443/x");
        one("http://intranet/holidays", "http://intranet/holidays");
        one("https://a.example/?to=https://b.example/c", "https://a.example/?to=https://b.example/c");
        one("请看https://studio.example/a。谢谢", "https://studio.example/a");
        one("詳細はhttps://studio.exampleをご覧ください", "https://studio.example");
        one("„https://studio.example“", "https://studio.example");
        one("https://bücher.example/straße", "https://bücher.example/straße");
        // One that turns the direction ends it.
        one("https://studio.example/\u{202e}gpj.exe", "https://studio.example/");
        assert_eq!(found("https://a.example,https://b.example").len(), 2);
        assert_eq!(found("www.studio.example/plan."), [("www.studio.example/plan", "http://www.studio.example/plan".to_string())]);
    }

    #[test]
    fn what_is_no_web_address_is_left_alone() {
        for text in ["", "http", "https://", "http:// x", "https://.", "www.", "www. x.example", "www.studio", "www.studio.", "awww.that.cute"] {
            assert!(found(text).is_empty(), "{text:?}");
        }
        for text in ["ftp://files.example/a", "javascript:alert(1)", "file:///c:/x", "hxxps://bad.example"] {
            assert!(found(text).is_empty(), "{text:?}");
        }
    }

    /// The bytes looked through are counted, held in proportion to the text.
    #[test]
    fn a_text_made_to_be_slow_is_read_in_one_pass() {
        for piece in [
            "http://",
            "http:///",
            "http://a",
            "http://a/(",
            "www.a:",
            "www.a,",
            "www.",
            "https://a.example/)",
            "https://a.example/. ",
            "w",
            "(",
            "@",
            "a@",
            "a@a",
            "a@a.aa",
            "a@a.aa,",
            "mailto:a@a.aa?",
            "www.a@",
            "é",
            "字@",
            "a@字.字",
        ] {
            let text = piece.repeat(50_000);
            let all = crate::work::linear(text.len(), || written_links(&text));
            assert!(all.iter().all(|w| text.get(w.at.clone()).is_some_and(|t| !t.is_empty())), "{piece:?}");
            assert!(all.windows(2).all(|w| w[0].at.end <= w[1].at.start), "{piece:?}");
        }
    }
}
