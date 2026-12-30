//! Nextcloud all-in-one autodiscovery for MailCraft.
//!
//! Normalizes a Nextcloud instance URL (for example `https://cloud.example.com` or
//! `https://cloud.example.com/remote.php/dav`), probes `/.well-known/caldav` and
//! `/.well-known/carddav` with HTTP Basic authentication (app password or account password),
//! follows redirects on the same host/site, and derives default IMAP/SMTP host hints when the
//! user enables Mail alongside Calendar & Tasks and Contacts.

use mailcraft_model::base64;

use crate::http::{self, Request, Url};
use crate::{NetError, Result};

/// Maximum response body read when probing Nextcloud discovery endpoints.
const MAX_BODY: usize = 256 << 10;

/// Maximum redirects followed for a `/.well-known/` probe.
const MAX_REDIRECTS: usize = 4;

/// Which Nextcloud services the user wants to configure.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NextcloudServices {
    pub mail: bool,
    pub calendar: bool,
    pub contacts: bool,
}

impl Default for NextcloudServices {
    fn default() -> Self {
        Self { mail: true, calendar: true, contacts: true }
    }
}

/// Discovered endpoints and suggested mail server hosts for a Nextcloud account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NextcloudEndpoints {
    /// Normalized instance base URL (e.g. `https://cloud.example.com`).
    pub base_url: String,
    /// CalDAV endpoint URL when `services.calendar` is enabled.
    pub caldav_url: Option<String>,
    /// CardDAV endpoint URL when `services.contacts` is enabled.
    pub carddav_url: Option<String>,
    /// Suggested IMAP host when `services.mail` is enabled.
    pub imap_host: Option<String>,
    /// Suggested SMTP host when `services.mail` is enabled.
    pub smtp_host: Option<String>,
}

/// Normalize a user-supplied Nextcloud URL.
///
/// Accepts bare hostnames (`cloud.example.com`), `https://` URLs, or full DAV URLs
/// (`https://cloud.example.com/remote.php/dav`). Plain `http://` is permitted only for
/// loopback hosts (`localhost`, `127.0.0.1`, `::1`).
pub fn normalize_base_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return Err(NetError::Bad("Nextcloud server address is required".into()));
    }
    let with_scheme = if trimmed.contains("://") { trimmed.to_string() } else { format!("https://{trimmed}") };
    let parsed = Url::parse(&with_scheme)?;
    if !parsed.https && !http::is_loopback(&parsed.host) {
        return Err(NetError::Refused("Nextcloud server address must use https:// (except localhost)".into()));
    }
    let path = parsed.path.split('?').next().unwrap_or("/").trim_end_matches('/');
    // If the user pasted `/remote.php/dav` (or a subpath beneath it), strip it back to the instance root.
    let base_path = match path.find("/remote.php/dav") {
        Some(idx) => path.get(..idx).unwrap_or(""),
        None if path == "/" => "",
        None => path,
    };
    Ok(format!("{}{base_path}", parsed.origin()))
}

/// Canonical Nextcloud DAV endpoint for a normalized instance base URL.
pub fn dav_url(base_url: &str) -> String {
    format!("{}/remote.php/dav", base_url.trim_end_matches('/'))
}

/// Discover Nextcloud CalDAV/CardDAV endpoints (and suggest IMAP/SMTP hosts when mail is enabled).
pub fn discover(base_raw: &str, email: &str, username: &str, password: &str, services: NextcloudServices) -> Result<NextcloudEndpoints> {
    let base_url = normalize_base_url(base_raw)?;
    let user = if username.trim().is_empty() { email.trim() } else { username.trim() };
    let auth = format!("Basic {}", base64::encode(format!("{user}:{password}").as_bytes()));
    let base_parsed = Url::parse(&base_url)?;

    let caldav_url = if services.calendar { Some(probe_well_known(&base_url, &base_parsed.host, "/.well-known/caldav", &auth)?) } else { None };
    let carddav_url = if services.contacts { Some(probe_well_known(&base_url, &base_parsed.host, "/.well-known/carddav", &auth)?) } else { None };

    let (imap_host, smtp_host) = if services.mail {
        let suggested = suggest_mail_host(email, &base_parsed.host);
        (Some(suggested.clone()), Some(suggested))
    } else {
        (None, None)
    };

    Ok(NextcloudEndpoints { base_url, caldav_url, carddav_url, imap_host, smtp_host })
}

/// Suggest an IMAP/SMTP hostname from the account's email domain, falling back to the Nextcloud host.
fn suggest_mail_host(email: &str, nc_host: &str) -> String {
    let domain = mailcraft_model::lookalike::domain_of(email);
    if !domain.is_empty() { format!("mail.{domain}") } else { nc_host.to_string() }
}

/// Probe a Nextcloud `/.well-known/*` endpoint with `PROPFIND`, following same-site redirects.
///
/// Falls back to `{base}/remote.php/dav` if the server returns 404 or 405 (common on reverse
/// proxies without `/.well-known/` rewrite rules). Returns `NetError::Auth` on 401.
fn probe_well_known(base_url: &str, allowed_host: &str, path: &str, auth: &str) -> Result<String> {
    let mut url = format!("{base_url}{path}");
    for _ in 0..=MAX_REDIRECTS {
        let req = Request {
            method: "PROPFIND".into(),
            url: url.clone(),
            headers: vec![("Authorization".into(), auth.into()), ("Depth".into(), "0".into()), ("Content-Type".into(), "application/xml".into())],
            body: Vec::new(),
            max: MAX_BODY,
        };
        let resp = http::send(&req)?;
        match resp.status {
            401 => return Err(NetError::Auth("Nextcloud refused the user name or app password".into())),
            301 | 302 | 303 | 307 | 308 => {
                let Some(loc) = resp.header("location") else {
                    return Ok(dav_url(base_url));
                };
                let current = Url::parse(&url)?;
                let next = current.join(loc)?;
                // Never forward credentials off-site or downgrade HTTPS to plain HTTP.
                if !http::same_site(&next.host, allowed_host) || (!next.https && !http::is_loopback(&next.host)) {
                    return Err(NetError::Refused(format!("refused cross-site redirect to {}", next.host)));
                }
                url = format!("{}{}", next.origin(), next.path);
            }
            404 | 405 => return Ok(dav_url(base_url)),
            200..=299 => return Ok(url),
            other => return Err(NetError::No(format!("Nextcloud returned HTTP {other} for {path}"))),
        }
    }
    Ok(dav_url(base_url))
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn spawn_server(handler: impl Fn(String) -> String + Send + 'static) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            for stream in listener.incoming().take(4) {
                let Ok(mut s) = stream else { break };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let resp = handler(req);
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[test]
    fn normalizes_nextcloud_urls() {
        assert_eq!(normalize_base_url("cloud.example.com").unwrap(), "https://cloud.example.com");
        assert_eq!(normalize_base_url("https://cloud.example.com/").unwrap(), "https://cloud.example.com");
        assert_eq!(normalize_base_url("https://cloud.example.com/remote.php/dav/").unwrap(), "https://cloud.example.com");
        assert_eq!(normalize_base_url("https://cloud.example.com/nextcloud/remote.php/dav").unwrap(), "https://cloud.example.com/nextcloud");
        assert_eq!(normalize_base_url("http://127.0.0.1:8080/").unwrap(), "http://127.0.0.1:8080");
        assert!(normalize_base_url("http://cloud.example.com").is_err());
        assert!(normalize_base_url("   ").is_err());
    }

    #[test]
    fn discovers_endpoints_through_well_known_redirects() {
        let (base, _h) = spawn_server(|req| {
            let first = req.lines().next().unwrap_or("");
            if first.contains("/.well-known/caldav") || first.contains("/.well-known/carddav") {
                "HTTP/1.1 301 Moved Permanently\r\nLocation: /remote.php/dav/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            } else {
                "HTTP/1.1 207 Multi-Status\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string()
            }
        });
        let ep = discover(&base, "alice@example.org", "alice", "app-pw", NextcloudServices::default()).unwrap();
        assert_eq!(ep.base_url, base);
        assert_eq!(ep.caldav_url.as_deref(), Some(format!("{base}/remote.php/dav/").as_str()));
        assert_eq!(ep.carddav_url.as_deref(), Some(format!("{base}/remote.php/dav/").as_str()));
        assert_eq!(ep.imap_host.as_deref(), Some("mail.example.org"));
        assert_eq!(ep.smtp_host.as_deref(), Some("mail.example.org"));
    }

    #[test]
    fn falls_back_to_remote_php_dav_on_404_and_respects_service_toggles() {
        let (base, _h) = spawn_server(|_| "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string());
        let services = NextcloudServices { mail: false, calendar: true, contacts: false };
        let ep = discover(&base, "alice@example.org", "alice", "app-pw", services).unwrap();
        assert_eq!(ep.caldav_url.as_deref(), Some(format!("{base}/remote.php/dav").as_str()));
        assert_eq!(ep.carddav_url, None);
        assert_eq!(ep.imap_host, None);
        assert_eq!(ep.smtp_host, None);
    }

    #[test]
    fn reports_auth_error_on_401() {
        let (base, _h) = spawn_server(|_| "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_string());
        let services = NextcloudServices { mail: false, calendar: true, contacts: false };
        let err = discover(&base, "alice@example.org", "alice", "wrong", services).unwrap_err();
        assert!(matches!(err, NetError::Auth(_)), "expected Auth error, got {err:?}");
    }
}
