//! The fake server's requests: each read, signed in (Basic, or Digest when set to), and answered.

use std::io::BufReader;
use std::net::TcpStream;

use super::*;
use crate::fakes::http;

/// A request: what the server heeds of it.
pub(super) struct Request {
    method: String,
    path: String,
    /// The `Authorization` header, as given.
    given: String,
    /// Signed in with the right Basic credentials.
    basic_ok: bool,
    /// Signed in with the right Bearer token.
    bearer_ok: bool,
    if_match: Option<String>,
    if_none: bool,
    /// A `MOVE`'s `Destination` (its path), and whether it may go over an item (`Overwrite`).
    destination: String,
    overwrite: bool,
    /// The `Originator` and `Recipient` headers of a free/busy query (RFC 6638's draft's).
    originator: String,
    recipient: String,
    body: String,
}

/// An answer: its status line's code and text, its headers, its body.
pub(super) type Reply = (&'static str, Vec<(&'static str, String)>, String);

pub(super) fn reply(status: &'static str) -> Reply {
    (status, Vec::new(), String::new())
}

/// The connection's request; `None` when it's closed before one came.
pub(super) fn read_request(s: &TcpStream, auth: &str, bearer: Option<&str>) -> Option<Request> {
    let r = http::read_request(&mut BufReader::new(s.try_clone().ok()?))?;
    let given = r.header("authorization").unwrap_or_default().to_string();
    let bearer_ok = bearer.is_some_and(|token| given == format!("Bearer {token}"));
    Some(Request {
        basic_ok: given == auth,
        bearer_ok,
        given,
        if_match: r.header("if-match").map(str::to_string),
        if_none: r.header("if-none-match").is_some(),
        destination: r
            .header("destination")
            .map(|d| d.split_once("://").and_then(|(_, rest)| rest.find('/').map(|i| rest[i..].to_string())).unwrap_or_else(|| d.to_string()))
            .unwrap_or_default(),
        overwrite: !r.header("overwrite").is_some_and(|o| o.eq_ignore_ascii_case("F")),
        originator: r.header("originator").unwrap_or_default().to_string(),
        recipient: r.header("recipient").unwrap_or_default().to_string(),
        body: String::from_utf8_lossy(&r.body).to_string(),
        method: r.method,
        path: r.target,
    })
}

impl Data {
    /// One request, logged: refused without the right sign-in (a Digest challenge, stale when
    /// the password was right for a nonce gone, or Bearer if set), else answered.
    pub(super) fn answer(&mut self, r: &Request) -> Reply {
        self.log.push(format!("{} {}", r.method, r.path));
        if !r.given.is_empty() {
            self.offered += 1;
        }
        // The right token, without the permission (Google's answer, RFC 6750 §3.1).
        let contacts = r.path.starts_with("/dav/card/");
        if self.contacts_reject_token && contacts && r.bearer_ok {
            self.refused += 1;
            return ("401 Unauthorized", vec![("WWW-Authenticate", "Bearer realm=\"fake\", error=\"invalid_token\"".to_string())], String::new());
        }
        let lacks = self.bearer_forbidden || if contacts { self.bearer_lacks_contacts } else { self.bearer_lacks_calendars };
        if lacks && r.bearer_ok {
            self.refused += 1;
            let scope = if contacts { "carddav" } else { "calendar" };
            let challenge = format!("Bearer realm=\"fake\", error=\"insufficient_scope\", scope=\"https://www.googleapis.com/auth/{scope}\"");
            return ("403 Forbidden", vec![("WWW-Authenticate", challenge)], String::new());
        }
        let mut authorized = r.basic_ok || (self.bearer.is_some() && r.bearer_ok);
        if let Some(nonce) = self.digest.clone() {
            authorized = digest_ok(&r.given, &r.method, &r.path, &nonce);
            if !authorized {
                // The right password with a nonce no longer current: stale, as RFC 7616 says.
                let old = crate::dav::digest::challenges(&r.given)
                    .into_iter()
                    .next()
                    .and_then(|(_, p)| p.into_iter().find(|(k, _)| k == "nonce"))
                    .map(|(_, v)| v);
                let stale = old.is_some_and(|o| o != nonce && digest_ok(&r.given, &r.method, &r.path, &o));
                let challenge = format!(
                    "Basic realm=\"fake\", Digest realm=\"fake\", qop=\"auth\", nonce=\"{nonce}\"{}",
                    if stale { ", stale=true" } else { "" }
                );
                self.refused += 1;
                return ("401 Unauthorized", vec![("WWW-Authenticate", challenge)], String::new());
            }
        }
        let open = self.open_principals && !["/dav/cal/", "/dav/card/"].iter().any(|home| r.path.starts_with(home));
        if !authorized && !open {
            let challenge = if self.bearer.is_some() { "Bearer realm=\"fake\"" } else { "Basic realm=\"fake\"" };
            return ("401 Unauthorized", vec![("WWW-Authenticate", challenge.to_string())], String::new());
        }
        if matches!(r.method.as_str(), "PROPFIND" | "REPORT") && self.unreadable.iter().any(|p| r.path.starts_with(p.as_str())) {
            return reply("403 Forbidden");
        }
        if let Some(to) = self.moved.get(&r.path).filter(|_| matches!(r.method.as_str(), "PROPFIND" | "PROPPATCH")) {
            return ("301 Moved Permanently", vec![("Location", to.clone())], String::new());
        }
        match r.method.as_str() {
            "OPTIONS" => {
                let dav = if self.schedules { "1, 2, access-control, calendar-access, calendar-auto-schedule" } else { "1, 2, 3, calendar-access" };
                ("200 OK", vec![("DAV", dav.into())], String::new())
            }
            "PROPFIND" => self.propfind(&r.path, &r.body),
            "POST" if self.schedules && r.path == OUTBOX => self.free_busy_query(r),
            "PROPPATCH" if self.schedules && r.path == INBOX => self.set_availability(&r.body),
            "REPORT" => self.report(&r.path, &r.body),
            "PUT" => self.put_item(r),
            "DELETE" if self.refuses_delete => reply("403 Forbidden"),
            "DELETE" => self.delete_item(&r.path, r.if_match.as_deref()),
            "MOVE" => self.move_item(r),
            // A task list made (issue #294): the one the fake keeps, when it has none.
            "MKCALENDAR" if r.path == TASKS && r.body.contains("VTODO") => match self.task_list {
                Some(_) => reply("405 Method Not Allowed"),
                None => {
                    self.task_list = Some(false);
                    self.ctag += 1;
                    reply("201 Created")
                }
            },
            "MKCALENDAR" => reply("403 Forbidden"),
            _ => reply("404 Not Found"),
        }
    }

    /// The well-known redirect, the principal and its homes, the collections and their items.
    fn propfind(&self, path: &str, body: &str) -> Reply {
        let found = |body: String| ("207 Multi-Status", Vec::new(), body);
        // A tag it can't give fails the whole answer, the home's listing too.
        if (body.contains("getctag") || body.contains("sync-token")) && self.broken_tag.as_deref().is_some_and(|b| b.starts_with(path)) {
            return reply("500 Internal Server Error");
        }
        #[cfg(test)]
        if path.starts_with("/caldav/v2/") {
            return self.google(path, body);
        }
        match path {
            // Who the user is, asked alone of their calendars' home (as MailCraft finds the outbox).
            "/dav/cal/" if body.contains("current-user-principal") && !body.contains("resourcetype") => found(multistatus(&[response(
                "/dav/cal/",
                &format!("<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>", esc(&self.principal())),
            )])),
            // Its outbox, when it schedules (RFC 6638 §2.1).
            "/dav/principals/me/" if body.contains("schedule-outbox-URL") => {
                let at = self.outbox_elsewhere.clone().unwrap_or_else(|| OUTBOX.into());
                let outbox = if self.schedules {
                    format!("<c:schedule-outbox-URL><d:href>{}</d:href></c:schedule-outbox-URL>", esc(&at))
                } else {
                    String::new()
                };
                found(multistatus(&[response("/dav/principals/me/", &outbox)]))
            }
            // Its inbox, and the default calendar the inbox names (§9.2), when it schedules.
            "/dav/principals/me/" if body.contains("schedule-inbox-URL") => {
                let at = self.inbox_elsewhere.clone().unwrap_or_else(|| INBOX.into());
                let inbox = if self.schedules {
                    format!("<c:schedule-inbox-URL><d:href>{}</d:href></c:schedule-inbox-URL>", esc(&at))
                } else {
                    String::new()
                };
                found(multistatus(&[response("/dav/principals/me/", &inbox)]))
            }
            // Its work time, in CDATA as Stalwart gives it.
            INBOX if self.schedules && body.contains("calendar-availability") => {
                let kept = self.availability.as_ref().map(|a| format!("<c:calendar-availability><![CDATA[{a}]]></c:calendar-availability>"));
                found(multistatus(&[response(INBOX, &kept.unwrap_or_default())]))
            }
            INBOX if self.schedules && body.contains("schedule-default-calendar-URL") => found(multistatus(&[response(
                INBOX,
                &format!("<c:schedule-default-calendar-URL><d:href>{CAL}</d:href></c:schedule-default-calendar-URL>"),
            )])),
            "/.well-known/caldav" | "/.well-known/carddav" => {
                ("301 Moved", vec![("Location", self.well_known_to.clone().unwrap_or_else(|| "/dav/".into()))], String::new())
            }
            "/dav/" => found(multistatus(&[response(
                "/dav/",
                &format!("<d:current-user-principal><d:href>{}</d:href></d:current-user-principal>", esc(&self.principal())),
            )])),
            "/dav/principals/me/" => {
                let props = "<c:calendar-home-set><d:href>/dav/cal/</d:href></c:calendar-home-set><card:addressbook-home-set><d:href>/dav/card/</d:href></card:addressbook-home-set>";
                let props = if self.contacts_only { &props[props.find("<card:").unwrap()..] } else { props };
                found(multistatus(&[response("/dav/principals/me/", props)]))
            }
            "/dav/cal/" | "/dav/card/" => {
                let (kind, child, name) = if path == "/dav/cal/" { ("<c:calendar/>", CAL, "Work") } else { ("<card:addressbook/>", BOOK, "Studio") };
                let comps = |c: &[&str]| -> String {
                    let names: String = c.iter().map(|n| format!("<c:comp name=\"{n}\"/>")).collect();
                    format!("<c:supported-calendar-component-set>{names}</c:supported-calendar-component-set>")
                };
                // Its colour in Apple's namespace, under a prefix of its own as Nextcloud's.
                let color = |href: &str| {
                    self.colors
                        .get(href)
                        .map(|c| format!("<x1:calendar-color xmlns:x1=\"http://apple.com/ns/ical/\">{}</x1:calendar-color>", esc(c)))
                        .unwrap_or_default()
                };
                let tag = if body.contains("getctag") { format!("<cs:getctag>{}</cs:getctag>", self.ctag) } else { String::new() };
                let col = |kind: &str, name: &str, write: bool, comps: String, href: &str| {
                    format!(
                        "<d:resourcetype><d:collection/>{kind}</d:resourcetype><d:displayname>{name}</d:displayname>{tag}<d:current-user-privilege-set><d:privilege><d:{}/></d:privilege></d:current-user-privilege-set>{comps}{}",
                        if write { "write" } else { "read" },
                        color(href)
                    )
                };
                let says = if path == "/dav/cal/" && self.cal_tasks { comps(&["VEVENT", "VTODO"]) } else { String::new() };
                let named = format!("{}{child}", self.collections_elsewhere.as_deref().unwrap_or_default());
                let mut rs =
                    vec![response(path, "<d:resourcetype><d:collection/></d:resourcetype>"), response(&named, &col(kind, name, true, says, child))];
                if path == "/dav/cal/" && self.home {
                    rs.push(response(HOME, &col(kind, "Home", true, String::new(), HOME)));
                }
                if let (true, Some(read_only)) = (path == "/dav/cal/", self.task_list) {
                    rs.push(response(TASKS, &col(kind, "Tasks", !read_only, comps(&["VTODO"]), TASKS)));
                }
                found(multistatus(&rs))
            }
            // One item, its etag (as MailCraft asks after a MOVE that didn't say it).
            p if self.items.contains_key(p) => {
                let etag = self.items.get(p).map(|(e, _)| e.clone()).unwrap_or_default();
                found(multistatus(&[response(p, &format!("<d:getetag>{}</d:getetag>", esc(&etag)))]))
            }
            p if (p == CAL || p == BOOK || p == TASKS || (p == HOME && self.home)) && body.contains("getctag") => {
                found(multistatus(&[response(p, &format!("<cs:getctag>{}</cs:getctag>", self.ctag))]))
            }
            p if p == CAL || p == BOOK || p == TASKS || (p == HOME && self.home) => {
                let mut rs = vec![response(p, "<d:resourcetype><d:collection/></d:resourcetype>")];
                for (href, (etag, _)) in self.items.iter().filter(|(h, _)| h.starts_with(p)) {
                    rs.push(response(href, &format!("<d:getetag>{}</d:getetag><d:resourcetype/>", esc(etag))));
                }
                found(multistatus(&rs))
            }
            _ => reply("404 Not Found"),
        }
    }

    /// The user's principal as it's named: on another server's origin, when asked to.
    fn principal(&self) -> String {
        format!("{}/dav/principals/me/", self.principal_elsewhere.as_deref().unwrap_or_default())
    }

    /// An item's href as a report names it: on another server's origin, when asked to.
    fn named(&self, href: &str) -> String {
        format!("{}{href}", self.items_elsewhere.as_deref().unwrap_or_default())
    }

    /// A calendar-query by uid, or a multiget of the items named.
    fn report(&self, p: &str, body: &str) -> Reply {
        // A control character XML 1.0 doesn't allow: not well-formed, refused, as Radicale does.
        if body.contains(|c: char| c < ' ' && !matches!(c, '\t' | '\n' | '\r')) {
            return reply("400 Bad Request");
        }
        if p == CAL && body.contains("calendar-query") {
            // By uid: its text-match finds the uid inside longer ones too, as RFC 4791's does.
            let query = crate::xml::parse(body);
            let wanted = query.find("text-match").map(|t| t.text.as_str());
            let mut rs = Vec::new();
            for (href, (etag, data)) in self.items.iter().filter(|(h, _)| h.starts_with(p)) {
                if !self.no_uid_search && wanted.is_some_and(|w| uid_of(data).is_some_and(|u| u.contains(w))) {
                    rs.push(response(&self.named(href), &format!("<d:getetag>{}</d:getetag>", esc(etag))));
                }
            }
            return ("207 Multi-Status", Vec::new(), multistatus(&rs));
        }
        // (An item at SOGo's kind of address is in a folder of its own.)
        let sogo = p.trim_end_matches('/') == format!("{CAL}SOGo");
        if !sogo && p != CAL && p != BOOK && p != TASKS && !(p == HOME && self.home) && !self.at_google(p) {
            return reply("404 Not Found");
        }
        let field = if p == BOOK { "card:address-data" } else { "c:calendar-data" };
        let mut rs = Vec::new();
        for href in body.split("<d:href>").skip(1).filter_map(|x| x.split("</d:href>").next()) {
            if let Some((etag, data)) = self.items.get(href) {
                rs.push(response(&self.named(href), &format!("<d:getetag>{}</d:getetag><{field}>{}</{field}>", esc(etag), esc(data))));
            }
        }
        ("207 Multi-Status", Vec::new(), multistatus(&rs))
    }

    /// An item stored, as its conditions allow: refused where the user may not change it, or
    /// (409) where its uid is another item's in the collection, as SOGo does.
    fn put_item(&mut self, r: &Request) -> Reply {
        let p = r.path.as_str();
        if self.forbidden.iter().any(|f| f == p) {
            return reply("403 Forbidden");
        }
        if let Some(status) = self.refuses_guests
            && r.body.contains("ORGANIZER")
            && self.items.get(p).is_some_and(|(_, v)| !v.contains("ORGANIZER"))
        {
            return reply(status);
        }
        let taken = !self.items.contains_key(p)
            && uid_of(&r.body).is_some_and(|u| {
                let folder = p.rsplit_once('/').map_or("", |(f, _)| f);
                self.items.iter().any(|(h, (_, v))| h.rsplit_once('/').map_or("", |(f, _)| f) == folder && uid_of(v).as_ref() == Some(&u))
            });
        if taken {
            return ("409 Conflict", Vec::new(), "<D:error xmlns:D=\"DAV:\">Event UID already in use.</D:error>".into());
        }
        let current = self.items.get(p).map(|(e, _)| e.clone());
        let ok = match (&current, &r.if_match, r.if_none) {
            (Some(_), _, true) => self.overwrites,
            (Some(c), Some(m), _) => c == m,
            (None, Some(_), _) => false,
            _ => true,
        };
        if ok {
            if let Some((_, old)) = self.items.get(p) {
                self.sogo_answers(p, answer_in(old), answer_in(&r.body));
            }
            let etag = self.put(p, &r.body);
            ("201 Created", vec![("ETag", etag)], String::new())
        } else {
            reply("412 Precondition Failed")
        }
    }

    /// SOGo's way (an item whose path has `/SOGo/`), as a Mailcow showed it: an answer of the
    /// user's changed in a meeting's copy it has, or the copy deleted, is mailed to the organizer,
    /// whatever the copy or the request says; nothing for a copy that was no meeting.
    fn sogo_answers(&mut self, path: &str, was: Option<String>, now: Option<String>) {
        if let (Some(was), Some(now)) = (was, now)
            && path.contains("/SOGo/")
            && was != now
        {
            self.mailed.push(now);
        }
    }

    /// A free/busy query (RFC 6638 §5): each `ATTENDEE`'s busy times, or that they're unknown.
    fn free_busy_query(&mut self, r: &Request) -> Reply {
        self.queries.push((r.originator.clone(), r.recipient.clone(), r.body.clone()));
        let mut responses = String::new();
        for who in r.body.lines().filter_map(|l| l.trim().strip_prefix("ATTENDEE:mailto:")) {
            let answer = match self.free_busy.get(who) {
                Some(lines) => format!(
                    "<c:request-status>2.0;Success</c:request-status><c:calendar-data>BEGIN:VCALENDAR\r\nMETHOD:REPLY\r\nBEGIN:VFREEBUSY\r\n{}END:VFREEBUSY\r\nEND:VCALENDAR\r\n</c:calendar-data>",
                    esc(lines)
                ),
                None => "<c:request-status>3.7;Invalid calendar user</c:request-status>".into(),
            };
            responses.push_str(&format!("<c:response><c:recipient><d:href>mailto:{}</d:href></c:recipient>{answer}</c:response>", esc(who)));
        }
        let body = format!(
            "<?xml version=\"1.0\"?><c:schedule-response xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\">{responses}</c:schedule-response>"
        );
        ("200 OK", vec![("Content-Type", "application/xml".into())], body)
    }

    /// A work time set on the inbox (`PROPPATCH`, RFC 7953 §7.2.4): kept and said so, or refused
    /// (403) as SOGo refuses it, or failed.
    fn set_availability(&mut self, body: &str) -> Reply {
        if let Some(status) = self.refuses_availability {
            return reply(status);
        }
        let doc = crate::xml::parse(body);
        let Some(value) = doc.find("calendar-availability") else { return reply("400 Bad Request") };
        self.availability = Some(value.text.clone());
        ("207 Multi-Status", Vec::new(), multistatus(&[response(INBOX, "<c:calendar-availability/>")]))
    }

    /// A `MOVE` (RFC 4918 §9.9) to another calendar: kept as it is under its new name, refused
    /// over an item there with `Overwrite: F` (412), or when the server moves nothing (405).
    fn move_item(&mut self, r: &Request) -> Reply {
        if self.no_moves {
            return reply("405 Method Not Allowed");
        }
        let (from, to) = (r.path.as_str(), r.destination.as_str());
        if self.forbidden.iter().any(|f| f == from) {
            return reply("403 Forbidden");
        }
        let Some((etag, _)) = self.items.get(from) else { return reply("404 Not Found") };
        if r.if_match.as_deref().is_some_and(|m| m != etag) || (!r.overwrite && self.items.contains_key(to)) {
            return reply("412 Precondition Failed");
        }
        let Some(item) = self.items.remove(from) else { return reply("404 Not Found") };
        self.items.insert(to.to_string(), item);
        self.ctag += 1;
        reply("201 Created")
    }

    fn delete_item(&mut self, p: &str, if_match: Option<&str>) -> Reply {
        if self.forbidden.iter().any(|f| f == p) {
            return reply("403 Forbidden");
        }
        // Changed since the version named (RFC 7232): left as it is.
        if let (Some(m), Some((etag, _))) = (if_match, self.items.get(p))
            && m != etag
        {
            return reply("412 Precondition Failed");
        }
        if let Some((_, old)) = self.items.remove(p) {
            self.sogo_answers(p, answer_in(&old), Some("DECLINED".into()));
            self.ctag += 1;
            reply("204 No Content")
        } else {
            reply("404 Not Found")
        }
    }
}

/// The user's answer in a meeting's copy (`None`: they aren't asked).
fn answer_in(data: &str) -> Option<String> {
    let events = mailcraft_model::ical::parse(data, 0).events;
    let e = events.first().filter(|e| e.organizer.is_some())?;
    e.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(USER)).map(|a| a.partstat.clone())
}
