//! Issue #61: an account with calendars and contacts only, at a CalDAV and CardDAV server (a
//! Nextcloud, a Radicale), and no mail server. Its mail side is a local account's; what concerns
//! its calendars and contacts goes to its server.

use super::*;

const SERVER: &str = "https://cloud.example.org/remote.php/dav";

fn add(s: &mut Session) -> String {
    let added = s.run("account.add", &json!({"email": "zoe@example.org", "username": "zoe", "password": "app-pw", "dav": SERVER})).unwrap();
    added["account"].as_str().unwrap().to_string()
}

#[test]
fn a_calendar_only_account_starts_with_its_server_and_no_mail_one() {
    let mut s = Session::open(Some(temp("calendar-only-add")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = add(&mut s);
    let c = s.account(&id).unwrap().config.clone();
    assert!(c.is_calendar_only() && c.is_local() && c.has_server());
    assert_eq!((c.username.as_str(), c.imap.host.as_str(), c.smtp.host.as_str()), ("zoe", "", ""));
    let dav = c.dav.clone().unwrap();
    assert_eq!((dav.caldav.as_str(), dav.carddav.as_str(), dav.username), (SERVER, SERVER, None), "one address for both, its own sign-in");
    // Connected with its password; what it brings is shown.
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { password: Some(p), .. }] if p.0 == "app-pw"));
    assert_eq!(s.module, crate::Module::Calendar);
    // No mail goes from it, and it isn't the sample mailbox.
    assert_eq!(s.send_block(&id), Some(crate::session::SendBlock::NoServer));
    assert!(!s.account(&id).unwrap().is_data_file());
    // Opened again, it connects again.
    let store = s.store.clone();
    let mut again = Session::open(store, mailcraft_model::dates::Clock::new(NOW, 0));
    assert!(again.take_jobs().iter().any(|j| matches!(j, Job::Start { account, .. } if account.id == id)));
    // Send / Receive and working offline take it in; a plain local account isn't.
    let local = again.run("account.add", &json!({"email": "me@example.org", "local": true})).unwrap()["account"].as_str().unwrap().to_string();
    again.take_jobs();
    assert_eq!(again.sync_all(None), 1);
    assert!(matches!(again.take_jobs().as_slice(), [Job::SyncAll { account }] if *account == id));
    again.set_work_offline(true);
    assert_eq!(again.account(&id).unwrap().status, mailcraft_model::SyncStatus::Offline);
    assert!(again.account(&local).is_some());
}

/// Issue #86: it has no mailbox, so the folder pane doesn't show it (several of them filled the
/// pane with accounts that open to nothing); it's still an account, with its place among the
/// calendars. A mailbox moved up or down moves past the mailbox shown next to it.
#[test]
fn it_is_no_mailbox_in_the_folder_pane() {
    let mut s = sample_session("calendar-only-pane");
    let zoe = add(&mut s);
    let mail =
        s.run("account.add", &json!({"email": "riley@example.net", "password": "pw", "imapHost": "127.0.0.1", "imapPort": 1})).unwrap()["account"]
            .as_str()
            .unwrap()
            .to_string();
    let keys = |sections: Vec<crate::PaneSection>| sections.into_iter().map(|x| x.key).collect::<Vec<_>>();
    assert_eq!(keys(s.pane_sections()), ["sample".to_string(), zoe.clone(), mail.clone()], "an account like the others");
    assert_eq!(keys(s.mail_sections()), ["sample".to_string(), mail.clone()], "with no mailbox to show");
    // Up one place is above the sample mailbox, not above the account that isn't shown.
    assert_eq!(s.run("folderPane.move", &json!({"key": mail, "by": -1})).unwrap()["position"], 0);
    assert_eq!(keys(s.mail_sections()), [mail.clone(), "sample".to_string()]);
    assert_eq!(s.run("folderPane.move", &json!({"key": mail, "by": 1})).unwrap()["position"], 1);
    assert_eq!(keys(s.mail_sections()), ["sample".to_string(), mail.clone()]);
    assert_eq!(keys(s.pane_sections()).len(), 3, "none is lost in the moving");
    // Itself, it moves among all the accounts (its calendars are listed in that order).
    s.run("folderPane.move", &json!({"key": zoe, "by": -5})).unwrap();
    assert_eq!(keys(s.pane_sections()).first(), Some(&zoe));
    assert_eq!(keys(s.mail_sections()), ["sample".to_string(), mail]);
}

#[test]
fn what_it_needs_is_asked_for() {
    let mut s = Session::open(Some(temp("calendar-only-asks")), mailcraft_model::dates::Clock::new(NOW, 0));
    let add = |s: &mut Session, v: serde_json::Value| s.run("account.add", &v).err().map(|e| e.to_string());
    assert!(add(&mut s, json!({"email": "zoe@example.org", "dav": SERVER})).is_some_and(|e| e.contains("password")));
    assert!(add(&mut s, json!({"dav": SERVER, "password": "pw"})).is_some_and(|e| e.contains("email")));
    assert!(add(&mut s, json!({"email": "zoe@example.org", "password": "pw", "dav": "   "})).is_some_and(|e| e.contains("required")));
    // The password never crosses the network unprotected (this computer's own server aside).
    assert!(
        add(&mut s, json!({"email": "zoe@example.org", "password": "pw", "dav": "http://cloud.example.org/dav"}))
            .is_some_and(|e| e.contains("https"))
    );
    assert!(add(&mut s, json!({"email": "zoe@example.org", "password": "pw", "dav": "http://localhost:8080/dav"})).is_none());
    assert!(
        add(&mut s, json!({"email": "zo@example.org", "username": "z\no","password": "pw", "dav": SERVER})).is_some_and(|e| e.contains("user name"))
    );
    // The same one again (another server's would be another account, issue #366).
    assert!(
        add(&mut s, json!({"email": "zoe@example.org", "password": "pw", "dav": "http://localhost:8080/dav/"}))
            .is_some_and(|e| e.contains("already"))
    );
}

#[test]
fn its_calendar_and_contacts_go_to_its_server() {
    let mut s = Session::open(Some(temp("calendar-only-changes")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = add(&mut s);
    s.take_jobs();
    // Waiting for its calendars, as an invitation's arrival does for any account's.
    assert!(s.calendars_pending(&id));
    let cal = "https://cloud.example.org/remote.php/dav/calendars/zoe/personal/".to_string();
    let book = "https://cloud.example.org/remote.php/dav/addressbooks/users/zoe/contacts/".to_string();
    let sync = mailcraft_model::pim::DavSync {
        caldav_home: Some("https://cloud.example.org/remote.php/dav/calendars/zoe/".into()),
        calendars: Some(vec![mailcraft_model::pim::CalendarInfo {
            id: cal.clone(),
            name: "Personal".into(),
            ctag: "1".into(),
            ..Default::default()
        }]),
        carddav_home: Some("https://cloud.example.org/remote.php/dav/addressbooks/users/zoe/".into()),
        books: Some(vec![mailcraft_model::pim::BookInfo { id: book.clone(), name: "Contacts".into(), ..Default::default() }]),
        checked: NOW,
        caldav_found_at: Some("dav.cloud.example.org".into()),
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    assert!(!s.calendars_pending(&id));
    // Where the home was found is kept with it, for the next sync to keep it (found in the ninth
    // review).
    assert_eq!((s.pim[&id].caldav_found_at.as_deref(), s.pim[&id].carddav_found_at.as_deref()), (Some("dav.cloud.example.org"), None));
    s.module = crate::Module::Calendar;
    s.run("event.create", &json!({"summary": "Dentist", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "account": id})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { account } if *account == id)), "the server hears of a new event");
    assert_eq!(s.pim[&id].events.iter().map(|e| e.calendar.as_str()).collect::<Vec<_>>(), [cal.as_str()]);
    s.run("contact.create", &json!({"name": "Ana Lee", "account": id})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::SyncDav { account } if *account == id)), "and of a new contact");
    assert_eq!(s.pim[&id].cards.iter().map(|c| c.book.as_str()).collect::<Vec<_>>(), [book.as_str()]);
}

#[test]
fn its_server_and_sign_in_can_change_but_not_go() {
    let mut s = Session::open(Some(temp("calendar-only-settings")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = add(&mut s);
    s.take_jobs();
    // Its server's address: changed through Calendars and contacts, never emptied.
    assert!(s.run("account.dav", &json!({"account": id, "caldav": "", "carddav": ""})).is_err());
    s.run("account.dav", &json!({"account": id, "caldav": "https://dav.example.org/", "carddav": ""})).unwrap();
    assert!(s.account(&id).unwrap().config.is_calendar_only());
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Start { .. })), "connects to the new server");
    // A new password, and another user name: the other user's calendars move out of the way.
    s.run("account.setPassword", &json!({"account": id, "password": "new-pw"})).unwrap();
    assert!(matches!(s.take_jobs().as_slice(), [Job::Start { password: Some(p), .. }] if p.0 == "new-pw"));
    s.pim_mut(&id).caldav_home = Some("https://dav.example.org/zoe/".into());
    s.run("account.update", &json!({"account": id, "name": "Zoe", "username": "zoe2"})).unwrap();
    let c = &s.account(&id).unwrap().config;
    assert_eq!((c.name.as_str(), c.username.as_str()), ("Zoe", "zoe2"));
    assert_eq!(s.pim[&id].caldav_home, None, "looked for again as the new user");
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Start { .. })));
    // It has no mail server to set, nor to keep mail online on, nor automatic replies.
    assert!(s.run("account.update", &json!({"account": id, "onlineOnly": true})).is_err());
    assert!(s.run("account.update", &json!({"account": id, "smtpUsername": "x", "smtpPassword": "y"})).is_err());
    assert_eq!(s.account(&id).unwrap().config.imap.host, "");
    s.run("account.vacation", &json!({"account": id})).unwrap();
    assert!(!s.take_jobs().iter().any(|j| matches!(j, Job::GetVacation { .. })));
    // Removed, the keychain's password goes with it (the pool's `Remove`).
    s.run("account.remove", &json!({"account": id})).unwrap();
    assert!(s.take_jobs().iter().any(|j| matches!(j, Job::Remove { account } if *account == id)));
}

/// Meetings with no mail to send their invitations with: a server that schedules (Nextcloud)
/// sends them, and the answers; one that doesn't (Radicale) can't, and the user is told so.
#[test]
fn a_meetings_invitations_go_through_a_server_that_schedules() {
    for schedules in [true, false] {
        let mut s = Session::open(Some(temp(&format!("calendar-only-meetings-{schedules}"))), mailcraft_model::dates::Clock::new(NOW, 0));
        let id = add(&mut s);
        let cal = "https://cloud.example.org/remote.php/dav/calendars/zoe/personal/".to_string();
        let sync = mailcraft_model::pim::DavSync {
            caldav_home: Some("https://cloud.example.org/remote.php/dav/calendars/zoe/".into()),
            calendars: Some(vec![mailcraft_model::pim::CalendarInfo { id: cal.clone(), name: "Personal".into(), ..Default::default() }]),
            auto_schedule: Some(schedules),
            checked: NOW,
            ..Default::default()
        };
        s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
        s.take_jobs();
        s.notices.clear();
        let made = s.run(
            "event.create",
            &json!({"summary": "Planning", "start": "2026-10-20T10:00", "attendees": "Ana Lee <ana@example.org>", "account": id}),
        );
        let uid = made.unwrap()["uid"].as_str().unwrap().to_string();
        let jobs = s.take_jobs();
        assert!(!jobs.iter().any(|j| matches!(j, Job::Send { .. })), "no mail goes from it");
        assert!(jobs.iter().any(|j| matches!(j, Job::SyncDav { .. })), "the server has the meeting");
        let not_sent = s.notices.iter().any(|n| n.text.contains("not sent"));
        if schedules {
            assert_eq!(s.meeting_route(&id, &uid), crate::Route::Server);
            assert!(!not_sent && s.pim[&id].notices.is_empty(), "the server sends them: {:?}", s.notices);
        } else {
            assert!(not_sent, "said it couldn't go: {:?}", s.notices);
        }
    }
}

/// Issue #104: an account set to look only when asked is left out of Send / Receive for all, and
/// looked at by Send / Receive on it; a time set again makes it look by itself as before.
#[test]
fn an_account_looking_only_when_asked_is_left_out_of_send_receive_for_all() {
    let mut s = Session::open(Some(temp("check-by-hand")), mailcraft_model::dates::Clock::new(NOW, 0));
    let add = |s: &mut Session, email: &str| {
        let p = json!({"email": email, "deferSignIn": true, "imapHost": "imap.example.org", "imapPort": 993, "smtpHost": "smtp.example.org", "smtpPort": 465});
        s.run("account.add", &p).unwrap()["account"].as_str().unwrap().to_string()
    };
    let (often, daily) = (add(&mut s, "boss@example.org"), add(&mut s, "news@example.org"));
    s.run("account.checkEvery", &json!({"account": daily, "byHand": true})).unwrap();
    let c = s.account(&daily).unwrap().config.clone();
    assert!(c.check_by_hand && c.check_every.is_none());
    s.take_jobs();
    let synced = |s: &mut Session| -> Vec<String> {
        s.take_jobs()
            .into_iter()
            .filter_map(|j| match j {
                Job::SyncAll { account } => Some(account),
                _ => None,
            })
            .collect()
    };
    assert_eq!(s.run("mail.sync", &json!({})).unwrap()["accounts"], 1);
    assert_eq!(synced(&mut s), std::slice::from_ref(&often), "Send / Receive for all: not the one looking when asked");
    assert_eq!(s.run("mail.sync", &json!({"account": daily})).unwrap()["accounts"], 1);
    assert_eq!(synced(&mut s), std::slice::from_ref(&daily), "Send / Receive on it: it alone");
    s.run("account.checkEvery", &json!({"account": daily, "minutes": 30})).unwrap();
    let c = s.account(&daily).unwrap().config.clone();
    assert!(!c.check_by_hand && c.check_every == Some(30));
}

/// Issue #176: a mail account added with the calendar and contacts servers its provider's settings
/// named starts with them; one not on https is refused, and with none it looks for them.
#[test]
fn a_mail_account_starts_with_the_servers_its_settings_name() {
    let mut s = sample_session("dav-from-autoconfig");
    let with = s
        .run("account.add", &json!({"email": "kim@cloud.example", "password": "pw", "caldav": format!("{SERVER}/calendars/kim/"), "carddav": SERVER}))
        .unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    let dav = s.account(&with).unwrap().config.dav.clone().unwrap();
    assert_eq!((dav.caldav.as_str(), dav.carddav.as_str(), dav.username), ("https://cloud.example.org/remote.php/dav/calendars/kim/", SERVER, None));
    let bad = s.run("account.add", &json!({"email": "lee@cloud.example", "password": "pw", "caldav": "http://cloud.example.org/dav"}));
    assert!(bad.is_err(), "{bad:?}");
    assert!(s.accounts.iter().all(|a| a.config.email != "lee@cloud.example"), "not added");
    let without = s.run("account.add", &json!({"email": "ann@cloud.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    assert_eq!(s.account(&without).unwrap().config.dav, None, "found as it connects");
}

/// Issue #366: an Apple ID that is the address of a mail account already here; its calendars and
/// contacts are added beside that mail account. The same one twice is still turned away.
#[test]
fn its_address_may_be_a_mail_accounts_too() {
    let mut s = Session::open(Some(temp("calendar-only-same-address")), mailcraft_model::dates::Clock::new(NOW, 0));
    let mail = json!({"email": "zoe@example.org", "password": "pw", "imapHost": "127.0.0.1", "imapPort": 1});
    let add = |s: &mut Session, v: &serde_json::Value| s.run("account.add", v).map(|r| r["account"].as_str().unwrap().to_string());
    let mail_id = add(&mut s, &mail).unwrap();
    let cal = json!({"email": "Zoe@example.org", "username": "zoe", "password": "app-pw", "dav": SERVER});
    let cal_id = add(&mut s, &cal).expect("calendars and contacts beside the mail");
    assert_ne!(mail_id, cal_id);
    assert!(s.account(&cal_id).unwrap().config.is_calendar_only());
    // Over their calendars and address books, not named the same.
    assert_eq!(s.account_heading(&mail_id), "zoe@example.org");
    assert_eq!(s.account_heading(&cal_id), "Zoe@example.org · cloud.example.org");
    // Each is turned away a second time; another server's calendars are another account.
    assert!(add(&mut s, &cal).is_err_and(|e| e.to_string().contains("already added")));
    assert!(add(&mut s, &mail).is_err_and(|e| e.to_string().contains("already added")));
    let elsewhere = json!({"email": "zoe@example.org", "password": "pw", "dav": "https://dav.example.net/"});
    let third = add(&mut s, &elsewhere).unwrap();
    assert_eq!(s.account_heading(&third), "zoe@example.org · dav.example.net");
    assert_eq!(s.account_heading("nobody"), "");
    // A mail account may take that address too, while no other mail account has it.
    let other = add(&mut s, &json!({"email": "riley@example.org", "password": "pw", "imapHost": "127.0.0.1", "imapPort": 1})).unwrap();
    assert!(s.run("account.update", &json!({"account": other, "email": "zoe@example.net"})).is_ok());
    let taken = s.run("account.update", &json!({"account": other, "email": "ZOE@example.org"}));
    assert!(taken.is_err_and(|e| e.to_string().contains("already added")));
}

#[test]
fn google_pim_only_account_uses_calendar_and_contacts_without_gmail() {
    let mut s = Session::open(Some(temp("google-pim-only")), mailcraft_model::dates::Clock::new(NOW, 0));
    let added = s
        .run(
            "account.add",
            &json!({"email": "ada@gmail.com", "name": "Ada", "oauth": "google", "googlePimOnly": true, "clientId": "custom-client-123"}),
        )
        .unwrap();
    let id = added["account"].as_str().unwrap().to_string();
    let c = s.account(&id).unwrap().config.clone();
    assert!(c.is_calendar_only(), "Google PIM-only account must be calendar-only");
    assert_eq!(c.oauth.as_deref(), Some("google"));
    assert_eq!(c.oauth_client_id.as_deref(), Some("custom-client-123"));
    assert_eq!(c.imap.host, "");
    assert_eq!(c.smtp.host, "");
    let dav = c.dav.unwrap();
    assert_eq!(dav.caldav, mailcraft_model::GOOGLE_CALENDAR_API);
    assert_eq!(dav.carddav, mailcraft_model::GOOGLE_PEOPLE_API);
    assert_eq!(s.module, crate::Module::Calendar);
}

#[test]
fn apply_dav_preserves_dirty_flag_for_partial_move_receipt() {
    let mut s = Session::open(Some(temp("partial-move-receipt")), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = add(&mut s);
    let local_event =
        mailcraft_model::ical::CalEvent { uid: "mv1".into(), summary: "Edited title".into(), start: NOW, end: NOW + 3600, ..Default::default() };
    s.pim_mut(&id).events.push(mailcraft_model::pim::StoredEvent {
        calendar: "calB".into(),
        href: "gcal:calA/srv1".into(),
        etag: "\"v1\"".into(),
        event: local_event.clone(),
        dirty: true,
    });
    // Partial-move receipt: destination href/etag updated, dirty still true.
    let partial = mailcraft_model::pim::DavSync {
        calendars: Some(vec![mailcraft_model::pim::CalendarInfo { id: "calB".into(), name: "B".into(), ..Default::default() }]),
        pushed_events: vec![mailcraft_model::pim::StoredEvent {
            calendar: "calB".into(),
            href: "gcal:calB/srv1-moved".into(),
            etag: "\"v2\"".into(),
            event: local_event.clone(),
            dirty: true,
        }],
        synced_calendars: vec!["calB".into()],
        events: vec![mailcraft_model::pim::StoredEvent {
            calendar: "calB".into(),
            href: "gcal:calB/srv1-moved".into(),
            etag: "\"v2\"".into(),
            event: mailcraft_model::ical::CalEvent { summary: "Old server title".into(), ..local_event.clone() },
            dirty: false,
        }],
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(partial) });
    assert_eq!(s.pim[&id].events.iter().filter(|e| e.event.uid == "mv1").count(), 1, "stale pull must not duplicate the event");
    let ev = s.pim[&id].events.iter().find(|e| e.event.uid == "mv1").unwrap();
    assert_eq!(ev.href, "gcal:calB/srv1-moved");
    assert_eq!(ev.etag, "\"v2\"");
    assert!(ev.dirty, "partial-move receipt must keep event dirty for retry");
    assert_eq!(ev.event.summary, "Edited title", "local unfinished edit must not be overwritten by pull");

    // Subsequent completed receipt clears dirty.
    let completed = mailcraft_model::pim::DavSync {
        pushed_events: vec![mailcraft_model::pim::StoredEvent {
            calendar: "calB".into(),
            href: "gcal:calB/srv1-moved".into(),
            etag: "\"v3\"".into(),
            event: local_event,
            dirty: false,
        }],
        checked: NOW + 10,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(completed) });
    let ev_done = s.pim[&id].events.iter().find(|e| e.event.uid == "mv1").unwrap();
    assert_eq!(ev_done.etag, "\"v3\"");
    assert!(!ev_done.dirty, "completed receipt must clear dirty");
}

/// Issue #558: another CardDAV server is added from People, with the address of an account there
/// is: People stays in view, and a server of contacts alone lists no calendar.
#[test]
fn an_address_book_is_added_beside_an_account_of_the_same_address() {
    use mailcraft_model::pim::{BookInfo, DavSync, LOCAL};
    let mut s = Session::open(Some(temp("address-book-add")), mailcraft_model::dates::Clock::new(NOW, 0));
    let mail = s.run("account.add", &json!({"email": "zoe@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::DavSynced { account: mail.clone(), sync: Box::new(DavSync { checked: NOW, ..Default::default() }) });
    s.run("view.people", &json!({})).unwrap();
    let id = add(&mut s);
    assert_ne!(id, mail);
    assert_eq!(s.module, crate::Module::People);
    let book = "https://cloud.example.org/remote.php/dav/addressbooks/users/zoe/contacts/";
    let sync = DavSync {
        carddav_home: Some("https://cloud.example.org/remote.php/dav/addressbooks/users/zoe/".into()),
        books: Some(vec![BookInfo { id: book.into(), ..BookInfo::local() }]),
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    assert!(s.calendar_listed(&mail, LOCAL) && !s.calendar_listed(&id, LOCAL), "one calendar, the mail account's");
    assert_eq!(s.listed_books().map(|(a, b)| (a.config.id.as_str(), b.id.as_str())).collect::<Vec<_>>(), [(id.as_str(), book)]);
}
