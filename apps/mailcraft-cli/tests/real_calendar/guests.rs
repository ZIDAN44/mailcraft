//! A meeting's guests on real servers (issue #429): an optional guest stays optional through
//! MailCraft (CalDAV's `ROLE=OPT-PARTICIPANT`, Exchange's OptionalAttendees), and what a guest
//! changes of their own copy (Private, Show as, the reminder, as the read view and the guest's
//! form send them) keeps the copy's version, so the organizer's next change still comes in.
//! Never a real account; run by hand, one variable at a time or together:
//!
//! ```text
//! MAILCRAFT_REAL_OPTIONAL="<server> <user> <password>" \
//! MAILCRAFT_REAL_GUEST_VERSION="<server> <organizer> <guest> <password>" \
//! MAILCRAFT_REAL_GUEST_MAIL="127.0.0.1:31143 http://127.0.0.1:25232/riley@studio.example/personal/" \
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//! MAILCRAFT_REAL_EWS_PEOPLE="bob@gro.test carol@gro.test" \
//!   cargo test -p mailcraft-cli --test real_calendar real_guests -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Users are `address` or `address=sign-in name`, as `MAILCRAFT_REAL_FREE_BUSY`'s; the servers
//! are the setup scripts' (`.claude/skills/mailcraft-issues/reference/setup/`):
//! - `MAILCRAFT_REAL_OPTIONAL`, any CalDAV server: Nextcloud
//!   `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann <password>`, SOGo (Mailcow)
//!   `http://127.0.0.1:22080/SOGo/dav ann@mc31.test <password>`, Stalwart
//!   `http://127.0.0.1:23080 ann@st.test <password>`, Radicale
//!   `http://127.0.0.1:25232 riley@studio.example pw`;
//! - `MAILCRAFT_REAL_GUEST_VERSION`, a server that schedules (the organizer's meeting reaches the
//!   guest's calendar through it): Nextcloud `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann
//!   bob@nc.test=bob <password>`, Stalwart `http://127.0.0.1:23080 ann@st.test bob@st.test
//!   <password>`.
//!   Both accounts in one MailCraft too (`real_guests_two_accounts_in_one_app`): each one's copy
//!   of the meeting is the one changed by the commands naming it;
//! - `MAILCRAFT_REAL_GUEST_MAIL`: Dovecot (any user, `pw`) and Radicale with a calendar `personal`
//!   for `riley@studio.example`; the organizer's invitation and change come by mail;
//! - EWS: grommunio, with a third mailbox (`carol`, optional) beside `ann` and `bob`; the first of
//!   `MAILCRAFT_REAL_EWS_PEOPLE` organizes, signing in with the same password.
//!
//! Microsoft Graph's `"optional"` can't be tried here (no test tenant): its fake's test has it.

use mailcraft_engine::model::ical::{Privacy, ShowAs};
use mailcraft_engine::model::{Event, SyncStatus};
use mailcraft_net::ews::esc;
use serde_json::json;

use super::servers::{App, Imap, basic, http, now};

/// Unfolded iCalendar text: a line's continuation joined to it.
fn unfolded(ics: &str) -> String {
    ics.replace("\r\n ", "").replace("\n ", "")
}

/// The `ATTENDEE` line for `email`, unfolded.
fn attendee_line(ics: &str, email: &str) -> Option<String> {
    let mailto = format!("mailto:{}", email.to_ascii_lowercase());
    unfolded(ics).lines().find(|l| l.starts_with("ATTENDEE") && l.to_ascii_lowercase().contains(&mailto)).map(str::to_string)
}

/// A local time `YYYY-MM-DDTHH:MM` (UTC) for the commands.
fn at(t: i64) -> String {
    let day = 86_400;
    let (y, m, d) = mailcraft_engine::model::dates::civil_from_days(t.div_euclid(day));
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}", t.rem_euclid(day) / 3600, t.rem_euclid(3600) / 60)
}

/// `address` or `address=sign-in name`.
fn person(s: &str) -> (String, String) {
    s.split_once('=').map_or((s.to_string(), s.to_string()), |(e, l)| (e.to_string(), l.to_string()))
}

/// What a guest changes of their own copy at once from the read view (each its own
/// `event.update`, as the toolbar sends it), then the guest's form saved (its own part alone).
fn guests_own_changes(app: &mut App, uid: &str) {
    for change in [json!({"privacy": "private"}), json!({"showAs": "free"}), json!({"reminders": [5]})] {
        let mut p = json!({"uid": uid});
        if let (Some(p), Some(c)) = (p.as_object_mut(), change.as_object()) {
            p.extend(c.clone());
        }
        app.s.run("event.update", &p).unwrap();
    }
    let form = json!({"uid": uid, "description": "My notes", "reminders": [10], "categories": [], "privacy": "private", "showAs": "free"});
    app.s.run("event.update", &form).unwrap();
}

/// An optional guest stays one when MailCraft saves the meeting again on a CalDAV server: the
/// meeting is made in MailCraft, one guest made optional by another program (MailCraft can't make
/// one: it keeps one, issue #429), read so by MailCraft, saved again from the form (its guests
/// as typed, one added), and read back optional, here and by another MailCraft.
#[test]
#[ignore = "needs a real CalDAV server in MAILCRAFT_REAL_OPTIONAL"]
fn real_guests_optional_on_caldav() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_OPTIONAL") else {
        eprintln!("MAILCRAFT_REAL_OPTIONAL isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_OPTIONAL: server user password") };
    let (email, login) = person(user);
    let auth = basic(&format!("{login}:{password}"));
    let open = |tag: &str| {
        let mut app = App::open(tag, password);
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        app.sync_dav(&id);
        (app, id)
    };
    let tag = std::process::id();
    let (required, optional, added) = (format!("ana{tag}@guests.test"), format!("bo{tag}@guests.test"), format!("cy{tag}@guests.test"));
    let (mut a, aid) = open("optional-a");
    let start = (now() / 86_400 + 12) * 86_400 + 10 * 3600;
    let summary = format!("Mix review {tag}");
    let made =
        json!({"summary": summary, "start": at(start), "end": at(start + 3600), "attendees": format!("{required}, {optional}"), "account": aid});
    let uid = a.s.run("event.create", &made).unwrap()["uid"].as_str().unwrap().to_string();
    a.sync_dav(&aid);
    let href = a.s.find_event(&uid).map(|(_, e)| e.href.clone()).filter(|h| !h.is_empty()).expect("on the server");

    // Another program makes one guest optional.
    let item = http("GET", &href, &[("Authorization", &auth)], b"");
    assert_eq!(item.status, 200, "{}", item.text());
    let ics = unfolded(&item.text());
    let line = attendee_line(&ics, &optional).expect("the guest on the server");
    let opt = line.replacen("ATTENDEE", "ATTENDEE;ROLE=OPT-PARTICIPANT", 1).replace(";ROLE=REQ-PARTICIPANT", "");
    let changed = ics.replace(&line, &opt);
    let put = http("PUT", &href, &[("Authorization", &auth), ("Content-Type", "text/calendar; charset=utf-8")], changed.as_bytes());
    eprintln!("made optional on the server: {} {}", put.status, attendee_line(&changed, &optional).unwrap_or_default());
    assert!((200..300).contains(&put.status), "{}: {}", put.status, put.text());

    let role = |app: &App, who: &str| {
        app.s.find_event(&uid).and_then(|(_, e)| e.event.attendees.iter().find(|g| g.email.eq_ignore_ascii_case(who)).map(|g| g.optional))
    };
    for _ in 0..5 {
        a.sync_dav(&aid);
        if role(&a, &optional) == Some(true) {
            break;
        }
    }
    assert_eq!((role(&a, &required), role(&a, &optional)), (Some(false), Some(true)), "read as the server has them");

    // Saved again from the form: its guests as typed, one added, and a new title.
    let again = json!({"uid": uid, "summary": format!("{summary} (v2)"), "attendees": format!("{required}, {optional}, {added}")});
    a.s.run("event.update", &again).unwrap();
    a.sync_dav(&aid);
    let after = http("GET", &href, &[("Authorization", &auth)], b"").text();
    let (r, o, n) = (attendee_line(&after, &required), attendee_line(&after, &optional), attendee_line(&after, &added));
    eprintln!("on the server after MailCraft saved it:\n  {r:?}\n  {o:?}\n  {n:?}");
    assert!(after.contains("(v2)"), "saved: {after}");
    assert!(o.as_deref().is_some_and(|l| l.contains("ROLE=OPT-PARTICIPANT")), "still optional on the server: {o:?}");
    for l in [&r, &n] {
        assert!(l.as_deref().is_some_and(|l| !l.contains("OPT-PARTICIPANT")), "required: {l:?}");
    }

    // Another MailCraft of the same user reads it so.
    let (b, _) = open("optional-b");
    assert_eq!((role(&b, &required), role(&b, &optional), role(&b, &added)), (Some(false), Some(true), Some(false)));
    a.s.run("event.delete", &json!({"uid": uid})).unwrap();
    a.sync_dav(&aid);
}

/// A guest's own changes keep their copy's version on a CalDAV server that schedules: the
/// organizer's meeting reaches the guest's calendar through the server; the guest changes
/// Private, Show as and the reminder at once and saves the guest's form; their copy keeps its
/// `SEQUENCE`, and the organizer's new time comes into it.
#[test]
#[ignore = "needs a real CalDAV server that schedules in MAILCRAFT_REAL_GUEST_VERSION"]
fn real_guests_own_changes_on_a_scheduling_server() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GUEST_VERSION") else {
        eprintln!("MAILCRAFT_REAL_GUEST_VERSION isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, organizer, guest, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_GUEST_VERSION: server organizer guest password") };
    let ((organizer, organizer_login), (guest, guest_login)) = (person(organizer), person(guest));
    let open = |tag: &str, email: &str, login: &str| {
        let mut app = App::open(tag, password);
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        app.sync_dav(&id);
        (app, id)
    };
    let tag = std::process::id();
    let summary = format!("Colour pass {tag}");
    let start = (now() / 86_400 + 13) * 86_400 + 9 * 3600;
    let (mut org, oid) = open("guest-version-organizer", &organizer, &organizer_login);
    let made = json!({"summary": summary, "start": at(start), "end": at(start + 3600), "attendees": guest, "account": oid});
    let uid = org.s.run("event.create", &made).unwrap()["uid"].as_str().unwrap().to_string();
    org.sync_dav(&oid);

    // The guest's calendar has it from the server.
    let (mut g, gid) = open("guest-version-guest", &guest, &guest_login);
    for _ in 0..10 {
        if g.s.find_event(&uid).is_some() {
            break;
        }
        g.settle(2);
        g.sync_dav(&gid);
    }
    let copy = g.s.find_event(&uid).map(|(_, e)| e.clone()).expect("the meeting in the guest's calendar");
    assert!(g.s.guest_in(&gid, &copy.event), "the guest's copy");
    let (version, href) = (copy.event.sequence, copy.href.clone());
    let server_version = || {
        let ics = http("GET", &href, &[("Authorization", &basic(&format!("{guest_login}:{password}")))], b"").text();
        unfolded(&ics).lines().find_map(|l| l.strip_prefix("SEQUENCE:").map(|s| s.trim().to_string())).unwrap_or_else(|| "0".into())
    };
    let before = server_version();

    guests_own_changes(&mut g, &uid);
    let sync = g.sync_dav(&gid);
    let e = g.s.find_event(&uid).map(|(_, e)| e.clone()).expect("kept");
    eprintln!(
        "the guest's copy: version {} (was {version}), on the server {} (was {before}), {:?}, {:?}, errors {:?}",
        e.event.sequence,
        server_version(),
        mailcraft_engine::model::ical::privacy(&e.event),
        mailcraft_engine::model::ical::show_as(&e.event),
        sync.errors
    );
    assert_eq!(e.event.sequence, version, "the guest's changes keep its version");
    assert_eq!(server_version(), before, "and so does the server's copy");
    assert!(!e.dirty, "saved to the server");

    // The organizer moves it an hour later: the guest's copy has the new time.
    org.s.run("event.update", &json!({"uid": uid, "start": at(start + 3600), "end": at(start + 7200)})).unwrap();
    org.sync_dav(&oid);
    let mut moved = None;
    for _ in 0..10 {
        g.sync_dav(&gid);
        moved = g.s.find_event(&uid).map(|(_, e)| e.event.clone());
        if moved.as_ref().is_some_and(|m| m.start == start + 3600) {
            break;
        }
        g.settle(2);
    }
    let moved = moved.expect("still there");
    eprintln!(
        "after the organizer's change: start {} (want {}), version {}, {:?}, {:?}",
        moved.start,
        start + 3600,
        moved.sequence,
        mailcraft_engine::model::ical::privacy(&moved),
        mailcraft_engine::model::ical::show_as(&moved)
    );
    org.s.run("event.delete", &json!({"uid": uid})).unwrap();
    org.sync_dav(&oid);
    assert_eq!(moved.start, start + 3600, "the organizer's new time in the guest's calendar");
}

/// An invitation from Zoe to the user, `SEQUENCE` `sequence`, at `start` (`YYYYMMDDTHHMMSSZ`).
fn invitation(uid: &str, summary: &str, start: &str, sequence: u32, user: &str) -> Vec<u8> {
    let subject = if sequence == 0 { format!("Invitation: {summary}") } else { format!("Updated invitation: {summary}") };
    format!(
        "From: Zoe Park <zoe@organizer.example>\r\nTo: Riley <{user}>\r\nSubject: {subject}\r\nMessage-ID: <{uid}.{sequence}@organizer.example>\r\n\
         Date: Sat, 31 Oct 2026 09:00:00 +0000\r\nMIME-Version: 1.0\r\nContent-Type: multipart/alternative; boundary=\"b\"\r\n\r\n\
         --b\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n{summary}\r\n--b\r\nContent-Type: text/calendar; charset=utf-8; method=REQUEST\r\n\r\n\
         BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//organizer.example//EN\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:2026103{sequence}T090000Z\r\n\
         DTSTART:{start}\r\nDURATION:PT1H\r\nSUMMARY:{summary}\r\nORGANIZER;CN=Zoe Park:mailto:zoe@organizer.example\r\n\
         ATTENDEE;PARTSTAT=NEEDS-ACTION;RSVP=TRUE:mailto:{user}\r\nSEQUENCE:{sequence}\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n--b--\r\n"
    )
    .into_bytes()
}

/// A guest's own changes keep their copy's version when invitations come by mail (Dovecot and
/// Radicale, which doesn't schedule): two changes put it ahead of the organizer's next version,
/// which was then refused as out of date.
#[test]
#[ignore = "needs real IMAP and CalDAV servers in MAILCRAFT_REAL_GUEST_MAIL"]
fn real_guests_own_changes_by_mail() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GUEST_MAIL") else {
        eprintln!("MAILCRAFT_REAL_GUEST_MAIL isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [imap, calendar] = p.as_slice() else { panic!("MAILCRAFT_REAL_GUEST_MAIL: imap calendar") };
    let user = "riley@studio.example";
    let home = calendar.trim_end_matches('/').rsplit_once('/').map(|(h, _)| format!("{h}/")).expect("a calendar's address");
    let mut app = App::open("guest-mail", "pw");
    app.watch = |e| {
        if let Event::Status { status, .. } = e {
            eprintln!("status: {status:?}");
        }
    };
    let id = app.add_plain(imap, "127.0.0.1:1", json!({"email": user, "password": "pw"}));
    app.s.run("account.dav", &json!({"account": id, "caldav": home})).unwrap();
    app.pump(120, "online", |_, e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    app.sync_dav(&id);
    let mut other = Imap::connect(imap, user, "pw");
    other.create("Trash");
    let tag = std::process::id();
    let (uid, summary) = (format!("guest-{tag}@organizer.example"), format!("Grade review {tag}"));
    other.append("INBOX", "", &invitation(&uid, &summary, "20271105T100000Z", 0, user));
    for _ in 0..60 {
        if app.s.find_event(&uid).is_some() {
            break;
        }
        app.pool.submit(mailcraft_engine::model::Job::SyncFolder { account: id.clone(), folder: "INBOX".into() });
        app.settle(2);
    }
    app.sync_dav(&id);
    let copy = app.s.find_event(&uid).map(|(_, e)| e.event.clone()).expect("put in the calendar");
    assert!(app.s.guest_in(&id, &copy), "a guest's copy");
    assert_eq!(copy.sequence, 0);

    guests_own_changes(&mut app, &uid);
    app.sync_dav(&id);
    let e = app.s.find_event(&uid).map(|(_, e)| e.event.clone()).expect("kept");
    eprintln!(
        "the guest's copy: version {}, {:?}, {:?}",
        e.sequence,
        mailcraft_engine::model::ical::privacy(&e),
        mailcraft_engine::model::ical::show_as(&e)
    );
    assert_eq!(
        (e.sequence, mailcraft_engine::model::ical::privacy(&e), mailcraft_engine::model::ical::show_as(&e)),
        (0, Privacy::Private, ShowAs::Free)
    );
    let stored = http(
        "GET",
        &app.s.find_event(&uid).map(|(_, e)| e.href.clone()).unwrap_or_default(),
        &[("Authorization", &basic(&format!("{user}:pw")))],
        b"",
    )
    .text();
    assert!(unfolded(&stored).lines().any(|l| l == "SEQUENCE:0") || !stored.contains("SEQUENCE:"), "the server's copy keeps it: {stored}");

    // The organizer's change, version 1, an hour later: not out of date, and taken.
    other.append("INBOX", "", &invitation(&uid, &summary, "20271105T110000Z", 1, user));
    let key = app.wait_for_mail(&id, &format!("Updated invitation: {summary}"));
    app.s.run("folder.open", &json!({"account": id, "folder": "INBOX"})).unwrap();
    app.s.run("list.open", &json!({"key": key.to_id()})).unwrap();
    app.pump(60, "the change read", |s, _| s.invite().is_some());
    let card = app.s.invite().expect("its card");
    eprintln!("the change's card: problem {:?}", card.problem);
    assert!(card.problem.is_none(), "not out of date: {:?}", card.problem);
    app.s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    app.settle(3);
    let moved = app.s.find_event(&uid).map(|(_, e)| e.event.clone()).expect("kept");
    assert_eq!(moved.start, copy.start + 3600, "the new time taken");
    app.s.run("event.delete", &json!({"uid": uid})).unwrap();
    app.sync_dav(&id);
}

/// The server, the user's address and password, and the other people's addresses.
fn ews() -> Option<(String, String, String, Vec<String>)> {
    let (Ok(v), Ok(people)) = (std::env::var("MAILCRAFT_REAL_EWS"), std::env::var("MAILCRAFT_REAL_EWS_PEOPLE")) else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_PEOPLE isn't set: skipped");
        return None;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    Some((url.to_string(), user.to_string(), password.to_string(), people.split_whitespace().map(str::to_string).collect()))
}

/// On Exchange (grommunio): a meeting made by another with the user required and a colleague
/// optional (a raw `CreateItem`, as Outlook makes it: MailCraft makes no optional guest) reads
/// back optional in the user's calendar; the user's own changes (Private, Show as, the reminder,
/// the guest's form) are saved, and the organizer's new time still comes into their copy.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS, with two others in MAILCRAFT_REAL_EWS_PEOPLE"]
fn real_guests_on_exchange() {
    let Some((url, user, password, people)) = ews() else { return };
    let [organizer, optional, ..] = people.as_slice() else { panic!("MAILCRAFT_REAL_EWS_PEOPLE: the organizer and an optional guest") };
    let tag = std::process::id();
    let summary = format!("Sound mix {tag}");
    let org = mailcraft_net::ews::Client::connect(&url, organizer, &password, organizer).unwrap();
    let day = 86_400;
    let start = (now() / day + 11) * day + 14 * 3600;
    let z = |t: i64| format!("{}:00Z", at(t));
    let made = org
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToAllAndSaveCopy\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject><t:Start>{}</t:Start><t:End>{}</t:End>\
             <t:RequiredAttendees><t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee></t:RequiredAttendees>\
             <t:OptionalAttendees><t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee></t:OptionalAttendees>\
             </t:CalendarItem></m:Items></m:CreateItem>",
            esc(&summary),
            z(start),
            z(start + 3600),
            esc(&user),
            esc(optional)
        ))
        .unwrap();
    let item = made.find("ItemId").expect("the meeting made");
    let (made_id, change_key) = (item.attr("Id").unwrap_or_default().to_string(), item.attr("ChangeKey").unwrap_or_default().to_string());

    let mut g = App::open("guests-ews", &password);
    let gid = g.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    let find =
        |g: &App| g.s.pim.get(&gid).and_then(|p| p.events.iter().find(|e| e.event.summary == summary && e.event.recurrence_id.is_none()).cloned());
    for _ in 0..20 {
        g.sync_dav(&gid);
        if find(&g).is_some() {
            break;
        }
        g.settle(3);
    }
    let copy = find(&g).expect("the meeting in the user's calendar");
    let roles: Vec<(String, bool)> = copy.event.attendees.iter().map(|a| (a.email.to_ascii_lowercase(), a.optional)).collect();
    eprintln!("the user's copy: {roles:?}, organizer {:?}", copy.event.organizer.as_ref().map(|o| o.email.clone()));
    assert!(roles.contains(&(optional.to_ascii_lowercase(), true)), "the colleague optional: {roles:?}");
    assert!(roles.contains(&(user.to_ascii_lowercase(), false)), "the user required: {roles:?}");
    assert!(g.s.guest_in(&gid, &copy.event), "a guest's copy");
    let version = copy.event.sequence;

    let uid = copy.event.uid.clone();
    guests_own_changes(&mut g, &uid);
    let sync = g.sync_dav(&gid);
    let e = find(&g).expect("kept");
    eprintln!(
        "the user's changes: version {} (was {version}), {:?}, {:?}, errors {:?}",
        e.event.sequence,
        mailcraft_engine::model::ical::privacy(&e.event),
        mailcraft_engine::model::ical::show_as(&e.event),
        sync.errors
    );
    assert_eq!(e.event.sequence, version, "kept its version");
    assert!(!e.dirty && sync.errors.is_empty(), "saved: {:?}", sync.errors);

    // The organizer moves it an hour later: the user's copy has the new time.
    let moved = org.call(&format!(
        "<m:UpdateItem ConflictResolution=\"AlwaysOverwrite\" SendMeetingInvitationsOrCancellations=\"SendToAllAndSaveCopy\"><m:ItemChanges><t:ItemChange>\
         <t:ItemId Id=\"{}\" ChangeKey=\"{}\"/><t:Updates>\
         <t:SetItemField><t:FieldURI FieldURI=\"calendar:Start\"/><t:CalendarItem><t:Start>{}</t:Start></t:CalendarItem></t:SetItemField>\
         <t:SetItemField><t:FieldURI FieldURI=\"calendar:End\"/><t:CalendarItem><t:End>{}</t:End></t:CalendarItem></t:SetItemField>\
         </t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>",
        esc(&made_id),
        esc(&change_key),
        z(start + 3600),
        z(start + 7200)
    ));
    eprintln!("the organizer's change: {:?}", moved.as_ref().err());
    let mut now_at = None;
    for _ in 0..20 {
        g.sync_dav(&gid);
        now_at = find(&g).map(|e| e.event.start);
        if now_at == Some(start + 3600) {
            break;
        }
        g.settle(3);
    }
    let _ = org.call(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(&made_id)
    ));
    assert_eq!(now_at, Some(start + 3600), "the organizer's new time in the user's calendar");
}

/// Both people's accounts in one MailCraft (the organizer's added first, so the guest's isn't the
/// one taken when none is named): each account's copy of the meeting, on a server that
/// schedules, is the one each command naming that account changes, here and on the server. The
/// guest's Private and answer go to the guest's copy alone, keeping its version; the organizer's
/// new time to the organizer's (a new version), which the server then brings into the guest's;
/// the guest's copy deleted leaves the organizer's.
#[test]
#[ignore = "needs a real CalDAV server that schedules in MAILCRAFT_REAL_GUEST_VERSION"]
fn real_guests_two_accounts_in_one_app() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_GUEST_VERSION") else {
        eprintln!("MAILCRAFT_REAL_GUEST_VERSION isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, organizer, guest, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_GUEST_VERSION: server organizer guest password") };
    let ((organizer, organizer_login), (guest, guest_login)) = (person(organizer), person(guest));
    let mut app = App::open("two-accounts", password);
    let oid = app.add(json!({"email": organizer, "username": organizer_login, "password": password, "dav": server}));
    let gid = app.add(json!({"email": guest, "username": guest_login, "password": password, "dav": server}));
    app.sync_dav(&oid);
    app.sync_dav(&gid);
    let tag = std::process::id();
    let start = (now() / 86_400 + 15) * 86_400 + 9 * 3600;
    let made = json!({"account": oid, "summary": format!("Grade check {tag}"), "start": at(start), "end": at(start + 3600), "attendees": guest});
    let uid = app.s.run("event.create", &made).unwrap()["uid"].as_str().unwrap().to_string();
    app.sync_dav(&oid);
    for _ in 0..10 {
        if app.s.find_event_in(Some(&gid), &uid).is_some_and(|(a, _)| a == gid) {
            break;
        }
        app.settle(2);
        app.sync_dav(&gid);
    }
    let copy = |app: &App, id: &str| app.s.find_event_in(Some(id), &uid).filter(|(a, _)| *a == id).map(|(_, e)| e.clone());
    let theirs = copy(&app, &gid).expect("the meeting in the guest's calendar");
    let mine = copy(&app, &oid).expect("the organizer's own copy");
    assert!(app.s.guest_in(&gid, &theirs.event) && !app.s.guest_in(&oid, &mine.event));
    let on_server = |href: &str, login: &str| unfolded(&http("GET", href, &[("Authorization", &basic(&format!("{login}:{password}")))], b"").text());
    // A field's value (no SEQUENCE is version 0).
    let field = |ics: &str, name: &str| {
        ics.lines()
            .find_map(|l| l.strip_prefix(name).map(|s| s.trim().to_string()))
            .unwrap_or_else(|| if name == "SEQUENCE:" { "0".into() } else { String::new() })
    };
    let (guest_href, organizer_href) = (theirs.href.clone(), mine.href.clone());
    let (guest_was, organizer_was) = (on_server(&guest_href, &guest_login), on_server(&organizer_href, &organizer_login));

    // The guest's copy: Private, and an answer, by its account.
    app.s.run("event.update", &json!({"account": gid, "uid": uid, "privacy": "private"})).unwrap();
    app.s.run("event.respond", &json!({"account": gid, "uid": uid, "answer": "tentative"})).unwrap();
    let sync = app.sync_dav(&gid);
    let (g_ics, o_ics) = (on_server(&guest_href, &guest_login), on_server(&organizer_href, &organizer_login));
    eprintln!(
        "after the guest's changes: guest's copy CLASS {:?} SEQUENCE {:?} (was {:?}), {:?}; organizer's CLASS {:?} SEQUENCE {:?} (was {:?}); errors {:?}",
        field(&g_ics, "CLASS:"),
        field(&g_ics, "SEQUENCE:"),
        field(&guest_was, "SEQUENCE:"),
        attendee_line(&g_ics, &guest),
        field(&o_ics, "CLASS:"),
        field(&o_ics, "SEQUENCE:"),
        field(&organizer_was, "SEQUENCE:"),
        sync.errors
    );
    assert_eq!(field(&g_ics, "CLASS:"), "PRIVATE", "the guest's copy is private");
    assert!(attendee_line(&g_ics, &guest).is_some_and(|l| l.contains("PARTSTAT=TENTATIVE")), "and answered");
    assert_eq!(field(&g_ics, "SEQUENCE:"), field(&guest_was, "SEQUENCE:"), "its version kept");
    assert_ne!(field(&o_ics, "CLASS:"), "PRIVATE", "the organizer's copy isn't");
    assert_eq!(field(&o_ics, "SEQUENCE:"), field(&organizer_was, "SEQUENCE:"), "nor a new version of it");
    assert_eq!(copy(&app, &oid).map(|e| ical_private(&e.event)), Some(false), "nor here");

    // The organizer's copy: a new time, by its account; the server brings it to the guest's.
    app.s.run("event.update", &json!({"account": oid, "uid": uid, "start": at(start + 3600), "end": at(start + 7200)})).unwrap();
    app.sync_dav(&oid);
    let o_ics = on_server(&organizer_href, &organizer_login);
    assert_ne!(field(&o_ics, "SEQUENCE:"), field(&organizer_was, "SEQUENCE:"), "a new version of the organizer's");
    let mut moved = None;
    for _ in 0..10 {
        app.sync_dav(&gid);
        moved = copy(&app, &gid).map(|e| e.event.start);
        if moved == Some(start + 3600) {
            break;
        }
        app.settle(2);
    }
    eprintln!("the guest's copy after the organizer's change: start {moved:?} (want {})", start + 3600);
    assert_eq!(moved, Some(start + 3600), "the new time in the guest's copy");

    // The guest's copy deleted, by its account: the organizer's stays.
    app.s.run("event.delete", &json!({"account": gid, "uid": uid, "notify": false})).unwrap();
    app.sync_dav(&gid);
    app.sync_dav(&oid);
    let left = (copy(&app, &gid).is_some(), copy(&app, &oid).is_some());
    eprintln!("after the guest's copy is deleted: (guest's, organizer's) here {left:?}");
    app.s.run("event.delete", &json!({"account": oid, "uid": uid, "notify": false})).unwrap();
    app.sync_dav(&oid);
    assert_eq!(left, (false, true), "the guest's copy gone, the organizer's kept");
}

/// Whether an event is private.
fn ical_private(e: &mailcraft_engine::model::ical::CalEvent) -> bool {
    mailcraft_engine::model::ical::privacy(e) == mailcraft_engine::model::ical::Privacy::Private
}
