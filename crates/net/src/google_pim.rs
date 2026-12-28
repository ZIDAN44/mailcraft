//! Bidirectional sync connector for Google Calendar API v3 and Google People API v1.
//!
//! Used for Google Calendar & Contacts-only accounts (PIM-only mode, no Gmail scope).
//! Maps Google JSON payloads directly onto MailCraft's local [`DavSync`], [`StoredEvent`],
//! [`CalEvent`], [`StoredCard`], and [`Card`] models.

use mailcraft_model::dates::{civil_from_days, days_from_civil};
use mailcraft_model::ical::CalEvent;
use mailcraft_model::pim::{BookInfo, CalendarInfo, DavSync, Pim, StoredCard, StoredEvent};
use mailcraft_model::vcard::{Card, Typed};
use mailcraft_model::{GOOGLE_CALENDAR_API, GOOGLE_PEOPLE_API};
use serde_json::{Value, json};

use crate::http::{self, Request, Response, Url, pct};
use crate::{NetError, Result};

/// Largest JSON response read from Google APIs.
const MAX_BODY: usize = 32 << 20;

/// Maximum pages followed for a single list request to avoid infinite loops.
const MAX_PAGES: usize = 100;

/// Synthetic book id for Google People contacts.
pub const GOOGLE_CONTACTS_BOOK: &str = "google:contacts";

/// Prefix for Google Calendar event `href`s stored in [`StoredEvent`].
const CAL_HREF_PREFIX: &str = "gcal:";

/// Prefix for Google People contact `href`s stored in [`StoredCard`].
const PEOPLE_HREF_PREFIX: &str = "gpeople:";

/// Authenticated client for Google Calendar v3 and Google People v1 APIs.
pub struct GooglePimClient {
    auth_header: String,
    calendar_base: String,
    people_base: String,
    allowed_hosts: Vec<String>,
}

impl GooglePimClient {
    /// Create a client targeting Google's production Calendar v3 and People v1 endpoints.
    pub fn new(access_token: &str) -> Result<Self> {
        Self::with_bases(access_token, GOOGLE_CALENDAR_API, GOOGLE_PEOPLE_API)
    }

    /// Create a client targeting custom base URLs (for tests with local mock HTTP servers).
    pub fn with_bases(access_token: &str, calendar_base: &str, people_base: &str) -> Result<Self> {
        let cal = Url::parse(calendar_base)?;
        let ppl = Url::parse(people_base)?;
        for (label, u) in [("Google Calendar", &cal), ("Google People", &ppl)] {
            if !u.https && !http::is_loopback(&u.host) {
                return Err(NetError::Refused(format!("{label} API URL must use https://")));
            }
        }
        let mut allowed_hosts = vec![cal.host.to_ascii_lowercase()];
        let ppl_host = ppl.host.to_ascii_lowercase();
        if !allowed_hosts.contains(&ppl_host) {
            allowed_hosts.push(ppl_host);
        }
        Ok(Self {
            auth_header: format!("Bearer {access_token}"),
            calendar_base: calendar_base.trim_end_matches('/').to_string(),
            people_base: people_base.trim_end_matches('/').to_string(),
            allowed_hosts,
        })
    }

    fn send(&self, method: &str, url: &str, body: Option<&Value>) -> Result<Response> {
        let parsed = Url::parse(url)?;
        let host = parsed.host.to_ascii_lowercase();
        if (!parsed.https && !http::is_loopback(&host)) || !self.allowed_hosts.contains(&host) {
            return Err(NetError::Refused(format!("refused to send Google token to {host}")));
        }
        let mut req = Request {
            method: method.into(),
            url: url.into(),
            headers: vec![("Authorization".into(), self.auth_header.clone())],
            body: Vec::new(),
            max: MAX_BODY,
        };
        if let Some(payload) = body {
            req.headers.push(("Content-Type".into(), "application/json".into()));
            req.body = serde_json::to_vec(payload).map_err(|e| NetError::Protocol(format!("json encode: {e}")))?;
        }
        let resp = http::send(&req)?;
        match resp.status {
            401 => Err(NetError::Auth("Google refused the access token: sign in again".into())),
            403 if is_quota_refusal(&resp.body) => Err(NetError::Later("Google temporarily rate-limited the request; retrying shortly".into())),
            403 => Err(NetError::Auth("Google refused access: ensure Calendar and People APIs are enabled and granted".into())),
            _ => Ok(resp),
        }
    }

    fn get_json(&self, url: &str) -> Result<Value> {
        let resp = self.send("GET", url, None)?;
        if !resp.ok() {
            return Err(NetError::No(format!("Google API returned HTTP {} for {url}", resp.status)));
        }
        serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid Google JSON: {e}")))
    }
}

/// Perform a full or incremental bidirectional sync of Google Calendar and Google People.
pub fn sync(client: &GooglePimClient, pim: &Pim, now: i64) -> Result<DavSync> {
    let mut out = DavSync {
        caldav_home: Some(client.calendar_base.clone()),
        carddav_home: Some(client.people_base.clone()),
        checked: now,
        ..DavSync::default()
    };

    // 1. Push deletions (tombstones).
    for tomb in &pim.deleted {
        if let Some(rest) = tomb.href.strip_prefix(CAL_HREF_PREFIX) {
            if let Some((cal_id, event_id)) = rest.split_once('/') {
                let url = format!("{}/calendars/{}/events/{}", client.calendar_base, pct(cal_id), pct(event_id));
                match client.send("DELETE", &url, None) {
                    Ok(r) if r.ok() || r.status == 404 || r.status == 410 => out.deleted.push(tomb.href.clone()),
                    Ok(r) => out.errors.push(format!("delete event failed: HTTP {}", r.status)),
                    Err(e) => out.errors.push(e.to_string()),
                }
            }
        } else if let Some(resource_name) = tomb.href.strip_prefix(PEOPLE_HREF_PREFIX) {
            let url = format!("{}/{resource_name}:deleteContact", client.people_base);
            match client.send("DELETE", &url, None) {
                Ok(r) if r.ok() || r.status == 404 => out.deleted.push(tomb.href.clone()),
                Ok(r) => out.errors.push(format!("delete contact failed: HTTP {}", r.status)),
                Err(e) => out.errors.push(e.to_string()),
            }
        }
    }

    // 2. Push local dirty events.
    for ev in pim.events.iter().filter(|e| e.dirty && !e.calendar.is_empty() && e.calendar != mailcraft_model::pim::LOCAL) {
        match push_event(client, ev) {
            Ok(pushed) => out.pushed_events.push(pushed),
            Err(e) => out.errors.push(format!("push event {}: {e}", ev.event.summary)),
        }
    }

    // 3. Push local dirty contacts.
    for card in pim.cards.iter().filter(|c| c.dirty && c.book != mailcraft_model::pim::LOCAL) {
        match push_contact(client, card) {
            Ok(pushed) => out.pushed_cards.push(pushed),
            Err(e) => out.errors.push(format!("push contact {}: {e}", card.card.display())),
        }
    }

    // 4. Pull calendars & events.
    match pull_calendars(client, pim) {
        Ok((calendars, events, synced, unchanged)) => {
            out.calendars = Some(calendars);
            out.events = events;
            out.synced_calendars = synced;
            out.unchanged_calendars = unchanged;
        }
        Err(e) => {
            if matches!(e, NetError::Auth(_)) {
                return Err(e);
            }
            out.errors.push(format!("calendars: {e}"));
        }
    }

    // 5. Pull contacts.
    match pull_contacts(client, pim) {
        Ok((book, cards, changed)) => {
            out.books = Some(vec![book]);
            if changed {
                out.synced_books.push(GOOGLE_CONTACTS_BOOK.into());
                out.cards = cards;
            } else {
                out.unchanged_books.push(GOOGLE_CONTACTS_BOOK.into());
            }
        }
        Err(e) => {
            if matches!(e, NetError::Auth(_)) {
                return Err(e);
            }
            out.errors.push(format!("contacts: {e}"));
        }
    }

    Ok(out)
}

fn pull_calendars(client: &GooglePimClient, pim: &Pim) -> Result<(Vec<CalendarInfo>, Vec<StoredEvent>, Vec<String>, Vec<String>)> {
    let list = client.get_json(&format!("{}/users/me/calendarList", client.calendar_base))?;
    let items = list.get("items").and_then(Value::as_array).cloned().unwrap_or_default();

    let mut calendars = Vec::with_capacity(items.len());
    let mut events = Vec::new();
    let mut synced = Vec::new();
    let unchanged = Vec::new();
    let _ = pim;

    for (idx, item) in items.iter().enumerate() {
        let Some(cal_id) = item.get("id").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let name = item.get("summary").and_then(Value::as_str).unwrap_or(cal_id).to_string();
        let access = item.get("accessRole").and_then(Value::as_str).unwrap_or("reader");
        let read_only = !matches!(access, "owner" | "writer");
        let server_color = item.get("backgroundColor").and_then(Value::as_str).and_then(mailcraft_model::pim::server_color);

        // Always fetch the full event list for each calendar so MailCraft's
        // `synced_calendars` full-collection replacement never wipes unchanged events.
        let (cal_events, next_token) = pull_events_for_calendar(client, cal_id)?;
        calendars.push(CalendarInfo {
            id: cal_id.to_string(),
            name,
            color: u8::try_from(idx % 8).unwrap_or(0),
            server_color,
            read_only,
            ctag: next_token.unwrap_or_default(),
            foreign: item.get("primary").and_then(Value::as_bool) != Some(true) && read_only,
            free_busy: false,
        });
        synced.push(cal_id.to_string());
        events.extend(cal_events);
    }

    Ok((calendars, events, synced, unchanged))
}

fn pull_events_for_calendar(client: &GooglePimClient, cal_id: &str) -> Result<(Vec<StoredEvent>, Option<String>)> {
    let mut all = Vec::new();
    let mut page_token: Option<String> = None;
    let mut new_sync_token: Option<String> = None;

    for _ in 0..MAX_PAGES {
        let mut url = format!("{}/calendars/{}/events?singleEvents=false&maxResults=2500", client.calendar_base, pct(cal_id));
        if let Some(pt) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&pct(pt));
        }
        let resp = client.send("GET", &url, None)?;
        if !resp.ok() {
            return Err(NetError::No(format!("Google Calendar events HTTP {}", resp.status)));
        }
        let v: Value = serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid events JSON: {e}")))?;
        if let Some(items) = v.get("items").and_then(Value::as_array) {
            for item in items {
                if item.get("status").and_then(Value::as_str) == Some("cancelled") {
                    continue;
                }
                if let Some(ev) = parse_google_event(cal_id, item) {
                    all.push(ev);
                }
            }
        }
        if let Some(nt) = v.get("nextSyncToken").and_then(Value::as_str) {
            new_sync_token = Some(nt.to_string());
        }
        match v.get("nextPageToken").and_then(Value::as_str) {
            Some(pt) if !pt.is_empty() => page_token = Some(pt.to_string()),
            _ => break,
        }
    }

    Ok((all, new_sync_token))
}

fn is_quota_refusal(body: &[u8]) -> bool {
    let Ok(v) = serde_json::from_slice::<Value>(body) else { return false };
    let reasons = v
        .get("error")
        .and_then(|e| e.get("errors"))
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(|item| item.get("reason").and_then(Value::as_str)).collect::<Vec<_>>())
        .unwrap_or_default();
    reasons.iter().any(|r| matches!(*r, "rateLimitExceeded" | "userRateLimitExceeded" | "quotaExceeded" | "dailyLimitExceeded"))
}

fn push_event(client: &GooglePimClient, stored: &StoredEvent) -> Result<StoredEvent> {
    let mut payload = encode_google_event(&stored.event);
    let existing = stored.href.strip_prefix(CAL_HREF_PREFIX).and_then(|r| r.split_once('/'));
    let (method, url) = match existing {
        Some((src_cal, eid)) if src_cal != stored.calendar => {
            // Event was moved to another calendar: call Google's events.move endpoint first.
            let move_url =
                format!("{}/calendars/{}/events/{}/move?destination={}", client.calendar_base, pct(src_cal), pct(eid), pct(&stored.calendar));
            let moved = client.send("POST", &move_url, None)?;
            if !moved.ok() {
                return Err(NetError::No(format!("move HTTP {}", moved.status)));
            }
            let moved_v: Value = serde_json::from_slice(&moved.body).map_err(|e| NetError::Protocol(format!("invalid move response: {e}")))?;
            let moved_id = moved_v.get("id").and_then(Value::as_str).unwrap_or(eid).to_string();
            let moved_etag = moved_v.get("etag").and_then(Value::as_str).unwrap_or(&stored.etag).to_string();
            let patch_url = format!("{}/calendars/{}/events/{}", client.calendar_base, pct(&stored.calendar), pct(&moved_id));
            let resp = client.send("PATCH", &patch_url, Some(&payload))?;
            if !resp.ok() {
                return Err(NetError::No(format!("HTTP {}", resp.status)));
            }
            let v: Value = serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid event response: {e}")))?;
            let id = v.get("id").and_then(Value::as_str).unwrap_or(&moved_id);
            let etag = v.get("etag").and_then(Value::as_str).unwrap_or(&moved_etag).to_string();
            return Ok(StoredEvent {
                calendar: stored.calendar.clone(),
                href: format!("{CAL_HREF_PREFIX}{}/{id}", stored.calendar),
                etag,
                event: stored.event.clone(),
                dirty: false,
            });
        }
        Some((_, eid)) => ("PATCH", format!("{}/calendars/{}/events/{}", client.calendar_base, pct(&stored.calendar), pct(eid))),
        None => {
            if !stored.event.uid.is_empty() {
                payload["iCalUID"] = json!(stored.event.uid);
            }
            ("POST", format!("{}/calendars/{}/events", client.calendar_base, pct(&stored.calendar)))
        }
    };
    let resp = client.send(method, &url, Some(&payload))?;
    if !resp.ok() {
        return Err(NetError::No(format!("HTTP {}", resp.status)));
    }
    let v: Value = serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid event response: {e}")))?;
    let id = v.get("id").and_then(Value::as_str).unwrap_or(&stored.event.uid);
    let etag = v.get("etag").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(StoredEvent {
        calendar: stored.calendar.clone(),
        href: format!("{CAL_HREF_PREFIX}{}/{id}", stored.calendar),
        etag,
        event: stored.event.clone(),
        dirty: false,
    })
}

fn pull_contacts(client: &GooglePimClient, pim: &Pim) -> Result<(BookInfo, Vec<StoredCard>, bool)> {
    let _ = pim;
    let mut cards = Vec::new();
    let mut page_token: Option<String> = None;
    let mut new_sync_token: Option<String> = None;

    for _ in 0..MAX_PAGES {
        // Always fetch the full contact list so MailCraft's `synced_books`
        // full-collection replacement never wipes unchanged contacts.
        let mut url = format!(
            "{}/people/me/connections?personFields=names,emailAddresses,phoneNumbers,organizations,biographies,metadata&pageSize=1000",
            client.people_base
        );
        if let Some(pt) = &page_token {
            url.push_str("&pageToken=");
            url.push_str(&pct(pt));
        }
        let resp = client.send("GET", &url, None)?;
        if !resp.ok() {
            return Err(NetError::No(format!("Google People connections HTTP {}", resp.status)));
        }
        let v: Value = serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid people JSON: {e}")))?;
        if let Some(conns) = v.get("connections").and_then(Value::as_array) {
            for person in conns {
                if person.get("metadata").and_then(|m| m.get("deleted")).and_then(Value::as_bool) == Some(true) {
                    continue;
                }
                if let Some(c) = parse_google_contact(person) {
                    cards.push(c);
                }
            }
        }
        if let Some(nt) = v.get("nextSyncToken").and_then(Value::as_str) {
            new_sync_token = Some(nt.to_string());
        }
        match v.get("nextPageToken").and_then(Value::as_str) {
            Some(pt) if !pt.is_empty() => page_token = Some(pt.to_string()),
            _ => break,
        }
    }

    let ctag = new_sync_token.unwrap_or_default();
    let book = BookInfo { id: GOOGLE_CONTACTS_BOOK.into(), name: "Google Contacts".into(), read_only: false, ctag };
    Ok((book, cards, true))
}

fn push_contact(client: &GooglePimClient, stored: &StoredCard) -> Result<StoredCard> {
    let mut payload = encode_google_contact(&stored.card);
    let existing = stored.href.strip_prefix(PEOPLE_HREF_PREFIX);
    let (method, url) = match existing {
        Some(resource_name) => {
            if !stored.etag.is_empty() {
                payload["etag"] = json!(stored.etag);
            }
            (
                "PATCH",
                format!(
                    "{}/{resource_name}:updateContact?updatePersonFields=names,emailAddresses,phoneNumbers,organizations,biographies",
                    client.people_base
                ),
            )
        }
        None => ("POST", format!("{}/people:createContact", client.people_base)),
    };
    let resp = client.send(method, &url, Some(&payload))?;
    if !resp.ok() {
        return Err(NetError::No(format!("HTTP {}", resp.status)));
    }
    let v: Value = serde_json::from_slice(&resp.body).map_err(|e| NetError::Protocol(format!("invalid contact response: {e}")))?;
    let resource_name = v.get("resourceName").and_then(Value::as_str).unwrap_or("");
    let etag = v.get("etag").and_then(Value::as_str).unwrap_or("").to_string();
    Ok(StoredCard {
        book: GOOGLE_CONTACTS_BOOK.into(),
        href: if resource_name.is_empty() { stored.href.clone() } else { format!("{PEOPLE_HREF_PREFIX}{resource_name}") },
        etag,
        card: stored.card.clone(),
        dirty: false,
    })
}

/// Parse a Google Calendar v3 event JSON object into a [`StoredEvent`].
pub fn parse_google_event(cal_id: &str, v: &Value) -> Option<StoredEvent> {
    let id = v.get("id").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let uid = v.get("iCalUID").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or(id).to_string();
    let (start, all_day_start) = parse_google_time(v.get("start")?)?;
    let (end, all_day_end) = parse_google_time(v.get("end")?).unwrap_or((start.saturating_add(3600), all_day_start));
    let all_day = all_day_start || all_day_end;
    let mut rrule: Option<String> = None;
    let mut exdates = Vec::new();
    let mut rdates = Vec::new();
    if let Some(arr) = v.get("recurrence").and_then(Value::as_array) {
        for line in arr.iter().filter_map(Value::as_str) {
            if let Some(r) = line.strip_prefix("RRULE:") {
                rrule = Some(r.to_string());
            } else if let Some(rest) = line.strip_prefix("EXDATE") {
                exdates.extend(parse_recurrence_dates(rest));
            } else if let Some(rest) = line.strip_prefix("RDATE") {
                rdates.extend(parse_recurrence_dates(rest));
            }
        }
    }
    let event = CalEvent {
        uid,
        summary: v.get("summary").and_then(Value::as_str).unwrap_or("").to_string(),
        description: v.get("description").and_then(Value::as_str).unwrap_or("").to_string(),
        location: v.get("location").and_then(Value::as_str).unwrap_or("").to_string(),
        start,
        end,
        all_day,
        rrule,
        exdates,
        rdates,
        status: v.get("status").and_then(Value::as_str).unwrap_or("confirmed").to_ascii_uppercase(),
        ..CalEvent::default()
    };
    Some(StoredEvent {
        calendar: cal_id.to_string(),
        href: format!("{CAL_HREF_PREFIX}{cal_id}/{id}"),
        etag: v.get("etag").and_then(Value::as_str).unwrap_or("").to_string(),
        event,
        dirty: false,
    })
}

/// Encode a MailCraft [`CalEvent`] as a Google Calendar v3 event JSON payload.
pub fn encode_google_event(ev: &CalEvent) -> Value {
    let (start, end) = if ev.all_day {
        (json!({ "date": format_unix_date(ev.start) }), json!({ "date": format_unix_date(ev.end) }))
    } else {
        (json!({ "dateTime": format_unix_rfc3339(ev.start) }), json!({ "dateTime": format_unix_rfc3339(ev.end) }))
    };
    let mut obj = json!({
        "summary": ev.summary,
        "description": ev.description,
        "location": ev.location,
        "start": start,
        "end": end,
    });
    let mut recurrence = Vec::new();
    if let Some(rrule) = &ev.rrule {
        recurrence.push(format!("RRULE:{rrule}"));
    }
    if !ev.exdates.is_empty() {
        recurrence.push(encode_recurrence_dates("EXDATE", &ev.exdates, ev.all_day));
    }
    if !ev.rdates.is_empty() {
        recurrence.push(encode_recurrence_dates("RDATE", &ev.rdates, ev.all_day));
    }
    // Always include `recurrence` (empty array clears stale recurrence on PATCH).
    obj["recurrence"] = json!(recurrence);
    obj
}

/// Parse a Google People API v1 person JSON object into a [`StoredCard`].
pub fn parse_google_contact(v: &Value) -> Option<StoredCard> {
    let resource_name = v.get("resourceName").and_then(Value::as_str).filter(|s| !s.is_empty())?;
    let name_obj = v.get("names").and_then(Value::as_array).and_then(|a| a.first());
    let name = name_obj.and_then(|n| n.get("displayName")).and_then(Value::as_str).unwrap_or("").to_string();
    let given = name_obj.and_then(|n| n.get("givenName")).and_then(Value::as_str).unwrap_or("").to_string();
    let family = name_obj.and_then(|n| n.get("familyName")).and_then(Value::as_str).unwrap_or("").to_string();
    let emails = v
        .get("emailAddresses")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|e| {
                    let value = e.get("value").and_then(Value::as_str)?.trim().to_string();
                    let kind = e.get("type").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    (!value.is_empty()).then_some(Typed { value, kind })
                })
                .collect()
        })
        .unwrap_or_default();
    let phones = v
        .get("phoneNumbers")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|p| {
                    let value = p.get("value").and_then(Value::as_str)?.trim().to_string();
                    let kind = p.get("type").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
                    (!value.is_empty()).then_some(Typed { value, kind })
                })
                .collect()
        })
        .unwrap_or_default();
    let org_obj = v.get("organizations").and_then(Value::as_array).and_then(|a| a.first());
    let org = org_obj.and_then(|o| o.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
    let title = org_obj.and_then(|o| o.get("title")).and_then(Value::as_str).unwrap_or("").to_string();
    let note = v
        .get("biographies")
        .and_then(Value::as_array)
        .and_then(|a| a.first())
        .and_then(|b| b.get("value"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let card = Card { uid: resource_name.to_string(), name, given, family, emails, phones, org, title, note, ..Card::default() };
    Some(StoredCard {
        book: GOOGLE_CONTACTS_BOOK.into(),
        href: format!("{PEOPLE_HREF_PREFIX}{resource_name}"),
        etag: v.get("etag").and_then(Value::as_str).unwrap_or("").to_string(),
        card,
        dirty: false,
    })
}

/// Encode a MailCraft [`Card`] as a Google People API v1 person JSON payload.
pub fn encode_google_contact(card: &Card) -> Value {
    let emails: Vec<Value> = card.emails.iter().map(|e| json!({ "value": e.value, "type": e.kind })).collect();
    let phones: Vec<Value> = card.phones.iter().map(|p| json!({ "value": p.value, "type": p.kind })).collect();
    let name_entry = if card.given.trim().is_empty() && card.family.trim().is_empty() {
        json!({ "unstructuredName": card.display() })
    } else {
        json!({
            "givenName": card.given,
            "familyName": card.family,
        })
    };
    let mut obj = json!({
        "names": [name_entry],
        "emailAddresses": emails,
        "phoneNumbers": phones,
    });
    if !card.org.is_empty() || !card.title.is_empty() {
        obj["organizations"] = json!([{ "name": card.org, "title": card.title }]);
    }
    if !card.note.is_empty() {
        obj["biographies"] = json!([{ "value": card.note, "contentType": "TEXT_PLAIN" }]);
    }
    obj
}

fn parse_google_time(v: &Value) -> Option<(i64, bool)> {
    if let Some(dt) = v.get("dateTime").and_then(Value::as_str) {
        return parse_rfc3339(dt).map(|ts| (ts, false));
    }
    if let Some(d) = v.get("date").and_then(Value::as_str) {
        return parse_iso_date(d).map(|days| (days.saturating_mul(86_400), true));
    }
    None
}

fn parse_iso_date(s: &str) -> Option<i64> {
    let mut parts = s.trim().split('-');
    let y: i64 = parts.next()?.parse().ok()?;
    let m: u32 = parts.next()?.parse().ok()?;
    let d: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

fn parse_rfc3339(s: &str) -> Option<i64> {
    let s = s.trim();
    let (date_part, rest) = s.split_once(['T', 't'])?;
    let days = parse_iso_date(date_part)?;
    let (time_part, offset_secs) = if let Some(t) = rest.strip_suffix(['Z', 'z']) {
        (t, 0i64)
    } else if let Some(pos) = rest.rfind(['+', '-']) {
        let sign = if rest.as_bytes().get(pos) == Some(&b'-') { -1i64 } else { 1i64 };
        let off = rest.get(pos + 1..)?;
        let (oh, om) = off.split_once(':')?;
        let oh: i64 = oh.parse().ok()?;
        let om: i64 = om.parse().ok()?;
        (rest.get(..pos)?, sign.saturating_mul(oh.saturating_mul(3600).saturating_add(om.saturating_mul(60))))
    } else {
        (rest, 0i64)
    };
    let time_part = time_part.split('.').next().unwrap_or(time_part);
    let mut tp = time_part.split(':');
    let h: i64 = tp.next()?.parse().ok()?;
    let min: i64 = tp.next()?.parse().ok()?;
    let sec: i64 = tp.next().unwrap_or("0").parse().ok()?;
    if !(0..=23).contains(&h) || !(0..=59).contains(&min) || !(0..=60).contains(&sec) {
        return None;
    }
    let secs = days.saturating_mul(86_400).saturating_add(h.saturating_mul(3600)).saturating_add(min.saturating_mul(60)).saturating_add(sec);
    Some(secs.saturating_sub(offset_secs))
}

fn format_unix_rfc3339(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let sod = ts.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    let h = sod / 3600;
    let min = (sod % 3600) / 60;
    let sec = sod % 60;
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{min:02}:{sec:02}Z")
}

fn parse_recurrence_dates(after_prop: &str) -> Vec<i64> {
    let Some((_, value_part)) = after_prop.split_once(':') else { return Vec::new() };
    value_part.split(',').filter_map(parse_ical_date_or_datetime).collect()
}

fn parse_ical_date_or_datetime(s: &str) -> Option<i64> {
    let s = s.trim();
    if s.len() == 8 && s.bytes().all(|b| b.is_ascii_digit()) {
        let y: i64 = s.get(0..4)?.parse().ok()?;
        let m: u32 = s.get(4..6)?.parse().ok()?;
        let d: u32 = s.get(6..8)?.parse().ok()?;
        return Some(days_from_civil(y, m, d).saturating_mul(86_400));
    }
    if s.len() >= 15 && s.as_bytes().get(8) == Some(&b'T') {
        let y: i64 = s.get(0..4)?.parse().ok()?;
        let m: u32 = s.get(4..6)?.parse().ok()?;
        let d: u32 = s.get(6..8)?.parse().ok()?;
        let h: i64 = s.get(9..11)?.parse().ok()?;
        let min: i64 = s.get(11..13)?.parse().ok()?;
        let sec: i64 = s.get(13..15)?.parse().ok()?;
        let days = days_from_civil(y, m, d);
        return Some(days.saturating_mul(86_400).saturating_add(h.saturating_mul(3600)).saturating_add(min.saturating_mul(60)).saturating_add(sec));
    }
    None
}

fn encode_recurrence_dates(prop: &str, dates: &[i64], all_day: bool) -> String {
    if all_day {
        let joined: Vec<String> = dates
            .iter()
            .map(|&ts| {
                let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
                format!("{y:04}{m:02}{d:02}")
            })
            .collect();
        format!("{prop};VALUE=DATE:{}", joined.join(","))
    } else {
        let joined: Vec<String> = dates
            .iter()
            .map(|&ts| {
                let (y, m, d) = civil_from_days(ts.div_euclid(86_400));
                let sod = ts.rem_euclid(86_400);
                format!("{y:04}{m:02}{d:02}T{:02}{:02}{:02}Z", sod / 3600, (sod % 3600) / 60, sod % 60)
            })
            .collect();
        format!("{prop}:{}", joined.join(","))
    }
}

fn format_unix_date(ts: i64) -> String {
    let days = ts.div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::thread;

    use super::*;

    fn spawn_mock(handler: impl Fn(String, String) -> (u16, String) + Send + 'static, count: usize) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        thread::spawn(move || {
            for stream in listener.incoming().take(count) {
                let Ok(mut s) = stream else { break };
                let mut buf = vec![0u8; 16384];
                let n = s.read(&mut buf).unwrap_or(0);
                let raw = String::from_utf8_lossy(&buf[..n]).to_string();
                let req_line = raw.lines().next().unwrap_or("").to_string();
                let body = raw.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
                let (status, resp_body) = handler(req_line, body);
                let resp = format!(
                    "HTTP/1.1 {status} OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{resp_body}",
                    resp_body.len()
                );
                let _ = s.write_all(resp.as_bytes());
                let _ = s.flush();
            }
        });
        format!("http://127.0.0.1:{port}")
    }

    #[test]
    fn refuses_plain_http_for_non_loopback() {
        assert!(GooglePimClient::with_bases("tok", "http://example.com/cal", "https://people.googleapis.com/v1").is_err());
    }

    #[test]
    fn parses_and_encodes_google_event_and_contact() {
        let ev_json = json!({
            "id": "ev1",
            "iCalUID": "ev1@google.com",
            "etag": "\"e1\"",
            "summary": "Standup",
            "location": "Room A",
            "start": { "dateTime": "2026-12-24T09:00:00Z" },
            "end": { "dateTime": "2026-12-24T09:30:00Z" },
            "recurrence": ["RRULE:FREQ=DAILY"]
        });
        let parsed = parse_google_event("primary", &ev_json).unwrap();
        assert_eq!(parsed.event.summary, "Standup");
        assert_eq!(parsed.event.rrule.as_deref(), Some("FREQ=DAILY"));
        assert!(!parsed.event.all_day);
        let encoded = encode_google_event(&parsed.event);
        assert_eq!(encoded["summary"], "Standup");
        assert_eq!(encoded["recurrence"][0], "RRULE:FREQ=DAILY");

        let person_json = json!({
            "resourceName": "people/c123",
            "etag": "%abc",
            "names": [{ "displayName": "Ada Lovelace", "givenName": "Ada", "familyName": "Lovelace" }],
            "emailAddresses": [{ "value": "ada@example.org", "type": "work" }],
            "phoneNumbers": [{ "value": "+33123456789", "type": "mobile" }],
            "organizations": [{ "name": "Analytical", "title": "Engineer" }],
            "biographies": [{ "value": "Pioneer" }]
        });
        let card = parse_google_contact(&person_json).unwrap();
        assert_eq!(card.href, "gpeople:people/c123");
        assert_eq!(card.card.display(), "Ada Lovelace");
        assert_eq!(card.card.emails[0].value, "ada@example.org");
        let card_enc = encode_google_contact(&card.card);
        assert_eq!(card_enc["names"][0]["givenName"], "Ada");
    }

    #[test]
    fn encodes_name_only_contacts_with_unstructured_name() {
        let name_only = Card { uid: "c2".into(), name: "Acme Support".into(), ..Card::default() };
        let enc = encode_google_contact(&name_only);
        assert_eq!(enc["names"][0]["unstructuredName"], "Acme Support");
        assert!(enc["names"][0].get("displayName").is_none());
    }

    #[test]
    fn round_trips_rrule_exdate_and_rdate() {
        let ev_json = json!({
            "id": "rec1",
            "summary": "Daily",
            "start": { "dateTime": "2026-12-24T09:00:00Z" },
            "end": { "dateTime": "2026-12-24T09:30:00Z" },
            "recurrence": [
                "RRULE:FREQ=DAILY",
                "EXDATE:20261225T090000Z",
                "RDATE:20261231T100000Z"
            ]
        });
        let parsed = parse_google_event("primary", &ev_json).unwrap();
        assert_eq!(parsed.event.exdates.len(), 1);
        assert_eq!(parsed.event.rdates.len(), 1);
        let encoded = encode_google_event(&parsed.event);
        let rec = encoded["recurrence"].as_array().unwrap();
        assert!(rec.iter().any(|v| v == "RRULE:FREQ=DAILY"));
        assert!(rec.iter().any(|v| v == "EXDATE:20261225T090000Z"));
        assert!(rec.iter().any(|v| v == "RDATE:20261231T100000Z"));
        // Removing recurrence sends empty array so PATCH clears stale values.
        let mut cleared = parsed.event;
        cleared.rrule = None;
        cleared.exdates.clear();
        cleared.rdates.clear();
        assert_eq!(encode_google_event(&cleared)["recurrence"], json!([]));
    }

    #[test]
    fn treats_quota_403_as_retryable_later_error() {
        let base = spawn_mock(
            |_line, _body| {
                (
                    403,
                    json!({
                        "error": { "errors": [{ "reason": "userRateLimitExceeded" }] }
                    })
                    .to_string(),
                )
            },
            1,
        );
        let client = GooglePimClient::with_bases("tok", &base, &base).unwrap();
        let err = client.get_json(&format!("{base}/users/me/calendarList")).unwrap_err();
        assert!(matches!(err, NetError::Later(_)), "expected NetError::Later, got {err:?}");
    }

    #[test]
    fn pushes_create_with_ical_uid_patch_on_edit_and_move_on_calendar_change() {
        use std::sync::{Arc, Mutex};
        let seen = Arc::new(Mutex::new(Vec::<(String, String)>::new()));
        let seen_c = seen.clone();
        let base = spawn_mock(
            move |line, body| {
                seen_c.lock().unwrap().push((line.clone(), body.clone()));
                if line.starts_with("POST /calendars/calA/events ") {
                    (200, json!({ "id": "srv1", "etag": "\"v1\"" }).to_string())
                } else if line.starts_with("PATCH /calendars/calA/events/srv1 ") {
                    (200, json!({ "id": "srv1", "etag": "\"v2\"" }).to_string())
                } else if line.starts_with("POST /calendars/calA/events/srv1/move?destination=calB ") {
                    (200, json!({ "id": "srv1", "etag": "\"v3\"" }).to_string())
                } else if line.starts_with("PATCH /calendars/calB/events/srv1 ") {
                    (200, json!({ "id": "srv1", "etag": "\"v4\"" }).to_string())
                } else {
                    (404, "{}".into())
                }
            },
            4,
        );
        let client = GooglePimClient::with_bases("tok", &base, &base).unwrap();
        let ev = CalEvent { uid: "local-uid-1".into(), summary: "Hello".into(), start: 1_800_000_000, end: 1_800_003_600, ..Default::default() };
        let created = push_event(&client, &StoredEvent { calendar: "calA".into(), event: ev.clone(), dirty: true, ..Default::default() }).unwrap();
        assert_eq!(created.href, "gcal:calA/srv1");

        let mut edited = created.clone();
        edited.event.summary = "Updated".into();
        let patched = push_event(&client, &edited).unwrap();
        assert_eq!(patched.etag, "\"v2\"");

        let mut moved = patched;
        moved.calendar = "calB".into();
        let moved_res = push_event(&client, &moved).unwrap();
        assert_eq!(moved_res.href, "gcal:calB/srv1");

        let log = seen.lock().unwrap();
        assert!(log[0].1.contains("\"iCalUID\":\"local-uid-1\""), "create must send iCalUID: {}", log[0].1);
        assert!(log[1].0.starts_with("PATCH /calendars/calA/events/srv1 "), "edit must use PATCH: {}", log[1].0);
        assert!(!log[1].1.contains("iCalUID"), "edit must not overwrite iCalUID: {}", log[1].1);
        assert!(log[2].0.contains("/move?destination=calB"), "move must use move endpoint: {}", log[2].0);
    }

    #[test]
    fn syncs_events_and_contacts_against_mock_google_apis() {
        let base = spawn_mock(
            |line, _body| {
                if line.contains("/users/me/calendarList") {
                    (
                        200,
                        json!({
                            "items": [{ "id": "primary", "summary": "Personal", "accessRole": "owner", "primary": true }]
                        })
                        .to_string(),
                    )
                } else if line.contains("/calendars/primary/events") && line.starts_with("GET") {
                    (
                        200,
                        json!({
                            "nextSyncToken": "cal-tok-2",
                            "items": [
                                {
                                    "id": "e1",
                                    "summary": "Sync Meeting",
                                    "start": { "date": "2026-12-25" },
                                    "end": { "date": "2026-12-26" }
                                },
                                {
                                    "id": "e2",
                                    "status": "cancelled"
                                }
                            ]
                        })
                        .to_string(),
                    )
                } else if line.contains("/people/me/connections") {
                    (
                        200,
                        json!({
                            "nextSyncToken": "ppl-tok-2",
                            "connections": [
                                {
                                    "resourceName": "people/1",
                                    "etag": "et1",
                                    "names": [{ "displayName": "Grace Hopper" }],
                                    "emailAddresses": [{ "value": "grace@example.org", "type": "work" }]
                                },
                                {
                                    "resourceName": "people/2",
                                    "metadata": { "deleted": true }
                                }
                            ]
                        })
                        .to_string(),
                    )
                } else {
                    (404, "{}".into())
                }
            },
            4,
        );
        let client = GooglePimClient::with_bases("test-token", &base, &base).unwrap();
        let sync_res = sync(&client, &Pim::default(), 1_800_000_000).unwrap();
        assert_eq!(sync_res.calendars.as_ref().map(|c| c.len()), Some(1));
        assert_eq!(sync_res.events.len(), 1);
        assert_eq!(sync_res.events[0].event.summary, "Sync Meeting");
        assert!(sync_res.events[0].event.all_day);
        assert_eq!(sync_res.cards.len(), 1);
        assert_eq!(sync_res.cards[0].card.display(), "Grace Hopper");
    }
}
