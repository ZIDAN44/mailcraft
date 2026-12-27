//! Every calendar of a Google account (issue #546). Google's CalDAV gives each calendar an address
//! of its own, `…/caldav/v2/<calendar's id>/events`, the user's first by their email address, and
//! says nothing there of where the others are. The user's principal, `…/caldav/v2/<email>/user`,
//! names a home that lists them all, each outside the home's own path: those shared with the
//! user and subscribed to among them, as far as they're chosen to sync on Google's page for it
//! (`www.google.com/calendar/syncselect`). Google documents the addresses, not the listing: when
//! it gives nothing, the first calendar alone is synced, as before.

use super::*;

/// The account's own calendar and what comes before its id, of the address of one of Google's:
/// `https://…/caldav/v2/` and the id.
fn parts(url: &str) -> Option<(String, String)> {
    let u = Url::parse(url).ok()?;
    let id = u.path.strip_prefix("/caldav/v2/")?.trim_end_matches('/').strip_suffix("/events")?;
    (!id.is_empty() && !id.contains('/')).then(|| (format!("{}/caldav/v2/", u.origin()), id.to_string()))
}

/// Whether two addresses are the same one: Google writes an `@` as itself or as `%40`, with a
/// slash at the end or not.
fn same(a: &str, b: &str) -> bool {
    let plain = |s: &str| mailcraft_model::mailto::percent_decode(s).trim_end_matches('/').to_ascii_lowercase();
    plain(a) == plain(b)
}

/// The account's own calendar at Google, when that's where its calendars are looked for with an
/// access token. One of another id was typed by the user: that one alone.
pub(super) fn own<'a>(dav: &Dav, at: &Where<'a>) -> Option<&'a str> {
    let given = at.caldav?;
    let (_, id) = parts(given)?;
    (dav.has_token() && same(&id, at.email)).then_some(given)
}

impl Dav {
    /// The home that lists all the calendars of the account whose own one is at `own`; `None` when
    /// Google names none, or it lists nothing.
    pub(super) fn google_home(&self, own: &str) -> Result<Option<String>> {
        let none = |e: NetError| match e {
            // What it said made no sense, or it wouldn't say.
            NetError::No(e) | NetError::Protocol(e) => {
                log::info!("Google's other calendars weren't found: {e}");
                Ok(None)
            }
            e => Err(e),
        };
        let Some((before, id)) = parts(own) else { return Ok(None) };
        let (items, at) = match self.propfind(&format!("{before}{id}/user"), "0", "<c:calendar-home-set/>") {
            Ok(found) => found,
            Err(e) => return none(e),
        };
        let Some(home) = items.iter().find_map(|i| i.hrefs.get(Kind::Calendars.home()).and_then(|h| h.first())) else { return Ok(None) };
        // On Google's own server, as the calendar is: nothing it names elsewhere is asked.
        let Some(home) = absolute(&at, home).ok().filter(|h| Url::parse(h).is_ok_and(|h| Url::parse(own).is_ok_and(|o| o.origin() == h.origin())))
        else {
            log::info!("Google's other calendars weren't found: it names no home of its own");
            return Ok(None);
        };
        match self.collections(Kind::Calendars, &home) {
            Ok(c) => Ok((!c.is_empty()).then_some(home)),
            Err(e) => none(e),
        }
    }

    /// The account's calendars at Google, listed in `home`: its own (`own`) first, there though
    /// the list leaves it out, each by the address `known` has it by. And whether the list was
    /// given: when not, its own is there alone, and nothing is known of the others.
    pub(super) fn google_calendars(&self, home: &str, own: &str, known: &Pim) -> Result<(Vec<Item>, bool)> {
        let mut all = match self.all_collections(Kind::Calendars, home) {
            Ok(all) => all,
            Err(NetError::No(e) | NetError::Protocol(e)) => {
                log::info!("Google's other calendars weren't listed: {e}");
                Vec::new()
            }
            Err(e) => return Err(e),
        };
        let listed = !all.is_empty();
        if !all.iter().any(|c| same(&c.href, own)) {
            all.extend(self.all_collections(Kind::Calendars, own)?);
        }
        all.sort_by_key(|c| !same(&c.href, own));
        for c in &mut all {
            // Google doesn't say whose each is, but another person's is by their address: a meeting
            // there is their copy of it.
            c.foreign |= !same(&c.href, own) && persons(&c.href);
            if let Some(k) = known.calendars.iter().find(|k| same(&k.id, &c.href)) {
                c.href.clone_from(&k.id);
            }
        }
        Ok((all, listed))
    }
}

/// Whether a calendar at Google is a person's own one, by its id: their email address. The others
/// a person makes, imports or subscribes to have ids at `calendar.google.com`.
fn persons(href: &str) -> bool {
    parts(href).is_some_and(|(_, id)| !mailcraft_model::mailto::percent_decode(&id).to_ascii_lowercase().ends_with("calendar.google.com"))
}

/// Whether a calendar kept here is one of Google's list.
pub(super) fn is_listed(id: &str) -> bool {
    parts(id).is_some()
}

/// Of `calendars`, the account's own at Google: where a new event goes unless the user chose
/// another, as a calendar shared with them is no place for it.
pub(super) fn own_of<'a>(own: &str, calendars: &'a [mailcraft_model::pim::CalendarInfo]) -> Option<&'a str> {
    calendars.iter().map(|c| c.id.as_str()).find(|id| same(id, own))
}

/// Whether `home` is that one calendar itself, taken when nothing listed the others: they're
/// looked for again a day on.
pub(super) fn is_own(home: &str, own: &str) -> bool {
    same(home, own)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn googles_addresses() {
        let own = "https://apidata.googleusercontent.com/caldav/v2/zoe%40example.org/events";
        assert_eq!(parts(own), Some(("https://apidata.googleusercontent.com/caldav/v2/".into(), "zoe%40example.org".into())));
        assert!(same(own, "https://apidata.googleusercontent.com/caldav/v2/Zoe@example.org/events/"));
        for other in [
            "https://dav.example.org/caldav/v2/events",
            "https://dav.example.org/caldav/v2/a/b/events",
            "https://dav.example.org/cal/zoe/events",
            "junk",
        ] {
            assert_eq!(parts(other), None, "{other}");
        }
        let token = Dav::bearer("t", &["apidata.googleusercontent.com"]);
        let at = |caldav| Where { email: "Zoe@example.org", caldav: Some(caldav), ..Default::default() };
        assert_eq!(super::own(&token, &at(own)), Some(own));
        // One calendar the user typed the address of, and a server signed in to with a password.
        assert_eq!(super::own(&token, &at("https://apidata.googleusercontent.com/caldav/v2/team%40example.org/events")), None);
        assert_eq!(super::own(&Dav::new("zoe", "pw"), &at(own)), None);
    }
}
