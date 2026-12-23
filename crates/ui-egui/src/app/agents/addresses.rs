//! The password a web address can carry (`https://name:password@server/`), covered wherever an
//! agent's question or the list of what agents asked shows the address: whoever stands by, or a
//! screenshot, would have it. What the command is given stays as it is.

use std::ops::Range;

use serde_json::Value;

use super::unsaid::COVERED;

/// The params that are a server or a web address, with or without its scheme.
const ADDRESSES: [&str; 11] = ["url", "dav", "caldav", "carddav", "jmap", "ews", "graph", "host", "imapHost", "popHost", "smtpHost"];
/// Those that may be a link, or a name or address of something else.
const LINKS: [&str; 4] = ["address", "calendar", "onlineMeeting", "room"];

/// Where the password in `address` is, if it carries one. One with no scheme counts if `bare`.
/// The server is read as it's connected to (`net`'s `Url::parse`), so what's covered is never
/// where it goes.
fn password(address: &str, bare: bool) -> Option<Range<usize>> {
    let scheme = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b));
    let after = match address.split_once("://") {
        Some((before, after)) if scheme(before.trim_start()) => after,
        // Whom a mail goes to, not a name and a password.
        _ if bare && !address.trim_start().get(..7).is_some_and(|s| s.eq_ignore_ascii_case("mailto:")) => address,
        _ => return None,
    };
    let rest = after.trim_start_matches('/');
    let start = address.len() - rest.len();
    let end = rest.find(['/', '\\', '?', '#']).unwrap_or(rest.len());
    let server = rest.get(..end)?;
    let colon = server.find(':')? + 1;
    let (host, port) = server.rsplit_once(':')?;
    // An IPv6 address may have no brackets; any other host has no colon.
    let one = !host.contains(':') || host.split('%').next().is_some_and(|h| h.parse::<std::net::Ipv6Addr>().is_ok());
    let to = match server.rfind('@') {
        Some(at) => at,
        // A server and its port: an `@` further on is in the path.
        None if server.starts_with('[') || one && (port.is_empty() || port.parse::<u16>().is_ok()) => return None,
        // No port, and an `@` after it: a password written with a `/` in it. Nothing connects to
        // that; what follows isn't shown as a server either.
        None if rest.contains('@') => rest.len(),
        None => return None,
    };
    (colon < to).then(|| start + colon..start + to)
}

/// `address` with the password it carries covered.
pub(super) fn shown(address: &str) -> String {
    covered(address, true)
}

fn covered(address: &str, bare: bool) -> String {
    let mut out = address.to_string();
    if let Some(at) = password(address, bare) {
        out.replace_range(at, COVERED);
    }
    out
}

/// Each address among `params`, however deep, with whether it may have no scheme.
fn each(name: &str, value: &mut Value, f: &mut impl FnMut(&mut String, bool)) {
    match value {
        Value::String(text) if ADDRESSES.contains(&name) => f(text, true),
        Value::String(text) if LINKS.contains(&name) => f(text, false),
        // A feed's link without its scheme, else its name, which can have an address in it.
        Value::String(text) if name == "feed" => {
            let bare = !text.trim().contains(char::is_whitespace);
            f(text, bare);
        }
        Value::Object(fields) => fields.iter_mut().for_each(|(name, value)| each(name, value, f)),
        Value::Array(items) => items.iter_mut().for_each(|value| each(name, value, f)),
        _ => {}
    }
}

/// `params` with the passwords in their addresses covered. Text the user is asked to send is
/// left as it is.
pub(super) fn params(params: &Value) -> Value {
    let mut out = params.clone();
    each("", &mut out, &mut |text, bare| *text = covered(text, bare));
    out
}

/// Why a command given `params` failed, with the passwords in their addresses covered: a refusal
/// can quote the address, or the start of it.
pub(super) fn why(error: &str, params: &Value) -> String {
    // Where each is, found before any is covered: two can begin alike.
    let mut found: Vec<Range<usize>> = Vec::new();
    each("", &mut params.clone(), &mut |text, bare| {
        let Some(at) = password(text, bare) else { return };
        let (Some(before), Some(secret)) = (text.get(..at.start), text.get(at)) else { return };
        for (start, before) in error.match_indices(before.trim_start()) {
            let start = start + before.len();
            let tail = error.get(start..).unwrap_or_default();
            let same: usize = tail.chars().zip(secret.chars()).take_while(|(a, b)| a == b).map(|(a, _)| a.len_utf8()).sum();
            if same > 0 {
                found.push(start..start + same);
            }
        }
    });
    found.sort_by_key(|at| at.start);
    let mut out = String::new();
    let mut done = 0;
    for at in found {
        if at.start >= done {
            out.push_str(error.get(done..at.start).unwrap_or_default());
            out.push_str(COVERED);
        }
        done = done.max(at.end);
    }
    out.push_str(error.get(done..).unwrap_or_default());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_password_in_an_address_is_covered() {
        for (address, says) in [
            ("https://zoe:hunter2@dav.example.org/cal", "https://zoe:•••@dav.example.org/cal"),
            ("webcal://zoe:hunter2@dav.example.org:8443", "webcal://zoe:•••@dav.example.org:8443"),
            ("https://:hunter2@dav.example.org", "https://:•••@dav.example.org"),
            ("zoe:hunter2@dav.example.org", "zoe:•••@dav.example.org"),
            ("https://zoe:hunt:er2@dav.example.org/a@b", "https://zoe:•••@dav.example.org/a@b"),
            ("https://zoe:hun@ter2@dav.example.org", "https://zoe:•••@dav.example.org"),
            // No server can be read from it, so none is shown.
            ("https://zoe:hunt/er2@dav.example.org", "https://zoe:•••"),
            ("https:///zoe:hunter2@dav.example.org", "https:///zoe:•••@dav.example.org"),
            ("zoe:hunter2@dav.example.org/?next=https://a.example", "zoe:•••@dav.example.org/?next=https://a.example"),
            ("https://zoe:hunt:44/x@dav.example.org", "https://zoe:•••"),
            ("https://zoe:hünter2@dav.example.org", "https://zoe:•••@dav.example.org"),
            // Where it goes is never covered with it.
            ("https://bank.example:x@evil.example/", "https://bank.example:•••@evil.example/"),
        ] {
            assert_eq!(shown(address), says);
        }
        for plain in [
            "",
            "https://dav.example.org:8443/zoe@example.org/",
            "https://zoe@dav.example.org:8443/a@b",
            // A port as it's read, however it's written.
            "https://evil.example:+443/x@bank.example",
            "https://evil.example:/x@bank.example",
            "https://2001:db8::1:443/x@bank.example",
            "https://::1:8443/x@bank.example",
            "https://[2001:db8::1]:443/x@bank.example",
            "mailto:boss@a.example,evil@b.example",
            "MAILTO:zoe@example.org?body=a:b@c",
            "https://zoe:@dav.example.org",
            "https://[2001:db8::1]:8443/zoe@example.org",
            "dav.example.org",
            "zoe@example.org",
        ] {
            assert_eq!(shown(plain), plain);
        }
        assert_eq!(covered("Zoe: zoe@example.org", false), "Zoe: zoe@example.org");
    }

    /// A refusal quotes the address whole, or cut short inside the password.
    #[test]
    fn a_refusal_shows_none_of_it() {
        let given = serde_json::json!({"url": " https://zoe:hunter2@dav.example.org/cal", "others": [{"host": "ana:s3cret@own.example"}]});
        for (error, says) in [
            ("not a link: https://zoe:hunter2@dav.example.org/cal", "not a link: https://zoe:•••@dav.example.org/cal"),
            ("not a link: https://zoe:hunt", "not a link: https://zoe:•••"),
            ("no server https://ana:s3cret@own.example, ana:s3c", "no server https://ana:•••@own.example, ana:•••"),
            ("not a link: https://zoe:", "not a link: https://zoe:"),
            ("no answer", "no answer"),
        ] {
            assert_eq!(why(error, &given), says);
        }
        // Two that begin alike, whichever is refused.
        let given = serde_json::json!({"caldav": "https://zoe:hunter2@a.example", "carddav": "https://zoe:hunger9@b.example/x y"});
        assert_eq!(why("not a link: https://zoe:hunger9@b.example/x y", &given), "not a link: https://zoe:•••@b.example/x y");
        assert_eq!(why("not a link: https://zoe:hunter2@a.example", &given), "not a link: https://zoe:•••@a.example");
        // A meeting's link given alone, and a feed's without its scheme; a feed's name stays.
        let given = serde_json::json!({"onlineMeeting": "https://zoe:hunter2@a.example/x", "feed": "ana:s3cret@own.example/x"});
        assert_eq!(params(&given), serde_json::json!({"onlineMeeting": "https://zoe:•••@a.example/x", "feed": "ana:•••@own.example/x"}));
        let named = serde_json::json!({"feed": "Zoe: zoe@example.org"});
        assert_eq!(params(&named), named);
    }
}
