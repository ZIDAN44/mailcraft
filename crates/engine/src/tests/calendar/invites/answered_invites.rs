//! Engine tests: meeting mail out of the Inbox once it's answered (issue #31), as Outlook's
//! "Delete meeting requests and notifications from Inbox after responding".

use mailcraft_model::ical::{Attendee, CalEvent};
use mailcraft_model::pim::{DavSync, StoredEvent};

use super::*;
use super::{ANA, WEEK, ZOE, deliver, invitation, me, parts, weekly_series};
use crate::{AnsweredInvites, Prefs};

/// The subjects in a folder of the sample mailbox (`deliver` names its messages `<METHOD> <n>`).
fn subjects(s: &mut Session, folder: &str) -> Vec<String> {
    s.folder_state("sample", folder).messages.iter().map(|m| m.subject.clone()).collect()
}

fn has(s: &mut Session, folder: &str, subject: &str) -> bool {
    subjects(s, folder).iter().any(|x| x == subject)
}

/// New installs do as Outlook does; settings saved before the option came keep their mail where
/// it was.
#[test]
fn outlooks_way_for_new_installs_and_none_for_old_settings() {
    assert_eq!(Prefs::default().answered_invites, AnsweredInvites::Delete);
    let old: Prefs = serde_json::from_str(r#"{"notify": false}"#).unwrap();
    assert_eq!(old.answered_invites, AnsweredInvites::Keep);
    assert!(!old.notify, "the rest of the old settings read as they were");
    let round: Prefs = serde_json::from_str(&serde_json::to_string(&Prefs::default()).unwrap()).unwrap();
    assert_eq!(round.answered_invites, AnsweredInvites::Delete, "a saved choice stays");
}

/// Accepting in the reading pane moves the invitation and its earlier version from the Inbox to
/// Deleted Items; another meeting's invitation, and plain mail, stay.
#[test]
fn answering_in_the_message_moves_it_and_its_earlier_versions() {
    let mut s = sample_session("answered-message");
    let uid = "grade@studio.example";
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW);
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation("other@studio.example", "Grade review", 0)], NOW);
    let plain = subjects(&mut s, "INBOX").len();
    deliver(&mut s, 3, ZOE, "REQUEST", &[invitation(uid, "Grade review", 1)], NOW);
    let r = s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 2, "{r}");
    assert!(has(&mut s, "Trash", "REQUEST 1") && has(&mut s, "Trash", "REQUEST 3"));
    assert!(has(&mut s, "INBOX", "REQUEST 2"), "another meeting's stays");
    assert_eq!(subjects(&mut s, "INBOX").len(), plain - 1);
    // The meeting itself is in the calendar, answered, and the answer went.
    assert!(parts(&s, uid).iter().all(|e| e.event.attendees.iter().any(|a| a.partstat == "ACCEPTED")));
    assert!(has(&mut s, "Sent", "Accepted: Grade review"));
}

/// Invited through a mailing list, the user isn't among the guests: the answer, and the copy in
/// the calendar, still say who answered and what.
#[test]
fn an_invitation_to_a_list_is_answered_by_name() {
    let mut s = sample_session("answered-list");
    let uid = "list@studio.example";
    let list = Attendee { email: "everyone@lists.example".into(), partstat: "NEEDS-ACTION".into(), rsvp: true, ..Default::default() };
    deliver(&mut s, 1, ZOE, "REQUEST", &[CalEvent { attendees: vec![list], ..invitation(uid, "All hands", 0) }], NOW);
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    let mine = |e: &CalEvent| e.attendees.iter().find(|a| a.email == "riley@studio.example").map(|a| (a.partstat.clone(), a.rsvp));
    assert_eq!(mine(&parts(&s, uid)[0].event), Some(("ACCEPTED".to_string(), false)));
    let sent = s.store.as_ref().unwrap().load_folder("sample", "Sent").unwrap();
    let key = sent.messages.iter().find(|m| m.subject == "Accepted: All hands").map(|m| m.key.clone()).expect("the answer went");
    let answer = s.message_calendar(&key).unwrap();
    assert_eq!((answer.events[0].attendees.len(), mine(&answer.events[0])), (1, Some(("ACCEPTED".to_string(), false))));
}

/// Answered from the calendar (the event form): its invitations in the Inbox go too. With the
/// option off, nothing moves.
#[test]
fn answering_in_the_calendar_moves_it_too_and_keep_leaves_it() {
    let mut s = sample_session("answered-calendar");
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("cal@studio.example", "Grade review", 0)], NOW);
    s.run("folder.open", &json!({"account": "sample", "folder": "Archive"})).unwrap();
    let r = s.run("event.respond", &json!({"uid": "cal@studio.example", "answer": "tentative"})).unwrap();
    assert_eq!(r["moved"], 1, "{r}");
    assert!(has(&mut s, "Trash", "REQUEST 1"));

    s.run("options.answeredInvites", &json!({"after": "keep"})).unwrap();
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation("kept@studio.example", "Grade review", 0)], NOW);
    let r = s.run("event.respond", &json!({"uid": "kept@studio.example", "answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 0);
    let r = s.run("invite.respond", &json!({"answer": "declined"})).unwrap();
    assert_eq!(r["moved"], 0);
    assert!(has(&mut s, "INBOX", "REQUEST 2"));
}

/// To a folder of the user's choosing; an account without one leaves it. Folders that can't
/// take them are refused.
#[test]
fn a_folder_of_the_users_choosing() {
    let mut s = sample_session("answered-folder");
    s.run("options.answeredInvites", &json!({"after": "move"})).unwrap();
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation("one@studio.example", "Grade review", 0)], NOW);
    assert_eq!(s.run("invite.respond", &json!({"answer": "accepted"})).unwrap()["moved"], 0, "no folder chosen yet");
    s.run("options.answeredInvites", &json!({"account": "sample", "folder": "Projects"})).unwrap();
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation("two@studio.example", "Grade review", 0)], NOW);
    assert_eq!(s.run("invite.respond", &json!({"answer": "accepted"})).unwrap()["moved"], 1);
    assert!(has(&mut s, "Projects", "REQUEST 2") && has(&mut s, "INBOX", "REQUEST 1"));
    for bad in [
        json!({"account": "sample", "folder": "INBOX"}),
        json!({"account": "sample", "folder": "Sent"}),
        json!({"account": "sample", "folder": "Nowhere"}),
        json!({"account": "nobody", "folder": "Projects"}),
        json!({"folder": "Projects"}),
        json!({"after": "shred"}),
    ] {
        assert!(s.run("options.answeredInvites", &bad).is_err(), "{bad}");
    }
    assert_eq!(s.prefs.answered_folders.get("sample").map(String::as_str), Some("Projects"));
    // The folder chosen is gone: nothing moves.
    s.prefs.answered_folders.insert("sample".into(), "Gone".into());
    deliver(&mut s, 3, ZOE, "REQUEST", &[invitation("three@studio.example", "Grade review", 0)], NOW);
    assert_eq!(s.run("invite.respond", &json!({"answer": "accepted"})).unwrap()["moved"], 0);
}

/// Answering one occurrence moves that occurrence's invitation, not the series'; a cancellation
/// taken in moves itself and the meeting's invitations; one of an occurrence only, itself.
#[test]
fn occurrences_and_cancellations() {
    let mut s = sample_session("answered-cancel");
    let uid = "weekly@studio.example";
    let series = CalEvent { rrule: Some("FREQ=WEEKLY;COUNT=4".into()), ..invitation(uid, "Grade review", 0) };
    let week2 = series.start + 7 * 86_400;
    let moved = CalEvent { recurrence_id: Some(week2), start: week2 + 3600, end: week2 + 7200, rrule: None, ..invitation(uid, "Grade review", 1) };
    deliver(&mut s, 1, ZOE, "REQUEST", std::slice::from_ref(&series), NOW);
    s.run("options.answeredInvites", &json!({"after": "keep"})).unwrap();
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    s.run("options.answeredInvites", &json!({"after": "delete"})).unwrap();
    deliver(&mut s, 2, ZOE, "REQUEST", std::slice::from_ref(&moved), NOW);
    assert_eq!(s.run("invite.respond", &json!({"answer": "accepted"})).unwrap()["moved"], 1);
    assert!(has(&mut s, "Trash", "REQUEST 2") && has(&mut s, "INBOX", "REQUEST 1"), "the series' invitation stays");
    // Week 3 cancelled: that cancellation only.
    let week3 = series.start + 14 * 86_400;
    deliver(&mut s, 3, ZOE, "CANCEL", &[CalEvent { recurrence_id: Some(week3), rrule: None, ..invitation(uid, "Grade review", 2) }], NOW);
    assert_eq!(s.run("invite.apply", &json!({})).unwrap()["moved"], 1);
    assert!(has(&mut s, "INBOX", "REQUEST 1"));
    // The whole meeting cancelled: the cancellation and the invitation.
    deliver(&mut s, 4, ZOE, "CANCEL", &[invitation(uid, "Grade review", 3)], NOW);
    assert_eq!(s.run("invite.apply", &json!({})).unwrap()["moved"], 2);
    assert!(has(&mut s, "Trash", "CANCEL 4") && has(&mut s, "Trash", "REQUEST 1"));
    assert!(parts(&s, uid).is_empty());
    // A cancellation of a meeting no longer in the calendar is taken in too.
    deliver(&mut s, 5, ZOE, "CANCEL", &[invitation("gone@studio.example", "Grade review", 1)], NOW);
    assert_eq!(s.run("invite.apply", &json!({})).unwrap()["moved"], 1);
}

/// A guest's answer to the user's own meeting moves once recorded, only when asked for.
#[test]
fn guests_answers_when_asked_for() {
    let mut s = sample_session("answered-replies");
    let r = s.run("event.create", &json!({"summary": "Mix", "start": NOW + 86_400, "end": NOW + 90_000})).unwrap();
    let own = s.find_event(r["uid"].as_str().unwrap()).unwrap().1.event.clone();
    let reply = |stat: &str| CalEvent {
        organizer: Some(Attendee { email: "riley@studio.example".into(), ..Default::default() }),
        attendees: vec![Attendee { email: ZOE.1.into(), name: ZOE.0.into(), partstat: stat.into(), rsvp: false, ..Default::default() }],
        ..own.clone()
    };
    deliver(&mut s, 1, ZOE, "REPLY", &[reply("ACCEPTED")], NOW);
    s.run("invite.apply", &json!({})).unwrap();
    assert!(has(&mut s, "INBOX", "REPLY 1"), "off at first");
    s.run("options.answeredInvites", &json!({"replies": true})).unwrap();
    deliver(&mut s, 2, ZOE, "REPLY", &[reply("DECLINED")], NOW);
    s.run("invite.apply", &json!({})).unwrap();
    assert!(has(&mut s, "Trash", "REPLY 2"));
}

/// Trying to break it: mail that only talks about calendars, one with a calendar for another
/// meeting, and the invitation answered after its own body was taken out of the cache: only the
/// meeting's own mail moves, and answering still works.
#[test]
fn only_the_meetings_own_mail_moves() {
    let mut s = sample_session("answered-only");
    let uid = "own@studio.example";
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW);
    deliver(&mut s, 2, ZOE, "PUBLISH", &[invitation(uid, "Grade review", 0)], NOW);
    deliver(&mut s, 3, ZOE, "REQUEST", &[invitation(uid, "Grade review", 1)], NOW);
    // Its body gone from the cache (kept online only): the answer still goes, it moves (it's
    // the one answered), the others are found by their own bodies.
    let store = s.store.clone().unwrap();
    let st = store.load_folder("sample", "INBOX").unwrap();
    let first = st.messages.iter().find(|m| m.subject == "REQUEST 1").map(|m| m.key.clone()).unwrap();
    store.remove_body(&first);
    let r = s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 1, "only the one answered: the first's body isn't here to tell: {r}");
    assert!(has(&mut s, "INBOX", "REQUEST 1") && has(&mut s, "INBOX", "PUBLISH 2"), "a published copy isn't an invitation");
}

/// An update newer than the version answered (not taken into the calendar: tentative
/// invitations off here, or held while the account's calendars are found) stays in the Inbox, to
/// be seen and answered; it isn't moved to Deleted Items with the one answered.
#[test]
fn a_newer_update_not_taken_in_stays() {
    let mut s = sample_session("answered-newer");
    s.run("calendar.tentativeInvites", &json!({"on": false})).unwrap();
    let uid = "moved@studio.example";
    deliver(
        &mut s,
        1,
        ZOE,
        "REQUEST",
        &[CalEvent { start: NOW + 3 * 86_400, end: NOW + 3 * 86_400 + 3600, ..invitation(uid, "Grade review", 1) }],
        NOW + 60,
    );
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW);
    let r = s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 1, "only the one answered: {r}");
    assert!(has(&mut s, "Trash", "REQUEST 2") && has(&mut s, "INBOX", "REQUEST 1"), "the newer update stays");
    // Answered from the calendar: the update still stays, it isn't what was answered.
    let r = s.run("event.respond", &json!({"uid": uid, "answer": "tentative"})).unwrap();
    assert_eq!(r["moved"], 0, "{r}");
    assert!(has(&mut s, "INBOX", "REQUEST 1"));
}

/// The calendar's copy of a meeting is stamped (`DTSTAMP`) when MailCraft writes it to the
/// server; with the organizer's clock ahead, that's before the invitation's own stamp. It's still
/// the same version, so answering it from the calendar moves the invitation.
#[test]
fn the_calendars_own_stamp_isnt_a_version() {
    let mut s = sample_session("answered-stamp");
    let uid = "stamp@studio.example";
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW + 3600);
    for e in s.pim.get_mut("sample").unwrap().events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.dtstamp = NOW - 60;
    }
    let r = s.run("event.respond", &json!({"uid": uid, "answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 1, "{r}");
}

/// Answered while read, the invitation leaves the Inbox and the list goes on to the next
/// message, as after a delete: the reading pane, the focus and the Shift anchor (issue #26) are
/// there, not lost with it (Down went back to the top of the list, Shift+Down selected from
/// there). An earlier version further down doesn't take the list with it.
#[test]
fn answered_while_read_the_list_goes_on_to_the_next() {
    let mut s = sample_session("answered-next");
    let uid = "next@studio.example";
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW - 30 * 86_400);
    deliver(&mut s, 2, ZOE, "REQUEST", &[invitation(uid, "Grade review", 1)], NOW);
    // The newest invitation, read in the middle of the list (the list is by date).
    let store = s.store.clone().unwrap();
    let mut inbox = store.load_folder("sample", "INBOX").unwrap();
    let rows_before: Vec<i64> = inbox.messages.iter().map(|m| m.date).collect();
    let mut dates = rows_before.clone();
    dates.sort_unstable();
    let middle = dates.get(dates.len() / 2).copied().unwrap();
    for m in inbox.messages.iter_mut().filter(|m| m.subject.starts_with("REQUEST")).map(std::sync::Arc::make_mut) {
        m.date = if m.subject == "REQUEST 2" { middle - 1 } else { dates[0] - 1 };
    }
    store.save_folder("sample", "INBOX", &inbox).unwrap();
    s.apply(Event::FolderChanged { account: "sample".into(), folder: "INBOX".into() });
    let rows = s.row_keys();
    let read = s.reading.as_ref().map(|r| r.key.clone()).unwrap();
    let at = rows.iter().position(|k| *k == read).unwrap();
    assert!(at > 0 && at + 2 < rows.len(), "in the middle: {at} of {}", rows.len());
    let after = rows[at + 1].clone();
    assert_eq!(s.run("invite.respond", &json!({"answer": "accepted"})).unwrap()["moved"], 2);
    assert!(has(&mut s, "Trash", "REQUEST 1") && has(&mut s, "Trash", "REQUEST 2"));
    assert_eq!(s.reading.as_ref().map(|r| &r.key), Some(&after), "the next one is read");
    assert_eq!(s.selection, vec![after.clone()]);
    assert_eq!((s.focus.as_ref(), s.anchor.as_ref()), (Some(&after), Some(&after)));
    // Shift+Down goes on from there.
    s.run("list.extendNext", &json!({})).unwrap();
    let rows = s.row_keys();
    let from = rows.iter().position(|k| *k == after).unwrap();
    assert_eq!(s.selection, rows[from..=from + 1].to_vec());
    // Answered from the calendar, the message read isn't the invitation: it stays read.
    deliver(&mut s, 3, ZOE, "REQUEST", &[invitation("cal-next@studio.example", "Grade review", 0)], NOW);
    s.run("list.open", &json!({"key": after.to_id()})).unwrap();
    s.run("event.respond", &json!({"uid": "cal-next@studio.example", "answer": "accepted"})).unwrap();
    assert!(has(&mut s, "Trash", "REQUEST 3"));
    assert_eq!(s.reading.as_ref().map(|r| &r.key), Some(&after));
}

/// Answered from the calendar with other meetings' invitations in the Inbox: each Inbox message
/// is read once to see whether it carries the meeting. One carrying a calendar was read twice,
/// once to look for a calendar in it and again to read the calendar.
#[test]
fn each_inbox_message_is_read_once_to_tidy() {
    let mut s = sample_session("answered-reads");
    for n in 1..=6 {
        deliver(&mut s, n, ZOE, "REQUEST", &[invitation(&format!("other{n}@studio.example"), "Grade review", 0)], NOW);
    }
    deliver(&mut s, 7, ZOE, "REQUEST", &[invitation("read@studio.example", "Grade review", 0)], NOW);
    s.run("folder.open", &json!({"account": "sample", "folder": "Archive"})).unwrap();
    let inbox = subjects(&mut s, "INBOX").len();
    let store = s.store.clone().unwrap();
    let before = store.reads();
    let r = s.run("event.respond", &json!({"uid": "read@studio.example", "answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 1, "{r}");
    let reads = store.reads().saturating_sub(before);
    // And the one moved, read again as it moves.
    assert_eq!(reads, inbox as u64 + 1, "an Inbox of {inbox}");
    assert!(has(&mut s, "Trash", "REQUEST 7") && (1..=6).all(|n| has(&mut s, "INBOX", &format!("REQUEST {n}"))));
}

/// Issue #101: an answer goes into a calendar on a server first, and the invitation moves only
/// once the server has it. One the server refuses (SOGo refused a guest's change) leaves the
/// invitation in the Inbox, to be answered again; it went to Deleted Items with nothing recorded.
#[test]
fn an_invitation_moves_once_the_server_has_the_answer() {
    let mut s = sample_session("answered-on-the-server");
    let master = weekly_series(&mut s);
    let uid = master.uid.clone();
    let week3 = master.start + 3 * WEEK;
    let moved = CalEvent {
        recurrence_id: Some(week3),
        start: week3 + 3600,
        end: week3 + 7200,
        rrule: None,
        sequence: 2,
        attendees: vec![me("NEEDS-ACTION")],
        ..master.clone()
    };
    deliver(&mut s, 1, ANA, "REQUEST", &[moved], NOW);
    let r = s.run("invite.respond", &json!({"answer": "declined"})).unwrap();
    assert_eq!(r["moved"], 0, "not before the server has it: {r}");
    assert!(has(&mut s, "INBOX", "REQUEST 1"));

    // Refused: the server's copy stays, and so does the invitation.
    let refused = DavSync { refused: vec![uid.clone()], checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: "sample".into(), sync: Box::new(refused) });
    assert!(has(&mut s, "INBOX", "REQUEST 1"), "still to be answered");

    // Answered again, and stored this time: then it moves.
    s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    assert!(has(&mut s, "INBOX", "REQUEST 1"));
    // Stored as the server stores it: in the series' item.
    let item = parts(&s, &uid).iter().find(|e| e.event.recurrence_id.is_none()).map(|e| e.href.clone()).unwrap();
    let pushed: Vec<StoredEvent> = parts(&s, &uid)
        .into_iter()
        .filter(|e| e.dirty)
        .map(|e| StoredEvent { href: item.clone(), etag: "\"2\"".into(), dirty: false, ..e.clone() })
        .collect();
    assert!(!pushed.is_empty());
    let stored = DavSync { pushed_events: pushed, checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: "sample".into(), sync: Box::new(stored) });
    assert!(has(&mut s, "Trash", "REQUEST 1") && !has(&mut s, "INBOX", "REQUEST 1"));
}

/// Issue #385: Exchange gives an answer first, as its own, then sets the fields that differ, and
/// may refuse one of those. The answer is on its copy all the same: the invitation goes, as the
/// setting says. It stayed in the Inbox. A copy read back without the answer keeps it there.
#[test]
fn an_answer_the_server_has_moves_its_invitation_though_a_field_was_refused() {
    let mut s = sample_session("answered-field-refused");
    let master = weekly_series(&mut s);
    let uid = master.uid.clone();
    let update = CalEvent { sequence: 2, attendees: vec![me("NEEDS-ACTION")], ..master.clone() };
    deliver(&mut s, 1, ANA, "REQUEST", &[update], NOW);
    s.run("invite.respond", &json!({"answer": "tentative"})).unwrap();
    let synced = |s: &mut Session, answer: &str| {
        let read: Vec<StoredEvent> = parts(s, &uid)
            .into_iter()
            .map(|e| {
                let mut e = e.clone();
                e.dirty = false;
                e.event.attendees = vec![me(answer)];
                e
            })
            .collect();
        let calendars = Some(s.pim["sample"].calendars.clone());
        let synced_calendars = read.iter().map(|e| e.calendar.clone()).take(1).collect();
        let sync = DavSync { refused: vec![uid.clone()], events: read, calendars, synced_calendars, checked: NOW, ..Default::default() };
        s.apply(Event::DavSynced { account: "sample".into(), sync: Box::new(sync) });
    };
    // Read back without it (the answer not given): it stays, to be answered again.
    synced(&mut s, "ACCEPTED");
    assert!(has(&mut s, "INBOX", "REQUEST 1"));
    // Answered again; read back with it: it goes.
    s.run("invite.respond", &json!({"answer": "tentative"})).unwrap();
    synced(&mut s, "TENTATIVE");
    assert!(has(&mut s, "Trash", "REQUEST 1") && !has(&mut s, "INBOX", "REQUEST 1"));
}

/// Issue #385, still a minute late in 0.45: Exchange's answer is told as soon as it's sent, in a
/// sync that read nothing yet (what was sent alone): the invitation goes then, as in Outlook. It
/// waited for the whole pass of the calendars.
#[test]
fn an_answer_told_as_sent_moves_its_invitation_at_once() {
    let mut s = sample_session("answered-told-as-sent");
    let master = weekly_series(&mut s);
    let uid = master.uid.clone();
    let update = CalEvent { sequence: 2, attendees: vec![me("NEEDS-ACTION")], ..master.clone() };
    deliver(&mut s, 1, ANA, "REQUEST", &[update], NOW);
    s.run("invite.respond", &json!({"answer": "accept"})).unwrap();
    assert!(has(&mut s, "INBOX", "REQUEST 1"), "not sent yet");
    let pushed_events: Vec<StoredEvent> =
        parts(&s, &uid).into_iter().map(|e| StoredEvent { dirty: false, etag: "\"2\"".into(), ..e.clone() }).collect();
    let before: Vec<(Option<i64>, String)> = parts(&s, &uid).iter().map(|e| (e.event.recurrence_id, e.calendar.clone())).collect();
    let sent = DavSync {
        sent_only: true,
        pushed_events,
        caldav_home: Some("ews".into()),
        carddav_home: Some("ews".into()),
        checked: NOW,
        ..Default::default()
    };
    s.apply(Event::DavSynced { account: "sample".into(), sync: Box::new(sent) });
    assert!(has(&mut s, "Trash", "REQUEST 1") && !has(&mut s, "INBOX", "REQUEST 1"));
    let after: Vec<(Option<i64>, String)> = parts(&s, &uid).iter().map(|e| (e.event.recurrence_id, e.calendar.clone())).collect();
    assert_eq!(after, before, "the calendar as it was: nothing read in it");
    assert!(parts(&s, &uid).iter().all(|e| !e.dirty), "stored");
}

/// The answered message's folder not listed now (the online archive left out of a listing the
/// server refused): it isn't moved out of where it may be (into the account's Deleted Items).
#[test]
fn an_answered_message_in_a_folder_not_listed_stays() {
    let mut s = sample_session("answered-unlisted");
    let uid = "grade@studio.example";
    deliver(&mut s, 1, ZOE, "REQUEST", &[invitation(uid, "Grade review", 0)], NOW);
    // Not listed, with the message still open.
    s.accounts.iter_mut().filter(|a| a.config.id == "sample").for_each(|a| a.folders.retain(|f| f.path != "INBOX"));
    let r = s.run("invite.respond", &json!({"answer": "accepted"})).unwrap();
    assert_eq!(r["moved"], 0, "{r}");
    assert!(!has(&mut s, "Trash", "REQUEST 1"));
}
