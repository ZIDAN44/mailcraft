//! A web address's origin, as a browser compares them: where the site's own sign-in may go
//! (issue #457), for the requests that carry it (`fetch.rs`) and the site's account (`site.rs`).
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

/// An absolute web address's origin as a browser compares them (`https://host[:port]`, in lower
/// case, the scheme's own port left out); `None` for anything else.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    // Never a name and password in it (`user:pw@host`): not an origin of its own.
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let authority = authority.to_ascii_lowercase();
    let own = if scheme == "https" { ":443" } else { ":80" };
    let authority = authority.strip_suffix(own).unwrap_or(&authority);
    Some(format!("{scheme}://{authority}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn origins_are_compared_as_a_browser_does() {
        assert_eq!(origin_of("HTTPS://Mail.Example.org:443/jmap?x").as_deref(), Some("https://mail.example.org"));
        assert_eq!(origin_of("http://localhost:8080/").as_deref(), Some("http://localhost:8080"));
        assert_eq!(origin_of("http://localhost:80").as_deref(), Some("http://localhost"));
        for not in ["mailcraft-profile.json", "/jmap", "ftp://x.example/", "https://ana:pw@mail.example.org/", "https:///x"] {
            assert_eq!(origin_of(not), None, "{not}");
        }
    }
}
