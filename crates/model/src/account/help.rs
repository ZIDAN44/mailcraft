//! A page of help an account's mail service gives for it (issue #486): the `<documentation>` of the
//! configuration file its own domain served as the account was added, such as where to change its
//! password. Opened only when it's clicked, as a link in a message is.

use serde::{Deserialize, Serialize};

/// The most pages kept for an account.
pub const MAX_PROVIDER_HELP: usize = 4;
/// The longest address kept.
const URL_MAX: usize = 2048;
/// The longest description kept, in characters.
const ABOUT_MAX: usize = 200;
/// The most languages a page's description is kept in.
const LANGUAGES_MAX: usize = 32;

/// A page of help: its address, and what it's about in each language the file gave.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderHelp {
    /// Its address: an http or https one.
    pub url: String,
    /// What it's about, by language (`("en", "Change your password")`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub about: Vec<(String, String)>,
}

impl ProviderHelp {
    /// A page at `url`, about what `about` says by language, as a file from the network gives
    /// them: `None` for an address that isn't a web page's (another scheme, spaces or invisible
    /// characters in it, too long). A description is cut short, its invisible characters left
    /// out; one empty, or of a language that isn't one, is left out.
    pub fn new(url: &str, about: impl IntoIterator<Item = (String, String)>) -> Option<ProviderHelp> {
        let url = url.trim();
        let web = ["https://", "http://"].iter().any(|s| url.get(..s.len()).is_some_and(|p| p.eq_ignore_ascii_case(s)));
        let host = url.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default());
        if !web || host.is_empty() || url.len() > URL_MAX || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let mut kept: Vec<(String, String)> = Vec::new();
        for (lang, text) in about {
            let lang = lang.trim().to_ascii_lowercase();
            let text: String =
                text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            let text: String = text.chars().take(ABOUT_MAX).collect();
            let language = lang.len() <= 16 && lang.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
            if language && !text.is_empty() && !kept.iter().any(|(l, _)| *l == lang) && kept.len() < LANGUAGES_MAX {
                kept.push((lang, text));
            }
        }
        Some(ProviderHelp { url: url.to_string(), about: kept })
    }

    /// What it's about in `lang` (`de`, `zh-hans`), else in the language that is its first part
    /// (`zh` for `zh-hans`), else in English, else in the first language given.
    pub fn about_in(&self, lang: &str) -> Option<&str> {
        let lang = lang.to_ascii_lowercase();
        let primary = lang.split('-').next().unwrap_or_default();
        let find = |want: &str| self.about.iter().find(|(l, _)| l == want).map(|(_, t)| t.as_str());
        find(&lang)
            .or_else(|| self.about.iter().find(|(l, _)| l.split('-').next() == Some(primary)).map(|(_, t)| t.as_str()))
            .or_else(|| find("en"))
            .or_else(|| self.about.first().map(|(_, t)| t.as_str()))
    }

    /// Where it is: its address's host.
    pub fn host(&self) -> &str {
        self.url.split_once("://").map_or("", |(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn about(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(l, t)| (l.to_string(), t.to_string())).collect()
    }

    /// Issue #486: only a web page's address is taken; what it's about is kept tidy, short and
    /// once per language, and read in the window's language where it's given.
    #[test]
    fn a_help_page_is_a_web_pages() {
        let h = ProviderHelp::new(" https://www.example.com/help/mail ", about(&[("en", " Change your\n password "), ("DE", "Passwort ändern")]))
            .unwrap();
        assert_eq!(h.url, "https://www.example.com/help/mail");
        assert_eq!(h.host(), "www.example.com");
        assert_eq!(h.about_in("de"), Some("Passwort ändern"));
        assert_eq!(h.about_in("fr"), Some("Change your password"), "else English");
        for bad in ["javascript:alert(1)", "file:///etc/passwd", "https://", "https://a b.example", "ftp://example.com", "https://x\u{7}.example", ""]
        {
            assert!(ProviderHelp::new(bad, []).is_none(), "{bad}");
        }
        assert!(ProviderHelp::new(&format!("https://example.com/{}", "a".repeat(3000)), []).is_none());
        assert!(ProviderHelp::new("HTTP://example.com/help", []).is_some(), "http too: the reporter's own page was");
        let long = ProviderHelp::new(
            "https://example.com",
            about(&[("en", &"x".repeat(500)), ("en", "again"), ("zh-hans", "帮助"), ("../x", "y"), ("it", "")]),
        )
        .unwrap();
        assert_eq!(long.about.len(), 2, "{:?}", long.about);
        assert_eq!(long.about_in("en").map(|t| t.chars().count()), Some(200));
        assert_eq!(long.about_in("zh-hant"), Some("帮助"), "the language's first part");
        let none = ProviderHelp::new("https://example.com", []).unwrap();
        assert_eq!(none.about_in("en"), None);
    }
}
