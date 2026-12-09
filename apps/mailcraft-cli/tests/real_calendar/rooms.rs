use super::*;

/// Issue #293: a meeting room on a CalDAV server that schedules, run by hand with
/// `MAILCRAFT_REAL_ROOMS="<server> <user> <room> <password> [unlisted]"`: the user `address` or
/// `address=sign-in name` (as `MAILCRAFT_REAL_FREE_BUSY`), the room's address, and `unlisted`
/// for a server that lists no rooms (its rooms are invited by address):
/// - Stalwart 1.2 (a `Resource` account, `booking` `Automatic`, and the Sharing object's
///   `allowDirectoryQueries`): `http://127.0.0.1:23080 ann@st.test harbour@st.test <password>`;
/// - Nextcloud 31 with Calendar Resource Management (a room made with its `occ`
///   `calendar-resource:room:create`):
///   `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann harbour@nc.test <password>`;
/// - SOGo (Mailcow, a resource of kind `location`, one booking at a time; SOGo names it a
///   person, so it isn't listed): `http://127.0.0.1:22080/SOGo/dav ann@mc31.test Harbourroom@mc31.test <password> unlisted`.
///
/// The setup scripts make these rooms. The room is listed, and a meeting invites it as a room:
/// the server answers for it, accepting it; a second meeting at that time is declined (SOGo turns
/// the meeting down as it's stored, in its own words, where the others have the room decline
/// it). Its times are a guest's in the meeting's form, and Next free time goes past the hour it's
/// booked.
///
/// With `MAILCRAFT_REAL_ROOMS_MAIL="<imap> <smtp>"` (GreenMail's, any password) the user's mail
/// is there, MailCraft mailing their meetings' invitations itself: a person invited with the room
/// gets one by mail, the room none (one listed: one that isn't is mailed as a person), its server
/// booking it all the same.
#[test]
#[ignore = "needs a real CalDAV server that schedules, with a room, in MAILCRAFT_REAL_ROOMS"]
fn real_caldav_rooms() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_ROOMS") else {
        eprintln!("MAILCRAFT_REAL_ROOMS isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let (server, user, room, password, listed) = match p.as_slice() {
        [server, user, room, password] => (*server, *user, room.to_string(), *password, true),
        [server, user, room, password, "unlisted"] => (*server, *user, room.to_string(), *password, false),
        _ => panic!("MAILCRAFT_REAL_ROOMS: server user room password [unlisted]"),
    };
    let (user, login) = user.split_once('=').map_or((user.to_string(), user.to_string()), |(e, l)| (e.to_string(), l.to_string()));
    let mail = std::env::var("MAILCRAFT_REAL_ROOMS_MAIL").ok();
    let mail: Option<(String, String)> = mail.as_deref().and_then(|m| m.split_once(' ')).map(|(i, s)| (i.trim().to_string(), s.trim().to_string()));
    // A meeting turned down is said by the sync: not a failure here.
    let watch = |e: &Event| {
        if let Event::DavSynced { sync, .. } = e {
            eprintln!("calendars: {:?}, {} deleted, {:?}", sync.calendars.as_ref().map(Vec::len), sync.deleted.len(), sync.errors);
        }
    };
    let (mut app, id) = match &mail {
        Some((imap, smtp)) => {
            let (mut app, id) = App::at(imap, smtp, &user, &user, password, "rooms-mail");
            app.watch = watch;
            app.s.run("account.dav", &json!({"account": id, "caldav": server, "username": login, "password": password})).unwrap();
            app.pump(120, "online", |_, e| matches!(e, Event::Status { status: mailcraft_engine::model::SyncStatus::Online { .. }, .. }));
            (app, id)
        }
        None => {
            let mut app = App::open("rooms", password);
            app.watch = watch;
            let id = app.add(json!({"email": user, "username": login, "password": password, "dav": server}));
            (app, id)
        }
    };
    app.sync_dav(&id);
    // A person invited with the room, whose invitation MailCraft mails (to GreenMail).
    let person = format!("zoe{}@guests.test", std::process::id());
    let guests = if mail.is_some() { format!("{person}, {room}") } else { room.clone() };

    // Listed by the server, as a room.
    let r = app.s.run("event.rooms", &json!({"account": id})).unwrap();
    if r["asking"] == true {
        app.pump(60, "the rooms", |_, e| matches!(e, Event::Rooms { .. }));
    }
    let r = app.s.run("event.rooms", &json!({"account": id})).unwrap();
    eprintln!("rooms: {r}");
    let rooms = r["rooms"].as_array().cloned().unwrap_or_default();
    let found = rooms.iter().find(|x| x["email"].as_str().is_some_and(|e| e.eq_ignore_ascii_case(&room)));
    if listed {
        assert_eq!(found.map(|x| x["cutype"].clone()), Some(json!("ROOM")), "{r}");
    } else {
        assert!(found.is_none() && r["error"].is_null(), "{r}");
    }

    // A meeting with the room, Wednesday of next week at 10:00 for an hour (UTC); then another at
    // that time.
    let day = 86_400;
    let today = now() / day * day;
    let monday = today + (7 - (today / day + 3) % 7) * day;
    let start = monday + 2 * day + 10 * 3600;
    let at = |t: i64| {
        let (y, m, d) = mailcraft_engine::model::dates::civil_from_days(t / day);
        format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}", t % day / 3600, t % 3600 / 60)
    };
    let tag = std::process::id();
    let make = |app: &mut App, summary: &str| {
        let p =
            json!({"summary": summary, "start": at(start), "end": at(start + 3600), "attendees": guests, "location": "Harbour room", "account": id});
        let uid = app.s.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
        (uid, app.sync_dav(&id).errors)
    };
    let answer = |app: &App, uid: &str| {
        let e = &app.s.find_event(uid).expect("the meeting").1.event;
        e.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(&room)).map(|a| (a.partstat.clone(), a.cutype.clone()))
    };
    let (first, refused) = make(&mut app, &format!("Planning {tag}"));
    assert!(refused.is_empty(), "{refused:?}");
    if listed {
        assert_eq!(answer(&app, &first).map(|(_, c)| c).as_deref(), Some("ROOM"), "invited as a room");
    }
    // The room's server answers for it (at once, or soon after).
    let mut first_answer = answer(&app, &first);
    for _ in 0..10 {
        if first_answer.as_ref().is_some_and(|(p, _)| p != "NEEDS-ACTION") {
            break;
        }
        app.settle(3);
        app.sync_dav(&id);
        first_answer = answer(&app, &first);
    }
    let (second, refused) = make(&mut app, &format!("Clash {tag}"));
    let mut second_answer = answer(&app, &second);
    for _ in 0..10 {
        if !refused.is_empty() || second_answer.as_ref().is_some_and(|(p, _)| p != "NEEDS-ACTION") {
            break;
        }
        app.settle(3);
        app.sync_dav(&id);
        second_answer = answer(&app, &second);
    }
    eprintln!("the room's answers: {first_answer:?}, then {second_answer:?} {refused:?}");
    // By mail: the person's invitation, none for the room.
    let mailed = mail.as_ref().map(|(imap, _)| {
        app.settle(5);
        let planning = format!("Planning {tag}");
        let got = |who: &str| servers::Imap::connect(imap, who, "pw").subjects("INBOX").into_iter().filter(|s| s.contains(&planning)).count();
        (got(&person), got(&room))
    });
    eprintln!("mailed (the person's, the room's): {mailed:?}");

    // Its times in the meeting's form, and Next free time past them.
    let ask = json!({"account": id, "attendees": room, "date": &at(start)[..10]});
    app.s.run("event.scheduling", &ask).unwrap();
    if matches!(app.s.guest_times(&id, &room), mailcraft_engine::GuestTimes::Asking) {
        app.pump(60, "the room's times", |s, _| !matches!(s.guest_times(&id, &room), mailcraft_engine::GuestTimes::Asking));
    }
    let times = app.s.run("event.scheduling", &ask).unwrap();
    eprintln!("the form's: {times}");
    let busy = times["guests"][0]["busy"].as_array().cloned().unwrap_or_default();
    let next = app.s.run("event.nextFree", &json!({"account": id, "attendees": room, "start": at(start), "minutes": 60})).unwrap();
    for uid in [&first, &second] {
        app.s.run("event.delete", &json!({"uid": uid})).unwrap();
    }
    app.sync_dav(&id);
    app.settle(3);
    assert_eq!(first_answer.map(|(p, _)| p).as_deref(), Some("ACCEPTED"), "the room took the meeting");
    let turned_down = refused.iter().any(|e| e.contains("the server turned it down"));
    assert!(turned_down || second_answer.as_ref().is_some_and(|(p, _)| p == "DECLINED"), "taken at that time: {second_answer:?} {refused:?}");
    assert!(busy.iter().any(|b| b["start"].as_i64().is_some_and(|s| s <= start) && b["end"].as_i64().is_some_and(|e| e >= start + 3600)), "{times}");
    assert!(next["found"] == true && next["start"].as_i64().is_some_and(|t| t >= start + 3600), "{next}");
    // A room not listed isn't known for one: mailed as a person (SOGo books it all the same).
    if let Some((person, room)) = mailed {
        assert!(person >= 1 && (room == 0 || !listed), "the person by mail, the room by its server: {person} {room}");
    }
}
