//! Whether two hosts are one site's: a sign-in kept to the site it was given for (a redirect, an
//! address a server names), as far as can be told without the list of public suffixes. That list
//! is MPL-2.0, which MailCraft's licences don't take: what's here is a short rule, the names most
//! often given out to all comers, and the mail services' own names the rule would take for a
//! registry's. The rule errs towards two sites: any short name under a country's (`biz.pl`,
//! `nom.br`) is taken for a registry's unless it's listed as someone's own ([`OWN_SHORT`]). It
//! can't tell a longer one it doesn't know (`a.tokyo.jp` and `b.tokyo.jp` read as one site's).

/// The longest second level under a country's two letters taken for a registry's (`co.uk`,
/// `com.au`, `biz.pl`, `ne.jp`), unless it's in [`OWN_SHORT`].
const SHORT: usize = 3;

/// Longer second levels a country's registry gives names under (`gouv.fr`, `info.pl`), and the
/// regions and kinds some give names under to anyone (`kiev.ua`, `priv.hu`; found in review).
const COUNTRY_LONG: &[&str] = &[
    "agrar", "asso", "blog", "city", "film", "firm", "gouv", "govt", "hotel", "info", "kharkiv", "kharkov", "kiev", "kiwi", "kyiv", "lviv", "media",
    "name", "news", "nome", "odesa", "odessa", "priv", "shop", "sport",
];

/// Short names under a country's that are a mail service's own, not a registry's (found in
/// review: `imap.gmx.de` and `caldav.gmx.de` were two sites).
const OWN_SHORT: [&str; 12] = ["abv.bg", "aon.at", "gmx.at", "gmx.ch", "gmx.de", "gmx.fr", "o2.pl", "op.pl", "sfr.fr", "web.de", "wp.pl", "ya.ru"];

/// Names that give out a name under them to anyone: shared hosting, dynamic DNS (FreeDNS's
/// most used among them, `mooo.com`…) and the names a home server or a tunnel is given (found in
/// review: with an account's mail server at `alice.synology.me`, every `*.synology.me` was the
/// account's own), and the registries run under a name of their own (`uk.com`, `co.com`). A list
/// kept by hand: what it misses is in `docs/gaps.md`. Synology's and No-IP's are the names their
/// own name servers serve (`ddns-ns*.quickconnect.to`, `nf*.no-ip.com`; found in the ninth review).
const SHARED: &[&str] = &[
    "3utilities.com",
    "appspot.com",
    "asuscomm.com",
    "azurewebsites.net",
    "blogspot.com",
    "blogsyte.com",
    "bounceme.net",
    "br.com",
    "brasilia.me",
    "cable-modem.org",
    "chickenkiller.com",
    "ciscofreak.com",
    "cloudfront.net",
    "cn.com",
    "co.com",
    "collegefan.org",
    "couchpotatofries.org",
    "crabdance.com",
    "damnserver.com",
    "ddns.net",
    "ddnsking.com",
    "ddnss.de",
    "de.com",
    "dedyn.io",
    "diskstation.me",
    "ditchyourip.com",
    "dnsfor.me",
    "dscloud.biz",
    "dscloud.me",
    "dscloud.mobi",
    "dsmynas.com",
    "dsmynas.net",
    "dsmynas.org",
    "duckdns.org",
    "dvrcam.info",
    "dynalias.com",
    "dynns.com",
    "dynu.net",
    "dynv6.net",
    "eating-organic.net",
    "eu.com",
    "eu.org",
    "familyds.com",
    "familyds.net",
    "familyds.org",
    "fantasyleague.cc",
    "firebaseapp.com",
    "fly.dev",
    "freeboxos.fr",
    "freeddns.org",
    "freedynamicdns.net",
    "freedynamicdns.org",
    "freemyip.com",
    "gb.com",
    "gb.net",
    "geekgalaxy.com",
    "github.io",
    "gitlab.io",
    "goip.de",
    "golffan.us",
    "googleusercontent.com",
    "gotdns.ch",
    "health-carereform.com",
    "herokuapp.com",
    "homeip.net",
    "homesecuritymac.com",
    "homesecuritypc.com",
    "hopto.me",
    "hopto.org",
    "hosthampster.com",
    "hu.net",
    "i234.me",
    "ignorelist.com",
    "ilovecollege.info",
    "ipv64.net",
    "jpn.com",
    "jumpingcrab.com",
    "kr.com",
    "loginto.me",
    "mlbfan.org",
    "mmafan.biz",
    "mooo.com",
    "myactivedirectory.com",
    "myddns.me",
    "mydissent.net",
    "myds.me",
    "myeffect.net",
    "myfritz.net",
    "myftp.biz",
    "myftp.org",
    "mymediapc.net",
    "mypsx.net",
    "myqnapcloud.com",
    "mysecuritycamera.com",
    "mysecuritycamera.net",
    "mysecuritycamera.org",
    "myvnc.com",
    "mywire.org",
    "net-freaks.com",
    "netlify.app",
    "ngrok-free.app",
    "ngrok.app",
    "ngrok.io",
    "nhlfan.net",
    "no-ip.co.uk",
    "nsupdate.info",
    "onrender.com",
    "onthewifi.com",
    "pages.dev",
    "pgafan.net",
    "point2this.com",
    "pointto.us",
    "privatizehealthinsurance.net",
    "qc.com",
    "quicksytes.com",
    "r2.dev",
    "read-books.org",
    "redirectme.net",
    "ru.com",
    "run.app",
    "sa.com",
    "se.net",
    "securitytactics.com",
    "selfip.com",
    "servebeer.com",
    "serveblog.net",
    "servecounterstrike.com",
    "serveexchange.com",
    "serveftp.com",
    "servegame.com",
    "servehalflife.com",
    "servehttp.com",
    "serveirc.com",
    "serveminecraft.net",
    "servemp3.com",
    "servepics.com",
    "servequake.com",
    "spdns.de",
    "strangled.net",
    "synology.me",
    "sytes.net",
    "tplinkdns.com",
    "trycloudflare.com",
    "ts.net",
    "twilightparadox.com",
    "ufcfan.org",
    "uk.com",
    "uk.net",
    "us.com",
    "us.org",
    "us.to",
    "vercel.app",
    "viewdns.net",
    "web.app",
    "webhop.me",
    "workers.dev",
    "za.com",
    "zapto.org",
];

/// Dynamic DNS services that give out names under their own name in many top-level domains
/// (`no-ip.org`, `no-ip.biz`, `dyndns.org`, `dyndns.info`): any `<name>.<top level>` is shared.
const SHARED_ANYWHERE: [&str; 3] = ["dyndns", "no-ip", "noip"];

/// Hosting whose customers' names go deeper than one level (`bucket.s3.amazonaws.com`,
/// `account.blob.core.windows.net`): every name under it is taken for one given out, so two hosts
/// there are one site's only when they're the same.
const SHARED_DEEP: [&str; 4] = ["amazonaws.com", "cloudapp.azure.com", "cloudapp.net", "windows.net"];

/// Mail services whose addresses and mail servers are under one name and their calendar and
/// contacts servers under another, the service's own (found in review: `@me.com`'s calendars,
/// on `caldav.icloud.com`, were taken for someone else's): each name, and the one it's also.
/// Kept by hand, as [`SHARED`] is.
const ALSO: [(&str, &str); 23] = [
    ("mac.com", "icloud.com"),
    ("me.com", "icloud.com"),
    ("rocketmail.com", "yahoo.com"),
    ("yahoo.ca", "yahoo.com"),
    ("yahoo.co.id", "yahoo.com"),
    ("yahoo.co.in", "yahoo.com"),
    ("yahoo.co.nz", "yahoo.com"),
    ("yahoo.co.uk", "yahoo.com"),
    ("yahoo.com.ar", "yahoo.com"),
    ("yahoo.com.au", "yahoo.com"),
    ("yahoo.com.br", "yahoo.com"),
    ("yahoo.com.hk", "yahoo.com"),
    ("yahoo.com.mx", "yahoo.com"),
    ("yahoo.com.sg", "yahoo.com"),
    ("yahoo.com.tw", "yahoo.com"),
    ("yahoo.de", "yahoo.com"),
    ("yahoo.es", "yahoo.com"),
    ("yahoo.fr", "yahoo.com"),
    ("yahoo.gr", "yahoo.com"),
    ("yahoo.ie", "yahoo.com"),
    ("yahoo.in", "yahoo.com"),
    ("yahoo.it", "yahoo.com"),
    ("ymail.com", "yahoo.com"),
];

/// Mail servers deeper than one level under their service's name, and the names its calendar and
/// contacts servers are under: an address at one's own domain hosted there (iCloud+, Yahoo's)
/// reaches them (found in review). Named one by one: a name walked up to from a mail server
/// can be a hosting company's, its customers' machines under it (found in the seventh review:
/// `ssl0.ovh.net` took `vps-x.vps.ovh.net` for the account's). Kept by hand, as [`SHARED`] is.
const DEEP_MAIL: [(&str, &[&str]); 2] = [("mail.me.com", &["me.com", "icloud.com"]), ("mail.yahoo.com", &["yahoo.com"])];

/// `name`, and the service's other name where it has one ([`ALSO`]).
fn and_also(name: &str) -> [&str; 2] {
    let also = ALSO.iter().find(|(n, _)| *n == name).map_or(name, |(_, a)| a);
    [name, also]
}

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

/// Whether hosts `a` and `b` are one site's: the same, one under the other, or two under one
/// name that isn't a registry's (`api.example.com` and `www.example.com`; not `a.co.uk` and
/// `b.co.uk`, whose shared name is a registry's).
pub fn same_site(a: &str, b: &str) -> bool {
    let (a, b) = (a.trim_end_matches('.').to_ascii_lowercase(), b.trim_end_matches('.').to_ascii_lowercase());
    let under = |host: &str, parent: &str| host.strip_suffix(parent).is_some_and(|h| h.ends_with('.'));
    // An address is itself and no other's neighbour.
    if a == b {
        return true;
    }
    if a.parse::<std::net::IpAddr>().is_ok() || b.parse::<std::net::IpAddr>().is_ok() {
        return false;
    }
    // One under the other, when the upper one is someone's (not `uk`, `co.uk`, `github.io`).
    if (under(&a, &b) && !registry(&b)) || (under(&b, &a) && !registry(&a)) {
        return true;
    }
    let parent = |host: &str| host.split_once('.').map(|(_, p)| p.to_string());
    match (parent(&a), parent(&b)) {
        (Some(pa), Some(pb)) if pa == pb => !registry(&pa),
        _ => false,
    }
}

/// The first labels of a mail service's own servers beside its mail server: the only hosts
/// beside it taken for the account's (found in the eighth review: `vps123456.ovh.net` beside
/// `ssl0.ovh.net`, `w0123456.kasserver.com` beside another customer's, are machines anyone rents).
const SERVICE: [&str; 10] = ["caldav", "carddav", "dav", "webdav", "calendar", "contacts", "sync", "mail", "imap", "smtp"];

/// Whether `host` is an account's own, for the account at `email` whose mail server is
/// `mail_host`: its address's domain or a host under it, its mail server, the name it's under,
/// a service's server beside it ([`SERVICE`]: `caldav.fastmail.com` for `imap.fastmail.com`),
/// under the other name of a mail service that has two ([`ALSO`]: `caldav.icloud.com` for
/// `@me.com`), or under the names of a mail server deeper than one level ([`DEEP_MAIL`]:
/// `p42-caldav.icloud.com` for `imap.mail.me.com`, whatever the address's domain).
pub fn accounts_own(email: &str, mail_host: &str, host: &str) -> bool {
    let domain = email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default();
    let mail_host = mail_host.trim().trim_end_matches('.').to_ascii_lowercase();
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let under = |parent: &str| !parent.is_empty() && (host == parent || host.strip_suffix(parent).is_some_and(|h| h.ends_with('.')));
    if host.is_empty() {
        return false;
    }
    if under(&domain) || host == mail_host {
        return true;
    }
    // The name the mail server is under (the provider's own: `ovh.net` for `ssl0.ovh.net`), or a
    // service's server beside it; never what's under it (found in the eighth review: a
    // customer's own `user.<mail server>`, as Uberspace gives), nor any other host beside it
    // (its customers' machines), nor what's further up.
    let parent = mail_host.split_once('.').map(|(_, p)| p).unwrap_or_default();
    let label = host.split_once('.').map(|(l, _)| l).unwrap_or_default();
    if !parent.is_empty() && !registry(parent) && mail_host.parse::<std::net::IpAddr>().is_err() {
        let beside = host.split_once('.').is_some_and(|(_, p)| p == parent);
        if host == parent || (beside && SERVICE.contains(&label)) {
            return true;
        }
    }
    if and_also(&domain)[1] != domain && under(and_also(&domain)[1]) {
        return true;
    }
    let deep = |name: &str| mail_host == name || mail_host.strip_suffix(name).is_some_and(|h| h.ends_with('.'));
    DEEP_MAIL.iter().filter(|(server, _)| deep(server)).any(|(_, names)| names.iter().any(|n| under(n)))
}

/// Whether `name` is one anyone can have a name under, as far as can be told without the list
/// of them: a top-level name, a short second level under a country's ([`SHORT`], but those in
/// [`OWN_SHORT`]) or a longer one known ([`COUNTRY_LONG`]), or one of the widely used ones that
/// give out names to all comers ([`SHARED`], [`SHARED_ANYWHERE`], and any name under one of
/// [`SHARED_DEEP`]).
pub fn registry(name: &str) -> bool {
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    let at_or_under = |s: &str| name == s || name.strip_suffix(s).is_some_and(|h| h.ends_with('.'));
    if SHARED.contains(&name.as_str()) || SHARED_DEEP.iter().any(|s| at_or_under(s)) {
        return true;
    }
    if let Some((label, tld)) = name.split_once('.')
        && !tld.contains('.')
        && SHARED_ANYWHERE.contains(&label)
    {
        return true;
    }
    match name.rsplit_once('.') {
        None => true,
        Some((label, tld)) => {
            tld.len() == 2 && !label.contains('.') && ((label.len() <= SHORT && !OWN_SHORT.contains(&name.as_str())) || COUNTRY_LONG.contains(&label))
        }
    }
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
