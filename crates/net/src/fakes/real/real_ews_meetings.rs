//! A meeting someone else organizes, answered here, on a real Exchange Web Services server
//! (grommunio in Docker; never a real account), run by hand:
//!
//! ```text
//! bash .claude/skills/mailcraft-issues/reference/setup/grommunio.sh <password>
//! MAILCRAFT_REAL_EWS="http://127.0.0.1:28080/EWS/Exchange.asmx ann@gro.test <password>" \
//!   MAILCRAFT_REAL_EWS_PEOPLE="bob@gro.test" \
//!   cargo test -p mailcraft-net real_ews_meeting -- --ignored --nocapture --test-threads 1
//! ```
//!
//! The first of `MAILCRAFT_REAL_EWS_PEOPLE` organizes, signing in with the same password (the
//! setup script gives every user one). The server delivers between its mailboxes: grommunio's
//! own delivery needs IPv6 on its network, which the setup script gives it.

use std::time::{Duration, Instant};

use mailcraft_model::pim::{Pim, StoredEvent};

use crate::ews::{Client, El, esc};

/// `url user password` and the organizer's address, from the environment, or `None` (the test is
/// skipped).
fn servers() -> Option<(String, String, String, String)> {
    let v = std::env::var("MAILCRAFT_REAL_EWS").ok()?;
    let mut parts = v.split_whitespace().map(str::to_string);
    let organizer = std::env::var("MAILCRAFT_REAL_EWS_PEOPLE").ok()?.split_whitespace().next()?.to_string();
    Some((parts.next()?, parts.next()?, parts.next()?, organizer))
}

/// The parts of the meeting `subject` in the user's calendar as a sync reads them, once there
/// are some (the server delivers the invitation in a few seconds).
fn parts_of(c: &Client, subject: &str) -> Vec<StoredEvent> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let sync = crate::ews_pim::sync(c, &Pim::default(), 1_792_000_000).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        let parts: Vec<StoredEvent> = sync.events.into_iter().filter(|e| e.event.summary == subject).collect();
        if !parts.is_empty() || Instant::now() > end {
            return parts;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// The subjects and classes of the messages in `c`'s Inbox naming `subject`, once there are
/// `want` of them (or a minute has gone).
fn answers_in_inbox(c: &Client, subject: &str, want: usize) -> Vec<(String, String)> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let doc = c
            .call(
                "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                 <t:FieldURI FieldURI=\"item:Subject\"/><t:FieldURI FieldURI=\"item:ItemClass\"/></t:AdditionalProperties></m:ItemShape>\
                 <m:ParentFolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:ParentFolderIds></m:FindItem>",
            )
            .unwrap();
        let mut items = Vec::new();
        doc.all("Items", &mut items);
        let found: Vec<(String, String)> = items
            .iter()
            .flat_map(|i| i.kids.iter())
            .map(|m: &El| (m.text_of("Subject").unwrap_or("").to_string(), m.text_of("ItemClass").unwrap_or("").to_string()))
            .filter(|(s, _)| s.contains(subject))
            .collect();
        if found.len() >= want || Instant::now() > end {
            return found;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// Bob's weekly meeting of four, Ann invited, answered from Ann's calendar: the series accepted
/// and its second occurrence declined go as the server's own answers. The server's copy then has
/// them (Ann's answer, the occurrence taken out), and Bob gets both answers, mailed by the
/// server: none was mailed by MailCraft, and the copy there stayed unanswered.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_meeting_answers_go_as_the_servers() {
    let Some((url, user, password, organizer)) = servers() else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_PEOPLE isn't set: skipped");
        return;
    };
    let ann = Client::connect(&url, &user, &password, &user).unwrap();
    let bob = Client::connect(&url, &organizer, &password, &organizer).unwrap();
    let subject = format!("Mix review {}", std::process::id());
    let made = bob
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToAllAndSaveCopy\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject>\
             <t:Start>2026-12-08T10:00:00Z</t:Start><t:End>2026-12-08T10:30:00Z</t:End>\
             <t:RequiredAttendees><t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee></t:RequiredAttendees>\
             <t:Recurrence><t:WeeklyRecurrence><t:Interval>1</t:Interval><t:DaysOfWeek>Tuesday</t:DaysOfWeek></t:WeeklyRecurrence>\
             <t:NumberedRecurrence><t:StartDate>2026-12-08Z</t:StartDate><t:NumberOfOccurrences>4</t:NumberOfOccurrences></t:NumberedRecurrence>\
             </t:Recurrence></t:CalendarItem></m:Items></m:CreateItem>",
            esc(&subject),
            esc(&user)
        ))
        .unwrap();
    let series_id = made.find("ItemId").and_then(|i| i.attr("Id")).map(str::to_string).expect("the meeting made");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut parts = parts_of(&ann, &subject);
        let [master] = &mut parts[..] else { panic!("the invitation in Ann's calendar: {parts:?}") };
        let own =
            |e: &StoredEvent| e.event.attendees.iter().find(|a| a.email.eq_ignore_ascii_case(&user)).map(|a| a.partstat.clone()).unwrap_or_default();
        eprintln!("before: {:?}", own(master));
        // The series accepted.
        if let Some(a) = master.event.attendees.iter_mut().find(|a| a.email.eq_ignore_ascii_case(&user)) {
            a.partstat = "ACCEPTED".into();
        }
        master.dirty = true;
        let sync = crate::ews_pim::sync(&ann, &Pim { events: parts.clone(), ..Default::default() }, 1_792_000_100).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        assert!(sync.mail_answers.is_empty(), "the server answers");
        let after = parts_of(&ann, &subject);
        let [master] = &after[..] else { panic!("{after:?}") };
        assert_eq!(own(master), "ACCEPTED", "answered on the server's copy");
        // Its second occurrence declined.
        let second = master.event.start + 7 * 86_400;
        let mut occurrence = master.clone();
        occurrence.href.clear();
        occurrence.event.recurrence_id = Some(second);
        occurrence.event.start = second;
        occurrence.event.end = second + 1800;
        occurrence.event.rrule = None;
        occurrence.event.exdates.clear();
        if let Some(a) = occurrence.event.attendees.iter_mut().find(|a| a.email.eq_ignore_ascii_case(&user)) {
            a.partstat = "DECLINED".into();
        }
        occurrence.dirty = true;
        let sync = crate::ews_pim::sync(&ann, &Pim { events: vec![master.clone(), occurrence], ..Default::default() }, 1_792_000_200).unwrap();
        assert!(sync.errors.is_empty(), "{:?}", sync.errors);
        assert!(sync.mail_answers.is_empty(), "the server answers");
        let after = parts_of(&ann, &subject);
        for p in &after {
            eprintln!("after: {:?} {:?} exdates {:?} {}", p.event.recurrence_id, own(p), p.event.exdates, p.event.summary);
        }
        let master = after.iter().find(|p| p.event.recurrence_id.is_none()).expect("the series");
        assert_eq!(master.event.exdates, [second], "the declined occurrence taken out of Ann's calendar");
        assert!(after.iter().all(|p| p.event.recurrence_id != Some(second)));
        // Bob has both answers, from the server.
        let answers = answers_in_inbox(&bob, &subject, 2);
        eprintln!("Bob's Inbox: {answers:?}");
        assert!(answers.iter().any(|(_, class)| class.starts_with("IPM.Schedule.Meeting.Resp.Pos")), "{answers:?}");
        assert!(answers.iter().any(|(_, class)| class.starts_with("IPM.Schedule.Meeting.Resp.Neg")), "{answers:?}");
    }));
    let delete = |c: &Client, id: &str| {
        let _ = c.call(&format!(
            "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
            esc(id)
        ));
    };
    delete(&bob, &series_id);
    for p in parts_of(&ann, &subject).iter().filter(|p| !p.href.is_empty()) {
        delete(&ann, &p.href);
    }
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}

/// Issue #293: the organisation's rooms, from its room lists, and a room's free/busy times, run
/// by hand with `MAILCRAFT_REAL_EWS` and `MAILCRAFT_REAL_EWS_ROOM="<room's address>"` (grommunio:
/// a user with `displaytypeex=7` in a mailing list, `setup/grommunio.sh` makes `harbour@gro.test`
/// in `rooms@gro.test`): the room is listed as one, and its times can be asked for as a guest's.
#[test]
#[ignore = "needs a real Exchange server with a room list in MAILCRAFT_REAL_EWS and MAILCRAFT_REAL_EWS_ROOM"]
fn real_ews_rooms_are_listed() {
    let (Ok(v), Ok(room)) = (std::env::var("MAILCRAFT_REAL_EWS"), std::env::var("MAILCRAFT_REAL_EWS_ROOM")) else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_ROOM isn't set: skipped");
        return;
    };
    let p: Vec<&str> = v.split_whitespace().collect();
    let [url, user, password] = p.as_slice() else { panic!("MAILCRAFT_REAL_EWS: url user password") };
    let c = Client::connect(url, user, password, user).unwrap();
    let rooms = c.rooms().unwrap();
    eprintln!("rooms: {rooms:?}");
    assert!(rooms.iter().any(|r| r.email.eq_ignore_ascii_case(&room) && r.cutype == "ROOM" && !r.name.is_empty()), "{rooms:?}");
    let answers = c.availability(std::slice::from_ref(&room), 1_796_000_000, 1_796_000_000 + 7 * 86_400).unwrap();
    eprintln!("its times: {answers:?}");
    assert_eq!(answers.first().map(|a| a.error.clone()), Some(None), "{answers:?}");
}

/// The ids of the messages in `c`'s Inbox whose subject has `subject` in it, once there are
/// `want` (or a minute has gone).
fn inbox_ids(c: &Client, subject: &str, want: usize) -> Vec<String> {
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let doc = c
            .call(
                "<m:FindItem Traversal=\"Shallow\"><m:ItemShape><t:BaseShape>IdOnly</t:BaseShape><t:AdditionalProperties>\
                 <t:FieldURI FieldURI=\"item:Subject\"/></t:AdditionalProperties></m:ItemShape>\
                 <m:ParentFolderIds><t:DistinguishedFolderId Id=\"inbox\"/></m:ParentFolderIds></m:FindItem>",
            )
            .unwrap();
        let mut items = Vec::new();
        doc.all("Items", &mut items);
        let found: Vec<String> = items
            .iter()
            .flat_map(|i| i.kids.iter())
            .filter(|m: &&El| m.text_of("Subject").is_some_and(|s| s.contains(subject)))
            .filter_map(|m| m.child("ItemId").and_then(|i| i.attr("Id")).map(str::to_string))
            .collect();
        if found.len() >= want || Instant::now() > end {
            return found;
        }
        std::thread::sleep(Duration::from_secs(2));
    }
}

/// The Inbox of `user` as the app syncs it (the worker pool, into a store of its own): each
/// message naming `subject`, and what meeting mail its list entry says it is.
fn synced_inbox(url: &str, user: &str, password: &str, subject: &str, tag: &str) -> Vec<(String, mailcraft_model::Meeting)> {
    use mailcraft_model::job::Secret;
    use mailcraft_model::{AccountConfig, Event, Job, SyncStatus};
    let store = crate::fake::store(&format!("real-ews-meeting-mail-{tag}"));
    let mut pool = crate::worker::Pool::new(store.clone(), std::sync::Arc::new(crate::worker::MemoryCredentials::default()));
    let account = AccountConfig { id: "x1".into(), email: user.into(), username: user.into(), ews: Some(url.into()), ..Default::default() };
    pool.submit(Job::Start { account, password: Some(Secret(password.into())) });
    let end = Instant::now() + Duration::from_secs(600);
    while Instant::now() < end {
        match pool.wait(Duration::from_millis(100)) {
            Some(Event::Status { status: SyncStatus::Online { .. }, .. }) => break,
            Some(Event::Notice { message, .. }) => eprintln!("notice: {message}"),
            _ => {}
        }
    }
    let inbox = store.load_folders("x1").unwrap().into_iter().find(|f| f.role == mailcraft_model::FolderRole::Inbox).expect("the Inbox").path;
    let fs = store.load_folder("x1", &inbox).unwrap();
    fs.messages.iter().filter(|m| m.subject.contains(subject)).map(|m| (m.subject.clone(), m.meeting)).collect()
}

/// Issue #424: meeting mail is marked in the list as the app syncs it from Exchange: Bob's
/// invitation in Ann's Inbox (looked at before she answers: the server then moves it out), Ann's
/// answer in Bob's, and once he calls the meeting off, its cancellation in Ann's, each by the kind
/// of item the server keeps it as.
#[test]
#[ignore = "needs a real Exchange server in MAILCRAFT_REAL_EWS"]
fn real_ews_meeting_mail_is_marked() {
    use mailcraft_model::Meeting;
    let Some((url, user, password, organizer)) = servers() else {
        eprintln!("MAILCRAFT_REAL_EWS or MAILCRAFT_REAL_EWS_PEOPLE isn't set: skipped");
        return;
    };
    let ann = Client::connect(&url, &user, &password, &user).unwrap();
    let bob = Client::connect(&url, &organizer, &password, &organizer).unwrap();
    let subject = format!("Grade review {}", std::process::id());
    let made = bob
        .call(&format!(
            "<m:CreateItem SendMeetingInvitations=\"SendToAllAndSaveCopy\"><m:SavedItemFolderId><t:DistinguishedFolderId Id=\"calendar\"/>\
             </m:SavedItemFolderId><m:Items><t:CalendarItem><t:Subject>{}</t:Subject>\
             <t:Start>2026-12-22T10:00:00Z</t:Start><t:End>2026-12-22T10:30:00Z</t:End>\
             <t:RequiredAttendees><t:Attendee><t:Mailbox><t:EmailAddress>{}</t:EmailAddress></t:Mailbox></t:Attendee></t:RequiredAttendees>\
             </t:CalendarItem></m:Items></m:CreateItem>",
            esc(&subject),
            esc(&user)
        ))
        .unwrap();
    let meeting_id = made.find("ItemId").and_then(|i| i.attr("Id")).map(str::to_string).expect("the meeting made");
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let invitation = inbox_ids(&ann, &subject, 1);
        let [invitation] = &invitation[..] else { panic!("the invitation in Ann's Inbox: {invitation:?}") };
        let asked = synced_inbox(&url, &user, &password, &subject, "ann-asked");
        eprintln!("Ann's Inbox synced: {asked:?}");
        assert_eq!(asked.iter().map(|(_, m)| *m).collect::<Vec<_>>(), [Meeting::Request], "the invitation: {asked:?}");
        ann.call(&format!(
            "<m:CreateItem MessageDisposition=\"SendAndSaveCopy\"><m:Items><t:AcceptItem><t:ReferenceItemId Id=\"{}\"/></t:AcceptItem></m:Items></m:CreateItem>",
            esc(invitation)
        ))
        .unwrap();
        assert!(!answers_in_inbox(&bob, &subject, 1).is_empty(), "Ann's answer in Bob's Inbox");
        bob.call(&format!(
            "<m:DeleteItem DeleteType=\"MoveToDeletedItems\" SendMeetingCancellations=\"SendToAllAndSaveCopy\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
            esc(&meeting_id)
        ))
        .unwrap();
        let classes = answers_in_inbox(&ann, &subject, 2);
        eprintln!("Ann's Inbox on the server: {classes:?}");
        let anns = synced_inbox(&url, &user, &password, &subject, "ann-called-off");
        eprintln!("Ann's Inbox synced: {anns:?}");
        assert!(anns.iter().any(|(_, m)| *m == Meeting::Cancel), "the cancellation: {anns:?}");
        let bobs = synced_inbox(&url, &organizer, &password, &subject, "bob");
        eprintln!("Bob's Inbox synced: {bobs:?}");
        assert!(bobs.iter().any(|(_, m)| *m == Meeting::Reply), "Ann's answer: {bobs:?}");
        assert!(bobs.iter().chain(&anns).all(|(_, m)| !m.is_none()), "nothing else: {anns:?} {bobs:?}");
    }));
    let _ = bob.call(&format!(
        "<m:DeleteItem DeleteType=\"HardDelete\" SendMeetingCancellations=\"SendToNone\"><m:ItemIds><t:ItemId Id=\"{}\"/></m:ItemIds></m:DeleteItem>",
        esc(&meeting_id)
    ));
    if let Err(e) = result {
        std::panic::resume_unwind(e);
    }
}
