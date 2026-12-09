//! A meeting's optional guests on real servers (issue #429): an optional guest stays optional
//! through MailCraft (CalDAV's `ROLE=OPT-PARTICIPANT`). Never a real account; run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_OPTIONAL="<server> <user> <password>" //!   cargo test -p mailcraft-cli --test real_calendar real_guests -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The user `address` or `address=sign-in name`, as `MAILCRAFT_REAL_FREE_BUSY`'s; any CalDAV
//! server the setup scripts make (`.claude/skills/mailcraft-issues/reference/setup/`): Nextcloud
//! `http://127.0.0.1:26080/remote.php/dav ann@nc.test=ann <password>`, SOGo (Mailcow)
//! `http://127.0.0.1:22080/SOGo/dav ann@mc31.test <password>`, Stalwart
//! `http://127.0.0.1:23080 ann@st.test <password>`, Radicale
//! `http://127.0.0.1:25232 riley@studio.example pw`.
//!
//! Microsoft Graph's `"optional"` can't be tried here (no test tenant): its fake's test has it.

use serde_json::json;

use super::servers::{App, basic, http, now};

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
