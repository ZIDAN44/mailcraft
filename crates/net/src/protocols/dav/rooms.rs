//! Meeting rooms and equipment a CalDAV server lists (issue #293): its principals whose calendar
//! user type is `ROOM` or `RESOURCE` (RFC 6638 §2.4.2), searched for with a
//! `principal-property-search` (RFC 3744 §9.4), as Stalwart answers one; where the search finds
//! none, the principal collections other than the user's own listed whole, as Nextcloud keeps its
//! rooms and resources (from its Calendar Resource Management app) in collections of their own,
//! and doesn't search by that type.

use mailcraft_model::pim::rooms::{self, Room};

use super::*;

/// The most principal collections listed when the search finds nothing.
const COLLECTIONS_MAX: usize = 8;

/// The search: the principals whose calendar user type is a room's or equipment's, in every
/// principal collection, with their names and addresses.
const SEARCH: &str = "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
<d:principal-property-search xmlns:d=\"DAV:\" xmlns:c=\"urn:ietf:params:xml:ns:caldav\" test=\"anyof\">\
<d:property-search><d:prop><c:calendar-user-type/></d:prop><d:match>ROOM</d:match></d:property-search>\
<d:property-search><d:prop><c:calendar-user-type/></d:prop><d:match>RESOURCE</d:match></d:property-search>\
<d:prop><d:displayname/><c:calendar-user-type/><c:calendar-user-address-set/></d:prop>\
<d:apply-to-principal-collection-set/></d:principal-property-search>";

/// What's asked of each principal listed.
const PROPS: &str = "<d:displayname/><c:calendar-user-type/><c:calendar-user-address-set/>";

impl Dav {
    /// The rooms and equipment the server lists, from where the user's calendars are (`home`):
    /// none when it lists none (or names no principal for the user).
    pub fn rooms(&self, home: &str) -> Result<Vec<Room>> {
        let Some(principal) = self.principal(home)? else { return Ok(Vec::new()) };
        let (items, at) = self.propfind(&principal, "0", "<d:principal-collection-set/>")?;
        let origin = Url::parse(&at)?.origin();
        // Collections on the principal's own server alone: a server naming another can't have the
        // password sent there.
        let collections: Vec<String> = items
            .iter()
            .flat_map(|i| i.hrefs.get("principal-collection-set").into_iter().flatten())
            .filter_map(|h| absolute(&at, h).ok())
            .filter(|c| Url::parse(c).is_ok_and(|u| u.origin() == origin))
            .take(COLLECTIONS_MAX)
            .collect();
        let Some(first) = collections.first() else { return Ok(Vec::new()) };
        // A server that can't search (or not by this) answers with an error or none found.
        let found = match self.request("REPORT", first, Some("0"), SEARCH, &[]) {
            Ok((resp, _)) if resp.status == 207 => rooms_in(&multistatus(&String::from_utf8_lossy(&resp.body))),
            Ok((resp, _)) => {
                log::info!("rooms: the principal search answered HTTP {}", resp.status);
                Vec::new()
            }
            Err(e @ NetError::Auth(_)) => return Err(e),
            Err(e) => {
                log::info!("rooms: the principal search: {e}");
                Vec::new()
            }
        };
        if !found.is_empty() {
            return Ok(rooms::tidy(found));
        }
        // The user's own collection is the people's: never listed (all of an organisation's
        // people, where the server lets it be).
        let mut found = Vec::new();
        for c in collections.iter().filter(|c| !principal.starts_with(c.as_str())) {
            match self.propfind(c, "1", PROPS) {
                Ok((items, _)) => found.extend(rooms_in(&items)),
                Err(e @ NetError::Auth(_)) => return Err(e),
                Err(e) => log::info!("rooms: {c}: {e}"),
            }
            if found.len() >= rooms::ROOMS_MAX {
                break;
            }
        }
        Ok(rooms::tidy(found))
    }
}

/// The rooms and equipment among principals read: each one's `mailto:` address, name and kind;
/// a person, a group or one without an address left out.
pub(crate) fn rooms_in(items: &[Item]) -> Vec<Room> {
    items
        .iter()
        .filter_map(|i| {
            let cutype = ical::cutype_kept(i.props.get("calendar-user-type").map_or("", String::as_str));
            if !ical::is_room_type(&cutype) {
                return None;
            }
            let email = i.hrefs.get("calendar-user-address-set")?.iter().find_map(|h| {
                let h = h.trim();
                h.get(..7).filter(|p| p.eq_ignore_ascii_case("mailto:")).and_then(|_| h.get(7..)).map(str::trim)
            })?;
            Some(Room { email: email.to_string(), name: i.props.get("displayname").cloned().unwrap_or_default(), cutype })
        })
        .take(rooms::ROOMS_MAX)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nextcloud 31's rooms collection, as it lists it (Calendar Resource Management 0.12): the
    /// collection itself, two rooms; and a person among them is left out.
    #[test]
    fn nextclouds_rooms_are_read() {
        let xml = r#"<?xml version="1.0"?>
<d:multistatus xmlns:d="DAV:" xmlns:cal="urn:ietf:params:xml:ns:caldav"><d:response><d:href>/remote.php/dav/principals/calendar-rooms/</d:href><d:propstat><d:prop><d:displayname/><cal:calendar-user-type/><cal:calendar-user-address-set/></d:prop><d:status>HTTP/1.1 404 Not Found</d:status></d:propstat></d:response><d:response><d:href>/remote.php/dav/principals/calendar-rooms/calendar_resource_management-room-harbour/</d:href><d:propstat><d:prop><d:displayname>Harbour room</d:displayname><cal:calendar-user-type>ROOM</cal:calendar-user-type><cal:calendar-user-address-set><d:href>mailto:harbour@nc.test</d:href><d:href>/remote.php/dav/principals/calendar-rooms/calendar_resource_management-room-harbour/</d:href></cal:calendar-user-address-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response><d:response><d:href>/remote.php/dav/principals/calendar-rooms/calendar_resource_management-room-loft/</d:href><d:propstat><d:prop><d:displayname>Loft</d:displayname><cal:calendar-user-type>ROOM</cal:calendar-user-type><cal:calendar-user-address-set><d:href>/remote.php/dav/principals/calendar-rooms/calendar_resource_management-room-loft/</d:href><d:href>MAILTO:loft@nc.test</d:href></cal:calendar-user-address-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response><d:response><d:href>/remote.php/dav/principals/users/ann/</d:href><d:propstat><d:prop><d:displayname>Ann</d:displayname><cal:calendar-user-type>INDIVIDUAL</cal:calendar-user-type><cal:calendar-user-address-set><d:href>mailto:ann@nc.test</d:href></cal:calendar-user-address-set></d:prop><d:status>HTTP/1.1 200 OK</d:status></d:propstat></d:response></d:multistatus>"#;
        let got: Vec<(String, String, String)> = rooms_in(&multistatus(xml)).into_iter().map(|r| (r.email, r.name, r.cutype)).collect();
        assert_eq!(got, [("harbour@nc.test".into(), "Harbour room".into(), "ROOM".into()), ("loft@nc.test".into(), "Loft".into(), "ROOM".into())]);
    }

    /// SOGo 5.12's refusal of a meeting with a room booked at its time (Mailcow, a resource that
    /// takes one booking at a time): its words, as the sync says them; any other 409, as before.
    #[test]
    fn sogos_refusal_is_said_in_its_words() {
        let body = br#"<?xml version="1.0" encoding="utf-8"?>
<D:error xmlns:D="DAV:">{&quot;reject&quot;:&quot;Maximum number of simultaneous bookings (1) reached for resource \&quot;Harbour room Harbourroom@mc31.test\&quot;. The conflicting event is \&quot;Planning\&quot;, and starts on Wednesday, December 02, 2026 10:00 UTC.&quot;}</D:error>"#;
        let r = rejected(409, body).unwrap();
        assert_eq!(
            r.to_string(),
            "the server turned it down: Maximum number of simultaneous bookings (1) reached for resource \"Harbour room Harbourroom@mc31.test\". The conflicting event is \"Planning\", and starts on Wednesday, December 02, 2026 10:00 UTC."
        );
        assert_eq!(rejected(412, body), None);
        assert_eq!(rejected(409, b"<D:error xmlns:D=\"DAV:\"><D:no-uid-conflict/></D:error>"), None);
        assert_eq!(rejected(409, b"<<not xml"), None);
        assert_eq!(rejected(409, br#"<D:error xmlns:D="DAV:">{"reject":"\u0007 "}</D:error>"#), None);
    }

    /// Stalwart 1.2's answer to the search: a room and a projector (its `RESOURCE`).
    #[test]
    fn stalwarts_search_is_read() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><D:multistatus xmlns:D="DAV:" xmlns:A="urn:ietf:params:xml:ns:caldav"><D:response><D:href>/dav/pal/harbour%40st.test/</D:href><D:propstat><D:prop><D:displayname>Harbour room</D:displayname><A:calendar-user-type>ROOM</A:calendar-user-type><A:calendar-user-address-set><D:href>mailto:harbour@st.test</D:href></A:calendar-user-address-set></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response><D:response><D:href>/dav/pal/projector%40st.test/</D:href><D:propstat><D:prop><D:displayname>Projector</D:displayname><A:calendar-user-type>RESOURCE</A:calendar-user-type><A:calendar-user-address-set><D:href>mailto:projector@st.test</D:href></A:calendar-user-address-set></D:prop><D:status>HTTP/1.1 200 OK</D:status></D:propstat></D:response></D:multistatus>"#;
        let got: Vec<(String, String)> = rooms_in(&multistatus(xml)).into_iter().map(|r| (r.email, r.cutype)).collect();
        assert_eq!(got, [("harbour@st.test".into(), "ROOM".into()), ("projector@st.test".into(), "RESOURCE".into())]);
        // Junk, or a room with no address: none.
        assert!(rooms_in(&multistatus("<<not xml")).is_empty());
        let no_address = xml.replace("mailto:harbour@st.test", "/dav/pal/harbour/");
        assert_eq!(rooms_in(&multistatus(&no_address)).len(), 1);
    }
}
