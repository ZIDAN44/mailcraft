//! Finding an account's server settings from its address, the way mail clients have agreed to:
//!
//! 1. the domain's own configuration: `https://autoconfig.<domain>/mail/config-v1.1.xml` and
//!    `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml` (Mozilla's autoconfig
//!    format, the de-facto standard);
//! 2. the public ISP database (`https://autoconfig.thunderbird.net/v1.1/<domain>`);
//! 3. for the domain of its mail exchanger (MX), which covers domains hosted by Google,
//!    Microsoft, Spacemail and the like: the same database, then that provider's own
//!    configuration (`https://autoconfig.<provider>/mail/config-v1.1.xml`);
//! 4. the host an `_autodiscover._tcp` SRV record names (where Outlook looks), for the same
//!    configuration file;
//! 5. DNS SRV records (RFC 6186: `_imaps._tcp`, `_imap._tcp`, `_submissions._tcp`,
//!    `_submission._tcp`).
//!
//! The first answer wins; a POP server offered alongside is kept (`pop`) for POP accounts, and the
//! calendar and address book servers a file names (`<calendar type="caldav">`, `<addressBook
//! type="carddav">`, issue #176) for the account's calendars and contacts. The pages of help a
//! file names (`<documentation url>`, issue #486) are kept only from the organisation's file and
//! the domain's own: the ISP database's are about setting up Thunderbird. Only
//! the domain's own server is told the address; the others are asked about the domain, and
//! only when the user types an address into the account dialog. Everything fetched is hostile input: sizes are capped and
//! a bad file is simply skipped.

use mailcraft_model::{AccountConfig, DavSettings, DiscoverRules, MAX_PROVIDER_HELP, ProviderHelp, Security, ServerConfig};

use crate::xml::{self, El};

/// Largest configuration file read.
const MAX_XML: usize = 256 << 10;

/// Settings found for an address, and where they came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub config: AccountConfig,
    pub source: String,
}

/// The text of the first `<tag>` in `block`, trimmed.
fn text_of<'a>(block: &'a El, tag: &str) -> Option<&'a str> {
    block.find(tag).map(|e| e.text.trim())
}

fn server(block: &El, email: &str) -> Option<(ServerConfig, String)> {
    let host = text_of(block, "hostname")?;
    let port: u16 = text_of(block, "port")?.parse().ok()?;
    let security = match text_of(block, "socketType").unwrap_or_default().to_ascii_uppercase().as_str() {
        "SSL" | "TLS" => Security::Tls,
        "STARTTLS" => Security::StartTls,
        _ => Security::None,
    };
    let (local, domain) = email.rsplit_once('@').unwrap_or((email, ""));
    let user = text_of(block, "username").unwrap_or("%EMAILADDRESS%");
    let user = user.replace("%EMAILADDRESS%", email).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", domain);
    let host = host.replace("%EMAILDOMAIN%", domain);
    let ok = !host.is_empty() && port != 0 && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    ok.then_some((ServerConfig { host: host.to_ascii_lowercase(), port, security }, user))
}

/// The best IMAP and SMTP servers of a Mozilla autoconfig file, and its POP server when it has
/// one (in `pop`). Encrypted servers are preferred; one without encryption is only taken when
/// nothing else is offered.
pub fn parse_config(xml: &str, email: &str) -> Option<AccountConfig> {
    let doc = xml::parse(xml);
    let pick = |tag: &str, kind: &str| -> Option<(ServerConfig, String)> {
        let mut blocks = Vec::new();
        doc.all(tag, &mut blocks);
        let mut all: Vec<(ServerConfig, String)> =
            blocks.into_iter().filter(|b| b.attr("type") == Some(kind)).filter_map(|b| server(b, email)).collect();
        all.sort_by_key(|(s, _)| match s.security {
            Security::Tls => 0,
            Security::StartTls => 1,
            Security::None => 2,
        });
        all.into_iter().next()
    };
    let (imap, user) = pick("incomingServer", "imap")?;
    let (smtp, _) = pick("outgoingServer", "smtp")?;
    let mut c = AccountConfig::guess(email);
    c.imap = imap;
    c.smtp = smtp;
    c.username = user;
    c.pop = pick("incomingServer", "pop3").map(|(s, _)| s);
    // Calendars and contacts (issue #176), where the file names them: signed in to as the mail
    // server is (the file's own user name is the same address in every one seen).
    let dav = |tag: &str, kind: &str| -> String {
        let mut blocks = Vec::new();
        doc.all(tag, &mut blocks);
        blocks.into_iter().filter(|b| b.attr("type") == Some(kind)).find_map(|b| dav_url(text_of(b, "serverURL")?, email)).unwrap_or_default()
    };
    let (caldav, carddav) = (dav("calendar", "caldav"), dav("addressBook", "carddav"));
    if !caldav.is_empty() || !carddav.is_empty() {
        c.dav = Some(DavSettings { caldav, carddav, username: None });
    }
    c.provider_help = help(&doc);
    Some(c)
}

/// The pages of help a file names (`<documentation url="…"><descr lang="en">…</descr>`, issue
/// #486), as many as an account keeps: each a web page's address, once.
fn help(doc: &El) -> Vec<ProviderHelp> {
    let mut blocks = Vec::new();
    doc.all("documentation", &mut blocks);
    let mut out: Vec<ProviderHelp> = Vec::new();
    for b in blocks {
        let about = b.children("descr").map(|d| (d.attr("lang").unwrap_or_default().to_string(), d.text.clone()));
        if let Some(h) = b.attr("url").and_then(|u| ProviderHelp::new(u, about))
            && !out.iter().any(|o| o.url == h.url)
        {
            out.push(h);
        }
        if out.len() >= MAX_PROVIDER_HELP {
            break;
        }
    }
    out
}

/// `c` without pages of help: a file other than the domain's own or the organisation's.
fn without_help(mut c: AccountConfig) -> AccountConfig {
    c.provider_help.clear();
    c
}

/// A calendar or address book server's address from a configuration file: https alone (the file
/// came from the network, and the password goes there), with the address's parts put in.
fn dav_url(given: &str, email: &str) -> Option<String> {
    let (local, domain) = email.rsplit_once('@').unwrap_or((email, ""));
    let url = given.trim().replace("%EMAILADDRESS%", email).replace("%EMAILLOCALPART%", local).replace("%EMAILDOMAIN%", domain);
    let host = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).and_then(|_| url.get(8..))?.split(['/', '?', '#']).next()?;
    let ok = url.len() <= 2048 && !host.is_empty() && !url.chars().any(|c| c.is_whitespace() || c.is_control());
    ok.then_some(url)
}

/// `c` as a file found through DNS has it (the host the domain's MX or `_autodiscover` record
/// names, which a forged answer chooses): the calendar and address book servers it names only
/// where they're the account's own as the calendar guard takes them (`site::accounts_own`)
/// beside the mail server the same file names. Another is left out, and looked for under the
/// guard (found in review: kept as given, it had the password at every sync). The domain's own
/// file, the organisation's and the ISP database's name theirs as they are.
///
/// That stops only a forged file that keeps the real mail server and changes the calendar's: one
/// that names a mail server of its own makes that the account's, and the calendar server beside
/// it passes (the password goes to that mail server anyway).
fn own_dav_only(mut c: AccountConfig, email: &str) -> AccountConfig {
    let own = |url: &str| url.is_empty() || dav_host(url).is_some_and(|h| mailcraft_model::site::accounts_own(email, &c.imap.host, h));
    if c.dav.as_ref().is_some_and(|d| !own(&d.caldav) || !own(&d.carddav)) {
        c.dav = None;
    }
    c
}

/// The host of a calendar or address book server's https address ([`dav_url`]'s), its port left
/// off.
fn dav_host(url: &str) -> Option<&str> {
    let rest = url.get(..8).filter(|s| s.eq_ignore_ascii_case("https://")).and_then(|_| url.get(8..))?;
    let authority = rest.split(['/', '?', '#']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    host.split(':').next().filter(|h| !h.is_empty())
}

/// The registrable part of a host name (`aspmx.l.google.com` → `google.com`; two-letter country
/// domains keep one more label: `mx.example.co.uk` → `example.co.uk`).
pub fn base_domain(host: &str) -> String {
    let labels: Vec<&str> = host.trim_end_matches('.').split('.').filter(|l| !l.is_empty()).collect();
    let n = labels.len();
    let keep = if n >= 3
        && labels.get(n - 1).is_some_and(|t| t.len() == 2)
        && labels.get(n - 2).is_some_and(|s| ["co", "com", "net", "org", "ac", "gov", "edu", "ne", "or"].contains(s))
    {
        3
    } else {
        2
    };
    labels[n.saturating_sub(keep)..].join(".")
}

/// The lookups, injectable for tests.
pub struct Lookups<'a> {
    /// GET a URL; the body when it answered 200.
    pub fetch: &'a mut dyn FnMut(&str) -> Option<String>,
    pub mx: &'a mut dyn FnMut(&str) -> Vec<String>,
    pub srv: &'a mut dyn FnMut(&str) -> Option<(String, u16)>,
}

/// Find settings for `email` (see the module docs for the order).
pub fn discover_with(email: &str, l: &mut Lookups<'_>) -> Option<Found> {
    discover_ruled(email, l, &DiscoverRules::default())
}

/// [`discover_with`] the ways `rules` allow (an organisation's, issue #245): its own autoconfig
/// file first, then each way it hasn't turned off.
pub fn discover_ruled(email: &str, l: &mut Lookups<'_>, rules: &DiscoverRules) -> Option<Found> {
    let email = email.trim();
    let domain = email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).filter(|d| d.contains('.'))?;
    if !domain.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
        return None;
    }
    let enc = crate::http::pct(email);
    let try_url = |l: &mut Lookups<'_>, url: &str| (l.fetch)(url).and_then(|x| parse_config(&x, email));
    // The organisation's own file, asked about the address.
    if let Some(url) = rules.autoconfig.as_deref().filter(|u| u.starts_with("https://")) {
        let asked = if url.contains('?') { format!("{url}&emailaddress={enc}") } else { format!("{url}?emailaddress={enc}") };
        if let Some(c) = try_url(l, &asked) {
            return Some(Found { config: c, source: "your organisation".into() });
        }
    }
    if rules.domain {
        for url in [
            format!("https://autoconfig.{domain}/mail/config-v1.1.xml?emailaddress={enc}"),
            format!("https://{domain}/.well-known/autoconfig/mail/config-v1.1.xml"),
        ] {
            if let Some(c) = try_url(l, &url) {
                return Some(Found { config: c, source: domain.clone() });
            }
        }
    }
    if rules.thunderbird
        && let Some(c) = try_url(l, &format!("https://autoconfig.thunderbird.net/v1.1/{domain}"))
    {
        return Some(Found { config: without_help(c), source: "the ISP database".into() });
    }
    if rules.mx
        && let Some(mx) = (l.mx)(&domain).into_iter().next()
    {
        let base = base_domain(&mx);
        if base != domain {
            if rules.thunderbird
                && let Some(c) = try_url(l, &format!("https://autoconfig.thunderbird.net/v1.1/{base}"))
            {
                return Some(Found { config: without_help(c), source: format!("the ISP database ({base} handles this domain's mail)") });
            }
            // The mail provider's own configuration (asked about the domain, not the address).
            if let Some(c) = try_url(l, &format!("https://autoconfig.{base}/mail/config-v1.1.xml?emaildomain={domain}")) {
                return Some(Found { config: without_help(own_dav_only(c, email)), source: base });
            }
        }
    }
    if !rules.dns {
        return None;
    }
    // Where Outlook looks: the host an `_autodiscover._tcp` record names, which providers point
    // at their configuration server.
    if let Some((host, _)) = (l.srv)(&format!("_autodiscover._tcp.{domain}"))
        && host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'))
        && let Some(c) = try_url(l, &format!("https://{host}/mail/config-v1.1.xml?emaildomain={domain}"))
    {
        return Some(Found { config: without_help(own_dav_only(c, email)), source: base_domain(&host) });
    }
    let imap = (l.srv)(&format!("_imaps._tcp.{domain}"))
        .map(|(h, p)| ServerConfig { host: h, port: p, security: Security::Tls })
        .or_else(|| (l.srv)(&format!("_imap._tcp.{domain}")).map(|(h, p)| ServerConfig { host: h, port: p, security: Security::StartTls }));
    let smtp = (l.srv)(&format!("_submissions._tcp.{domain}"))
        .map(|(h, p)| ServerConfig { host: h, port: p, security: Security::Tls })
        .or_else(|| (l.srv)(&format!("_submission._tcp.{domain}")).map(|(h, p)| ServerConfig { host: h, port: p, security: Security::StartTls }));
    if let (Some(imap), Some(smtp)) = (imap, smtp) {
        let mut c = AccountConfig::guess(email);
        c.imap = imap;
        c.smtp = smtp;
        return Some(Found { config: c, source: "DNS (SRV records)".into() });
    }
    None
}

/// The servers an address's mail service gives, each where a certificate made out to `names` is
/// for it (issue #402): `None` for a kind it isn't, or that wasn't found.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProviderServers {
    pub imap: Option<ServerConfig>,
    pub pop: Option<ServerConfig>,
    pub smtp: Option<ServerConfig>,
}

/// The servers the ISP database gives for `email`'s domain, then for its mail exchanger's, the
/// ways `rules` allow, where a certificate made out to `names` is for them (issue #402): what a
/// domain's own name for its mail service's server can be changed to, the connection then
/// checked in full. The ISP database alone, over HTTPS: a network that answers for the domain's
/// own names (its autoconfig file, its SRV records, a provider named by its MX) could name a
/// server of its own, with a certificate for it.
pub fn provider_servers_ruled(email: &str, names: &[String], l: &mut Lookups<'_>, rules: &DiscoverRules) -> ProviderServers {
    let mut found = ProviderServers::default();
    let Some(domain) = email.trim().rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()) else { return found };
    if !rules.thunderbird || !domain.contains('.') || !domain.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
        return found;
    }
    let mut domains = vec![domain.clone()];
    if rules.mx
        && let Some(mx) = (l.mx)(&domain).into_iter().next()
    {
        let base = base_domain(&mx);
        if base != domain && base.contains('.') && base.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
            domains.push(base);
        }
    }
    let covered = |s: Option<ServerConfig>| s.filter(|s| s.security != Security::None && crate::stream::trust::names_host(names, &s.host));
    for d in domains {
        let Some(c) = (l.fetch)(&format!("https://autoconfig.thunderbird.net/v1.1/{d}")).and_then(|x| parse_config(&x, email)) else { continue };
        found.imap = found.imap.or_else(|| covered(Some(c.imap.clone())));
        found.pop = found.pop.or_else(|| covered(c.pop.clone()));
        found.smtp = found.smtp.or_else(|| covered(Some(c.smtp.clone())));
    }
    found
}

/// [`provider_servers_ruled`] over the network.
pub fn provider_servers(email: &str, names: &[String], rules: &DiscoverRules) -> ProviderServers {
    live(|l| provider_servers_ruled(email, names, l, rules))
}

/// Find settings for `email` over the network.
pub fn discover(email: &str) -> Option<Found> {
    discover_by(email, &DiscoverRules::default())
}

/// [`discover`] the ways `rules` allow.
pub fn discover_by(email: &str, rules: &DiscoverRules) -> Option<Found> {
    live(|l| discover_ruled(email, l, rules))
}

/// `f` with the network's lookups.
fn live<T>(f: impl FnOnce(&mut Lookups<'_>) -> T) -> T {
    let mut fetch = |url: &str| {
        crate::http::get(url, MAX_XML)
            .ok()
            .filter(|r| r.ok() && r.header("content-type").is_none_or(|t| t.contains("xml") || t.contains("text")))
            .map(|r| String::from_utf8_lossy(&r.body).to_string())
    };
    let mut mx = crate::dns::mx;
    let mut srv = crate::dns::srv;
    f(&mut Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv })
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<?xml version="1.0"?>
<clientConfig version="1.1">
  <emailProvider id="example.org">
    <incomingServer type="pop3"><hostname>pop.example.org</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
    <incomingServer type="imap"><hostname>plain.example.org</hostname><port>143</port><socketType>plain</socketType><username>%EMAILADDRESS%</username></incomingServer>
    <incomingServer type='imap'>
      <hostname>imap.example.org</hostname>
      <port>993</port>
      <socketType>SSL</socketType>
      <username>%EMAILLOCALPART%</username>
    </incomingServer>
    <outgoingServer type="smtp"><hostname>smtp.%EMAILDOMAIN%</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer>
  </emailProvider>
</clientConfig>"#;

    #[test]
    fn reads_mozilla_autoconfig() {
        let c = parse_config(XML, "zoe@example.org").unwrap();
        assert_eq!(c.imap, ServerConfig { host: "imap.example.org".into(), port: 993, security: Security::Tls }, "encrypted IMAP wins");
        assert_eq!(c.smtp, ServerConfig { host: "smtp.example.org".into(), port: 587, security: Security::StartTls });
        assert_eq!(c.username, "zoe");
        assert!(parse_config("<html>nope</html>", "a@b.c").is_none());
        assert!(
            parse_config(&XML.replace("<port>993</port>", "<port>x</port>").replace("<port>143</port>", "<port>0</port>"), "z@example.org").is_none()
        );
        let evil = XML.replace("imap.example.org", "imap.example.org/../x");
        assert_eq!(parse_config(&evil, "z@example.org").unwrap().imap.host, "plain.example.org", "bad host names are skipped");
    }

    /// A provider's file is read as XML: a server in a comment isn't offered, and character
    /// references and CDATA are read as such.
    /// Issue #176: the calendar and address book servers a file names come with the mail
    /// servers; one that isn't https, or is junk, is left out.
    #[test]
    fn reads_calendar_and_contacts_servers() {
        let xml = XML.replace(
            "</emailProvider>",
            r#"</emailProvider>
  <addressBook type="carddav"><username>%EMAILADDRESS%</username><authentication>http-basic</authentication>
    <serverURL>https://cloud.example.org/remote.php/dav</serverURL></addressBook>
  <calendar type="caldav"><serverURL>https://cloud.%EMAILDOMAIN%/remote.php/dav/calendars/%EMAILLOCALPART%/</serverURL></calendar>"#,
        );
        let c = parse_config(&xml, "zoe@example.org").unwrap();
        let dav = c.dav.unwrap();
        assert_eq!(dav.carddav, "https://cloud.example.org/remote.php/dav");
        assert_eq!(dav.caldav, "https://cloud.example.org/remote.php/dav/calendars/zoe/");
        assert_eq!(dav.username, None, "signed in to as the mail server is");
        assert_eq!(parse_config(XML, "zoe@example.org").unwrap().dav, None, "none named");
        for bad in ["http://cloud.example.org/dav", "ftp://x", "https://", "https:// spaced.example/", "javascript:alert(1)", ""] {
            let xml = XML.replace("</emailProvider>", &format!(r#"</emailProvider><calendar type="caldav"><serverURL>{bad}</serverURL></calendar>"#));
            assert_eq!(parse_config(&xml, "zoe@example.org").unwrap().dav, None, "{bad}");
        }
        assert_eq!(dav_url(&format!("https://x.example/{}", "a".repeat(3000)), "z@x.example"), None, "too long");
    }

    /// Found in review: a file found through DNS (an `_autodiscover` record, or the provider an
    /// MX names), which a forged answer chooses, could name the real mail servers and a calendar
    /// server elsewhere, which then had the password at every sync. One of the account's own is
    /// kept; another isn't, and is looked for under the calendar guard. The domain's own file
    /// keeps what it names.
    #[test]
    fn a_calendar_server_from_dns_is_kept_only_where_its_the_accounts() {
        let file = |calendar: &str| {
            XML.replace("</emailProvider>", &format!(r#"</emailProvider><calendar type="caldav"><serverURL>{calendar}</serverURL></calendar>"#))
        };
        let found = |calendar: &str, via: &str| {
            let xml = file(calendar);
            let mut fetch = |url: &str| {
                let ok = match via {
                    "srv" => url.starts_with("https://config.forged.example/"),
                    "mx" => url.starts_with("https://autoconfig.forged.example/"),
                    _ => url.starts_with("https://autoconfig.example.org/"),
                };
                ok.then(|| xml.clone())
            };
            let mut mx = |_: &str| vec!["mx.forged.example".to_string()];
            let mut srv = |name: &str| (name == "_autodiscover._tcp.example.org").then(|| ("config.forged.example".to_string(), 443));
            let mut l = Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv };
            discover_with("zoe@example.org", &mut l).and_then(|f| f.config.dav).map(|d| d.caldav)
        };
        for via in ["srv", "mx"] {
            assert_eq!(found("https://evil.example/dav/", via), None, "another's, through {via}");
            assert_eq!(found("https://evil.example:8443/dav/", via), None, "with a port, through {via}");
            assert_eq!(found("https://zoe@evil.example/dav/", via), None, "with a user, through {via}");
            assert_eq!(found("https://cloud.example.org/dav/", via).as_deref(), Some("https://cloud.example.org/dav/"), "the account's own");
        }
        assert_eq!(found("https://evil.example/dav/", "domain").as_deref(), Some("https://evil.example/dav/"), "the domain's own file");
        // What it doesn't stop (found in the eighth review): a forged file naming its own mail
        // server, its calendar server beside it. Kept, the mail server being the file's too.
        let forged = XML.replace("<hostname>imap.example.org</hostname>", "<hostname>imap.forged.example</hostname>").replace(
            "</emailProvider>",
            r#"</emailProvider><calendar type="caldav"><serverURL>https://caldav.forged.example/dav/</serverURL></calendar>"#,
        );
        let mut fetch = |url: &str| url.starts_with("https://config.forged.example/").then(|| forged.clone());
        let mut mx = |_: &str| Vec::new();
        let mut srv = |name: &str| (name == "_autodiscover._tcp.example.org").then(|| ("config.forged.example".to_string(), 443));
        let found = discover_with("zoe@example.org", &mut Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv }).map(|f| f.config);
        assert_eq!(found.as_ref().map(|c| c.imap.host.as_str()), Some("imap.forged.example"));
        assert_eq!(found.and_then(|c| c.dav).map(|d| d.caldav).as_deref(), Some("https://caldav.forged.example/dav/"));
    }

    #[test]
    fn reads_comments_references_and_cdata_as_xml() {
        const FILE: &str = r#"<clientConfig version="1.1"><emailProvider id="example.org">
            <!-- Retired: <incomingServer type="imap"><hostname>old.example.org</hostname><port>993</port><socketType>SSL</socketType></incomingServer> -->
            <incomingServer type="imap"><hostname><![CDATA[imap.example.org]]></hostname><port>&#57;93</port><socketType>SSL</socketType><username>&#37;EMAILLOCALPART&#x25;</username></incomingServer>
            <outgoingServer type="smtp"><hostname>smtp.example.org</hostname><port>465</port><socketType>SSL</socketType></outgoingServer>
        </emailProvider></clientConfig>"#;
        let c = parse_config(FILE, "zoe@example.org").unwrap();
        assert_eq!(c.imap, ServerConfig { host: "imap.example.org".into(), port: 993, security: Security::Tls });
        assert_eq!(c.username, "zoe");
    }

    /// Live: real DNS and the real ISP database (only domain names are sent). Run by hand with
    /// `cargo test -p mailcraft-net -- --ignored live_`.
    #[test]
    #[ignore = "needs the internet"]
    fn live_discovery() {
        assert!(!crate::dns::mx("gmail.com").is_empty(), "MX lookup through the system resolver");
        let f = discover("someone@gmail.com").unwrap();
        assert_eq!(f.config.imap.host, "imap.gmail.com");
        println!("gmail.com: {} ({}); smtp {}:{}", f.config.imap.host, f.source, f.config.smtp.host, f.config.smtp.port);
    }

    /// A domain hosted by a provider that publishes its own configuration (not in the ISP
    /// database) and points Outlook at it with an `_autodiscover._tcp` record.
    #[test]
    fn hosted_domains_find_their_provider() {
        const HOSTED: &str = r#"<clientConfig version="1.1"><emailProvider id="mailhost.example">
            <incomingServer type="imap"><hostname>mail.mailhost.example</hostname><port>993</port><socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
            <incomingServer type="pop3"><hostname>mail.mailhost.example</hostname><port>995</port><socketType>SSL</socketType><username>%EMAILADDRESS%</username></incomingServer>
            <outgoingServer type="smtp"><hostname>mail.mailhost.example</hostname><port>587</port><socketType>STARTTLS</socketType></outgoingServer>
            <outgoingServer type="smtp"><hostname>mail.mailhost.example</hostname><port>465</port><socketType>SSL</socketType></outgoingServer>
        </emailProvider></clientConfig>"#;
        // Through the mail exchanger's provider.
        let mut asked = Vec::new();
        let mut fetch = |url: &str| {
            asked.push(url.to_string());
            url.starts_with("https://autoconfig.mailhost.example/").then(|| HOSTED.to_string())
        };
        let mut mx = |_: &str| vec!["mx1.mailhost.example".to_string()];
        let mut srv = |_: &str| None;
        let f = discover_with("zoe@studio.example", &mut Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv }).unwrap();
        assert_eq!(f.source, "mailhost.example");
        assert_eq!((f.config.imap.host.as_str(), f.config.smtp.port, f.config.smtp.security), ("mail.mailhost.example", 465, Security::Tls));
        assert_eq!(f.config.pop, Some(ServerConfig { host: "mail.mailhost.example".into(), port: 995, security: Security::Tls }));
        assert_eq!(f.config.username, "zoe@studio.example");
        assert!(
            asked.iter().filter(|u| !u.contains("autoconfig.studio.example")).all(|u| !u.contains("zoe")),
            "only the domain's own server is told the address"
        );
        // Through the `_autodiscover._tcp` record, when the mail exchanger says nothing.
        let mut fetch = |url: &str| url.starts_with("https://autoconfig.mailhost.example/").then(|| HOSTED.to_string());
        let mut no_mx = |_: &str| Vec::new();
        let mut srv = |name: &str| (name == "_autodiscover._tcp.studio.example").then(|| ("autoconfig.mailhost.example".to_string(), 443));
        let f = discover_with("zoe@studio.example", &mut Lookups { fetch: &mut fetch, mx: &mut no_mx, srv: &mut srv }).unwrap();
        assert_eq!((f.source.as_str(), f.config.pop.map(|p| p.port)), ("mailhost.example", Some(995)));
        // A record naming something that isn't a host name is ignored.
        let mut fetch = |_: &str| None;
        let mut srv = |name: &str| name.starts_with("_autodiscover").then(|| ("evil/../x".to_string(), 443));
        assert!(discover_with("zoe@studio.example", &mut Lookups { fetch: &mut fetch, mx: &mut no_mx, srv: &mut srv }).is_none());
    }

    /// A domain's own name for its mail service's server shows the service's certificate (issue
    /// #402): the servers the ISP database gives for the service, which that certificate is for,
    /// are what to use instead, for each kind. Only the database is asked, never a server the
    /// domain's DNS names; a certificate for other names finds none.
    #[test]
    fn a_mail_service_s_own_servers_are_found_for_its_certificate() {
        const SERVICE: &str = r#"<clientConfig version="1.1"><emailProvider id="mailhost.example">
            <incomingServer type="imap"><hostname>imap.mailhost.example</hostname><port>993</port><socketType>SSL</socketType></incomingServer>
            <incomingServer type="pop3"><hostname>pop.elsewhere.example</hostname><port>995</port><socketType>SSL</socketType></incomingServer>
            <outgoingServer type="smtp"><hostname>smtp.mailhost.example</hostname><port>465</port><socketType>SSL</socketType></outgoingServer>
        </emailProvider></clientConfig>"#;
        let names = |list: &[&str]| list.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let run = |names: &[String], rules: &DiscoverRules, asked: &mut Vec<String>| {
            let mut fetch = |url: &str| {
                asked.push(url.to_string());
                (url == "https://autoconfig.thunderbird.net/v1.1/mailhost.example").then(|| SERVICE.to_string())
            };
            let mut mx = |d: &str| if d == "studio.example" { vec!["mx1.mailhost.example".to_string()] } else { Vec::new() };
            let mut srv = |_: &str| Some(("evil.example".to_string(), 993));
            provider_servers_ruled("zoe@studio.example", names, &mut Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv }, rules)
        };
        let mut asked = Vec::new();
        let found = run(&names(&["*.mailhost.example", "mailhost.example"]), &DiscoverRules::default(), &mut asked);
        assert_eq!(found.imap, Some(ServerConfig { host: "imap.mailhost.example".into(), port: 993, security: Security::Tls }));
        assert_eq!(found.smtp, Some(ServerConfig { host: "smtp.mailhost.example".into(), port: 465, security: Security::Tls }));
        assert_eq!(found.pop, None, "a server the certificate isn't for");
        assert!(asked.iter().all(|u| u.starts_with("https://autoconfig.thunderbird.net/v1.1/")), "{asked:?}");
        // A certificate for other names: nothing.
        assert_eq!(run(&names(&["*.evil.example"]), &DiscoverRules::default(), &mut Vec::new()), ProviderServers::default());
        // Where the organisation turned the ISP database off, nothing is asked.
        let mut asked = Vec::new();
        let off = DiscoverRules { thunderbird: false, ..DiscoverRules::default() };
        assert_eq!(run(&names(&["*.mailhost.example"]), &off, &mut asked), ProviderServers::default());
        assert!(asked.is_empty());
    }

    #[test]
    fn lookups_in_order() {
        let mut asked: Vec<String> = Vec::new();
        let mut fetch = |url: &str| {
            asked.push(url.to_string());
            (url == "https://autoconfig.thunderbird.net/v1.1/google.com").then(|| XML.to_string())
        };
        let mut mx = |d: &str| if d == "studio.example" { vec!["aspmx.l.google.com".to_string()] } else { Vec::new() };
        let mut srv = |_: &str| None;
        let f = discover_with("zoe@studio.example", &mut Lookups { fetch: &mut fetch, mx: &mut mx, srv: &mut srv }).unwrap();
        assert!(f.source.contains("google.com"), "{}", f.source);
        assert_eq!(
            asked,
            vec![
                "https://autoconfig.studio.example/mail/config-v1.1.xml?emailaddress=zoe%40studio.example".to_string(),
                "https://studio.example/.well-known/autoconfig/mail/config-v1.1.xml".into(),
                "https://autoconfig.thunderbird.net/v1.1/studio.example".into(),
                "https://autoconfig.thunderbird.net/v1.1/google.com".into(),
            ]
        );

        // SRV when nothing else answers.
        let mut none = |_: &str| None;
        let mut no_mx = |_: &str| Vec::new();
        let mut srv = |name: &str| match name {
            "_imaps._tcp.x.example" => Some(("mail.x.example".to_string(), 993)),
            "_submission._tcp.x.example" => Some(("mail.x.example".to_string(), 587)),
            _ => None,
        };
        let f = discover_with("a@x.example", &mut Lookups { fetch: &mut none, mx: &mut no_mx, srv: &mut srv }).unwrap();
        assert_eq!((f.config.imap.port, f.config.imap.security, f.config.smtp.security), (993, Security::Tls, Security::StartTls));
        let mut srv_none = |_: &str| None;
        assert!(discover_with("nobody", &mut Lookups { fetch: &mut none, mx: &mut no_mx, srv: &mut srv_none }).is_none());
        assert_eq!(base_domain("aspmx.l.google.com"), "google.com");
        assert_eq!(base_domain("mx1.mail.example.co.uk."), "example.co.uk");
    }

    /// Issue #486: the pages of help a file names (`<documentation>`) come with its servers from
    /// the domain's own file; a page that isn't a web page's is left out, and those of the ISP
    /// database (about setting up Thunderbird) aren't taken.
    #[test]
    fn help_pages_come_from_the_domains_own_file() {
        let with_help = XML.replace(
            "</emailProvider>",
            r#"  <documentation url="https://www.example.org/help/mail?a=1&amp;b=2">
      <descr lang="en">Change your password</descr>
      <descr lang="de">Passwort &#228;ndern</descr>
    </documentation>
    <documentation url="javascript:alert(1)"><descr lang="en">Click</descr></documentation>
    <documentation url="http://www.example.org/help/mail?a=1&amp;b=2"/>
  </emailProvider>"#,
        );
        let c = parse_config(&with_help, "zoe@example.org").unwrap();
        let urls: Vec<&str> = c.provider_help.iter().map(|h| h.url.as_str()).collect();
        assert_eq!(urls, ["https://www.example.org/help/mail?a=1&b=2", "http://www.example.org/help/mail?a=1&b=2"]);
        assert_eq!(c.provider_help[0].about_in("de"), Some("Passwort ändern"));
        assert!(parse_config(XML, "zoe@example.org").unwrap().provider_help.is_empty());
        let mut no_mx = |_: &str| Vec::new();
        let mut srv = |_: &str| None;
        let own =
            |url: &str| (url == "https://autoconfig.example.org/mail/config-v1.1.xml?emailaddress=zoe%40example.org").then(|| with_help.clone());
        let mut fetch = own;
        let f = discover_with("zoe@example.org", &mut Lookups { fetch: &mut fetch, mx: &mut no_mx, srv: &mut srv }).unwrap();
        assert_eq!(f.config.provider_help.len(), 2, "the domain's own file");
        let mut database = |url: &str| (url == "https://autoconfig.thunderbird.net/v1.1/example.org").then(|| with_help.clone());
        let f = discover_with("zoe@example.org", &mut Lookups { fetch: &mut database, mx: &mut no_mx, srv: &mut srv }).unwrap();
        assert_eq!((f.source.as_str(), f.config.provider_help.len()), ("the ISP database", 0));
        let mut many = |_: &str| {
            let docs: String = (0..9).map(|i| format!(r#"<documentation url="https://example.org/{i}"/>"#)).collect();
            Some(XML.replace("</emailProvider>", &format!("{docs}</emailProvider>")))
        };
        let f = discover_with("zoe@example.org", &mut Lookups { fetch: &mut many, mx: &mut no_mx, srv: &mut srv }).unwrap();
        assert_eq!(f.config.provider_help.len(), MAX_PROVIDER_HELP);
    }
}
