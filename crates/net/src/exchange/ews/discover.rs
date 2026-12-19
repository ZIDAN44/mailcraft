//! Autodiscover (POX, MS-OXDSCLI): where a mailbox's EWS address is found.

use super::*;

/// Where Autodiscover is asked (POX, MS-OXDSCLI): the domain's `autodiscover.` host, then the
/// domain itself.
pub(super) fn autodiscover_urls(email: &str) -> Vec<String> {
    let domain = email.rsplit_once('@').map(|(_, d)| d.trim().to_ascii_lowercase()).unwrap_or_default();
    if domain.is_empty() || !domain.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return Vec::new();
    }
    vec![format!("https://autodiscover.{domain}/autodiscover/autodiscover.xml"), format!("https://{domain}/autodiscover/autodiscover.xml")]
}

/// What Autodiscover is asked about an address (POX's request).
pub(super) fn autodiscover_request(address: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><Autodiscover xmlns=\"http://schemas.microsoft.com/exchange/autodiscover/outlook/requestschema/2006\">\
         <Request><EMailAddress>{}</EMailAddress><AcceptableResponseSchema>http://schemas.microsoft.com/exchange/autodiscover/outlook/responseschema/2006a</AcceptableResponseSchema></Request></Autodiscover>",
        esc(address)
    )
}

/// Whether the address Autodiscover was asked at is this computer: the user's own server on it,
/// the only one whose answer may name a plain http address (on this computer too).
pub(super) fn asked_here(url: &str) -> bool {
    http::Url::parse(url).is_ok_and(|u| http::is_loopback(&u.host))
}

/// The EWS address in an Autodiscover answer (the outside one first), or the address to ask
/// about instead (a redirect). `here`: the answer is from a server on this computer
/// ([`asked_here`]); one from the network never names anything but https. For the account
/// `email`, on its own site or Microsoft 365's ([`ews_host_ok`]), or anywhere once the server
/// that answered asked for the account's password and took it (`signed`): any host that
/// answers for the domain (a forged DNS answer's) could otherwise name a server elsewhere,
/// which then had the password (found in review).
pub(super) fn autodiscover_answer(xml: &str, here: bool, email: &str, signed: bool) -> (Option<String>, Option<String>) {
    let doc = parse(xml);
    let Some(account) = doc.find("Account") else { return (None, None) };
    if account.text_of("Action") == Some("redirectAddr") {
        return (None, account.text_of("RedirectAddr").map(|r| r.trim().to_string()));
    }
    let protocols: Vec<&El> = account.children("Protocol").collect();
    let url = ["EXPR", "EXCH", "WEB"]
        .iter()
        .find_map(|kind| protocols.iter().find(|p| p.text_of("Type") == Some(kind)).and_then(|p| p.text_of("EwsUrl")))
        .map(|u| u.trim().to_string())
        // https, where it may be; plain http only to this computer, and only when a server on it
        // says so.
        .filter(|u| http::Url::parse(u).is_ok_and(|p| (p.https && (signed || ews_host_ok(email, &p.host))) || (here && http::is_loopback(&p.host))));
    (url, None)
}

/// Whether an EWS address on `host` may be taken from any Autodiscover answer for the account
/// `email`: on its address's site, or one of Microsoft 365's own (`outlook.office365.com`,
/// `*.outlook.com`), whose servers a Microsoft 365 mailbox signs in to anyway.
pub(super) fn ews_host_ok(email: &str, host: &str) -> bool {
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let mine = domain_of(email);
    let microsoft = host == "outlook.office365.com" || host.strip_suffix(".outlook.com").is_some_and(|h| !h.is_empty() && !h.ends_with('.'));
    microsoft || (!mine.is_empty() && !host.is_empty() && http::same_site(&mine, &host))
}

/// Whether the EWS address `url`, kept by an earlier version for the account `email` from an
/// answer nothing is known of now, is one any answer may name ([`ews_host_ok`]).
pub(crate) fn kept_url_ok(email: &str, url: &str) -> bool {
    http::Url::parse(url).is_ok_and(|p| p.https && ews_host_ok(email, &p.host))
}

/// The domain of an address, lower case.
fn domain_of(address: &str) -> String {
    address.rsplit_once('@').map(|(_, d)| d.trim().trim_end_matches('.').to_ascii_lowercase()).unwrap_or_default()
}

/// Whether the address an Autodiscover answer sends MailCraft on to (`to`) is at the account's
/// (`email`) own domain, or one of its site's: the next servers asked, and signed in to with the
/// account's password, are that domain's.
pub(super) fn same_domain(email: &str, to: &str) -> bool {
    let (mine, theirs) = (domain_of(email), domain_of(to));
    !mine.is_empty() && !theirs.is_empty() && http::same_site(&mine, &theirs)
}

/// Whether Autodiscover goes on to the address `to` it was sent on to for the account `email`:
/// within the account's domain ([`same_domain`]), or to a Microsoft 365 tenant's address
/// (`tenant.mail.onmicrosoft.com`, as a hybrid Exchange organisation's own Autodiscover sends a
/// mailbox moved to Microsoft 365 on to): Microsoft names every server under it, and they're the
/// servers a Microsoft 365 mailbox signs in to anyway.
pub(super) fn goes_on_to(email: &str, to: &str) -> bool {
    let theirs = domain_of(to);
    same_domain(email, to) || theirs.strip_suffix(".onmicrosoft.com").is_some_and(|t| !t.is_empty() && !t.ends_with('.'))
}

/// Find a mailbox's EWS address with Autodiscover, signed in as the account. `base`: where to
/// ask instead of the usual addresses (tests).
pub fn autodiscover(email: &str, user: &str, password: &str, base: Option<&str>) -> Result<String> {
    autodiscover_as(email, user, password, base, None)
}

/// [`autodiscover`], naming itself `agent` to the servers asked.
pub fn autodiscover_as(email: &str, user: &str, password: &str, base: Option<&str>, agent: Option<&str>) -> Result<String> {
    let mut address = email.to_string();
    for _ in 0..3 {
        let body = autodiscover_request(&address);
        let urls = base.map_or_else(|| autodiscover_urls(&address), |b| vec![b.to_string()]);
        let mut redirect = None;
        let mut last = NetError::No("Autodiscover found no Exchange server for this address".into());
        for url in urls {
            let c = match Client::new(&url, user, password, email) {
                Ok(c) => c.with_agent(agent),
                Err(e) => {
                    last = e;
                    continue;
                }
            };
            match c.post(body.clone().into_bytes()) {
                Ok(resp) if resp.ok() => {
                    match autodiscover_answer(&String::from_utf8_lossy(&resp.body), asked_here(&url), email, c.asked_sign_in()) {
                        (Some(url), _) => return Ok(url),
                        (None, Some(r)) => {
                            redirect = Some(r);
                            break;
                        }
                        _ => {}
                    }
                }
                Ok(resp) => last = NetError::Protocol(format!("Autodiscover answered HTTP {}", resp.status)),
                Err(NetError::Auth(m)) => return Err(NetError::Auth(m)),
                Err(e) => last = e,
            }
        }
        match redirect {
            Some(r) if r != address && r.contains('@') => {
                if !goes_on_to(email, &r) {
                    return Err(NetError::No(format!(
                        "Autodiscover sent MailCraft on to an address at {}, another domain: the password isn't sent there",
                        r.rsplit_once('@').map_or("", |(_, d)| d.trim())
                    )));
                }
                address = r;
            }
            _ => return Err(last),
        }
    }
    Err(NetError::No("Autodiscover sent MailCraft round in circles".into()))
}
