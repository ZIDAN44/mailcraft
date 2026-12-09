//! Issue #293: a meeting room or equipment among a meeting's guests (`CUTYPE`, RFC 5545 §3.2.3),
//! read and written back as it came, so its server answers for it.

use super::*;

/// A room and a projector keep their kind through a read and a write; a person's (`INDIVIDUAL`,
/// the default) isn't written, and a value can't add to the line.
#[test]
fn a_rooms_kind_reads_and_writes_back() {
    let invite = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:r1\r\nDTSTART:20261016T140000Z\r\nDTEND:20261016T150000Z\r\n\
ORGANIZER:mailto:zoe@studio.example\r\n\
ATTENDEE;CN=Harbour room;CUTYPE=ROOM;PARTSTAT=ACCEPTED:mailto:harbour@studio.example\r\n\
ATTENDEE;CUTYPE=resource:mailto:projector@studio.example\r\n\
ATTENDEE;CUTYPE=INDIVIDUAL;RSVP=TRUE:mailto:sam@studio.example\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
    let e = &parse(invite, 0).events[0];
    let kinds: Vec<(&str, bool)> = e.attendees.iter().map(|a| (a.cutype.as_str(), a.is_room())).collect();
    assert_eq!(kinds, [("ROOM", true), ("RESOURCE", true), ("", false)]);
    assert!(e.extra.iter().all(|l| !l.contains("CUTYPE")), "read, not kept as written: {:?}", e.extra);
    let out = write(std::slice::from_ref(e), Some("REQUEST"), 0).replace("\r\n ", "");
    assert!(out.contains("ATTENDEE;CN=\"Harbour room\";PARTSTAT=ACCEPTED;CUTYPE=ROOM:mailto:harbour@studio.example"), "{out}");
    assert!(out.contains("ATTENDEE;CUTYPE=RESOURCE:mailto:projector@studio.example"), "{out}");
    assert!(out.contains("ATTENDEE;RSVP=TRUE:mailto:sam@studio.example"), "{out}");
    assert_eq!(parse(&out, 0).events[0].attendees, e.attendees);
    let mut odd = e.clone();
    odd.attendees[0].cutype = "ROOM\r\nATTENDEE:mailto:evil@z;X=\"".into();
    let out = write(std::slice::from_ref(&odd), None, 0).replace("\r\n ", "");
    assert_eq!(out.lines().filter(|l| l.starts_with("ATTENDEE")).count(), 3, "{out}");
    assert!(out.contains("CUTYPE=ROOMATTENDEEMAILTOEVILZX:mailto:harbour"), "{out}");
}

/// The user's own meeting on a server that schedules, which MailCraft mails: the people's lines
/// say so (`SCHEDULE-AGENT=CLIENT`), a room's and the organizer's don't, for the server to book
/// the room (Stalwart books none under a CLIENT organizer). Read back, it's still MailCraft's to
/// mail, and the room's delivery by the server isn't the people's. A guest's own copy keeps
/// every line MailCraft's.
#[test]
fn a_room_is_left_to_the_server_that_books_it() {
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:r2\r\nDTSTART:20261016T140000Z\r\nDTEND:20261016T150000Z\r\n\
ORGANIZER:mailto:riley@studio.example\r\n\
ATTENDEE;RSVP=TRUE:mailto:sam@studio.example\r\n\
ATTENDEE;CUTYPE=ROOM:mailto:harbour@studio.example\r\n\
END:VEVENT\r\nEND:VCALENDAR\r\n";
    let mut e = parse(text, 0).events.remove(0);
    e.client_scheduled = true;
    let out = write_for_server(std::slice::from_ref(&e), 0).replace("\r\n ", "");
    let line = |who: &str| out.lines().find(|l| l.ends_with(who)).unwrap_or_default().to_string();
    assert_eq!(line("mailto:riley@studio.example"), "ORGANIZER:mailto:riley@studio.example", "{out}");
    assert_eq!(line("mailto:sam@studio.example"), "ATTENDEE;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:mailto:sam@studio.example");
    assert_eq!(line("mailto:harbour@studio.example"), "ATTENDEE;CUTYPE=ROOM:mailto:harbour@studio.example");
    // As the server keeps it: the room booked by it (Nextcloud, Stalwart), its lines in any order
    // (SOGo puts the organizer's last).
    let kept = out
        .replace("ATTENDEE;CUTYPE=ROOM:", "ATTENDEE;CUTYPE=ROOM;PARTSTAT=ACCEPTED;SCHEDULE-STATUS=2.0:")
        .replace("ORGANIZER:mailto:riley@studio.example\r\n", "")
        .replace("END:VEVENT", "ORGANIZER:mailto:riley@studio.example\r\nEND:VEVENT");
    let back = &parse(&kept, 0).events[0];
    assert!(back.client_scheduled && !back.server_delivered, "{kept}");
    assert_eq!(back.attendees[1].partstat, "ACCEPTED");
    // Without a room, every line as before.
    let mut alone = e.clone();
    alone.attendees.truncate(1);
    let out = write_for_server(std::slice::from_ref(&alone), 0);
    assert!(out.contains("ORGANIZER;SCHEDULE-AGENT=CLIENT:") && out.contains("ATTENDEE;RSVP=TRUE;SCHEDULE-AGENT=CLIENT:"), "{out}");
    // A guest's copy: all MailCraft's.
    let mut guest = e.clone();
    mark_guest_copy(&mut guest);
    let out = write_for_server(std::slice::from_ref(&guest), 0).replace("\r\n ", "");
    assert!(out.contains("ORGANIZER;SCHEDULE-AGENT=CLIENT:") && out.contains("ATTENDEE;CUTYPE=ROOM;SCHEDULE-AGENT=CLIENT:"), "{out}");
}
