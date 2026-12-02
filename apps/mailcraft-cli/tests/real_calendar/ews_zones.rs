//! Time zones on an Exchange account (issue #365), against grommunio in Docker (never a real
//! account), run by hand:
//!
//! ```text
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   cargo test -p mailcraft-cli --test real_calendar real_ews_series -- --ignored --nocapture --test-threads 1
//! ```
//!
//! A weekly series across the end of winter time in Berlin (28 March 2027): made in MailCraft, it
//! goes to the server in its zone; made as Outlook makes it, MailCraft reads its zone; made with
//! none, it's in the computer's. Each keeps its time of day there, as the server repeats it.

use mailcraft_engine::model::zone::Zone;
use mailcraft_net::ews::{Client, esc};
use serde_json::json;

use super::servers::App;

/// The server, the address and the password.
fn given() -> Option<(String, String, String)> {
    let Ok(v) = std::env::var("MAILCRAFT_REAL_EWS") else {
        eprintln!("MAILCRAFT_REAL_EWS isn't set: skipped");
        return None;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    Some((url.to_string(), user.to_string(), password.to_string()))
}

/// 22 March 2027, a Monday, at midnight UTC.
const MONDAY: i64 = 1_805_673_600;
const DAY: i64 = 86_400;

/// The starts of the occurrences of `subject` in its first three weeks, as the server repeats it.
fn on_the_server(c: &Client, subject: &str) -> Vec<i64> {
    let stamp = mailcraft_engine::model::dates::utc_stamp;
    let r = c
        .call(&format!(
            "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
             <t:FieldURI FieldURI=\"item:Subject\"/><t:FieldURI FieldURI=\"calendar:Start\"/></t:AdditionalProperties></m:ItemShape>\
             <m:CalendarView StartDate=\"{}\" EndDate=\"{}\"/><m:ParentFolderIds><t:DistinguishedFolderId Id=\"calendar\"/></m:ParentFolderIds></m:FindItem>",
            stamp(MONDAY),
            stamp(MONDAY + 21 * DAY)
        ))
        .unwrap();
    let mut items = Vec::new();
    r.all("CalendarItem", &mut items);
    let mut starts: Vec<i64> = items.into_iter().filter(|i| i.text_of("Subject") == Some(subject)).filter_map(|i| utc(i.text_of("Start")?)).collect();
    starts.sort_unstable();
    starts
}

/// `2027-03-22T08:00:00Z` in Unix seconds.
fn utc(s: &str) -> Option<i64> {
    let n = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let day = mailcraft_engine::model::dates::days_from_civil(n(0..4)?, u32::try_from(n(5..7)?).ok()?, u32::try_from(n(8..10)?).ok()?);
    Some(day * DAY + n(11..13)? * 3600 + n(14..16)? * 60 + n(17..19)?)
}

/// The starts of the occurrences of `subject` in its first three weeks, as MailCraft repeats it.
fn here(app: &App, id: &str, subject: &str) -> Vec<i64> {
    let events: Vec<_> = app.s.pim[id].events.iter().filter(|e| e.event.summary == subject).map(|e| &e.event).collect();
    mailcraft_engine::model::ical::occurrences(&events, MONDAY, MONDAY + 21 * DAY).iter().map(|o| o.start).collect()
}

/// An appointment made on the server, as another program makes it: its id.
fn made_there(c: &Client, subject: &str, zone: Option<&str>) -> String {
    let zone = zone.map(|z| format!("<t:StartTimeZone Id=\"{}\"/>", esc(z))).unwrap_or_default();
    let r = c
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject><t:Start>2027-03-22T08:00:00Z</t:Start>\
             <t:End>2027-03-22T08:30:00Z</t:End><t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek>\
             </t:WeeklyRecurrence><t:NumberedRecurrence><t:StartDate>2027-03-22</t:StartDate><t:NumberOfOccurrences>3</t:NumberOfOccurrences>\
             </t:NumberedRecurrence></t:Recurrence>{zone}</t:CalendarItem></m:Items></m:CreateItem>",
            esc(subject)
        ))
        .unwrap();
    r.find("ItemId").and_then(|i| i.attr("Id")).map(str::to_string).expect("made")
}

fn delete(c: &Client, id: &str) {
    let _ = c.call(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(id)
    ));
}

/// Issue #365: a series in Berlin, 09:00 on Mondays, is at 08:00 UTC before summer time and at
/// 07:00 after, here and on the server, wherever it was made. MailCraft wrote its own in no zone
/// (the server kept it at 08:00 UTC) and read the server's as UTC.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_series_keep_their_time_of_day_in_their_zone() {
    let Some((url, user, password)) = given() else { return };
    let tag = std::process::id();
    let berlin = Zone::named("Europe/Berlin");
    let mut app = App::open("ews-zones", &password);
    app.s.clock = app.s.clock.in_zone(berlin);
    let id = app.add(json!({"email": user, "username": user, "password": password, "ews": url}));
    app.sync_dav(&id);
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let nine = [MONDAY + 8 * 3600, MONDAY + 7 * DAY + 7 * 3600, MONDAY + 14 * DAY + 7 * 3600];

    // Made here, in the computer's zone.
    let mine = format!("Zone made here {tag}");
    app.s
        .run("event.create", &json!({"summary": mine, "start": "2027-03-22T09:00", "end": "2027-03-22T09:30", "repeat": "weekly", "account": id}))
        .unwrap();
    app.sync_dav(&id);
    assert_eq!(on_the_server(&c, &mine), nine, "made here, on the server");

    // Made as Outlook makes it, in its zone; and with none.
    let theirs = format!("Zone made there {tag}");
    let none = format!("Zone made in none {tag}");
    let made = [made_there(&c, &theirs, Some("W. Europe Standard Time")), made_there(&c, &none, None)];
    app.sync_dav(&id);
    assert_eq!(on_the_server(&c, &theirs), nine, "the server's own");
    assert_eq!(here(&app, &id, &theirs), nine, "made there, here");
    let zone = |s: &str| app.s.pim[&id].events.iter().find(|e| e.event.summary == s).map(|e| e.event.tzid.clone());
    assert_eq!(zone(&theirs).as_deref(), Some("Europe/Berlin"));
    assert_eq!(zone(&none).as_deref(), Some("Europe/Berlin"), "no zone: the computer's");
    assert_eq!(here(&app, &id, &none), nine, "no zone, here");
    eprintln!("{mine}, {theirs}, {none}: 09:00 in Berlin, summer and winter");

    for e in app.s.pim[&id].events.iter().filter(|e| e.event.summary == mine) {
        delete(&c, &e.href);
    }
    for m in made {
        delete(&c, &m);
    }
}
