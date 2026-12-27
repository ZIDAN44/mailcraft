//! Syncs with a server that fails, refuses or changed something meanwhile: what's right still
//! syncs, and nothing is asked, or said, over and over.

use mailcraft_model::ical::{self, CalEvent};
use mailcraft_model::pim::{Pim, StoredCard};
use mailcraft_model::vcard::{self, Card, Typed};
use mailcraft_model::zone::Zone;

use super::*;
use crate::dav::{Dav, Where, sync};

/// As in the other tests: nothing is looked for out on the network.
const AT: Where<'static> =
    Where { email: USER, username: "", others: &[], imap_host: "127.0.0.1", caldav: None, carddav: None, mails: true, own_sign_in: false };

fn pim(server: &Server) -> Pim {
    let home = |k: &str| Some(format!("{}/dav/{k}/", server.base));
    let mut pim = Pim { caldav_home: home("cal"), carddav_home: home("card"), dav_checked: Some(100), ..Default::default() };
    pim.ensure_defaults();
    pim
}

fn event(uid: &str) -> String {
    let start = 1_800_000_000;
    ical::write(&[CalEvent { uid: uid.into(), summary: uid.into(), start, end: start + 3600, ..Default::default() }], None, 0)
}

fn card(name: &str, email: &str) -> Card {
    Card { uid: "zoe".into(), name: name.into(), emails: vec![Typed { value: email.into(), kind: String::new() }], ..Default::default() }
}

/// Issue #493: a server answered 500 to the whole listing of the calendars when one of them,
/// subscribed to and gone, couldn't say its tag, and the account had no calendars at all. Listed
/// without the tags, all of them are read, the broken one by its items' etags.
#[test]
fn a_calendar_whose_tag_fails_hides_no_other() {
    let server = serve();
    {
        let mut d = server.data.lock().unwrap();
        d.home = true;
        d.put(&format!("{CAL}a.ics"), &event("Review"));
        d.put(&format!("{HOME}b.ics"), &event("Dentist"));
        d.broken_tag = Some(HOME.into());
    }
    let dav = Dav::new(USER, PASSWORD);
    let mut pim = pim(&server);
    let out = sync(&dav, &AT, &pim, 100, Zone::UTC).unwrap();
    let calendars = out.calendars.clone().unwrap();
    assert_eq!(calendars.iter().map(|c| (c.name.as_str(), c.ctag.is_empty())).collect::<Vec<_>>(), [("Work", false), ("Home", true)]);
    let mut read: Vec<&str> = out.events.iter().map(|e| e.event.summary.as_str()).collect();
    read.sort_unstable();
    assert_eq!((read, out.errors.len()), (vec!["Dentist", "Review"], 0), "{:?}", out.errors);

    // Synced again: the one with a tag is left alone, and the other's items aren't read again.
    (pim.calendars, pim.events) = (calendars, out.events);
    let out = sync(&dav, &AT, &pim, 200, Zone::UTC).unwrap();
    assert_eq!((out.unchanged_calendars, out.events.len(), out.kept.len()), (vec![format!("{}{CAL}", server.base)], 0, 1));

    // Every request refused (the home itself broken): said, as before.
    server.data.lock().unwrap().moved.insert("/dav/cal/".into(), "/dav/nowhere/".into());
    let e = sync(&dav, &AT, &pim, 300, Zone::UTC).unwrap_err().to_string();
    assert!(e.contains("404"), "{e}");
}

/// Issue #485: a mail account's domain had a calendar server that wasn't set up for it; found by
/// itself, it refused the mail password, and that was said at every sync. Nothing was asked of it
/// by the user, so it's taken as none; once it was theirs (an address or sign-in given, or its
/// calendars read before), a refusal is said.
#[test]
fn a_server_found_by_itself_that_refuses_the_password_is_no_error() {
    let server = serve();
    server.data.lock().unwrap().open_principals = true;
    let dav = Dav::new(USER, "the mail's");
    let found = pim(&server);
    let out = sync(&dav, &AT, &found, 100, Zone::UTC).unwrap();
    assert_eq!((out.caldav_home.clone(), out.carddav_home.clone(), out.errors.clone()), (None, None, vec![]));
    assert_eq!((out.calendars, out.books), (None, None));

    let refused = |at: &Where, pim: &Pim| matches!(sync(&dav, at, pim, 100, Zone::UTC), Err(crate::NetError::Auth(_)));
    let given = format!("{}/dav/", server.base);
    assert!(refused(&Where { caldav: Some(&given), ..AT }, &found), "its address given");
    assert!(refused(&Where { own_sign_in: true, ..AT }, &found), "a sign-in of its own given");
    assert!(refused(&Where { mails: false, ..AT }, &found), "an account of calendars alone");
    let mut before = found.clone();
    before.calendars = sync(&Dav::new(USER, PASSWORD), &AT, &found, 100, Zone::UTC).unwrap().calendars.unwrap();
    assert!(refused(&AT, &before), "its calendars read before: the password changed");
    let mut before = found.clone();
    before.books = sync(&Dav::new(USER, PASSWORD), &AT, &found, 100, Zone::UTC).unwrap().books.unwrap();
    assert!(refused(&AT, &before), "its contacts read before");
}

/// Found for issue #508: a contact changed here and on the server was refused (412) at every sync,
/// "changed on the server meanwhile" said each time, and neither change ever went the other way.
/// The server's copy is taken, said once, as an event's is.
#[test]
fn a_contact_changed_on_both_sides_is_settled() {
    let server = serve();
    let path = format!("{BOOK}zoe.vcf");
    let href = format!("{}{path}", server.base);
    let first = server.data.lock().unwrap().put(&path, &vcard::write(&card("Zoe Park", "zoe@studio.example")));
    let dav = Dav::new(USER, PASSWORD);
    let mut pim = pim(&server);
    let out = sync(&dav, &AT, &pim, 100, Zone::UTC).unwrap();
    (pim.books, pim.cards) = (out.books.unwrap(), out.cards);
    let mine = |etag: &str, href: &str| StoredCard {
        book: format!("{}{BOOK}", server.base),
        href: href.into(),
        etag: etag.into(),
        card: card("Zoe P.", "zoe@studio.example"),
        dirty: true,
    };

    // Changed there too.
    server.data.lock().unwrap().put(&path, &vcard::write(&card("Zoe Park", "zoe@new.example")));
    pim.cards = vec![mine(&first, &href)];
    let out = sync(&dav, &AT, &pim, 200, Zone::UTC).unwrap();
    assert_eq!(out.errors, ["Zoe P.: changed on the server meanwhile; the server's copy is kept"]);
    assert_eq!((out.refused, out.pushed_cards.len()), (vec!["zoe".to_string()], 0));
    assert_eq!(out.cards.iter().map(|c| c.card.emails[0].value.as_str()).collect::<Vec<_>>(), ["zoe@new.example"]);

    // Deleted there: the change made here brings it back.
    server.data.lock().unwrap().items.clear();
    let out = sync(&dav, &AT, &pim, 300, Zone::UTC).unwrap();
    assert_eq!((out.errors.len(), out.pushed_cards.len()), (0, 1), "{:?}", out.errors);
    assert!(server.data.lock().unwrap().items[&path].1.contains("Zoe P."));

    // New here, and there already under its name (stored by a sync whose answer never came).
    pim.cards = vec![mine("", "")];
    server.data.lock().unwrap().put(&path, &vcard::write(&card("Zoe", "zoe@studio.example")));
    let out = sync(&dav, &AT, &pim, 400, Zone::UTC).unwrap();
    assert_eq!((out.errors.len(), out.pushed_cards.len()), (0, 1), "{:?}", out.errors);
    assert!(server.data.lock().unwrap().items[&path].1.contains("Zoe P."));

    // One the user may not change: given up, the server's copy read again though it's the same.
    let tag = server.data.lock().unwrap().items[&path].0.clone();
    server.data.lock().unwrap().forbidden.push(path.clone());
    pim.cards = vec![mine(&tag, &href)];
    let out = sync(&dav, &AT, &pim, 500, Zone::UTC).unwrap();
    assert_eq!((out.errors.len(), out.refused.len(), out.cards.len()), (1, 1, 1), "{:?}", out.errors);
}

/// A calendar (its tasks with it) or address book that couldn't be read once was taken as read,
/// its tag kept: what changed there stayed unseen until something else did. It's read at the next
/// sync, and a failure that lasts is said once, not at every sync.
#[test]
fn what_couldnt_be_read_is_read_at_the_next_sync() {
    let server = serve();
    let dav = Dav::new(USER, PASSWORD);
    let known = |out: &mailcraft_model::pim::DavSync| Pim {
        caldav_home: out.caldav_home.clone(),
        carddav_home: out.carddav_home.clone(),
        dav_checked: Some(100),
        calendars: out.calendars.clone().unwrap(),
        task_lists: out.task_lists.clone().unwrap(),
        books: out.books.clone().unwrap(),
        ..Default::default()
    };
    let mut known_now = known(&sync(&dav, &AT, &pim(&server), 100, Zone::UTC).unwrap());
    let said = |errors: &[String]| errors.iter().filter(|e| e.contains("couldn't be read")).count();
    {
        let mut d = server.data.lock().unwrap();
        d.put(&format!("{CAL}new.ics"), &event("new"));
        d.put(&format!("{BOOK}new.vcf"), "BEGIN:VCARD\r\nVERSION:3.0\r\nUID:new\r\nFN:Zoe\r\nEND:VCARD\r\n");
        d.unreadable = vec![CAL.into(), BOOK.into()];
    }
    for (n, times) in [(1, 2), (2, 0)] {
        let out = sync(&dav, &AT, &known_now, 100 + n, Zone::UTC).unwrap();
        assert_eq!(said(&out.errors), times, "sync {n}: {:?}", out.errors);
        assert!(out.unchanged_calendars.iter().any(|c| c.ends_with(CAL)) && out.unchanged_books.iter().any(|b| b.ends_with(BOOK)));
        known_now = known(&out);
    }
    server.data.lock().unwrap().unreadable.clear();
    let out = sync(&dav, &AT, &known_now, 103, Zone::UTC).unwrap();
    assert!(out.events.iter().any(|e| e.event.uid == "new") && out.cards.iter().any(|c| c.card.uid == "new"), "{out:?}");
    assert!(sync(&dav, &AT, &known(&out), 104, Zone::UTC).unwrap().synced_calendars.is_empty(), "and then no more");
}
