//! A meeting's guests written to Exchange (issue #522).

use mailcraft_model::ical::{Attendee, CalEvent};
use mailcraft_model::pim::{DavSync, Pim, StoredEvent};

use super::*;

const ME: &str = "riley@contoso.example";

/// A mailbox with a calendar, and the calendar's id.
fn mailbox() -> (Data, String) {
    let mut d = Data::default();
    let cal = d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    (d, cal)
}

fn guest(email: &str) -> Attendee {
    Attendee { email: email.into(), ..Default::default() }
}

/// An hour's meeting `uid` with Zoe, Max (who needn't come) and a room, organized by `who`, as the
/// server has it.
fn meeting(d: &mut Data, cal: &str, uid: &str, who: &str) {
    let one =
        |email: &str| format!("<t:Attendee><t:Mailbox><t:Name>{email}</t:Name><t:EmailAddress>{email}</t:EmailAddress></t:Mailbox></t:Attendee>");
    let el = parse(&format!(
        "<t:CalendarItem><t:Subject>Plans</t:Subject><t:UID>{uid}</t:UID><t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T10:00:00Z</t:End>\
         <t:Organizer><t:Mailbox><t:EmailAddress>{who}</t:EmailAddress></t:Mailbox></t:Organizer>\
         <t:RequiredAttendees>{}{}<t:Attendee><t:Mailbox><t:Name>Someone with no address</t:Name></t:Mailbox></t:Attendee></t:RequiredAttendees>\
         <t:OptionalAttendees>{}</t:OptionalAttendees><t:Resources>{}</t:Resources></t:CalendarItem>",
        one("zoe@contoso.example"),
        one("ana@contoso.example"),
        one("max@contoso.example"),
        one("room@contoso.example"),
    ));
    d.pim.push(PimItem::new(uid, cal, el.kids[0].clone()));
}

fn client(server: &Server) -> crate::ews::Client {
    crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, ME).unwrap()
}

fn push(c: &crate::ews::Client, event: StoredEvent) -> (DavSync, Vec<String>) {
    let uid = event.event.uid.clone();
    let sync = crate::ews_pim::sync(c, &Pim { events: vec![StoredEvent { dirty: true, ..event }], ..Default::default() }, 1_792_000_100).unwrap();
    let back = sync.events.iter().find(|e| e.event.uid == uid).expect("the meeting");
    let guests = back.event.attendees.iter().map(|a| a.email.clone()).collect();
    (sync, guests)
}

/// The guests taken off a meeting the user organizes, and one put on it, stay so: they weren't
/// written, and the server's list came back. The rest of each list stays as the server has it.
#[test]
fn guests_changed_here_are_changed_on_exchange() {
    let (mut d, cal) = mailbox();
    meeting(&mut d, &cal, "plans-1", ME);
    let server = serve(d);
    let c = client(&server);
    let read = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut here = read.events[0].clone();
    assert_eq!(here.event.attendees.len(), 4);
    // Saved with nothing of them changed: nothing of them sent.
    here.event.location = "Studio 2".into();
    let (sync, _) = push(&c, here.clone());
    here.etag.clone_from(&sync.events[0].etag);
    assert_eq!(server.data.lock().unwrap().appointment_changes.pop(), Some(vec!["calendar:Location".to_string()]));

    here.event.attendees.retain(|a| !a.email.starts_with("zoe") && !a.email.starts_with("max"));
    here.event.attendees.push(guest("sam@contoso.example"));
    let (sync, guests) = push(&c, here.clone());
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(guests, ["ana@contoso.example", "sam@contoso.example", "room@contoso.example"]);
    {
        let d = server.data.lock().unwrap();
        assert_eq!(d.appointment_changes.last().unwrap(), &["calendar:RequiredAttendees", "calendar:OptionalAttendees"], "the room's list as it was");
        let names: Vec<_> = d.pim.iter().find(|p| p.id == "plans-1").unwrap().el.child("RequiredAttendees").unwrap().children("Attendee").collect();
        assert!(names.iter().any(|a| a.find("Name").is_some_and(|n| n.text == "Someone with no address")), "never shown here: left there");
    }
}

/// A meeting made here goes with its guests, rooms apart, under the uid its invitation was mailed
/// with; the server mails nobody. One that won't take the uid gives its own.
#[test]
fn a_meeting_made_here_keeps_its_guests() {
    let (d, _) = mailbox();
    let server = serve(d);
    let c = client(&server);
    let event = CalEvent {
        uid: "made-here@mailcraft.example".into(),
        summary: "Plans".into(),
        start: 1_791_200_000,
        end: 1_791_203_600,
        organizer: Some(guest(ME)),
        attendees: vec![
            guest("zoe@contoso.example"),
            Attendee { optional: true, ..guest("max@contoso.example") },
            Attendee { cutype: "ROOM".into(), ..guest("room@contoso.example") },
        ],
        ..Default::default()
    };
    let new = StoredEvent { calendar: crate::ews_pim::CALENDAR.into(), event, ..Default::default() };
    let (sync, guests) = push(&c, new);
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(guests, ["zoe@contoso.example", "max@contoso.example", "room@contoso.example"]);
    let d = server.data.lock().unwrap();
    let made = &d.pim.last().unwrap().el;
    let order: Vec<&str> = made
        .kids
        .iter()
        .map(|k| k.name.as_str())
        .filter(|n| ["UID", "Start", "Location", "RequiredAttendees", "OptionalAttendees", "Resources"].contains(n))
        .collect();
    assert_eq!(order, ["UID", "Start", "Location", "RequiredAttendees", "OptionalAttendees", "Resources"], "the schema's order");
}

/// Someone else's meeting: its guests are theirs to say, whatever the copy here has.
#[test]
fn someone_elses_meeting_keeps_its_guests() {
    let (mut d, cal) = mailbox();
    meeting(&mut d, &cal, "plans-1", "ana@contoso.example");
    let server = serve(d);
    let c = client(&server);
    let mut here = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap().events[0].clone();
    here.event.attendees.clear();
    here.event.categories = vec!["Work".into()];
    let (_, guests) = push(&c, here);
    assert_eq!(guests.len(), 4);
    assert_eq!(server.data.lock().unwrap().appointment_changes.last().unwrap(), &["item:Categories"]);
}

/// A guest put in from Outlook since the meeting was read here isn't taken out by a change made
/// here: the server's guests stay, and that's said.
#[test]
fn guests_changed_on_both_sides_stay_as_the_servers() {
    let (mut d, cal) = mailbox();
    meeting(&mut d, &cal, "plans-1", ME);
    let server = serve(d);
    let c = client(&server);
    let mut here = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap().events[0].clone();
    server.data.lock().unwrap().change_keys.push(("plans-1".into(), "changed-since".into()));
    here.event.attendees.remove(0);
    here.event.location = "Studio 2".into();
    let (sync, guests) = push(&c, here);
    assert_eq!(guests.len(), 4);
    assert_eq!(sync.events[0].event.location, "Studio 2", "the rest goes");
    assert!(sync.errors.iter().any(|e| e.contains("guests")), "{:?}", sync.errors);
}

/// A guest put in here goes in though the meeting changed there since it was read (a guest's
/// answer changes it): it was dropped, the server's list kept. Those the server names its own way
/// (a colleague gone, by Exchange's `EX` address) are written back so, where they went back as an
/// address of the internet's, which Exchange refuses.
#[test]
fn a_guest_put_in_goes_in_whatever_changed_there() {
    let (mut d, cal) = mailbox();
    meeting(&mut d, &cal, "plans-1", ME);
    let gone = "<t:Attendee><t:Mailbox><t:Name>Old colleague</t:Name><t:EmailAddress>/O=CONTOSO/OU=EXCHANGE/CN=RECIPIENTS/CN=OLD</t:EmailAddress><t:RoutingType>EX</t:RoutingType><t:MailboxType>Mailbox</t:MailboxType></t:Mailbox></t:Attendee>";
    let item = &mut d.pim[0].el;
    if let Some(list) = item.kids.iter_mut().find(|k| k.name.ends_with("RequiredAttendees")) {
        list.kids.push(parse(gone).kids[0].clone());
    }
    let server = serve(d);
    let c = client(&server);
    let mut here = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap().events[0].clone();
    server.data.lock().unwrap().change_keys.push(("plans-1".into(), "answered-since".into()));
    here.event.attendees.push(guest("sam@contoso.example"));
    let (sync, guests) = push(&c, here);
    assert!(guests.iter().any(|g| g == "sam@contoso.example"), "{guests:?}");
    assert!(guests.iter().any(|g| g == "zoe@contoso.example"), "{guests:?}");
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let data = server.data.lock().unwrap();
    let list = data.pim[0].el.kids.iter().find(|k| k.name.ends_with("RequiredAttendees")).expect("its guests");
    let old = list.kids.iter().filter_map(|a| a.find("Mailbox")).find(|m| m.text_of("Name").map(str::trim) == Some("Old colleague")).expect("kept");
    assert_eq!(old.text_of("RoutingType").map(str::trim), Some("EX"));
}
