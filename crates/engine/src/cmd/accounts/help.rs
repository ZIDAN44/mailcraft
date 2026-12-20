//! The pages of help an account's mail service gives (issue #486), taken with the settings found
//! for its address as it's added.

use mailcraft_model::ProviderHelp;

use super::*;

/// The pages of help found with `c`'s settings (`account.discover`), where it connects to the
/// server they found: none for an address whose settings weren't looked for here, nor one given
/// another server by hand (the help is that server's service's).
pub(super) fn found_help(s: &Session, c: &AccountConfig) -> Vec<ProviderHelp> {
    let Some(Some((Some(found), _))) = s.discovered.get(&c.email.trim().to_ascii_lowercase()) else { return Vec::new() };
    let same = |a: &ServerConfig, b: &ServerConfig| !a.host.is_empty() && a.host.eq_ignore_ascii_case(&b.host);
    let found_server = match (&c.pop, &found.pop) {
        (Some(pop), Some(f)) => same(pop, f),
        (Some(_), None) => false,
        (None, _) => c.jmap.is_none() && c.ews.is_none() && c.graph.is_none() && same(&c.imap, &found.imap),
    };
    if found_server { found.provider_help.clone() } else { Vec::new() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    /// Issue #486: an account added with the settings found for its address keeps the pages of
    /// help found with them; one given another server, or added without looking, has none.
    #[test]
    fn an_account_keeps_the_help_found_with_its_settings() {
        let mut s = Session::open(Some(mailcraft_store::Store::memory()), mailcraft_model::dates::Clock::new(1_792_000_000, 0));
        let mut found = AccountConfig::guess("zoe@example.org");
        found.imap.host = "imap.example.org".into();
        found.provider_help = vec![ProviderHelp::new("https://www.example.org/help", [("en".into(), "Change your password".into())]).unwrap()];
        s.discovered.insert("zoe@example.org".into(), Some((Some(found), "example.org".into())));
        let add = |s: &mut Session, email: &str, host: &str| {
            let id =
                s.run("account.add", &json!({"email": email, "password": "pw", "imapHost": host})).unwrap()["account"].as_str().unwrap().to_string();
            s.account(&id).unwrap().config.provider_help.clone()
        };
        let help = add(&mut s, "Zoe@Example.org", "imap.example.org");
        assert_eq!(help.first().map(|h| h.url.as_str()), Some("https://www.example.org/help"));
        let mut s2 = Session::open(Some(mailcraft_store::Store::memory()), mailcraft_model::dates::Clock::new(1_792_000_000, 0));
        s2.discovered = s.discovered.clone();
        assert!(add(&mut s2, "zoe@example.org", "mail.elsewhere.example").is_empty(), "another server");
        assert!(add(&mut s2, "ana@example.org", "imap.example.org").is_empty(), "not looked for");
    }
}
