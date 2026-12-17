//! A meeting a calendar server put in a guest's calendar itself, under the name MailCraft gives
//! it, then answered here from its invitation (issue #447), against a real CalDAV server on this
//! computer (never a real account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_CALDAV="http://127.0.0.1:25232/ann@rad.test/personal/ ann@rad.test pw" \
//!   cargo test -p mailcraft-net real_dav_ -- --ignored --nocapture --test-threads 1
//! ```

use mailcraft_model::ical::{self, Attendee, CalEvent};
use mailcraft_model::pim::{Pim, StoredEvent};
use mailcraft_model::zone::Zone;

use super::real_servers::{caldav_env, caldav_where};

/// The server refuses a new item over its copy (412 to `If-None-Match`), as the sync goes by;
/// the answer given here then goes over that copy, said nowhere as an error.
#[test]
#[ignore = "needs a real CalDAV server in MAILCRAFT_REAL_CALDAV"]
fn real_dav_an_answer_goes_over_the_servers_copy_under_its_name() {
    let Some((url, user, dav)) = caldav_env() else { return };
    let at = caldav_where(&url, &user);
    let now = crate::worker::now();
    let first = crate::dav::sync(&dav, &at, &Pim::default(), now, Zone::UTC).unwrap();
    let calendars = first.calendars.clone().unwrap_or_default();
    let cal = calendars.iter().find(|c| !c.read_only).map(|c| c.id.clone()).expect("a calendar to write to");
    let uid = format!("mc-447-{}-{now}", std::process::id());
    let meeting = |answer: &str| CalEvent {
        uid: uid.clone(),
        summary: "Test invite".into(),
        start: now + 86_400,
        end: now + 90_000,
        organizer: Some(Attendee { email: "ann@organizer.example".into(), ..Default::default() }),
        attendees: vec![Attendee { email: user.clone(), partstat: answer.into(), ..Default::default() }],
        ..Default::default()
    };
    let href = format!("{}/{uid}.ics", cal.trim_end_matches('/'));
    let kind = "text/calendar; charset=utf-8";
    let theirs = ical::write(&[meeting("NEEDS-ACTION")], None, 0);
    dav.put(&href, kind, &theirs, None).unwrap();
    // SOGo takes a new item over one that's there, whatever If-None-Match says: the server's copy
    // has to be looked for before, which is what's checked below.
    let over = dav.store(&href, kind, &theirs, None).unwrap();
    assert!(over.is_ok() || over == Err(crate::dav::Refused::Changed), "a new item over it: 412, or taken: {over:?}");

    let pim = Pim {
        caldav_home: first.caldav_home.clone(),
        carddav_home: Some(String::new()),
        dav_checked: Some(now),
        calendars,
        events: vec![StoredEvent { calendar: cal.clone(), event: meeting("ACCEPTED"), dirty: true, ..Default::default() }],
        ..Default::default()
    };
    let s = crate::dav::sync(&dav, &at, &pim, now, Zone::UTC).unwrap();
    assert!(s.errors.is_empty(), "{:?}", s.errors);
    let stored = s.pushed_events.iter().find(|e| e.event.uid == uid).expect("stored");
    let got = dav.multiget(crate::dav::Kind::Calendars, &cal, std::slice::from_ref(&stored.href)).unwrap();
    let (_, etag, data) = got.into_iter().next().expect("on the server");
    let _ = dav.remove(&stored.href, &etag);
    assert!(stored.href.ends_with(&format!("/{uid}.ics")), "over its copy: {}", stored.href);
    assert!(data.contains("PARTSTAT=ACCEPTED"), "{data}");
}
