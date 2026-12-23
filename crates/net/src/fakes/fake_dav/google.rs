//! Google's CalDAV as it's documented and as other programs found it (issue #546): each calendar
//! at `/caldav/v2/<id>/events`, saying nothing there of who the user is, and the user's principal
//! at `/caldav/v2/<email>/user`, naming a home that lists them all.

use mailcraft_model::ical;
use mailcraft_model::pim::Pim;
use mailcraft_model::zone::Zone;

use super::serving::{Reply, reply};
use super::*;
use crate::dav::{Dav, Where, sync};

const TOKEN: &str = "token";
const ME: &str = "/caldav/v2/me%40studio.example/";
const OWN: &str = "/caldav/v2/me%40studio.example/events/";
const TEAM: &str = "/caldav/v2/team%40group.calendar.google.com/events/";

/// The calendars there are, by address and name, and what's asked of them.
#[derive(Default)]
pub struct Google {
    pub calendars: Vec<(&'static str, &'static str)>,
    /// Names no home (404 to the principal), as when Google changes this.
    pub no_home: bool,
    /// The home it names (none: its own).
    pub home: Option<&'static str>,
    /// The home isn't listed (HTTP 403), nor can the team's calendar be.
    pub refuses: bool,
    /// Left out of the home's list, as one not chosen to sync.
    pub unlisted: Option<&'static str>,
}

impl Data {
    pub(super) fn at_google(&self, path: &str) -> bool {
        self.calendar_at(path).is_some()
    }

    /// An `@` in an address is as good as `%40`, and a slash at its end as none.
    fn calendar_at(&self, path: &str) -> Option<&(&'static str, &'static str)> {
        let path = path.replace('@', "%40");
        self.google.calendars.iter().find(|(p, _)| p.trim_end_matches('/') == path.trim_end_matches('/'))
    }

    pub(super) fn google(&self, path: &str, body: &str) -> Reply {
        let path = path.replace('@', "%40");
        let path = path.as_str();
        let found = |rs: &[String]| ("207 Multi-Status", Vec::new(), multistatus(rs));
        let calendar = |(p, name): &(&str, &str)| {
            let props = format!(
                "<d:resourcetype><d:collection/><c:calendar/></d:resourcetype><d:displayname>{name}</d:displayname><cs:getctag>{}</cs:getctag>",
                self.ctag
            );
            response(p, &props)
        };
        if path == format!("{ME}user") && !self.google.no_home {
            let home = if body.contains("calendar-home-set") {
                format!("<c:calendar-home-set><d:href>{}</d:href></c:calendar-home-set>", self.google.home.unwrap_or(ME))
            } else {
                String::new()
            };
            return found(&[response(path, &home)]);
        }
        if self.google.refuses && path == ME {
            return reply("403 Forbidden");
        }
        if path == ME {
            let mut rs = vec![
                response(ME, "<d:resourcetype><d:collection/></d:resourcetype>"),
                response(&format!("{ME}user"), "<d:resourcetype><d:principal/></d:resourcetype>"),
            ];
            rs.extend(self.google.calendars.iter().filter(|(p, _)| self.google.unlisted != Some(*p)).map(calendar));
            return found(&rs);
        }
        let Some(c) = self.calendar_at(path) else {
            return reply("404 Not Found");
        };
        if body.contains("current-user-principal") && !body.contains("resourcetype") {
            return found(&[response(c.0, "")]);
        }
        let items = self.items.iter().filter(|(h, _)| h.starts_with(c.0));
        found(
            &std::iter::once(calendar(c))
                .chain(items.map(|(h, (etag, _))| response(h, &format!("<d:getetag>{}</d:getetag><d:resourcetype/>", esc(etag)))))
                .collect::<Vec<_>>(),
        )
    }
}

/// A Google account with its own calendar and one shared with it, listed first.
fn google() -> Server {
    let server = serve();
    let mut d = server.data.lock().unwrap();
    d.bearer = Some(TOKEN.into());
    d.google.calendars = vec![(TEAM, "Team"), (OWN, "me@studio.example")];
    let event = |uid: &str| {
        ical::write(
            &[ical::CalEvent { uid: uid.into(), summary: uid.into(), start: 1_800_000_000, end: 1_800_003_600, ..Default::default() }],
            None,
            0,
        )
    };
    d.put(&format!("{OWN}mine.ics"), &event("mine"));
    d.put(&format!("{TEAM}ours.ics"), &event("ours"));
    drop(d);
    server
}

/// One sync, `now` seconds in, of an account that knows `pim`: what it knows after.
fn synced(server: &Server, pim: &Pim, now: i64) -> (Pim, mailcraft_model::pim::DavSync) {
    let own = format!("{}{}", server.base, OWN.trim_end_matches('/'));
    let at = Where { email: "me@studio.example", caldav: Some(&own), carddav: Some(&server.base), mails: true, ..Default::default() };
    let out = sync(&Dav::bearer(TOKEN, &["127.0.0.1"]), &at, pim, now, Zone::UTC).unwrap();
    let mut pim =
        Pim { caldav_home: out.caldav_home.clone(), calendars: out.calendars.clone().unwrap(), dav_checked: pim.dav_checked, ..Default::default() };
    if !out.homes_kept {
        pim.dav_checked = Some(out.checked);
    }
    (pim, out)
}

fn names(pim: &Pim) -> Vec<&str> {
    pim.calendars.iter().map(|c| c.name.as_str()).collect()
}

/// #546: the calendars shared with a Google account sync beside its own, which comes first and
/// takes new events; an account that knew its own alone finds the others within the day, its own
/// known by the address it had.
#[test]
fn every_calendar_of_a_google_account_syncs() {
    let server = google();
    let (pim, out) = synced(&server, &Pim::default(), 1_000);
    assert_eq!(names(&pim), ["me@studio.example", "Team"]);
    let mut read: Vec<&str> = out.events.iter().map(|e| e.event.uid.as_str()).collect();
    read.sort_unstable();
    assert_eq!(read, ["mine", "ours"]);
    assert_eq!(out.default_calendar.as_deref(), Some(format!("{}{OWN}", server.base).as_str()));
    assert_eq!(out.caldav_home.as_deref(), Some(format!("{}{ME}", server.base).as_str()));

    // Synced by an earlier version, a day ago or more.
    let own = format!("{}/caldav/v2/me@studio.example/events", server.base);
    let mut before = Pim { caldav_home: Some(own.clone()), dav_checked: Some(1_000), ..Default::default() };
    before.calendars = pim.calendars.iter().take(1).cloned().map(|c| mailcraft_model::pim::CalendarInfo { id: own.clone(), ..c }).collect();
    assert_eq!(names(&synced(&server, &before, 2_000).0), ["me@studio.example"], "not at every sync");
    let (after, _) = synced(&server, &before, 100_000);
    assert_eq!(names(&after), ["me@studio.example", "Team"]);
    assert_eq!(after.calendars[0].id, own);
}

/// Google naming no home, or listing it without the account's own calendar: that one syncs all
/// the same, and nothing is said to be wrong.
#[test]
fn a_google_accounts_own_calendar_always_syncs() {
    let server = google();
    server.data.lock().unwrap().google.no_home = true;
    let (pim, out) = synced(&server, &Pim::default(), 1_000);
    assert_eq!(names(&pim), ["me@studio.example"]);
    let calendars = |e: &&String| !e.contains("address books");
    assert_eq!(out.errors.iter().find(calendars), None);
    // A home found the next day.
    server.data.lock().unwrap().google.no_home = false;
    server.data.lock().unwrap().google.unlisted = Some(OWN);
    let (pim, _) = synced(&server, &pim, 100_000);
    assert_eq!(names(&pim), ["me@studio.example", "Team"]);
}

/// Google no longer listing the home, once it did: the account's own calendar syncs on, and the
/// others stay as they are. It failed the whole sync, contacts with it.
#[test]
fn a_home_that_isnt_listed_any_more_leaves_the_calendars_there() {
    let server = google();
    let (pim, _) = synced(&server, &Pim::default(), 1_000);
    server.data.lock().unwrap().google.refuses = true;
    let (after, out) = synced(&server, &pim, 2_000);
    assert_eq!(names(&after), names(&pim));
    assert_eq!(out.unchanged_calendars.iter().filter(|c| c.ends_with(TEAM)).count(), 1, "{out:?}");
    assert!(!out.synced_calendars.iter().any(|c| c.ends_with(TEAM)));
}

/// A home that's no address, or on another server: not asked, and the own calendar syncs.
#[test]
fn a_home_elsewhere_isnt_asked() {
    for home in ["https://elsewhere.example/caldav/v2/me/", "http://[", "//"] {
        let server = google();
        server.data.lock().unwrap().google.home = Some(home);
        assert_eq!(names(&synced(&server, &Pim::default(), 1_000).0), ["me@studio.example"], "{home}");
    }
}

/// Another person's own calendar is theirs, and the account's own is said to be the user's before
/// the others: a meeting in both keeps the user's copy (the engine's part of it is tested there).
#[test]
fn another_persons_calendar_is_theirs() {
    const ZOES: &str = "/caldav/v2/zoe%40studio.example/events/";
    let server = google();
    server.data.lock().unwrap().google.calendars.push((ZOES, "Zoe"));
    let (pim, out) = synced(&server, &Pim::default(), 1_000);
    let theirs: Vec<(&str, bool)> = pim.calendars.iter().map(|c| (c.name.as_str(), c.foreign)).collect();
    assert_eq!(theirs, [("me@studio.example", false), ("Team", false), ("Zoe", true)]);
    assert_eq!(out.own_calendar.as_deref(), Some(format!("{}{OWN}", server.base).as_str()));
}
