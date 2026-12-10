use super::*;

use crate::servers::unescape;
use mailcraft_engine::model::pim::work_hours::WorkPeriod;

/// The work time a CalDAV server keeps (RFC 7953's `calendar-availability`, on the scheduling
/// inbox), run by hand with `MAILCRAFT_REAL_WORK_TIME="<server> <user> <colleague> <password>"`
/// (as `MAILCRAFT_REAL_FREE_BUSY`):
/// - Stalwart: `http://127.0.0.1:23080 ann@st.test bob@st.test <password>`;
/// - Nextcloud: `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann bob@nc.test=bob <password>`.
///
/// SOGo refuses the property (`real_caldav_work_time_refused`), and Radicale has no scheduling
/// inbox: neither keeps one.
///
/// The server's is taken away first. A MailCraft whose work time wasn't set gives it none; once
/// set here, with a shorter Friday, it goes to the server; the colleague's MailCraft sees the
/// user unavailable from Friday's end, as the server's free/busy answer says. A holiday blocked
/// out on the server is left as it is when the work time changes here. Then the server's is
/// changed as Nextcloud's Availability settings write it (each day's own hours, in Dhaka's zone),
/// and taken here.
#[test]
#[ignore = "needs a real CalDAV server that schedules in MAILCRAFT_REAL_WORK_TIME"]
fn real_caldav_work_time() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_WORK_TIME") else {
        eprintln!("MAILCRAFT_REAL_WORK_TIME isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, colleague, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_WORK_TIME: server user colleague password") };
    let person = |s: &str| s.split_once('=').map_or((s.to_string(), s.to_string()), |(e, l)| (e.to_string(), l.to_string()));
    let ((user, user_login), (colleague, colleague_login)) = (person(user), person(colleague));
    let open = |tag: &str, email: &str, login: &str| {
        let mut app = App::open(tag, password);
        app.watch = watch;
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        app.sync_dav(&id);
        (app, id)
    };
    let auth = format!("{user_login}:{password}");
    // The user's scheduling inbox, as the server names it.
    let home = {
        let (app, id) = open("work-time-look", &user, &user_login);
        app.s.pim[&id].caldav_home.clone().expect("the calendars found")
    };
    let propfind = |url: &str, prop: &str| {
        let body = format!(r#"<d:propfind xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:prop>{prop}</d:prop></d:propfind>"#);
        http_as("PROPFIND", url, &auth, "application/xml", body.as_bytes()).text()
    };
    let origin = |url: &str| url.split('/').take(3).collect::<Vec<_>>().join("/");
    let principal =
        between(propfind(&home, "<d:current-user-principal/>").split_once("current-user-principal").expect("a principal").1, "href>", "<")
            .expect("the principal's href");
    let inbox = between(
        propfind(&format!("{}{principal}", origin(&home)), "<c:schedule-inbox-URL/>").split_once("schedule-inbox-URL").expect("an inbox").1,
        "href>",
        "<",
    )
    .expect("the inbox's href");
    let inbox = format!("{}{inbox}", origin(&home));
    let set = |value: Option<&str>| {
        let body = match value {
            Some(v) => format!(
                r#"<d:propertyupdate xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:set><d:prop><c:calendar-availability>{}</c:calendar-availability></d:prop></d:set></d:propertyupdate>"#,
                v.replace('&', "&amp;").replace('<', "&lt;")
            ),
            None => r#"<d:propertyupdate xmlns:d="DAV:" xmlns:c="urn:ietf:params:xml:ns:caldav"><d:remove><d:prop><c:calendar-availability/></d:prop></d:remove></d:propertyupdate>"#.into(),
        };
        let r = http_as("PROPPATCH", &inbox, &auth, "application/xml", body.as_bytes());
        assert!(r.status == 207 || r.status == 200, "PROPPATCH {}: {}", r.status, r.text());
        // Kept, or refused in the multistatus (Stalwart keeps working hours alone).
        !r.text().contains(" 403 ")
    };
    assert!(set(None));

    let value_there = || {
        let kept = propfind(&inbox, "<c:calendar-availability/>");
        between(&kept, "calendar-availability>", "</").map(|v| unescape(v.trim_start_matches("<![CDATA[").trim_end_matches("]]>")))
    };

    // A MailCraft whose work time wasn't set: none given to the server.
    let (mut app, id) = open("work-time-user", &user, &user_login);
    let read = |app: &mut App| app.pump(60, "the server's work time", |_, e| matches!(e, Event::WorkTime { .. }));
    read(&mut app);
    app.settle(3);
    assert_eq!(value_there(), None, "the default isn't given");
    // Set here, a Friday to 13:00: written, read back and agreed.
    let agreed = |app: &App| app.s.prefs.mailbox_work.get(&id).map(|a| a.each_day.clone());
    app.s.run("calendar.workTime", &json!({"eachDay": true})).unwrap();
    app.s.run("calendar.workTime", &json!({"day": 4, "end": "13:00"})).unwrap();
    read(&mut app);
    read(&mut app);
    assert_eq!(agreed(&app).map(|a| a.len()), Some(2), "agreed on each day's");
    let value = value_there().expect("a work time kept");
    eprintln!("kept: {value}");
    let work = mailcraft_engine::model::ical::read_availability(&value, now()).expect("readable").expect("one");
    assert_eq!(
        work.periods,
        [WorkPeriod { days: 0b000_1111, start: 8 * 60, end: 17 * 60 }, WorkPeriod { days: 0b001_0000, start: 8 * 60, end: 13 * 60 }],
        "{value}"
    );

    // The colleague sees the user unavailable from 13:00 on Friday of next week (UTC).
    let day = 86_400;
    let today = now() / day * day;
    // 1970-01-01 was a Thursday: the days since a Monday are (days + 3) % 7.
    let monday = today + (7 - (today / day + 3) % 7) * day;
    let friday_one = monday + 4 * day + 13 * 3600;
    let (mut theirs, tid) = open("work-time-colleague", &colleague, &colleague_login);
    theirs.pool.submit(Job::FreeBusy { account: tid.clone(), people: vec![user.clone()], from: monday, to: monday + 7 * day });
    let mut answer = None;
    theirs.pump(60, "the user's times", |_, e| match e {
        Event::FreeBusy { answers, .. } => {
            answer = answers.first().cloned();
            true
        }
        _ => false,
    });
    let answer = answer.expect("an answer");
    eprintln!("{answer:?}");
    assert!(
        answer.busy.iter().any(|b| b.start == friday_one && format!("{:?}", b.show_as) == "OutOfOffice"),
        "unavailable from Friday's end: {answer:?}"
    );

    // A holiday blocked out beside the week, on the server: when the work time changes here,
    // it's said that MailCraft can't hold it, and nothing is written over it. (Stalwart keeps
    // working hours alone, refusing one with a holiday: nothing to leave as it is there.)
    let holiday = value.replace(
        "END:VAVAILABILITY",
        "BEGIN:AVAILABLE\r\nUID:real-holiday\r\nDTSTAMP:20261201T000000Z\r\nDTSTART:20261224T000000Z\r\nDTEND:20261227T000000Z\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY",
    );
    if set(Some(&holiday)) {
        let before = value_there();
        let change = |app: &mut App, end: &str| {
            app.s.run("calendar.workTime", &json!({"day": 0, "end": end})).unwrap();
            let mut why = None;
            app.pump(60, "the server's work time", |_, e| match e {
                Event::WorkTime { error, .. } => {
                    why = error.clone();
                    true
                }
                _ => false,
            });
            app.settle(3);
            why
        };
        let why = change(&mut app, "18:00");
        assert!(why.as_deref().is_some_and(|w| w.contains("aren't every week")), "{why:?}");
        assert_eq!(value_there(), before, "left as it was");
        // Put back as agreed, so nothing waits to be written.
        change(&mut app, "17:00");
        assert_eq!(value_there(), before);
    } else {
        eprintln!("the server didn't keep a holiday beside the week: that step isn't run");
    }

    // Changed on the server, as Nextcloud's settings write it: Monday to Wednesday 09:00 to 17:00
    // and Thursday 10:00 to 14:00, in Dhaka (six hours east). Read again (as each hour): taken.
    assert!(set(Some(
        "BEGIN:VCALENDAR\r\nPRODID:Nextcloud DAV app\r\nBEGIN:VTIMEZONE\r\nTZID:Asia/Dhaka\r\nBEGIN:STANDARD\r\nTZNAME:+06\r\nTZOFFSETFROM:+0600\r\n\
TZOFFSETTO:+0600\r\nDTSTART:19700101T000000\r\nEND:STANDARD\r\nEND:VTIMEZONE\r\nBEGIN:VAVAILABILITY\r\nBEGIN:AVAILABLE\r\n\
DTSTART;TZID=Asia/Dhaka:20261207T090000\r\nDTEND;TZID=Asia/Dhaka:20261207T170000\r\nUID:real-1\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,TU,WE\r\n\
END:AVAILABLE\r\nBEGIN:AVAILABLE\r\nDTSTART;TZID=Asia/Dhaka:20261210T100000\r\nDTEND;TZID=Asia/Dhaka:20261210T140000\r\nUID:real-2\r\n\
RRULE:FREQ=WEEKLY;BYDAY=TH\r\nEND:AVAILABLE\r\nEND:VAVAILABILITY\r\nEND:VCALENDAR\r\n",
    )));
    // Read again with the next calendar sync an hour on, as the app does.
    app.s.clock.now += 3600;
    app.pool.submit(Job::SyncDav { account: id.clone() });
    read(&mut app);
    assert_eq!(app.s.work_time().days, 0b000_1111, "Friday not worked there");
    assert_eq!([app.s.day_hours(0), app.s.day_hours(3)], [(3 * 60, 11 * 60), (4 * 60, 8 * 60)]);
    assert_eq!(agreed(&app).map(|a| a.len()), Some(2), "agreed on the server's, nothing written");
    assert!(set(None));
}

/// A CalDAV server that says it schedules but won't keep a work time (SOGo: "cannot be set"),
/// run by hand with `MAILCRAFT_REAL_WORK_TIME_REFUSED="<server> <user> <password>"`:
/// - SOGo (Mailcow): `http://127.0.0.1:22080/SOGo/dav ann@mc31.test <password>`.
///
/// The work time set here is offered once, refused and said; changed again, it isn't sent.
#[test]
#[ignore = "needs a real CalDAV server that refuses calendar-availability in MAILCRAFT_REAL_WORK_TIME_REFUSED"]
fn real_caldav_work_time_refused() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_WORK_TIME_REFUSED") else {
        eprintln!("MAILCRAFT_REAL_WORK_TIME_REFUSED isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_WORK_TIME_REFUSED: server user password") };
    let mut app = App::open("work-time-refused", password);
    app.watch = watch;
    let id = app.add(json!({"email": user, "username": user, "password": password, "dav": server}));
    app.sync_dav(&id);
    let said = |app: &mut App| {
        let mut why = None;
        app.pump(60, "the server's work time", |_, e| match e {
            Event::WorkTime { error, .. } => {
                why = error.clone();
                true
            }
            _ => false,
        });
        why
    };
    assert_eq!(said(&mut app), None, "read: none kept");
    app.s.run("calendar.workTime", &json!({"start": "09:00"})).unwrap();
    assert_eq!(said(&mut app), None, "read again");
    let refused = said(&mut app);
    assert!(refused.as_deref().is_some_and(|w| w.contains("doesn't keep a work time (HTTP 403)")), "{refused:?}");
    app.s.run("calendar.workTime", &json!({"start": "10:00"})).unwrap();
    assert_eq!(said(&mut app), None);
    let again = said(&mut app);
    assert!(again.as_deref().is_some_and(|w| w.contains("keeps no work time")), "not sent again: {again:?}");
}
