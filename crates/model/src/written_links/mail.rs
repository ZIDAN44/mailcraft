//! A mail address written out in a text. Part of one is never taken for the whole
//! (`brien@example.org` in `o'brien@example.org`): the message would go to someone else.

use super::{CLOSING, WrittenLink, path_len, steps, without_next_words};

/// The longest name before the `@`, and server after it (RFC 5321, 4.5.3.1), in bytes.
const NAME_MAX: usize = 64;
const SERVER_MAX: usize = 255;

/// Addresses that read as a mail address's, and aren't: a call, a chat, a part of a message.
const OTHERS: &[&str] = &["sip", "sips", "xmpp", "cid", "mid", "acct"];

/// The mail address around the `@` at `at`, none of it before `floor`. Written as a link
/// (`mailto:leave@lists.example?subject=leave`), it's all of that.
pub(super) fn around(text: &str, floor: usize, at: usize) -> Option<WrittenLink> {
    let before = text.get(floor..at)?;
    let start = floor + name_start(before);
    let name = text.get(start..at).filter(|n| !n.is_empty() && n.len() <= NAME_MAX && !n.ends_with('.'))?;
    let ahead = text.get(..start)?;
    // `a@b@c`, and who signs in to a server (`ssh://git@example.org`).
    if ahead.ends_with('@') || ahead.ends_with("//") {
        return None;
    }
    let scheme = ahead.strip_suffix(':').map_or("", |a| a.get(a.trim_end_matches(|c: char| c.is_ascii_alphabetic()).len()..).unwrap_or(""));
    if OTHERS.iter().any(|o| scheme.eq_ignore_ascii_case(o)) {
        return None;
    }
    let rest = text.get(at + 1..)?;
    let server = server(rest)?;
    let end = at + 1 + server.len();
    if scheme.eq_ignore_ascii_case("mailto") && start > floor + scheme.len() {
        let fields = rest.get(server.len()..).filter(|r| r.starts_with('?')).map_or(0, path_len);
        let from = start - scheme.len() - 1;
        let written = text.get(from..end + fields)?.trim_end_matches(CLOSING);
        return Some(WrittenLink { at: from..from + written.len(), url: written.to_string() });
    }
    // Read by MailCraft's own `mailto` alone: only what it would take for something else is
    // encoded, so that the link's note reads as the address.
    let mut url = String::from("mailto:");
    for c in name.chars() {
        match c {
            '%' => url.push_str("%25"),
            '#' => url.push_str("%23"),
            '&' => url.push_str("%26"),
            '=' => url.push_str("%3D"),
            c => url.push(c),
        }
    }
    url.push('@');
    url.push_str(server);
    Some(WrittenLink { at: start..end, url })
}

/// Where the name at the end of `before` starts.
fn name_start(before: &str) -> usize {
    let mut start = before.len();
    let (mut ascii_letters, mut dot) = (false, false);
    for (i, c) in before.char_indices().rev() {
        steps(1);
        let part = match c {
            // Two are an ellipsis before it (`so...zoe@example.org`).
            '.' => !dot,
            'a'..='z' | 'A'..='Z' => {
                ascii_letters = true;
                true
            }
            '0'..='9' | '!' | '#' | '$' | '%' | '&' | '\'' | '+' | '-' | '=' | '_' | '~' => true,
            // Latin letters with accents, whole or as a letter and its accent.
            'ª' | 'µ' | 'º' | '\u{c0}'..='\u{24f}' | '\u{300}'..='\u{36f}' | '\u{1e00}'..='\u{1eff}' => true,
            // Another script's, in a name all its own (`почта@`, `用户@`): before Latin letters,
            // it's the sentence, written with no space (`联系zoe@example.org`).
            c => !c.is_ascii() && (c.is_alphanumeric() || is_mark(c)) && !ascii_letters,
        };
        if !part || before.len() - i > 2 * NAME_MAX {
            break;
        }
        dot = c == '.';
        start = i;
    }
    // A quote, a dash or a sign before it isn't its own.
    let name = before.get(start..).unwrap_or("");
    before.len() - name.trim_start_matches(|c: char| c.is_ascii_punctuation() && c != '_').len()
}

/// A mark that goes with the letter before it, in the scripts that write vowels so.
fn is_mark(c: char) -> bool {
    matches!(c, '\u{591}'..='\u{5c7}' | '\u{64b}'..='\u{65f}' | '\u{900}'..='\u{e7f}')
}

/// The server's name at the start of `rest`: two parts or more, the last one letters first (not
/// `react@18.2.0`).
fn server(rest: &str) -> Option<&str> {
    let len = rest.find(|c: char| !(c.is_alphanumeric() || c == '-' || c == '.' || is_mark(c))).unwrap_or(rest.len());
    steps(len);
    let all = rest.get(..len)?;
    // Something of an address goes on (`a@b.example@c`, `a@b.example_c`).
    if rest.get(len..).is_some_and(|r| r.starts_with(['@', '_'])) {
        return None;
    }
    let all = all.trim_end_matches(['.', '-']);
    let name = all.get(..without_next_words(all))?.trim_end_matches(['.', '-']);
    let (_, ending) = name.rsplit_once('.')?;
    let parts = name.split('.').all(|p| !p.is_empty() && !p.starts_with('-') && !p.ends_with('-'));
    (parts && name.len() <= SERVER_MAX && ending.starts_with(char::is_alphabetic) && ending.chars().nth(1).is_some()).then_some(name)
}

#[cfg(test)]
mod tests {
    use super::super::tests::found;

    /// `text` has the one address `written`, and a message started from it is to `written`.
    fn one(text: &str, written: &str) {
        let all = found(text);
        assert_eq!(all.iter().map(|(w, _)| *w).collect::<Vec<_>>(), [written], "{text:?}");
        assert_eq!(crate::mailto::parse(&all[0].1).map(|m| m.to).as_deref(), Some(written), "{text:?}");
    }

    #[test]
    fn mail_addresses_written_out_are_found_whole() {
        one("Ask zoe@studio.example.", "zoe@studio.example");
        one("Zoe <zoe.park+work@mail.studio.example>, then", "zoe.park+work@mail.studio.example");
        one("(zoe_p@studio.example)", "zoe_p@studio.example");
        one("'zoe@studio.example'", "zoe@studio.example");
        one("*zoe@studio.example*", "zoe@studio.example");
        one("E-mail:zoe@studio.example", "zoe@studio.example");
        one("so...zoe@studio.example...", "zoe@studio.example");
        one("me@www.studio.example", "me@www.studio.example");
        one("www.zoe@studio.example", "www.zoe@studio.example");
        // Never a part of one.
        one("o'brien@studio.example", "o'brien@studio.example");
        one("Mike&family@studio.example", "Mike&family@studio.example");
        one("a%b#c=d@studio.example", "a%b#c=d@studio.example");
        one("jürgen@bücher.example", "jürgen@bücher.example");
        one("ju\u{308}rgen@studio.example", "ju\u{308}rgen@studio.example");
        one("почта@пример.рф", "почта@пример.рф");
        // Written with no space around it.
        one("请联系zoe@studio.example。", "zoe@studio.example");
        one("zoe@studio.exampleまで", "zoe@studio.example");
        assert_eq!(found("a@x.example,b@x.example;c@x.example/d@x.example").len(), 4);
    }

    #[test]
    fn a_mailto_link_written_out_keeps_its_fields() {
        let link = "mailto:leave@lists.example?subject=leave%20now";
        assert_eq!(found(&format!("To leave: <{link}>.")), [(link, link.to_string())]);
        assert_eq!(found("MAILTO:zoe@studio.example, or"), [("MAILTO:zoe@studio.example", "MAILTO:zoe@studio.example".to_string())]);
    }

    #[test]
    fn what_is_no_mail_address_is_left_alone() {
        for text in [
            "@",
            "@zoe",
            "zoe@",
            "zoe@studio",
            "zoe@.example",
            "zoe@studio..example",
            "zoe.@studio.example",
            "zoe @studio.example",
            "react@18.2.0",
            "react@18.2.0-beta",
            "a@b.example@c.example",
            "ssh://git@studio.example/a",
            "sip:zoe@studio.example",
            "cid:image001.png@01DB.example",
            "zoe@127.0.0.1",
        ] {
            assert!(found(text).is_empty(), "{text:?}: {:?}", found(text));
        }
        // Longer than any server takes: not its end either.
        assert!(found(&format!("{}@studio.example", "a".repeat(65))).is_empty());
        // An `@` in a web address is the web address's.
        assert_eq!(found("https://social.example/@zoe@studio.example").len(), 1);
    }
}
