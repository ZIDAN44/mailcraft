//! Whether two hosts are one site's: a sign-in kept to the site it was given for (a redirect, an
//! address a server names), as far as can be told without the list of public suffixes.

/// Whether hosts `a` and `b` are one site's: the same, one under the other, or two under one
/// name that isn't a registry's (`api.example.com` and `www.example.com`; not `a.co.uk` and
/// `b.co.uk`, whose shared name is taken for a registry's: two letters after three at most).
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

/// Whether `name` is one anyone can have a name under, as far as can be told without the list
/// of them: a top-level name, a country's second level (`co.uk`, `com.au`: two letters after
/// three at most), or one of the widely used ones that give out names to all comers.
pub fn registry(name: &str) -> bool {
    const SHARED: [&str; 16] = [
        "github.io",
        "gitlab.io",
        "pages.dev",
        "workers.dev",
        "herokuapp.com",
        "azurewebsites.net",
        "cloudfront.net",
        "amazonaws.com",
        "duckdns.org",
        "dyndns.org",
        "no-ip.org",
        "netlify.app",
        "vercel.app",
        "web.app",
        "firebaseapp.com",
        "blogspot.com",
    ];
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    match name.rsplit_once('.') {
        None => true,
        Some((label, tld)) => (tld.len() == 2 && label.len() <= 3 && !label.contains('.')) || SHARED.contains(&name.as_str()),
    }
}
