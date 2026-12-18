//! Issue #506: a calendar file opened into a calendar picked, on a real CalDAV server: a series
//! with an occurrence of its own stored there whole, then, the file changed, moved to another of
//! the account's calendars and changed there, one item all along. Run by hand, one server at a
//! time (never a real account), with the servers `real_caldav_event_lengths` names:
//!
//! ```text
//! MAILCRAFT_REAL_LENGTHS="<dav server> <user>[=login] <password>" \
//!   cargo test -p mailcraft-cli --test real_calendar real_caldav_a_calendar_file -- --ignored --nocapture
//! ```

use super::*;

#[test]
#[ignore = "needs a real CalDAV server in MAILCRAFT_REAL_LENGTHS"]
fn real_caldav_a_calendar_file_goes_where_its_told() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_LENGTHS") else { return eprintln!("MAILCRAFT_REAL_LENGTHS isn't set: skipped") };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_LENGTHS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    let auth = format!("{login}:{password}");
    let open = |tag: &str| {
        let mut app = App::open(tag, password);
        app.watch = watch;
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        app.sync_dav(&id);
        (app, id)
    };
    let pid = std::process::id();
    let (mut app, id) = open("calendar-file");
    // Two calendars of the test's own.
    let home = app.s.pim[&id].caldav_home.clone().expect("a calendar server");
    let made: Vec<String> = ["one", "two"].iter().map(|n| format!("{}/mc{n}{pid}/", home.trim_end_matches('/'))).collect();
    for url in &made {
        let r = http_as("MKCALENDAR", url, &auth, "application/xml", b"");
        assert!(r.status < 300, "MKCALENDAR {url}: {} {}", r.status, r.text());
    }
    app.sync_dav(&id);
    let calendar = |app: &App, n: usize| {
        let name = format!("mc{}{pid}", ["one", "two"][n]);
        app.s.pim[&id].calendars.iter().find(|c| c.id.contains(&name)).map(|c| c.id.clone()).expect("listed")
    };
    let (one, two) = (calendar(&app, 0), calendar(&app, 1));
    let uid = format!("train-{pid}@rail.example");
    let path = std::env::temp_dir().join(format!("mailcraft-real-train-{pid}.ics"));
    let write = |title: &str| {
        let event = |more: &str| format!("BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261101T090000Z\r\nSUMMARY:{title}\r\n{more}END:VEVENT\r\n");
        let whole = event("DTSTART:20261112T120000Z\r\nDTEND:20261112T150000Z\r\nRRULE:FREQ=DAILY;COUNT=3\r\n");
        let moved = event("RECURRENCE-ID:20261113T120000Z\r\nDTSTART:20261113T140000Z\r\nDTEND:20261113T150000Z\r\n");
        std::fs::write(&path, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{whole}{moved}END:VCALENDAR\r\n")).unwrap();
    };
    // Where it is on the server, as a fresh MailCraft reads it: calendar, title, occurrences' starts.
    let there = |tag: &str| {
        let (fresh, fid) = open(tag);
        let mut parts: Vec<(String, String, i64)> = fresh.s.pim[&fid]
            .events
            .iter()
            .filter(|e| e.event.uid == uid)
            .map(|e| (e.calendar.clone(), e.event.summary.clone(), e.event.start % 86_400 / 3600))
            .collect();
        parts.sort();
        parts
    };
    let both = |cal: &str, title: &str| vec![(cal.to_string(), title.to_string(), 12), (cal.to_string(), title.to_string(), 14)];
    let given = |calendar: &str| json!({"path": path.to_string_lossy(), "account": id, "calendar": calendar});

    write("Train");
    app.s.run("file.open", &given(&one)).unwrap();
    let first = app.sync_dav(&id);
    let after = there("calendar-file-first");
    write("Train, later");
    app.s.run("file.open", &given(&two)).unwrap();
    let second = app.sync_dav(&id);
    let moved = there("calendar-file-moved");
    // Once more where it is, then nothing left to send.
    write("Train, last");
    app.s.run("file.open", &given(&two)).unwrap();
    let third = app.sync_dav(&id);
    let last = there("calendar-file-last");
    // One occurrence of it alone, as other apps send "this one changed": the series stays.
    let one_day = format!(
        "BEGIN:VEVENT\r\nUID:{uid}\r\nDTSTAMP:20261101T090000Z\r\nSUMMARY:Train, one day\r\nRECURRENCE-ID:20261114T120000Z\r\nDTSTART:20261114T160000Z\r\nDTEND:20261114T170000Z\r\nEND:VEVENT\r\n"
    );
    std::fs::write(&path, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{one_day}END:VCALENDAR\r\n")).unwrap();
    app.s.run("file.open", &given(&two)).unwrap();
    let fourth = app.sync_dav(&id);
    let with_one = there("calendar-file-one");
    let unsent = app.s.pim[&id].events.iter().filter(|e| e.event.uid == uid && e.dirty).count();
    for url in &made {
        http_as("DELETE", url, &auth, "application/xml", b"");
    }
    std::fs::remove_file(&path).ok();
    assert_eq!([first.errors, second.errors, third.errors, fourth.errors], [(); 4].map(|()| Vec::<String>::new()));
    assert_eq!(after, both(&one, "Train"));
    assert_eq!(moved, both(&two, "Train, later"), "moved, and changed");
    assert_eq!((last, unsent), (both(&two, "Train, last"), 0));
    let mut expected = both(&two, "Train, last");
    expected.push((two.clone(), "Train, one day".to_string(), 16));
    expected.sort();
    assert_eq!(with_one, expected);
}

/// On an Exchange server, which keeps each occurrence changed on its own apart (run with
/// `MAILCRAFT_REAL_EWS="<EWS address> <user> <password>"`): a file's series and its changed
/// occurrence, then the file changed, then another occurrence alone: each changes its own.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_a_calendar_file_changes_what_it_says() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_EWS") else { return eprintln!("MAILCRAFT_REAL_EWS isn't set: skipped") };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    let open = |tag: &str| {
        let mut app = App::open(tag, password);
        app.watch = watch;
        let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
        app.sync_dav(&id);
        (app, id)
    };
    let pid = std::process::id();
    let (mut app, id) = open("ews-file");
    let path = std::env::temp_dir().join(format!("mailcraft-real-ews-{pid}.ics"));
    let put = |app: &mut App, uid: &str, parts: &[(&str, &str)]| {
        let part = |(title, more): &(&str, &str)| format!("BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{title} {pid}\r\n{more}END:VEVENT\r\n");
        let parts: String = parts.iter().map(part).collect();
        std::fs::write(&path, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Test//EN\r\n{parts}END:VCALENDAR\r\n")).unwrap();
        app.s.run("file.open", &json!({"path": path.to_string_lossy(), "account": id})).unwrap();
        // The series first, then what's changed of it, by the series' item.
        let mut errors = app.sync_dav(&id).errors;
        errors.extend(app.sync_dav(&id).errors);
        assert_eq!(errors, Vec::<String>::new());
    };
    let whole = "DTSTART:20261112T120000Z\r\nDTEND:20261112T130000Z\r\nRRULE:FREQ=DAILY;COUNT=4\r\n";
    let second = "RECURRENCE-ID:20261113T120000Z\r\nDTSTART:20261113T150000Z\r\nDTEND:20261113T160000Z\r\n";
    let third = "RECURRENCE-ID:20261114T120000Z\r\nDTSTART:20261114T170000Z\r\nDTEND:20261114T180000Z\r\n";
    let from = mailcraft_engine::model::dates::days_from_civil(2026, 11, 12) * 86_400;
    let shown = |tag: &str| {
        let (fresh, _) = open(tag);
        let mark = format!(" {pid}");
        let mut v: Vec<(i64, String)> = fresh
            .s
            .agenda(from, from + 6 * 86_400)
            .into_iter()
            .filter(|a| a.summary.ends_with(&mark))
            .map(|a| ((a.start - from) / 3600, a.summary.trim_end_matches(&mark).to_string()))
            .collect();
        v.sort();
        v
    };
    let want = |v: [(i64, &str); 4]| v.map(|(h, t)| (h, t.to_string())).to_vec();

    put(&mut app, &format!("ews-{pid}@rail.example"), &[("Train", whole), ("Train, second", second)]);
    let first = shown("ews-file-first");
    // The server may name it by a uid of its own.
    let is_ours = |e: &&mailcraft_engine::model::pim::StoredEvent| e.event.summary.ends_with(&format!(" {pid}"));
    let uid = app.s.pim[&id].events.iter().find(is_ours).map(|e| e.event.uid.clone()).expect("stored");
    put(&mut app, &uid, &[("Bus", whole), ("Bus, second", second)]);
    let changed = shown("ews-file-changed");
    put(&mut app, &uid, &[("Bus, third", third)]);
    let one = shown("ews-file-one");
    let _ = app.s.run("event.delete", &json!({"uid": uid}));
    app.sync_dav(&id);
    std::fs::remove_file(&path).ok();
    assert_eq!(first, want([(12, "Train"), (39, "Train, second"), (60, "Train"), (84, "Train")]));
    assert_eq!(changed, want([(12, "Bus"), (39, "Bus, second"), (60, "Bus"), (84, "Bus")]));
    assert_eq!(one, want([(12, "Bus"), (39, "Bus, second"), (65, "Bus, third"), (84, "Bus")]));
}
