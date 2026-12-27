//! Which of the accounts' calendars and address books are listed.

use mailcraft_model::pim::{BookInfo, CalendarInfo, DavSync, LOCAL};

use super::*;

/// Issue #496: a mail account whose server keeps no calendar or contacts lists none of its own
/// while they're empty and another account's server keeps them; what's made without choosing
/// goes to that one, and what's put in them lists them.
#[test]
fn an_empty_calendar_and_address_book_here_are_not_listed() {
    let (mut s, mail) = server_account("listed-pim", json!({"email": "zoe@example.org", "password": "pw"}), &[("INBOX", FolderRole::Inbox)]);
    // Its server was looked at, and keeps neither.
    let none =
        |s: &mut Session, id: &str| s.apply(Event::DavSynced { account: id.into(), sync: Box::new(DavSync { checked: NOW, ..Default::default() }) });
    none(&mut s, &mail);
    let books = |s: &Session| s.listed_books().map(|(a, b)| (a.config.id.clone(), b.id.clone())).collect::<Vec<_>>();
    assert!(s.calendar_listed(&mail, LOCAL), "the only account");
    assert_eq!(books(&s), [(mail.clone(), LOCAL.to_string())]);
    let cloud = s.run("account.add", &json!({"email": "zoe@cloud.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    none(&mut s, &cloud);
    assert!(s.calendar_listed(&mail, LOCAL) && s.calendar_listed(&cloud, LOCAL), "neither keeps one on its server");
    assert_eq!(books(&s).len(), 2);
    let (cal, book) = ("https://cloud.example/dav/cal/zoe/personal/", "https://cloud.example/dav/card/zoe/contacts/");
    let sync = DavSync {
        caldav_home: Some("https://cloud.example/dav/cal/zoe/".into()),
        carddav_home: Some("https://cloud.example/dav/card/zoe/".into()),
        calendars: Some(vec![CalendarInfo { id: cal.into(), name: "Personal".into(), ..Default::default() }]),
        books: Some(vec![BookInfo { id: book.into(), name: "Contacts".into(), ..BookInfo::local() }]),
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: cloud.clone(), sync: Box::new(sync) });
    assert!(!s.calendar_listed(&mail, LOCAL) && !s.calendar_shown(&mail, LOCAL) && s.calendar_listed(&cloud, cal));
    assert_eq!(books(&s), [(cloud.clone(), book.to_string())]);
    assert_eq!(s.address_books().len(), 1, "Select Names too");
    // Turned off in Options: listed as before.
    s.run("calendar.hideEmpty", &json!({"on": false})).unwrap();
    assert!(s.calendar_listed(&mail, LOCAL) && books(&s).len() == 2);
    s.run("calendar.hideEmpty", &json!({"on": true})).unwrap();
    // A contact made at the mail account's folder goes where the contacts are kept.
    s.run("folder.open", &json!({"account": mail, "folder": "INBOX"})).unwrap();
    assert_eq!(s.run("contact.create", &json!({"name": "Ana Ruiz"})).unwrap()["account"], cloud);
    assert_eq!(s.run_for_agent("contact.create", &json!({"name": "Kit"})).unwrap()["account"], mail, "an agent's isn't sent to another account");
    assert_eq!(books(&s).len(), 2, "one in it: listed");
    // An event put in the mail account's calendar lists it.
    s.run("event.create", &json!({"account": mail, "summary": "Dentist", "start": NOW + 3600, "end": NOW + 7200})).unwrap();
    assert!(s.calendar_listed(&mail, LOCAL) && s.calendar_shown(&mail, LOCAL));
}
