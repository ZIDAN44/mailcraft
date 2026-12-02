//! Issue #318: an event's start or end changed alone, as its edge is dragged in the calendar,
//! changed on the server: an event made longer at its end and earlier at its start, and one
//! occurrence of a weekly series made shorter on its own, as a fresh MailCraft reads them back.
//! Run by hand, one server at a time (never a real account):
//!
//! ```text
//! MAILCRAFT_REAL_LENGTHS="<dav server> <user>[=login] <password>" \
//!   cargo test -p mailcraft-cli --test real_calendar real_caldav_event_lengths -- --ignored --nocapture
//! MAILCRAFT_REAL_EWS="<EWS address> <user> <password>" \
//!   cargo test -p mailcraft-cli --test real_calendar real_ews_event_lengths -- --ignored --nocapture
//! ```
//! - Radicale: `http://127.0.0.1:25232/ riley@studio.example pw`;
//! - Nextcloud: `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann <password>`;
//! - Stalwart: `http://127.0.0.1:23080 ann@st.test <password>`;
//! - grommunio's EWS: `http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>`.

use super::*;

/// The event and the series made, their edges dragged, read back by a fresh MailCraft from the
/// server; `open(tag)` adds the account to a MailCraft of its own and syncs it.
fn lengths(open: &dyn Fn(&str) -> (App, String)) {
    let (mut app, id) = open("lengths");
    let tag = std::process::id();
    let (one, series) = (format!("Lengths {tag}"), format!("Lengths series {tag}"));
    app.s.run("event.create", &json!({"summary": one, "start": "2026-12-08T10:00", "end": "2026-12-08T11:00", "account": id})).unwrap();
    app.s
        .run("event.create", &json!({"summary": series, "start": "2026-12-07T09:00", "end": "2026-12-07T09:30", "repeat": "weekly", "account": id}))
        .unwrap();
    app.sync_dav(&id);
    // By the server's own UIDs, as it reads them back (Exchange gives its own).
    let made = |app: &App, id: &str, summary: &str| {
        app.s.pim[id]
            .events
            .iter()
            .find(|e| e.event.summary == summary && e.event.recurrence_id.is_none())
            .map(|e| (e.event.uid.clone(), e.event.start, e.event.end))
            .unwrap_or_else(|| panic!("{summary} on the server"))
    };
    let (uid, start, end) = made(&app, &id, &one);
    let (series_uid, first, first_end) = made(&app, &id, &series);
    let week = 7 * 86_400;
    // Its end half an hour later, its start a quarter of an hour earlier; the series' second
    // occurrence ends a quarter of an hour sooner.
    app.s.run("event.move", &json!({"uid": uid, "by": 1800, "edge": "end"})).unwrap();
    app.s.run("event.move", &json!({"uid": uid, "by": -900, "edge": "start"})).unwrap();
    app.s.run("event.move", &json!({"uid": series_uid, "occurrence": first + week, "by": -900, "edge": "end"})).unwrap();
    app.sync_dav(&id);
    let (fresh, fid) = open("lengths-read");
    let got = fresh.s.pim[&fid].events.iter().find(|e| e.event.uid == uid).map(|e| (e.event.start, e.event.end));
    let shown: Vec<(i64, i64)> =
        fresh.s.agenda(first, first + 3 * week).into_iter().filter(|a| a.uid == series_uid).map(|a| (a.start, a.end)).collect();
    eprintln!("made {start}..{end}, read back {got:?}; the series {shown:?}");
    for u in [&uid, &series_uid] {
        let _ = app.s.run("event.delete", &json!({"uid": u}));
    }
    app.sync_dav(&id);
    assert_eq!(got, Some((start - 900, end + 1800)), "its start and end, each moved alone");
    assert_eq!(shown, [(first, first_end), (first + week, first_end + week - 900), (first + 2 * week, first_end + 2 * week)], "one occurrence");
}

#[test]
#[ignore = "needs a real CalDAV server in MAILCRAFT_REAL_LENGTHS"]
fn real_caldav_event_lengths() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_LENGTHS") else { return eprintln!("MAILCRAFT_REAL_LENGTHS isn't set: skipped") };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [server, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_LENGTHS: server user password") };
    let (email, login) = user.split_once('=').unwrap_or((user, user));
    lengths(&|tag: &str| {
        let mut app = App::open(tag, password);
        app.watch = watch;
        let id = app.add(json!({"email": email, "username": login, "password": password, "dav": server}));
        app.sync_dav(&id);
        (app, id)
    });
}

#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_event_lengths() {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_EWS") else { return eprintln!("MAILCRAFT_REAL_EWS isn't set: skipped") };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    lengths(&|tag: &str| {
        let mut app = App::open(tag, password);
        app.watch = watch;
        let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
        app.sync_dav(&id);
        (app, id)
    });
}
