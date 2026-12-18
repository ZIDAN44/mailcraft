//! The user's work time on a CalDAV server that schedules (RFC 7953 §7): the
//! `calendar-availability` property of their scheduling inbox, a `VAVAILABILITY` its free/busy
//! answers follow (Nextcloud, Stalwart). SOGo refuses the property; Radicale has no inbox.
//!
//! Every request here goes to the account's own calendar server (the origin its calendars are
//! at), following redirects on that origin alone: an href the server names elsewhere, or a
//! redirect there, is refused, so the password goes nowhere else.

use mailcraft_model::pim::work_hours::WorkHours;

use super::*;

/// The `UID` MailCraft's work time is written with, where the server's had none.
const UID: &str = "mailcraft-work-time";

impl Dav {
    /// A request to `url`, which must be on `home`'s origin, and where it was answered: a
    /// redirect is followed there alone, its method and body kept (found in review: following
    /// none, a home typed without its last slash synced, and its free/busy times, rooms and work
    /// time failed). One elsewhere is said.
    pub(super) fn own(&self, home: &str, method: &str, url: &str, depth: Option<&str>, body: &str) -> Result<(Response, String)> {
        let home = Url::parse(home)?.origin();
        let mut at = Url::parse(url)?;
        for _ in 0..=http::MAX_REDIRECTS {
            let asked = format!("{}{}", at.origin(), at.path);
            let resp = self.own_once(&home, method, &asked, depth, body)?;
            // 303 is for a page about what was asked, not where to ask it.
            let next = if resp.status == 303 { None } else { http::next_hop(&at, &resp)? };
            match next {
                Some(next) if next.origin() == home => at = next,
                None if !(300..400).contains(&resp.status) => return Ok((resp, asked)),
                _ => return Err(NetError::No(format!("the calendar server sent MailCraft elsewhere (HTTP {})", resp.status))),
            }
        }
        Err(NetError::Protocol("too many redirects".into()))
    }

    /// [`Dav::own`], without following: `home` is the origin `url` must be on.
    fn own_once(&self, home: &str, method: &str, url: &str, depth: Option<&str>, body: &str) -> Result<Response> {
        let to = Url::parse(url)?;
        if to.origin() != home {
            return Err(NetError::No(format!("the calendar server named {}, not one of its own: the password isn't sent there", to.origin())));
        }
        if !to.https && !http::is_loopback(&to.host) {
            return Err(NetError::Tls(format!("{url} isn't https: MailCraft won't send the calendar password there")));
        }
        let mut req = Request {
            method: method.into(),
            url: url.into(),
            headers: vec![("Content-Type".into(), "application/xml; charset=utf-8".into())],
            body: body.as_bytes().to_vec(),
            max: MAX_BODY,
        };
        if let Some(d) = depth {
            req = req.header("Depth", d);
        }
        let resp = self.send(&req)?;
        if resp.status == 401 {
            return Err(NetError::Auth("the calendar server refused the user name or password".into()));
        }
        if let Some(why) = self.token_refused(&resp) {
            return Err(NetError::Auth(why));
        }
        Ok(resp)
    }

    /// A one-level PROPFIND of `props` on `url` (on `home`'s origin): what it found, and where it
    /// was answered.
    fn own_props(&self, home: &str, url: &str, props: &str) -> Result<(Vec<Item>, String)> {
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propfind xmlns:d=\"{DAV}\" xmlns:c=\"{CALDAV}\"><d:prop>{props}</d:prop></d:propfind>"
        );
        let (resp, at) = self.own(home, "PROPFIND", url, Some("0"), &body)?;
        if resp.status != 207 {
            return Err(NetError::No(format!("PROPFIND answered HTTP {}", resp.status)));
        }
        Ok((multistatus(&String::from_utf8_lossy(&resp.body)), at))
    }

    /// The href property `name` names, made absolute and kept on `home`'s origin: one elsewhere
    /// is said, and never asked (the password would go there).
    pub(super) fn own_href(&self, home: &str, url: &str, prop: &str, name: &str) -> Result<Option<String>> {
        let (items, answered) = self.own_props(home, url, prop)?;
        let Some(href) = items.iter().find_map(|i| i.hrefs.get(name).and_then(|h| h.first())) else { return Ok(None) };
        let at = absolute(&answered, href)?;
        if Url::parse(&at)?.origin() != Url::parse(home)?.origin() {
            return Err(NetError::No(format!("the calendar server named {at}, not one of its own: the password isn't sent there")));
        }
        Ok(Some(at))
    }

    /// The user's scheduling inbox (RFC 6638 §2.2), from where their calendars are (`home`):
    /// their principal's `schedule-inbox-URL`, both on the server's own origin; `None` when the
    /// server names none.
    pub fn inbox(&self, home: &str) -> Result<Option<String>> {
        let Some(principal) = self.principal(home)? else { return Ok(None) };
        self.own_href(home, &principal, "<c:schedule-inbox-URL/>", "schedule-inbox-url")
    }

    /// The work time the `inbox` keeps, with its availability's `UID`: `None` when it keeps
    /// none; an error for one MailCraft can't hold as a work week (a holiday blocked out beside
    /// it, say), to be left as it is.
    pub fn work_time(&self, home: &str, inbox: &str, now: i64) -> Result<Option<(WorkHours, Option<String>)>> {
        let (items, _) = self.own_props(home, inbox, "<c:calendar-availability/>")?;
        let Some(value) = items.iter().find_map(|i| i.props.get("calendar-availability")).filter(|v| !v.trim().is_empty()) else {
            return Ok(None);
        };
        let work = ical::read_availability(value, now).map_err(NetError::No)?;
        Ok(work.map(|w| (w, ical::availability_uid(value))))
    }

    /// Set the work time the `inbox` keeps to `work`, over whatever it keeps, under the `uid` it
    /// had: the status of a server that wouldn't (`Err` inside: SOGo's 403).
    pub fn set_work_time(&self, home: &str, inbox: &str, work: &WorkHours, uid: Option<&str>, now: i64) -> Result<std::result::Result<(), u16>> {
        let value = ical::write_availability(work, uid.unwrap_or(UID), now);
        let body = format!(
            "<?xml version=\"1.0\" encoding=\"utf-8\"?><d:propertyupdate xmlns:d=\"{DAV}\" xmlns:c=\"{CALDAV}\"><d:set><d:prop><c:calendar-availability>{}</c:calendar-availability></d:prop></d:set></d:propertyupdate>",
            crate::xml::esc(&value)
        );
        let (resp, _) = self.own(home, "PROPPATCH", inbox, None, &body)?;
        Ok(match resp.status {
            // A 207 says how the property went (RFC 4918 §9.2.1).
            207 => proppatch_status(&String::from_utf8_lossy(&resp.body)),
            200 | 204 => Ok(()),
            s => Err(s),
        })
    }
}

/// How a `PROPPATCH`'s multistatus says it went: done when every status it gives (each
/// propstat's, or a response's own) is 2xx and it gives one; else the first that isn't (403,
/// 409, 424…), a refusal (403, 405) first, or 207 when it gives none.
fn proppatch_status(xml: &str) -> std::result::Result<(), u16> {
    let doc = crate::xml::parse(xml);
    let mut responses = Vec::new();
    doc.all("response", &mut responses);
    let code = |s: &crate::xml::El| s.text.split_whitespace().nth(1).and_then(|c| c.parse::<u16>().ok()).unwrap_or(0);
    let mut codes = Vec::new();
    for r in responses {
        let stats: Vec<&crate::xml::El> = r.children("propstat").collect();
        if stats.is_empty() {
            codes.extend(r.child("status").map(code));
        }
        codes.extend(stats.iter().filter_map(|p| p.child("status")).map(code));
    }
    // A refusal (forbidden, not allowed) before a failure that only follows from it (424).
    let refused = codes.iter().find(|c| matches!(c, 403 | 405));
    match refused.or_else(|| codes.iter().find(|c| !(200..300).contains(*c))) {
        Some(c) => Err(*c),
        None if codes.is_empty() => Err(207),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::proppatch_status;

    #[test]
    fn a_property_refused_in_a_multistatus_is_told() {
        let answer = |inner: &str| {
            format!(
                "<d:multistatus xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\"><d:response><d:href>/inbox/</d:href>{inner}</d:response></d:multistatus>"
            )
        };
        let stat = |status: &str| {
            answer(&format!("<d:propstat><d:prop><c:calendar-availability/></d:prop><d:status>HTTP/1.1 {status}</d:status></d:propstat>"))
        };
        assert_eq!(proppatch_status(&stat("200 OK")), Ok(()));
        assert_eq!(proppatch_status(&stat("403 Forbidden")), Err(403));
        let two = "<d:propstat><d:prop><c:x/></d:prop><d:status>HTTP/1.1 424 Failed Dependency</d:status></d:propstat>\
<d:propstat><d:prop><c:calendar-availability/></d:prop><d:status>HTTP/1.1 403 Forbidden</d:status></d:propstat>";
        assert_eq!(proppatch_status(&answer(two)), Err(403), "the refusal, not what failed after it");
        // A response's own status, with no propstat (RFC 4918 §13): refused too.
        assert_eq!(proppatch_status(&answer("<d:status>HTTP/1.1 403 Forbidden</d:status>")), Err(403));
        // Saying nothing isn't saying it was done.
        assert_eq!(proppatch_status(&answer("")), Err(207));
        assert_eq!(proppatch_status("junk"), Err(207));
    }
}
