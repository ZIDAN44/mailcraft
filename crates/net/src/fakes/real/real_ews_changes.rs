//! Changes made here to a real Exchange Web Services server's calendar (grommunio in Docker;
//! never a real account), run by hand, as `real_ews.rs`'s tests are:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/grommunio.sh <password>
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   cargo test -p mailcraft-net real_ews_changes -- --ignored --nocapture --test-threads 1
//! ```
//!
//! Each makes what it needs in the mailbox's calendar and deletes it again. One makes it as
//! another program would, and waits for MailCraft to read it.

use mailcraft_model::pim::{Pim, StoredEvent};

use crate::ews::{Client, El, esc};

/// `url user password` from the environment, or `None` (the test is skipped).
fn server() -> Option<(String, String, String)> {
    let v = std::env::var("MAILCRAFT_REAL_EWS").ok()?;
    let mut parts = v.split_whitespace().map(str::to_string);
    Some((parts.next()?, parts.next()?, parts.next()?))
}

fn id_of(doc: &El) -> Option<String> {
    doc.find("ItemId")?.attr("Id").map(str::to_string)
}

/// A weekly series of six from Monday 7 December 2026, `subject`, with `attendees` (XML, none
/// sent anything): its id.
fn make_series(c: &Client, subject: &str, attendees: &str) -> String {
    let made = c
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject>\
             <t:Start>2026-12-07T09:00:00Z</t:Start><t:End>2026-12-07T09:30:00Z</t:End>{attendees}\
             <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
             <t:NumberedRecurrence><t:StartDate>2026-12-07Z</t:StartDate><t:NumberOfOccurrences>6</t:NumberOfOccurrences></t:NumberedRecurrence>\
             </t:Recurrence></t:CalendarItem></m:Items></m:CreateItem>",
            esc(subject)
        ))
        .unwrap();
    id_of(&made).expect("the series made")
}

fn delete(c: &Client, id: &str) {
    let _ = c.call(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(id)
    ));
}

/// The parts of the event `subject` begins as a sync reads them.
fn parts_of(c: &Client, subject: &str) -> Vec<StoredEvent> {
    let sync = crate::ews_pim::sync(c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    sync.events.into_iter().filter(|e| e.event.summary.starts_with(subject)).collect()
}

/// Issue #312: a place set here on a series with a changed occurrence, and that occurrence
/// changed here though it came with the series' rule. Every field went: the series' rule set
/// again took its changed occurrences off it (grommunio, as Exchange, makes the series anew), and
/// the rule set on the occurrence was refused ("Recurrence cannot be set on a single
/// occurrence", `ErrorInvalidPropertySet`) at every sync. What changed goes alone now.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_changes_go_as_what_changed() {
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let series = make_series(&c, "Series 312", "");
    let moved = c.call_all(&format!(
        "<m:UpdateItem ConflictResolution=\"AlwaysOverwrite\" SendMeetingInvitationsOrCancellations=\"SendToNone\"><m:ItemChanges>\
         <t:ItemChange><t:OccurrenceItemId RecurringMasterId=\"{}\" InstanceIndex=\"2\"/><t:Updates>\
         <t:SetItemField><t:FieldURI FieldURI=\"item:Subject\"/><t:CalendarItem><t:Subject>Series 312, moved</t:Subject></t:CalendarItem></t:SetItemField>\
         <t:SetItemField><t:FieldURI FieldURI=\"calendar:Start\"/><t:CalendarItem><t:Start>2026-12-15T14:00:00Z</t:Start></t:CalendarItem></t:SetItemField>\
         <t:SetItemField><t:FieldURI FieldURI=\"calendar:End\"/><t:CalendarItem><t:End>2026-12-15T14:30:00Z</t:End></t:CalendarItem></t:SetItemField>\
         </t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>",
        esc(&series)
    ));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        moved.unwrap();
        let mut parts = parts_of(&c, "Series 312");
        assert_eq!(parts.len(), 2, "the series and its moved occurrence");
        let rule = parts.iter().find(|p| p.event.recurrence_id.is_none()).and_then(|p| p.event.rrule.clone());
        for p in &mut parts {
            if p.event.recurrence_id.is_some() {
                p.event.summary = "Series 312, moved again".into();
                p.event.rrule = rule.clone();
            } else {
                p.event.location = "Room 2".into();
            }
            p.dirty = true;
        }
        let sync = crate::ews_pim::sync(&c, &Pim { events: parts, ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        assert_eq!(sync.pushed_events.len(), 2);
        let after = parts_of(&c, "Series 312");
        for e in &after {
            eprintln!("{:?} {:?} {:?}", e.event.summary, e.event.recurrence_id, e.event.location);
        }
        let master = after.iter().find(|e| e.event.recurrence_id.is_none()).expect("the series");
        assert_eq!(master.event.location, "Room 2");
        let moved = after.iter().find(|e| e.event.recurrence_id.is_some()).expect("its changed occurrence kept");
        assert_eq!(moved.event.summary, "Series 312, moved again");
    }));
    delete(&c, &series);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// One occurrence of a series deleted here (taken out of its copy here) is deleted on the
/// server, by its series and number: it came back with the next sync.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_an_occurrence_deleted_here_stays_deleted() {
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let series = make_series(&c, "Series one gone", "");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let third = mailcraft_jmap::utc_date("2026-12-21T09:00:00Z").unwrap();
        let mut parts = parts_of(&c, "Series one gone");
        let [master] = &mut parts[..] else { panic!("{parts:?}") };
        master.event.exdates.push(third);
        master.dirty = true;
        let sync = crate::ews_pim::sync(&c, &Pim { events: parts, ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let after = parts_of(&c, "Series one gone");
        let [master] = &after[..] else { panic!("{after:?}") };
        eprintln!("taken out: {:?}", master.event.exdates);
        assert_eq!(master.event.exdates, [third]);
    }));
    delete(&c, &series);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Issue #144: a meeting the user organizes, with them on its guest list (as Outlook lists the
/// organizer), comes accepted for them: grommunio gives that place no answer at all, and it was
/// drawn as one waiting for their answer ("No answer yet", tentative), though the meeting is
/// theirs.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_the_organizers_own_meeting_is_accepted() {
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let guest = |email: &str| format!("<t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee>", esc(email));
    let series =
        make_series(&c, "Series 144", &format!("<t:RequiredAttendees>{}{}</t:RequiredAttendees>", guest(&user), guest("someone@example.org")));
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let parts = parts_of(&c, "Series 144");
        let [series] = &parts[..] else { panic!("{parts:?}") };
        let answers: Vec<(String, &str)> = series.event.attendees.iter().map(|a| (a.email.to_ascii_lowercase(), a.partstat.as_str())).collect();
        eprintln!("{answers:?}, organizer {:?}", series.event.organizer.as_ref().map(|o| &o.email));
        assert_eq!(answers, [(user.to_ascii_lowercase(), "ACCEPTED"), ("someone@example.org".into(), "NEEDS-ACTION")]);
    }));
    delete(&c, &series);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Issue #312: a change to an appointment's notes goes without its zone. One whose copy there
/// names its zone otherwise than MailCraft would (or none it knows: the computer's is taken for
/// it) had the zone sent alone, which Exchange refused on a meeting someone else organised. The
/// notes go alone; the times moved, the zone goes with them.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_a_zone_goes_only_with_its_times() {
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let made = c
        .call(
            "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>Webinar 312</t:Subject>\
             <t:Start>2026-12-09T15:00:00Z</t:Start><t:End>2026-12-09T16:00:00Z</t:End></t:CalendarItem></m:Items></m:CreateItem>",
        )
        .unwrap();
    let id = id_of(&made).expect("made");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let parts = parts_of(&c, "Webinar 312");
        let [webinar] = &parts[..] else { panic!("{parts:?}") };
        eprintln!("its zone there: {:?}", webinar.event.tzid);
        let mut here = webinar.clone();
        here.event.tzid = if webinar.event.tzid == "Asia/Tokyo" { "Europe/Amsterdam" } else { "Asia/Tokyo" }.into();
        here.event.description = "Questions in the chat".into();
        here.dirty = true;
        let sync = crate::ews_pim::sync(&c, &Pim { events: vec![here.clone()], ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let after = parts_of(&c, "Webinar 312");
        let [after] = &after[..] else { panic!("{after:?}") };
        assert_eq!(after.event.description, "Questions in the chat");
        assert_eq!(after.event.tzid, webinar.event.tzid, "its zone not set alone");
        // Moved an hour: its zone with its times.
        here.event.start += 3600;
        here.event.end += 3600;
        let sync = crate::ews_pim::sync(&c, &Pim { events: vec![here.clone()], ..Default::default() }, 1_792_000_200).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let after = parts_of(&c, "Webinar 312");
        let [after] = &after[..] else { panic!("{after:?}") };
        assert_eq!((after.event.start, after.event.tzid.as_str()), (here.event.start, here.event.tzid.as_str()));
    }));
    delete(&c, &id);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Issue #388: an appointment made elsewhere (in OWA) comes with the next look for mail, the
/// subscription saying the calendar changed, not ten minutes on with the next full sync. Here the
/// Inbox is looked at every minute, the subscription asked every 15 seconds.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_an_appointment_made_elsewhere_comes_with_the_next_look() {
    use std::time::{Duration, Instant};

    use mailcraft_model::job::Secret;
    use mailcraft_model::{AccountConfig, Event, Job, SyncStatus};

    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    crate::worker::POLL_FOR.lock().unwrap().push(("x388".into(), Duration::from_secs(60)));
    let store = crate::fake::store("real-ews-watch-calendar");
    let mut pool = crate::worker::Pool::new(store, std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    let account = AccountConfig { id: "x388".into(), email: user.clone(), username: user, ews: Some(url), ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret(password)) });
    let (mut online, mut calendars) = (false, false);
    let end = Instant::now() + Duration::from_secs(300);
    while !(online && calendars) {
        assert!(Instant::now() < end, "online {online}, calendars read {calendars}");
        match pool.wait(Duration::from_millis(100)) {
            Some(Event::Status { status: SyncStatus::Online { .. }, .. }) => online = true,
            Some(Event::DavSynced { .. }) => calendars = true,
            _ => {}
        }
    }
    // Made in another program.
    let made = c
        .call(
            "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>Made elsewhere 388</t:Subject>\
             <t:Start>2026-12-10T10:00:00Z</t:Start><t:End>2026-12-10T10:30:00Z</t:End></t:CalendarItem></m:Items></m:CreateItem>",
        )
        .unwrap();
    let id = id_of(&made).expect("made");
    let came = Instant::now();
    let mut read = None;
    while read.is_none() && came.elapsed() < Duration::from_secs(90) {
        if let Some(Event::DavSynced { sync, .. }) = pool.wait(Duration::from_millis(200))
            && sync.events.iter().any(|e| e.event.summary == "Made elsewhere 388")
        {
            read = Some(sync);
        }
    }
    let took = came.elapsed();
    delete(&c, &id);
    let Some(read) = read else { panic!("not read within a minute and a half") };
    eprintln!("came in {:.1} s", took.as_secs_f32());
    // The calendar alone read (issue #388, 0.46): not the contacts, others' calendars or the
    // public folders.
    assert_eq!(read.synced_calendars, [crate::ews_pim::CALENDAR], "the calendar alone");
    assert!(read.synced_books.is_empty() && read.notes.is_none() && read.tasks.is_none(), "{:?} {:?}", read.synced_books, read.notes);
    assert!(took < Duration::from_secs(45), "with a look, not the full sync: {took:?}");
}

/// Issue #522: the guests of a meeting made here go with it, under the uid their invitation names;
/// one taken off it and one put on it stay so, the others' places as they were; and with the last
/// taken off none come back. They were never written: each came back, or was lost, at the next read.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_guests_stay_as_they_are_here() {
    use mailcraft_model::ical::{Attendee, CalEvent};
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let guest = |email: &str, optional: bool| Attendee { email: email.into(), name: "A Guest".into(), optional, ..Default::default() };
    let start = mailcraft_jmap::utc_date("2026-12-09T15:00:00Z").unwrap();
    let event = CalEvent {
        uid: "522-made-here@mailcraft.example".into(),
        summary: "Meeting 522".into(),
        start,
        end: start + 3600,
        organizer: Some(Attendee { email: user.clone(), ..Default::default() }),
        attendees: vec![guest("one@example.org", false), guest("two@example.org", false), guest("three@example.org", true)],
        ..Default::default()
    };
    let new = StoredEvent { calendar: crate::ews_pim::CALENDAR.into(), event, dirty: true, ..Default::default() };
    let push = |e: StoredEvent| {
        let sync = crate::ews_pim::sync(&c, &Pim { events: vec![e], ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let mut found = sync.events.into_iter().filter(|e| e.event.summary == "Meeting 522");
        let e = found.next().expect("the meeting");
        assert!(found.next().is_none(), "made once");
        let guests: Vec<(String, bool)> =
            e.event.attendees.iter().map(|a| (a.email.to_ascii_lowercase(), a.optional)).filter(|(a, _)| *a != user).collect();
        eprintln!("{} {guests:?}", e.event.uid);
        (e, guests)
    };
    let at = |email: &str, optional: bool| (email.to_string(), optional);
    let (mut made, guests) = push(new);
    let id = made.href.clone();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        assert_eq!(guests, [at("one@example.org", false), at("two@example.org", false), at("three@example.org", true)]);
        assert_eq!(made.event.uid, "522-made-here@mailcraft.example");
        made.event.attendees.retain(|a| !a.email.starts_with("one") && !a.email.starts_with("three"));
        made.event.attendees.push(guest("four@example.org", false));
        made.dirty = true;
        let (mut made, guests) = push(made);
        assert_eq!(guests, [at("two@example.org", false), at("four@example.org", false)]);
        made.event.attendees.push(guest("five@example.org", false));
        made.dirty = true;
        let (mut made, guests) = push(made);
        assert_eq!(guests, [at("two@example.org", false), at("four@example.org", false), at("five@example.org", false)]);
        made.event.attendees.clear();
        made.dirty = true;
        assert!(push(made).1.is_empty());
    }));
    delete(&c, &id);
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Issue #388: a calendar read again reads only what changed there since: an appointment made or
/// changed elsewhere, and a series whose occurrence was (the series' item is another then). What
/// the server never told is found by what changed last.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_a_calendar_read_again_reads_what_changed() {
    use crate::ews_pim::{Known, Pass};
    let Some((url, user, password)) = server() else {
        eprintln!("MAILCRAFT_REAL_EWS not set: skipped");
        return;
    };
    let c = Client::connect(&url, &user, &password, &user).unwrap();
    let mut pim = Pim::default();
    let mut known = Known::default();
    let mut read = |known: &mut Known| {
        let mut pass = Pass::of(1_792_000_000, &[crate::ews::PimFolder::Calendar]).knowing(std::mem::take(known));
        let sync = loop {
            if let Some(done) = pass.step(&c, &pim).unwrap() {
                break done;
            }
        };
        *known = pass.known();
        pim.events = sync.events;
        let mut there: Vec<(String, i64)> = pim.events.iter().map(|e| (e.event.summary.clone(), e.event.start)).collect();
        there.sort();
        eprintln!("{} of {} items read", known.read.0, known.read.1);
        (known.read.0, there)
    };
    let series = make_series(&c, "Series 388", "");
    let change = |target: &str, subject: &str| {
        c.call_all(&format!(
            "<m:UpdateItem ConflictResolution=\"AlwaysOverwrite\" SendMeetingInvitationsOrCancellations=\"SendToNone\"><m:ItemChanges>\
             <t:ItemChange>{target}<t:Updates><t:SetItemField><t:FieldURI FieldURI=\"item:Subject\"/><t:CalendarItem>\
             <t:Subject>{subject}</t:Subject></t:CalendarItem></t:SetItemField></t:Updates></t:ItemChange></m:ItemChanges></m:UpdateItem>"
        ))
        .unwrap();
    };
    let occurrence = format!("<t:OccurrenceItemId RecurringMasterId=\"{}\" InstanceIndex=\"2\"/>", esc(&series));
    let mut made = Vec::new();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        change(&occurrence, "Series 388, the second");
        let (whole, first) = read(&mut known);
        assert!(whole >= 1 && first.iter().any(|(s, _)| s == "Series 388, the second"));
        assert!(!known.calendar_changed(&c), "nothing changed since");
        assert_eq!(read(&mut known), (0, first.clone()), "nothing changed: nothing read, all there");

        let item = c
            .call(
                "<m:CreateItem SendMeetingInvitations=\"SendToNone\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
                 </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>Elsewhere 388</t:Subject>\
                 <t:Start>2026-12-10T10:00:00Z</t:Start><t:End>2026-12-10T10:30:00Z</t:End></t:CalendarItem></m:Items></m:CreateItem>",
            )
            .unwrap();
        made.push(id_of(&item).expect("made"));
        assert!(known.calendar_changed(&c), "found by what changed last");
        let (n, there) = read(&mut known);
        assert_eq!((n, there.len()), (1, first.len() + 1));

        change(&occurrence, "Series 388, the second again");
        assert!(known.calendar_changed(&c));
        let (n, there) = read(&mut known);
        assert!(there.iter().any(|(s, _)| s == "Series 388, the second again"), "{there:?}");
        assert_eq!(n, 1, "its series");

        delete(&c, &made[0]);
        assert!(known.calendar_changed(&c), "one deleted is missed from the count");
        assert_eq!(read(&mut known).1.len(), first.len());
    }));
    for id in made.iter().chain([&series]) {
        delete(&c, id);
    }
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
