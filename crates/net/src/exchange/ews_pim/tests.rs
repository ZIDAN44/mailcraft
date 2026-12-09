//! The EWS calendar, contacts and notes mapping, both ways.

use super::*;
use crate::ews::parse;

#[test]
fn recurrences_both_ways() {
    let start = mailcraft_jmap::utc_date("2026-10-05T09:00:00Z").unwrap_or(0);
    for rule in [
        "FREQ=WEEKLY;BYDAY=MO,WE;INTERVAL=2;UNTIL=20261231T235959Z",
        "FREQ=MONTHLY;BYDAY=-1FR;COUNT=6",
        "FREQ=YEARLY;BYMONTH=3;BYMONTHDAY=14",
        "FREQ=DAILY",
    ] {
        let xml = recurrence_xml(rule, start).unwrap();
        let el = parse(&xml);
        let back = el.find("Recurrence").and_then(recurrence_json).as_ref().and_then(rrule_of).unwrap();
        assert_eq!(back, rule, "{xml}");
    }
    assert!(recurrence_xml("FREQ=HOURLY", start).is_none());
    let junk = parse("<t:Recurrence><t:WeeklyRecurrence><t:Interval>x</t:Interval></t:WeeklyRecurrence></t:Recurrence>");
    assert!(junk.find("Recurrence").and_then(recurrence_json).is_some(), "a bad number falls back");
}

#[test]
fn contacts_both_ways() {
    let card = Card {
        uid: "x".into(),
        name: "Ana Lima".into(),
        given: "Ana".into(),
        family: "Lima".into(),
        emails: vec![Typed { value: "ana@contoso.example".into(), kind: String::new() }],
        // Issue #1: each number keeps what it is, two of a kind too.
        phones: vec![
            Typed { value: "+1 555 0101".into(), kind: "work".into() },
            Typed { value: "+1 555 0102".into(), kind: "work".into() },
            Typed { value: "+1 555 0103".into(), kind: "home".into() },
            Typed { value: "+1 555 0100".into(), kind: "cell".into() },
            Typed { value: "+1 555 0104".into(), kind: "fax".into() },
        ],
        org: "Contoso & Co".into(),
        title: "Producer".into(),
        note: "Met at the fair".into(),
        addresses: vec![
            PostalAddress {
                kind: "work".into(),
                street: "An street 1".into(),
                city: "Brussel".into(),
                postcode: "1000".into(),
                country: "Belgium".into(),
                ..Default::default()
            },
            PostalAddress { kind: "home".into(), street: "Rue Haute 9".into(), city: "Gent".into(), ..Default::default() },
        ],
        birthday: "1990-07-12".into(),
        ..Default::default()
    };
    let xml = contact_xml(&card).replace("<t:Contact>", "<t:Contact><t:ItemId Id=\"C1\" ChangeKey=\"k\"/>");
    // In the schema's order: addresses between emails and phones, the birthday after phones.
    let at = |s: &str| xml.find(s).unwrap();
    assert!(at("<t:EmailAddresses>") < at("<t:PhysicalAddresses>") && at("<t:PhysicalAddresses>") < at("<t:PhoneNumbers>"));
    assert!(at("<t:PhoneNumbers>") < at("<t:Birthday>") && at("<t:Birthday>") < at("<t:JobTitle>"));
    assert!(xml.contains("<t:Entry Key=\"BusinessPhone2\">+1 555 0102</t:Entry>"));
    let back = card_of(parse(&xml).find("Contact").unwrap()).unwrap();
    assert_eq!((back.name.as_str(), back.org.as_str(), back.note.as_str(), back.uid.as_str()), ("Ana Lima", "Contoso & Co", "Met at the fair", "C1"));
    assert_eq!(back.phones, card.phones);
    assert_eq!(back.emails, card.emails);
    assert_eq!(back.addresses, card.addresses);
    assert_eq!(back.birthday, "1990-07-12");
    // Exchange's own: a birthday kept as the start of that day in Brussels, in UTC.
    let theirs = "<t:Contact><t:ItemId Id=\"C2\"/><t:Birthday>1990-07-11T22:00:00Z</t:Birthday></t:Contact>";
    assert_eq!(card_of(parse(theirs).find("Contact").unwrap()).unwrap().birthday, "1990-07-12");
}

/// An appointment's categories come in, and go out between its body and its start (the
/// schema's order); none at all aren't written.
#[test]
fn categories_both_ways() {
    let xml = "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Pitch</t:Subject><t:Categories><t:String>Clients</t:String><t:String> </t:String><t:String>Red category</t:String></t:Categories>\
               <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T11:00:00Z</t:End></t:CalendarItem>";
    let e = event_of(parse(xml).find("CalendarItem").unwrap()).unwrap();
    assert_eq!(e.categories, ["Clients", "Red category"]);
    let names: Vec<&str> = event_fields(&e).iter().map(|(n, _)| *n).collect();
    assert_eq!(names.get(..6), Some(&["Subject", "Sensitivity", "Body", "Categories", "ReminderIsSet", "Start"][..]));
    assert!(event_fields(&e).iter().any(|(_, x)| x.contains("<t:String>Red category</t:String>")));
    let plain = CalEvent { categories: Vec::new(), ..e };
    assert!(event_fields(&plain).iter().all(|(n, _)| *n != "Categories"));
}

/// Issue #144: a meeting's answer is the mailbox owner's, as the appointment's `MyResponseType`
/// says it, not the one their place among the guests kept from the invitation (an accepted
/// weekly meeting showed as tentative); the other guests' answers stay as they are, and one
/// with no answer of the owner's (not answered yet) is left as it is.
#[test]
fn a_meetings_answer_is_the_owners_own() {
    let item = |mine: &str| {
        let xml = format!(
            "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Weekly review</t:Subject>\
             <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T11:00:00Z</t:End>\
             <t:CalendarItemType>RecurringMaster</t:CalendarItemType><t:MyResponseType>{mine}</t:MyResponseType>\
             <t:RequiredAttendees>\
             <t:Attendee><t:Mailbox><t:Name>Riley</t:Name><t:EmailAddress>Riley@Contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Tentative</t:ResponseType></t:Attendee>\
             <t:Attendee><t:Mailbox><t:Name>Ana</t:Name><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Decline</t:ResponseType></t:Attendee>\
             </t:RequiredAttendees></t:CalendarItem>"
        );
        let e = stored_events(vec![parse(&xml).find("CalendarItem").unwrap().clone()], "cal", &["riley@contoso.example"]).next().unwrap().event;
        e.attendees.iter().map(|a| a.partstat.clone()).collect::<Vec<_>>()
    };
    assert_eq!(item("Accept"), ["ACCEPTED", "DECLINED"]);
    assert_eq!(item("Decline"), ["DECLINED", "DECLINED"]);
    assert_eq!(item("Tentative"), ["TENTATIVE", "DECLINED"]);
    for none in ["NoResponseReceived", "Unknown"] {
        assert_eq!(item(none), ["TENTATIVE", "DECLINED"], "{none}");
    }
    // Issue #144: their own meeting, they among its guests, is accepted there.
    assert_eq!(item("Organizer"), ["ACCEPTED", "DECLINED"]);
}

/// Issue #429: Exchange's optional guests, kept apart from the required ones, are said to be
/// optional.
#[test]
fn optional_guests_are_said_to_be() {
    let xml = "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Planning</t:Subject>\
         <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T11:00:00Z</t:End>\
         <t:RequiredAttendees>\
         <t:Attendee><t:Mailbox><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox></t:Attendee>\
         </t:RequiredAttendees><t:OptionalAttendees>\
         <t:Attendee><t:Mailbox><t:EmailAddress>bo@contoso.example</t:EmailAddress></t:Mailbox></t:Attendee>\
         </t:OptionalAttendees></t:CalendarItem>";
    let e = stored_events(vec![parse(xml).find("CalendarItem").unwrap().clone()], "cal", &["riley@contoso.example"]).next().unwrap().event;
    let got: Vec<(&str, bool)> = e.attendees.iter().map(|a| (a.email.as_str(), a.optional)).collect();
    assert_eq!(got, [("ana@contoso.example", false), ("bo@contoso.example", true)]);
}

/// Issue #293: a meeting's room, which Exchange keeps apart from its guests (`Resources`), is
/// among them, as a room the server answers for, its answer with it.
#[test]
fn a_meetings_room_is_among_its_guests() {
    let xml = "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Planning</t:Subject>\
         <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T11:00:00Z</t:End>\
         <t:RequiredAttendees>\
         <t:Attendee><t:Mailbox><t:Name>Ana</t:Name><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Accept</t:ResponseType></t:Attendee>\
         </t:RequiredAttendees><t:Resources>\
         <t:Attendee><t:Mailbox><t:Name>Harbour room</t:Name><t:EmailAddress>harbour@contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Decline</t:ResponseType></t:Attendee>\
         </t:Resources></t:CalendarItem>";
    let e = stored_events(vec![parse(xml).find("CalendarItem").unwrap().clone()], "cal", &["riley@contoso.example"]).next().unwrap().event;
    let got: Vec<(&str, &str, bool)> = e.attendees.iter().map(|a| (a.email.as_str(), a.partstat.as_str(), a.is_room())).collect();
    assert_eq!(got, [("ana@contoso.example", "ACCEPTED", false), ("harbour@contoso.example", "DECLINED", true)]);
}

/// Issue #144: a meeting the user organized, with them on its guest list (as Outlook lists the
/// organizer) and that place given no answer (grommunio gives none; `Unknown`), comes accepted for
/// them: it was drawn as waiting for their answer, tentative. The organizer's place is accepted
/// in a calendar that isn't theirs too (a colleague's, a public folder's); the guests' stay.
#[test]
fn the_organizers_own_place_is_accepted() {
    let xml = |response: &str| {
        format!(
            "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>1-2-1</t:Subject><t:UID>one-1</t:UID>\
             <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T10:30:00Z</t:End>\
             <t:CalendarItemType>RecurringMaster</t:CalendarItemType><t:MyResponseType>Organizer</t:MyResponseType>\
             <t:Organizer><t:Mailbox><t:Name>Riley</t:Name><t:EmailAddress>riley@contoso.example</t:EmailAddress></t:Mailbox></t:Organizer>\
             <t:RequiredAttendees>\
             <t:Attendee><t:Mailbox><t:EmailAddress>Riley@Contoso.example</t:EmailAddress></t:Mailbox>{response}</t:Attendee>\
             <t:Attendee><t:Mailbox><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox>{response}</t:Attendee>\
             </t:RequiredAttendees></t:CalendarItem>"
        )
    };
    for response in ["", "<t:ResponseType>Unknown</t:ResponseType>", "<t:ResponseType>NoResponseReceived</t:ResponseType>"] {
        let it = parse(&xml(response)).find("CalendarItem").unwrap().clone();
        for me in [&["riley@contoso.example"][..], &[]] {
            let e = stored_events(vec![it.clone()], "cal", me).next().unwrap().event;
            let answers: Vec<&str> = e.attendees.iter().map(|a| a.partstat.as_str()).collect();
            assert_eq!(answers, ["ACCEPTED", "NEEDS-ACTION"], "{response} {me:?}");
        }
    }
}

/// Issue #32: Private and Show as come in as Exchange keeps them (Sensitivity, and the
/// LegacyFreeBusyStatus Outlook's Show As sets), and go out in the schema's order: Sensitivity
/// after the subject, the status between the all-day flag and the location.
#[test]
fn private_and_show_as_both_ways() {
    use mailcraft_model::ical::{Privacy, ShowAs};
    let item = |sensitivity: &str, status: &str| {
        let xml = format!(
            "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Doctor</t:Subject><t:Sensitivity>{sensitivity}</t:Sensitivity>             <t:Start>2026-10-16T10:00:00Z</t:Start><t:End>2026-10-16T11:00:00Z</t:End><t:IsAllDayEvent>false</t:IsAllDayEvent>             <t:LegacyFreeBusyStatus>{status}</t:LegacyFreeBusyStatus></t:CalendarItem>"
        );
        event_of(parse(&xml).find("CalendarItem").unwrap()).unwrap()
    };
    for (sens, want) in
        [("Normal", Privacy::Public), ("Personal", Privacy::Private), ("Private", Privacy::Private), ("Confidential", Privacy::Confidential)]
    {
        assert_eq!(privacy(&item(sens, "Busy")), want, "{sens}");
    }
    for (status, want) in [
        ("Free", ShowAs::Free),
        ("Tentative", ShowAs::Tentative),
        ("Busy", ShowAs::Busy),
        ("OOF", ShowAs::OutOfOffice),
        ("WorkingElsewhere", ShowAs::WorkingElsewhere),
        ("NoData", ShowAs::Busy),
        ("junk", ShowAs::Busy),
    ] {
        let e = item("Normal", status);
        assert_eq!(show_as(&e), want, "{status}");
        let fields = event_fields(&e);
        let back = fields.iter().find(|(n, _)| *n == "LegacyFreeBusyStatus").map(|(_, x)| x.clone()).unwrap();
        let written = match want {
            ShowAs::Free => "Free",
            ShowAs::WorkingElsewhere => "WorkingElsewhere",
            ShowAs::Tentative => "Tentative",
            ShowAs::Busy => "Busy",
            ShowAs::OutOfOffice => "OOF",
        };
        assert_eq!(back, format!("<t:LegacyFreeBusyStatus>{written}</t:LegacyFreeBusyStatus>"));
    }
    let e = item("Confidential", "OOF");
    let fields = event_fields(&e);
    let names: Vec<&str> = fields.iter().map(|(n, _)| *n).collect();
    let at = |n: &str| names.iter().position(|x| *x == n).unwrap();
    assert!(at("Subject") < at("Sensitivity") && at("Sensitivity") < at("Body"));
    assert!(at("IsAllDayEvent") < at("LegacyFreeBusyStatus") && at("LegacyFreeBusyStatus") < at("Location"));
    assert!(fields.iter().any(|(_, x)| x == "<t:Sensitivity>Confidential</t:Sensitivity>"));
    // A plain event is Normal and Busy, said outright (an update sets every field).
    let plain = CalEvent { uid: "p".into(), start: 0, end: 3600, ..Default::default() };
    let fields = event_fields(&plain);
    assert!(fields.iter().any(|(_, x)| x == "<t:Sensitivity>Normal</t:Sensitivity>"));
    assert!(fields.iter().any(|(_, x)| x == "<t:LegacyFreeBusyStatus>Busy</t:LegacyFreeBusyStatus>"));
    // Personal (iCalendar has no word for it) is private here, and goes back personal through
    // an edit; made confidential here, it's that.
    let mut mine = item("Personal", "Busy");
    mine.summary = "Doctor (moved)".into();
    mailcraft_model::ical::set_privacy(&mut mine, Privacy::Private);
    assert!(event_fields(&mine).iter().any(|(_, x)| x == "<t:Sensitivity>Personal</t:Sensitivity>"));
    mailcraft_model::ical::set_privacy(&mut mine, Privacy::Confidential);
    assert!(event_fields(&mine).iter().any(|(_, x)| x == "<t:Sensitivity>Confidential</t:Sensitivity>"));
}

/// Issue #204: a series' occurrences taken out come as its exceptions (`EXDATE`), and a changed
/// one (moved, its own subject) as the occurrence its series' start names (`RECURRENCE-ID`),
/// with no rule of its own: the series stayed at its usual time on both days, as if nothing had
/// changed. A changed one with no start it stands for is left out, as before.
#[test]
fn a_series_changed_and_cancelled_occurrences() {
    let t = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let master = parse(
        "<t:CalendarItem><t:ItemId Id=\"E1\"/><t:Subject>Weekly review</t:Subject><t:UID>weekly-1</t:UID>\
         <t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T10:00:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType>\
         <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
         <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence>\
         <t:ModifiedOccurrences><t:Occurrence><t:ItemId Id=\"X1\"/><t:Start>2026-10-13T14:00:00Z</t:Start>\
         <t:End>2026-10-13T15:00:00Z</t:End><t:OriginalStart>2026-10-12T09:00:00Z</t:OriginalStart></t:Occurrence></t:ModifiedOccurrences>\
         <t:DeletedOccurrences><t:DeletedOccurrence><t:Start>2026-10-19T09:00:00Z</t:Start></t:DeletedOccurrence></t:DeletedOccurrences>\
         </t:CalendarItem>",
    );
    let e = event_of(master.find("CalendarItem").unwrap()).unwrap();
    assert_eq!(e.exdates, [t("2026-10-19T09:00:00Z")]);
    assert!(e.rrule.is_some() && e.recurrence_id.is_none());

    let moved = |original: &str| {
        parse(&format!(
            "<t:CalendarItem><t:ItemId Id=\"X1\"/><t:Subject>Weekly review (moved)</t:Subject><t:UID>weekly-1</t:UID>\
             <t:Start>2026-10-13T14:00:00Z</t:Start><t:End>2026-10-13T15:00:00Z</t:End>\
             <t:CalendarItemType>Exception</t:CalendarItemType>{original}\
             <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
             <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence></t:CalendarItem>"
        ))
    };
    let x = moved("<t:OriginalStart>2026-10-12T09:00:00Z</t:OriginalStart>");
    let x = event_of(x.find("CalendarItem").unwrap()).unwrap();
    assert_eq!((x.recurrence_id, x.rrule.as_deref(), x.start), (Some(t("2026-10-12T09:00:00Z")), None, t("2026-10-13T14:00:00Z")));
    assert!(event_of(moved("").find("CalendarItem").unwrap()).is_none(), "no start it stands for");

    // Drawn: the 12th's is the moved one on the 13th, the 19th's is gone, the 26th's is there.
    let seen: Vec<i64> =
        mailcraft_model::pim::ical::occurrences(&[e, x], t("2026-10-05T00:00:00Z"), t("2026-11-01T00:00:00Z")).iter().map(|o| o.start).collect();
    assert_eq!(seen, [t("2026-10-05T09:00:00Z"), t("2026-10-13T14:00:00Z"), t("2026-10-26T09:00:00Z")]);
}

/// Issue #204: a changed occurrence edited here isn't asked to lose a rule it hasn't; an
/// appointment that stopped repeating is, as before.
#[test]
fn a_changed_occurrence_keeps_its_series() {
    let mut e = CalEvent { summary: "Weekly review".into(), start: 1_791_900_000, end: 1_791_903_600, ..Default::default() };
    let rule = "DeleteItemField><t:FieldURI FieldURI=\"calendar:Recurrence\"";
    assert!(pushing::event_updates(&e, &event_fields(&e), None).0.contains(rule), "a single appointment");
    e.recurrence_id = Some(1_791_795_600);
    let (updates, _) = pushing::event_updates(&e, &event_fields(&e), None);
    assert!(!updates.contains(rule) && updates.contains("calendar:Start"), "{updates}");
}

/// Issue #312: a changed occurrence is sent no rule, even one it came with (an invitation for
/// one occurrence may carry its series' RRULE): the server refuses one set on it, and the change
/// was sent again, refused again, at every sync.
#[test]
fn a_changed_occurrence_is_sent_no_rule() {
    let mut e = CalEvent { summary: "1-2-1".into(), start: 1_791_900_000, end: 1_791_901_800, ..Default::default() };
    e.rrule = Some("FREQ=WEEKLY;BYDAY=MO".into());
    assert!(event_fields(&e).iter().any(|(n, _)| *n == "Recurrence"), "the series' own");
    e.recurrence_id = Some(1_791_900_000);
    let names: Vec<&str> = event_fields(&e).iter().map(|(n, _)| *n).collect();
    assert!(!names.contains(&"Recurrence") && names.contains(&"Start"), "{names:?}");
}

/// Issue #312: only what differs from the server's copy is sent, as Outlook writes only what was
/// changed: a reminder set here doesn't rewrite the series' rule and times, which the server may
/// keep for itself on that item. One that stopped repeating has its rule taken off only where
/// the server's copy has one.
#[test]
fn only_what_changed_is_sent() {
    let series = CalEvent {
        summary: "1-2-1".into(),
        start: 1_791_900_000,
        end: 1_791_901_800,
        rrule: Some("FREQ=WEEKLY;BYDAY=MO".into()),
        ..Default::default()
    };
    let mut here = series.clone();
    mailcraft_model::ical::set_reminder(&mut here, Some(10));
    let (updates, names) = pushing::event_updates(&here, &event_fields(&here), Some(&series));
    assert_eq!(names, ["ReminderIsSet", "ReminderMinutesBeforeStart"]);
    assert!(!updates.contains("calendar:"), "{updates}");
    // The server's copy not read: everything, as before.
    let (_, all) = pushing::event_updates(&here, &event_fields(&here), None);
    assert!(all.contains(&"Recurrence") && all.contains(&"Start"), "{all:?}");
    // Nothing changed: nothing to send.
    assert!(pushing::event_updates(&series, &event_fields(&series), Some(&series)).1.is_empty());
    // A single appointment stays one: its rule isn't taken off a copy that has none.
    let single = CalEvent { rrule: None, ..series.clone() };
    let (updates, names) = pushing::event_updates(&single, &event_fields(&single), Some(&single));
    assert!(names.is_empty() && updates.is_empty(), "{updates}");
    let (updates, names) = pushing::event_updates(&single, &event_fields(&single), Some(&series));
    assert_eq!(names, ["Recurrence"]);
    assert!(updates.contains("DeleteItemField"), "{updates}");
}

/// Issue #365: an appointment's zone, as Exchange names it (2013's `StartTimeZoneId`, or 2010's
/// `StartTimeZone`), is the event's, so that its series repeats at its time of day there; and
/// one written goes with its zone, its rule counted from its day there.
#[test]
fn an_appointments_zone_both_ways() {
    let item = |zone: &str, all_day: bool| {
        let xml = format!(
            "<t:CalendarItem><t:ItemId Id=\"z1\"/><t:Subject>Stand-up</t:Subject><t:Start>2026-10-19T07:00:00Z</t:Start>\
             <t:End>2026-10-19T07:15:00Z</t:End><t:IsAllDayEvent>{all_day}</t:IsAllDayEvent>{zone}</t:CalendarItem>"
        );
        event_of(parse(&xml).find("CalendarItem").unwrap()).unwrap().tzid
    };
    assert_eq!(item("<t:StartTimeZoneId>W. Europe Standard Time</t:StartTimeZoneId>", false), "Europe/Berlin");
    assert_eq!(item("<t:StartTimeZone Id=\"Eastern Standard Time\" Name=\"x\"><t:Periods/></t:StartTimeZone>", false), "America/New_York");
    assert_eq!(item("<t:StartTimeZoneId>UTC</t:StartTimeZoneId>", false), "UTC");
    assert_eq!(item("<t:StartTimeZoneId>Mars Standard Time</t:StartTimeZoneId>", false), "", "not a zone");
    assert_eq!(item("", false), "", "none said");
    assert_eq!(item("<t:StartTimeZoneId>W. Europe Standard Time</t:StartTimeZoneId>", true), "", "all day");

    // Mondays at 00:30 in Amsterdam: Sunday evenings in UTC.
    let start = mailcraft_jmap::utc_date("2026-10-18T22:30:00Z").unwrap();
    let e = CalEvent {
        summary: "Night run".into(),
        start,
        end: start + 1800,
        tzid: "Europe/Amsterdam".into(),
        rrule: Some("FREQ=WEEKLY".into()),
        ..Default::default()
    };
    let xml: String = event_fields(&e).into_iter().map(|(_, x)| x).collect();
    assert!(xml.contains("<t:StartTimeZone Id=\"Central Europe Standard Time\"/><t:EndTimeZone Id=\"Central Europe Standard Time\"/>"), "{xml}");
    assert!(xml.contains("<t:DaysOfWeek>Monday</t:DaysOfWeek>") && xml.contains("<t:StartDate>2026-10-19</t:StartDate>"), "{xml}");
    // In no zone, all day, or a changed occurrence (its series' zone's): no zone written.
    for e in
        [CalEvent { tzid: String::new(), ..e.clone() }, CalEvent { all_day: true, ..e.clone() }, CalEvent { recurrence_id: Some(start), ..e.clone() }]
    {
        assert!(!event_fields(&e).iter().any(|(n, _)| n.contains("TimeZone")), "{e:?}");
    }
    // The server's copy in the same zone: nothing to send for it.
    let theirs = CalEvent { tzid: "Europe/Budapest".into(), ..e.clone() };
    let here = CalEvent { tzid: "Europe/Budapest".into(), summary: "Night run!".into(), ..e };
    assert_eq!(pushing::event_updates(&here, &event_fields(&here), Some(&theirs)).1, ["Subject"]);
}

/// Issue #312: an appointment's zone goes with its times or rule, never alone. A meeting someone
/// else organised whose copy on the server names no zone MailCraft knows (it took the computer's)
/// had its zone sent with a change to its notes, and Exchange refused it ("Set action is invalid
/// for property", `calendar:StartTimeZone`): the change was lost.
#[test]
fn a_zone_goes_only_with_its_times() {
    let start = mailcraft_jmap::utc_date("2026-12-03T09:00:00Z").unwrap();
    let theirs = CalEvent { summary: "Webinar".into(), description: "Join us".into(), start, end: start + 3600, ..Default::default() };
    let here = CalEvent { tzid: "Europe/Amsterdam".into(), description: "Join us. Bring questions".into(), ..theirs.clone() };
    let (updates, names) = pushing::event_updates(&here, &event_fields(&here), Some(&theirs));
    assert_eq!(names, ["Body"], "{updates}");
    // Named otherwise there: still not sent alone.
    let berlin = CalEvent { tzid: "Europe/Berlin".into(), ..theirs.clone() };
    assert_eq!(pushing::event_updates(&here, &event_fields(&here), Some(&berlin)).1, ["Body"]);
    // Moved: its zone goes with its times.
    let moved = CalEvent { start: start + 3600, end: start + 7200, ..here.clone() };
    let (updates, names) = pushing::event_updates(&moved, &event_fields(&moved), Some(&theirs));
    assert_eq!(names, ["Body", "Start", "End", "StartTimeZone", "EndTimeZone"], "{updates}");
    // Made repeating: with its rule.
    let weekly = CalEvent { rrule: Some("FREQ=WEEKLY".into()), ..here.clone() };
    assert!(pushing::event_updates(&weekly, &event_fields(&weekly), Some(&theirs)).1.ends_with(&["Recurrence", "StartTimeZone", "EndTimeZone"]));
    // The server's copy not read: every field, as before.
    assert!(pushing::event_updates(&here, &event_fields(&here), None).1.contains(&"StartTimeZone"));
}
