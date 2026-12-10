//! The fake EWS server's tests of when an account's calendar is read, and of what is said when
//! the server won't give it (issue #80: the calendar stayed empty, and nothing said why).

use mailcraft_model::pim::{PIM_DOC, Pim};

use super::*;

/// A mailbox with an Inbox, three more folders of mail, a calendar with one appointment and a
/// contact; the calendar's and the appointment's ids.
fn mailbox() -> (Data, String, String) {
    let mut d = Data::default();
    let inbox = d.folder("Inbox", None, Some("inbox"), "IPF.Note");
    d.deliver(&inbox, &mail("Storyboard", "m1"), true, "2024-05-06T09:00:00Z");
    for name in ["Alpha", "Beta", "Gamma"] {
        let f = d.folder(name, None, None, "IPF.Note");
        d.deliver(&f, &mail(name, name), true, "2024-05-01T10:00:00Z");
    }
    let cal = d.folder("Calendar", None, Some("calendar"), "IPF.Appointment");
    let contacts = d.folder("Contacts", None, Some("contacts"), "IPF.Contact");
    let review =
        parse("<t:CalendarItem><t:Subject>Review</t:Subject><t:Start>2026-10-05T09:00:00Z</t:Start><t:UID>review-1</t:UID></t:CalendarItem>");
    d.pim.push(PimItem::new("E1", cal.clone(), review.kids[0].clone()));
    let ana = parse(
        "<t:Contact><t:DisplayName>Ana Silva</t:DisplayName><t:EmailAddresses><t:Entry Key=\"EmailAddress1\">ana@contoso.example</t:Entry>\
         </t:EmailAddresses></t:Contact>",
    );
    d.pim.push(PimItem::new("K1", contacts, ana.kids[0].clone()));
    (d, cal, "E1".into())
}

fn store(name: &str) -> Store {
    Store::open(crate::data_files::scratch::scratch(&format!("ews-{name}"))).unwrap()
}

/// What was said until the account was online and its calendar read: the folders in the order
/// their sync began, with `calendar` where the calendar and contacts came.
fn order(pool: &crate::worker::Pool) -> Vec<String> {
    let (mut online, mut read) = (false, false);
    let seen = until(pool, "online with its calendar", |e| {
        online |= matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. });
        read |= matches!(e, Event::DavSynced { .. });
        online && read
    });
    let mut said: Vec<String> = Vec::new();
    for e in seen {
        let what = match e {
            Event::Status { status: SyncStatus::Syncing { folder, .. }, .. } => folder,
            Event::DavSynced { .. } => "calendar".into(),
            _ => continue,
        };
        if !said.contains(&what) {
            said.push(what);
        }
    }
    said
}

/// An account's calendar and contacts are read once its Inbox is in, the first time: after
/// every folder, a big mailbox's calendar stayed empty for as long as its mail took. Read
/// before, they wait for the mail as they did.
#[test]
fn the_calendar_comes_with_the_inbox_the_first_time() {
    let (d, ..) = mailbox();
    let server = serve(d);
    let store = store("calendar-first");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    let said = order(&pool);
    let at = |what: &str| said.iter().position(|s| s == what).unwrap_or_else(|| panic!("{what} isn't in {said:?}"));
    assert_eq!(at("INBOX"), 0, "{said:?}");
    assert_eq!(at("calendar"), 1, "the calendar waited: {said:?}");
    assert!(at("Alpha") > 1 && at("Gamma") > 1, "{said:?}");
    drop(pool);

    // Read before (the engine keeps when): after the mail, as ever.
    store.save_account_doc("a1", PIM_DOC, &Pim { dav_checked: Some(1_792_000_000), ..Default::default() }).unwrap();
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    let said = order(&pool);
    assert_eq!(said.last().map(String::as_str), Some("calendar"), "{said:?}");
    assert_eq!(said.len(), 5, "{said:?}");
    drop(pool);
}

/// A calendar the server won't list is said, with why, and the contacts still come; said once,
/// not at every sync.
#[test]
fn a_calendar_the_server_refuses_says_so_once() {
    let (mut d, cal, _) = mailbox();
    d.unreadable.push(cal);
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let sync = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(sync.events.is_empty());
    assert_eq!(sync.errors, ["Calendar: ErrorAccessDenied"]);
    assert_eq!(sync.cards.len(), 1, "the contacts are read all the same");

    let store = store("calendar-refused");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    let errors = |pool: &crate::worker::Pool| {
        let seen = until(pool, "the calendar's answer", |e| matches!(e, Event::DavSynced { .. }));
        match seen.into_iter().next_back() {
            Some(Event::DavSynced { sync, .. }) => sync.errors,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(errors(&pool), ["Calendar: ErrorAccessDenied"]);
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    pool.submit(Job::SyncDav { account: "a1".into() });
    assert!(errors(&pool).is_empty(), "said again");
    // Given again, then refused again: said again.
    let cal = std::mem::take(&mut server.data.lock().unwrap().unreadable);
    pool.submit(Job::SyncDav { account: "a1".into() });
    assert!(errors(&pool).is_empty());
    server.data.lock().unwrap().unreadable = cal;
    pool.submit(Job::SyncDav { account: "a1".into() });
    assert_eq!(errors(&pool), ["Calendar: ErrorAccessDenied"]);
    drop(pool);
}

/// Appointments the server fails on are counted and said with why (they were left out without a
/// word); the others come. A contact isn't asked for an appointment's recurrence, which Exchange
/// refuses for each contact: they'd all be left out.
#[test]
fn appointments_the_server_fails_on_are_said() {
    let (mut d, cal, first) = mailbox();
    let more = parse("<t:CalendarItem><t:Subject>Plan</t:Subject><t:Start>2026-10-06T09:00:00Z</t:Start><t:UID>plan-1</t:UID></t:CalendarItem>");
    d.pim.push(PimItem::new("E2", cal, more.kids[0].clone()));
    d.unreadable.push(first);
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let sync = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Plan"]);
    assert_eq!(sync.errors, ["Calendar: 1 items couldn't be read (ErrorInternalServerError)"]);
    assert_eq!(sync.cards.iter().map(|k| k.card.display()).collect::<Vec<_>>(), ["Ana Silva"]);
}

/// Issue #204: a series' changed occurrence, which the listing doesn't give, is read by the id
/// the series names and comes as the occurrence it stands for; one taken out is the series'
/// exception. One gone meanwhile is left to its series, and the calendar is read all the same.
#[test]
fn a_series_changed_occurrences_are_read() {
    let (mut d, cal, _) = mailbox();
    let series = parse(
        "<t:CalendarItem><t:Subject>Weekly review</t:Subject><t:UID>weekly-1</t:UID>\
         <t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T10:00:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType>\
         <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
         <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence>\
         <t:ModifiedOccurrences>\
         <t:Occurrence><t:ItemId Id=\"X1\"/><t:Start>2026-10-13T14:00:00Z</t:Start><t:End>2026-10-13T15:00:00Z</t:End><t:OriginalStart>2026-10-12T09:00:00Z</t:OriginalStart></t:Occurrence>\
         <t:Occurrence><t:ItemId Id=\"X2\"/><t:Start>2026-11-02T11:00:00Z</t:Start><t:End>2026-11-02T12:00:00Z</t:End><t:OriginalStart>2026-11-02T09:00:00Z</t:OriginalStart></t:Occurrence>\
         </t:ModifiedOccurrences>\
         <t:DeletedOccurrences><t:DeletedOccurrence><t:Start>2026-10-19T09:00:00Z</t:Start></t:DeletedOccurrence></t:DeletedOccurrences>\
         </t:CalendarItem>",
    );
    d.pim.push(PimItem::new("S1", cal.clone(), series.kids[0].clone()));
    let moved = parse(
        "<t:CalendarItem><t:Subject>Weekly review, Tuesday</t:Subject><t:UID>weekly-1</t:UID>\
         <t:Start>2026-10-13T14:00:00Z</t:Start><t:End>2026-10-13T15:00:00Z</t:End>\
         <t:CalendarItemType>Exception</t:CalendarItemType></t:CalendarItem>",
    );
    d.pim.push(PimItem::new("X1", cal, moved.kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let sync = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    let t = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let mut weekly: Vec<_> = sync.events.iter().filter(|e| e.event.uid == "weekly-1").map(|e| &e.event).collect();
    weekly.sort_by_key(|e| e.recurrence_id);
    let [series, moved] = weekly[..] else { panic!("{weekly:?}") };
    assert_eq!((series.recurrence_id, series.exdates.as_slice()), (None, [t("2026-10-19T09:00:00Z")].as_slice()));
    assert_eq!(
        (moved.recurrence_id, moved.start, moved.summary.as_str()),
        (Some(t("2026-10-12T09:00:00Z")), t("2026-10-13T14:00:00Z"), "Weekly review, Tuesday")
    );
    assert!(moved.rrule.is_none());
    assert!(sync.events.iter().any(|e| e.event.summary == "Review"), "the rest of the calendar");
}

/// Issue #229: a series whose every occurrence was deleted, which Exchange won't give
/// (`ErrorRecurrenceHasNoOccurrence`), has nothing to show and isn't said to be unreadable: it
/// was counted as an item the server refused, in a red notice at every start.
#[test]
fn a_series_with_no_occurrences_left_is_no_error() {
    let (mut d, cal, _) = mailbox();
    let empty = parse(
        "<t:CalendarItem><t:Subject>Old stand-up</t:Subject><t:UID>old-1</t:UID>\
         <t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T09:15:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType>\
         <t:Recurrence><t:DailyRecurrence><t:Interval>1</t:Interval></t:DailyRecurrence>\
         <t:NumberedRecurrence><t:StartDate>2026-10-05Z</t:StartDate><t:NumberOfOccurrences>2</t:NumberOfOccurrences></t:NumberedRecurrence></t:Recurrence>\
         <t:DeletedOccurrences><t:DeletedOccurrence><t:Start>2026-10-05T09:00:00Z</t:Start></t:DeletedOccurrence>\
         <t:DeletedOccurrence><t:Start>2026-10-06T09:00:00Z</t:Start></t:DeletedOccurrence></t:DeletedOccurrences></t:CalendarItem>",
    );
    d.pim.push(PimItem::new("S9", cal, empty.kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let sync = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Review"]);
}

/// Issue #144: a series the user accepted, sent to another of the account's addresses than its
/// own, comes accepted: it came still waiting for their answer (and drawn as one), Exchange's
/// answer being put only on the guest with the account's own address.
#[test]
fn an_answer_to_a_meeting_sent_to_another_address_is_the_users() {
    let (mut d, cal, _) = mailbox();
    let series = parse(
        "<t:CalendarItem><t:Subject>Sprint planning</t:Subject><t:UID>sprint-1</t:UID>\
         <t:Start>2026-10-05T13:00:00Z</t:Start><t:End>2026-10-05T14:00:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType><t:MyResponseType>Accept</t:MyResponseType>\
         <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
         <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence>\
         <t:RequiredAttendees>\
         <t:Attendee><t:Mailbox><t:EmailAddress>Riley.Lee@contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Unknown</t:ResponseType></t:Attendee>\
         <t:Attendee><t:Mailbox><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox><t:ResponseType>Unknown</t:ResponseType></t:Attendee>\
         </t:RequiredAttendees></t:CalendarItem>",
    );
    d.pim.push(PimItem::new("S2", cal, series.kids[0].clone()));
    let server = serve(d);
    let store = store("answer-elsewhere");
    let mut pool = crate::worker::Pool::new(store, Arc::new(crate::worker::MemoryCredentials::default()));
    let mut account = account("a1", &server.url);
    account.identities.push(mailcraft_model::Identity { email: "riley.lee@contoso.example".into(), ..Default::default() });
    pool.submit(Job::Start { account, password: Some(Secret(PASSWORD.into())) });
    let seen = until(&pool, "the calendar", |e| matches!(e, Event::DavSynced { .. }));
    let Some(Event::DavSynced { sync, .. }) = seen.into_iter().next_back() else { panic!("no calendar") };
    let sprint = sync.events.iter().find(|e| e.event.uid == "sprint-1").expect("the series");
    let answers: Vec<(&str, &str)> = sprint.event.attendees.iter().map(|a| (a.email.as_str(), a.partstat.as_str())).collect();
    assert_eq!(answers, [("Riley.Lee@contoso.example", "ACCEPTED"), ("ana@contoso.example", "NEEDS-ACTION")]);
}

/// Issue #312: a change made here to a meeting someone else organizes goes as what changed alone:
/// every field went, its rule and times too, which Exchange keeps for itself on some items
/// ("Set action is invalid for property."), and the change was refused at every sync. One the
/// server still won't take is said once, naming the field, and the server's copy is kept.
#[test]
fn a_change_goes_as_what_changed_and_one_refused_is_settled() {
    let (mut d, cal, _) = mailbox();
    let series = parse(
        "<t:CalendarItem><t:Subject>1-2-1</t:Subject><t:UID>one-1</t:UID>\
         <t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T09:30:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType><t:MyResponseType>Accept</t:MyResponseType>\
         <t:LegacyFreeBusyStatus>Busy</t:LegacyFreeBusyStatus>\
         <t:Organizer><t:Mailbox><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox></t:Organizer>\
         <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
         <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence></t:CalendarItem>",
    );
    d.pim.push(PimItem::new("S3", cal, series.kids[0].clone()));
    // As Exchange may on a meeting organized by someone else: its rule and time are theirs.
    d.unsettable = vec!["calendar:Recurrence".into(), "calendar:Start".into()];
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let read = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut pim = Pim { events: read.events.clone(), ..Default::default() };
    let one = pim.events.iter_mut().find(|e| e.event.uid == "one-1").expect("the series");
    mailcraft_model::ical::set_reminder(&mut one.event, Some(10));
    one.dirty = true;

    // A reminder set here: the reminder goes, and nothing else.
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.pushed_events.len(), 1);
    assert_eq!(server.data.lock().unwrap().appointment_changes, [["item:ReminderIsSet", "item:ReminderMinutesBeforeStart"]]);

    // Moved here, where the server won't move it: said once, naming the field; given up, and
    // the server's copy read again in its place.
    let one = pim.events.iter_mut().find(|e| e.event.uid == "one-1").expect("the series");
    one.event.start += 3600;
    one.event.end += 3600;
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert_eq!(sync.refused, ["one-1"]);
    assert_eq!(sync.errors.len(), 1, "{:?}", sync.errors);
    let said = &sync.errors[0];
    assert!(said.starts_with("1-2-1: ") && said.contains("calendar:Start") && said.ends_with("the server's copy is kept"), "{said}");
    assert!(sync.pushed_events.is_empty());
    let theirs = sync.events.iter().find(|e| e.event.uid == "one-1").expect("the server's copy, read again");
    assert_eq!(theirs.event.start, mailcraft_jmap::utc_date("2026-10-05T09:00:00Z").unwrap());
}

/// Issue #312: a change the server refuses for good is said each time. A second change to the
/// same appointment, refused the same way, was taken for the trouble said at the sync before and
/// left unsaid: the change was lost, and nothing said so.
#[test]
fn each_change_refused_is_said() {
    let (mut d, ..) = mailbox();
    d.unsettable = vec!["item:Body".into()];
    let server = serve(d);
    let store = store("calendar-refused-twice");
    let mut pool = crate::worker::Pool::new(store.clone(), Arc::new(crate::worker::MemoryCredentials::default()));
    pool.submit(Job::Start { account: account("a1", &server.url), password: Some(Secret(PASSWORD.into())) });
    let synced = |pool: &crate::worker::Pool| {
        let seen = until(pool, "the calendar", |e| matches!(e, Event::DavSynced { .. }));
        match seen.into_iter().next_back() {
            Some(Event::DavSynced { sync, .. }) => *sync,
            other => panic!("{other:?}"),
        }
    };
    let read = synced(&pool);
    until(&pool, "online", |e| matches!(e, Event::Status { status: SyncStatus::Online { .. }, .. }));
    for notes in ["Bring the figures", "Bring the figures and the plan"] {
        // Its notes changed here, as the engine keeps them until the server has them.
        let mut pim = Pim { events: read.events.clone(), dav_checked: Some(read.checked), ..Default::default() };
        let review = pim.events.iter_mut().find(|e| e.event.uid == "review-1").expect("the appointment");
        review.event.description = notes.into();
        review.dirty = true;
        store.save_account_doc("a1", PIM_DOC, &pim).unwrap();
        pool.submit(Job::SyncDav { account: "a1".into() });
        let sync = synced(&pool);
        assert_eq!(sync.refused, ["review-1"], "{notes}");
        assert!(sync.errors.iter().any(|e| e.starts_with("Review: ") && e.contains("item:Body")), "{notes}: said: {:?}", sync.errors);
    }
    drop(pool);
}

/// Issue #312: a changed occurrence of a series that came with the series' rule (an invitation
/// for one occurrence may carry it) is changed without it: the server refuses a rule set on an
/// occurrence (grommunio says so), and the change was refused at every sync.
#[test]
fn a_changed_occurrence_is_changed_without_a_rule() {
    let (mut d, cal, _) = mailbox();
    let moved = parse(
        "<t:CalendarItem><t:Subject>Weekly review, Tuesday</t:Subject><t:UID>weekly-1</t:UID>\
         <t:Start>2026-10-13T14:00:00Z</t:Start><t:End>2026-10-13T15:00:00Z</t:End>\
         <t:OriginalStart>2026-10-12T09:00:00Z</t:OriginalStart><t:CalendarItemType>Exception</t:CalendarItemType></t:CalendarItem>",
    );
    d.pim.push(PimItem::new("X1", cal, moved.kids[0].clone()));
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let t = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let event = mailcraft_model::ical::CalEvent {
        uid: "weekly-1".into(),
        summary: "Weekly review, Tuesday afternoon".into(),
        start: t("2026-10-13T14:00:00Z"),
        end: t("2026-10-13T15:00:00Z"),
        recurrence_id: Some(t("2026-10-12T09:00:00Z")),
        rrule: Some("FREQ=WEEKLY;BYDAY=MO".into()),
        ..Default::default()
    };
    let part =
        mailcraft_model::pim::StoredEvent { calendar: crate::ews_pim::CALENDAR.into(), href: "X1".into(), etag: String::new(), event, dirty: true };
    let sync = crate::ews_pim::sync(&c, &Pim { events: vec![part], ..Default::default() }, 1_792_000_000).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.pushed_events.len(), 1);
    let changes = server.data.lock().unwrap().appointment_changes.clone();
    assert!(!changes.iter().flatten().any(|f| f == "calendar:Recurrence"), "{changes:?}");
}

/// A weekly series on Mondays from 5 October 2026, `S1` on the server, with `extra` (XML) in it.
fn weekly(d: &mut Data, cal: &str, extra: &str) {
    let series = parse(&format!(
        "<t:CalendarItem><t:Subject>Weekly review</t:Subject><t:UID>weekly-1</t:UID>\
         <t:Start>2026-10-05T09:00:00Z</t:Start><t:End>2026-10-05T10:00:00Z</t:End>\
         <t:CalendarItemType>RecurringMaster</t:CalendarItemType>{extra}\
         <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Monday</t:DaysOfWeek></t:WeeklyRecurrence>\
         <t:NoEndRecurrence><t:StartDate>2026-10-05Z</t:StartDate></t:NoEndRecurrence></t:Recurrence></t:CalendarItem>"
    ));
    d.pim.push(PimItem::new("S1", cal, series.kids[0].clone()));
}

/// One occurrence of a series deleted here is deleted on the server, as its series' occurrence
/// of that number (`OccurrenceItemId`), as Outlook deletes it: it was taken out here alone (an
/// exception of the series' copy here, which no change sent says), and the next sync brought it
/// back. Sent again, nothing more is asked: the server has it taken out.
#[test]
fn an_occurrence_deleted_here_is_deleted_on_exchange() {
    let (mut d, cal, _) = mailbox();
    weekly(&mut d, &cal, "");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let t = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let read = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut pim = Pim { events: read.events.clone(), ..Default::default() };
    let series = pim.events.iter_mut().find(|e| e.event.uid == "weekly-1").expect("the series");
    series.event.exdates.push(t("2026-10-19T09:00:00Z"));
    series.dirty = true;

    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(server.data.lock().unwrap().occurrences_deleted, [("S1".to_string(), 3)]);
    let back = sync.events.iter().find(|e| e.event.uid == "weekly-1").expect("the series, read again");
    assert_eq!(back.event.exdates, [t("2026-10-19T09:00:00Z")], "taken out on the server");

    let again = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert!(again.errors.is_empty(), "{:?}", again.errors);
    assert_eq!(server.data.lock().unwrap().occurrences_deleted.len(), 1, "asked once");
}

/// Ana's weekly meeting in the account's calendar, as Exchange put it there from her
/// invitation, the user's answer there `mine` (`MyResponseType`).
fn anas_meeting(d: &mut Data, cal: &str, mine: &str) {
    weekly(
        d,
        cal,
        &format!(
            "<t:MyResponseType>{mine}</t:MyResponseType>\
             <t:Organizer><t:Mailbox><t:EmailAddress>ana@contoso.example</t:EmailAddress></t:Mailbox></t:Organizer>\
             <t:RequiredAttendees><t:Attendee><t:Mailbox><t:EmailAddress>riley@contoso.example</t:EmailAddress></t:Mailbox>\
             <t:ResponseType>Unknown</t:ResponseType></t:Attendee></t:RequiredAttendees>"
        ),
    );
}

/// The user's answer `partstat` given here on the meeting's part `e`.
fn answered(e: &mut mailcraft_model::pim::StoredEvent, partstat: &str) {
    for a in e.event.attendees.iter_mut().filter(|a| a.email == "riley@contoso.example") {
        a.partstat = partstat.into();
    }
    e.dirty = true;
}

/// An answer given here to a meeting in the account's own calendar goes as Exchange's own, as
/// Outlook gives it: a response object on the server's copy, sent and a copy saved, so the server
/// tells the organizer and keeps the answer. It was mailed alone, the copy there left unanswered.
/// Given again, nothing more is sent. One occurrence declined is declined there, which takes it
/// out of the series.
#[test]
fn an_answer_goes_to_exchange_as_its_own() {
    let (mut d, cal, _) = mailbox();
    anas_meeting(&mut d, &cal, "NoResponseReceived");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let t = |s: &str| mailcraft_jmap::utc_date(s).unwrap();
    let read = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut pim = Pim { events: read.events.clone(), ..Default::default() };
    let series = pim.events.iter_mut().find(|e| e.event.uid == "weekly-1").expect("the series");
    answered(series, "ACCEPTED");
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert!(sync.mail_answers.is_empty());
    let sent = |kind: &str, id: &str| (kind.to_string(), id.to_string(), "SendAndSaveCopy".to_string());
    assert_eq!(server.data.lock().unwrap().responses, [sent("AcceptItem", "S1")]);
    let back = sync.events.iter().find(|e| e.event.uid == "weekly-1").expect("the series, read again");
    assert_eq!(back.event.attendees[0].partstat, "ACCEPTED", "the server's copy answered");
    let again = crate::ews_pim::sync(&c, &pim, 1_792_000_200).unwrap();
    assert!(again.errors.is_empty(), "{:?}", again.errors);
    assert_eq!(server.data.lock().unwrap().responses.len(), 1, "answered once");

    // Its second occurrence declined here: declined there.
    let mut master = back.clone();
    master.dirty = false;
    let mut second = master.clone();
    second.href.clear();
    second.event.recurrence_id = Some(t("2026-10-12T09:00:00Z"));
    second.event.start = t("2026-10-12T09:00:00Z");
    second.event.end = t("2026-10-12T10:00:00Z");
    second.event.rrule = None;
    answered(&mut second, "DECLINED");
    let sync = crate::ews_pim::sync(&c, &Pim { events: vec![master, second], ..Default::default() }, 1_792_000_300).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(server.data.lock().unwrap().responses.last(), Some(&sent("DeclineItem", "S1#2")));
    let back = sync.events.iter().find(|e| e.event.uid == "weekly-1").expect("the series, read again");
    assert_eq!(back.event.exdates, [t("2026-10-12T09:00:00Z")], "out of the calendar there");
}

/// A meeting whose copy on the server is the user's own (one put in the calendar from the
/// invitation's mail): Exchange can't answer it, so it's said for MailCraft to mail, and nothing
/// is asked of the server.
#[test]
fn an_answer_exchange_cant_give_is_said_to_be_mailed() {
    let (mut d, cal, _) = mailbox();
    anas_meeting(&mut d, &cal, "Organizer");
    let server = serve(d);
    let c = crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap();
    let read = crate::ews_pim::sync(&c, &Pim::default(), 1_792_000_000).unwrap();
    let mut pim = Pim { events: read.events.clone(), ..Default::default() };
    let series = pim.events.iter_mut().find(|e| e.event.uid == "weekly-1").expect("the series");
    answered(series, "TENTATIVE");
    let sync = crate::ews_pim::sync(&c, &pim, 1_792_000_100).unwrap();
    assert!(sync.errors.is_empty(), "{:?}", sync.errors);
    assert_eq!(sync.mail_answers, [("weekly-1".to_string(), None)]);
    assert!(server.data.lock().unwrap().responses.is_empty());
}

/// A client signed in to `server`.
fn client(server: &Server) -> crate::ews::Client {
    crate::ews::Client::connect(&server.url, &format!("{DOMAIN}\\{USER}"), PASSWORD, "riley@contoso.example").unwrap()
}

/// A pass taken step by step, `between` run between two steps with what it has read so far.
fn run(
    c: &crate::ews::Client,
    pim: &Pim,
    mut pass: crate::ews_pim::Pass,
    mut between: impl FnMut(&mut crate::ews_pim::Pass),
) -> mailcraft_model::pim::DavSync {
    for _ in 0..100 {
        if let Some(done) = pass.step(c, pim).unwrap() {
            return done;
        }
        between(&mut pass);
    }
    panic!("the pass never ended");
}

/// Issue #388: the server said the calendar changed: a pass of the calendar alone reads it, not
/// the contacts, the colleagues' calendars or the public folders (a whole pass took a minute and
/// more on the reporter's mailbox). What it doesn't read is kept as it is: the calendars and
/// address books it didn't read are listed as they were, none of them read in full.
#[test]
fn a_pass_of_the_calendar_alone_reads_nothing_else() {
    use crate::ews::PimFolder;
    let (d, _, _) = mailbox();
    let server = serve(d);
    let c = client(&server);
    let mut pim = Pim { shared: vec!["ana@contoso.example".into()], ..Default::default() };
    let whole = run(&c, &pim, crate::ews_pim::Pass::new(1_792_000_000), |_| {});
    assert!(whole.synced_books.contains(&crate::ews_pim::CONTACTS.to_string()), "a whole pass reads the contacts");
    pim.calendars = whole.calendars.clone().unwrap_or_default();
    pim.books = whole.books.clone().unwrap_or_default();
    let calls = server.data.lock().unwrap().calls.len();
    let sync = run(&c, &pim, crate::ews_pim::Pass::of(1_792_000_000, &[PimFolder::Calendar]), |_| {});
    assert_eq!(sync.synced_calendars, [crate::ews_pim::CALENDAR]);
    assert!(sync.synced_books.is_empty() && sync.cards.is_empty() && sync.notes.is_none() && sync.tasks.is_none(), "{sync:?}");
    assert_eq!(sync.events.iter().map(|e| e.event.summary.as_str()).collect::<Vec<_>>(), ["Review"]);
    let ids = |l: &Option<Vec<mailcraft_model::pim::CalendarInfo>>| l.iter().flatten().map(|x| x.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&sync.calendars), ids(&whole.calendars), "the others listed as they were");
    assert_eq!(sync.books.as_ref().map(Vec::len), whole.books.as_ref().map(Vec::len));
    let asked = server.data.lock().unwrap().calls[calls..].to_vec();
    assert!(asked.len() < 6, "the calendar alone: {asked:?}");
}

/// Issue #388: a change to the calendar noticed while a pass is under way, after it read the
/// calendar (or Send / Receive asked then), is read by that pass, once: another whole pass
/// followed it, a minute and more on. One of a folder the pass doesn't read, or has read with its
/// last step, is given back for a pass of its own.
#[test]
fn a_change_noticed_during_a_pass_is_read_by_it() {
    use crate::ews::PimFolder;
    let (d, cal, _) = mailbox();
    let server = serve(d);
    let c = client(&server);
    let pim = Pim::default();
    let mut added = false;
    let data = server.data.clone();
    let sync = run(&c, &pim, crate::ews_pim::Pass::new(1_792_000_000), |pass| {
        // Once the calendar is read (its step is the second).
        if !added && data.lock().unwrap().calls.iter().filter(|c| *c == "FindItem").count() >= 1 {
            added = true;
            let item = parse(
                "<t:CalendarItem><t:Subject>Made in OWA</t:Subject><t:Start>2026-12-04T09:00:00Z</t:Start><t:UID>owa-1</t:UID></t:CalendarItem>",
            );
            data.lock().unwrap().pim.push(PimItem::new("OWA1", cal.clone(), item.kids[0].clone()));
            assert_eq!(pass.again(&[PimFolder::Calendar, PimFolder::Tasks]), [], "the calendar read again, the tasks still to come");
        }
    });
    assert!(added);
    let mut summaries: Vec<&str> = sync.events.iter().map(|e| e.event.summary.as_str()).collect();
    summaries.sort_unstable();
    assert_eq!(summaries, ["Made in OWA", "Review"], "each once");
    assert_eq!(sync.synced_calendars.iter().filter(|id| *id == crate::ews_pim::CALENDAR).count(), 1);
    assert_eq!(sync.calendars.iter().flatten().filter(|x| x.id == crate::ews_pim::CALENDAR).count(), 1);
    // A pass of the calendar alone gives the contacts back; one done gives everything back.
    let mut pass = crate::ews_pim::Pass::of(1_792_000_000, &[PimFolder::Calendar]);
    assert_eq!(pass.again(&[PimFolder::Contacts, PimFolder::Calendar]), [PimFolder::Contacts]);
    while pass.step(&c, &pim).unwrap().is_none() {}
    assert_eq!(pass.again(&[PimFolder::Calendar]), [PimFolder::Calendar]);
}

/// Issue #385: what a pass sent (an answer to an invitation, an appointment made here) is told
/// as soon as it's sent, before the calendars are read: an accepted invitation left the Inbox
/// only once the whole pass was done, a minute and more after the answer. Once, and only what
/// was sent.
#[test]
fn what_a_pass_sent_is_told_before_it_reads() {
    use mailcraft_model::ical::CalEvent;
    use mailcraft_model::pim::{LOCAL, StoredEvent};
    let (d, _, _) = mailbox();
    let server = serve(d);
    let c = client(&server);
    let mut pim = Pim::default();
    let event = CalEvent { uid: "made-here".into(), summary: "Made here".into(), start: 1_792_000_000, end: 1_792_003_600, ..Default::default() };
    pim.events.push(StoredEvent { calendar: LOCAL.into(), event, dirty: true, ..Default::default() });
    let mut pass = crate::ews_pim::Pass::new(1_792_000_000);
    assert!(pass.sent().is_none(), "nothing sent yet");
    assert!(pass.step(&c, &pim).unwrap().is_none());
    let sent = pass.sent().expect("told once sent");
    assert_eq!(sent.pushed_events.iter().map(|e| e.event.uid.as_str()).collect::<Vec<_>>(), ["made-here"]);
    assert!(sent.sent_only && sent.calendars.is_none() && sent.synced_calendars.is_empty() && sent.events.is_empty(), "nothing read in it");
    assert!(pass.sent().is_none(), "once");
    let done = run(&c, &pim, pass, |_| {});
    assert_eq!(done.pushed_events.len(), 1, "the pass says it too");
    // Nothing to send: nothing told.
    let mut idle = crate::ews_pim::Pass::new(1_792_000_000);
    assert!(idle.step(&c, &Pim::default()).unwrap().is_none());
    assert!(idle.sent().is_none());
}
