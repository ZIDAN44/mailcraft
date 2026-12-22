//! Events deleted from a calendar on a server: what the server is told to delete.

use mailcraft_model::ical::CalEvent;
use mailcraft_model::pim::{CalendarInfo, DavSync, StoredEvent};

use super::*;

/// A weekly series in a server calendar (`S1`), with two changed occurrences: one kept in the
/// series' own item (as CalDAV keeps them), one an item of its own (`I2`, as Exchange keeps
/// them). Returns the session and the two occurrences' times.
fn series(name: &str) -> (Session, i64, i64) {
    let mut s = sample_session(name);
    let (first, second) = (NOW + 7 * 86_400, NOW + 14 * 86_400);
    let p = s.pim_mut("sample");
    p.calendars.push(CalendarInfo { id: "CAL1".into(), name: "Work".into(), ..Default::default() });
    let master = CalEvent {
        uid: "weekly".into(),
        summary: "Stand-up".into(),
        start: NOW,
        end: NOW + 900,
        rrule: Some("FREQ=WEEKLY".into()),
        ..Default::default()
    };
    let moved = |at: i64| CalEvent { recurrence_id: Some(at), start: at + 3600, end: at + 4500, rrule: None, ..master.clone() };
    let item = |event: CalEvent, href: &str| StoredEvent { calendar: "CAL1".into(), href: href.into(), etag: "e".into(), event, dirty: false };
    p.events.extend([item(master.clone(), "S1"), item(moved(first), "S1"), item(moved(second), "I2")]);
    (s, first, second)
}

fn hrefs(s: &Session) -> Vec<String> {
    s.pim["sample"].deleted.iter().map(|t| t.href.clone()).collect()
}

/// What's left of the series.
fn left(s: &Session) -> Vec<&StoredEvent> {
    s.pim["sample"].events.iter().filter(|e| e.event.uid == "weekly").collect()
}

/// One occurrence deleted that's an item of its own on the server: that item is deleted there
/// (it stayed, and came back). One kept in the series' item: the series is written again
/// without it, nothing deleted.
#[test]
fn an_occurrence_with_its_own_item_is_deleted_on_the_server() {
    let (mut s, first, second) = series("delete-own-item");
    s.run("event.delete", &json!({"uid": "weekly", "occurrence": second})).unwrap();
    assert_eq!(hrefs(&s), ["I2"]);
    s.run("event.delete", &json!({"uid": "weekly", "occurrence": first})).unwrap();
    assert_eq!(hrefs(&s), ["I2"], "the series' own item isn't deleted");
    let master = left(&s).into_iter().find(|e| e.event.recurrence_id.is_none()).unwrap();
    assert!(master.dirty && master.event.exdates.contains(&first) && master.event.exdates.contains(&second));
    assert_eq!(left(&s).len(), 1, "both changed copies gone");
}

/// The whole series deleted: each of its items once (the series and an occurrence share one).
#[test]
fn a_series_deleted_deletes_each_item_once() {
    let (mut s, _, _) = series("delete-each-once");
    s.run("event.delete", &json!({"uid": "weekly"})).unwrap();
    let mut gone = hrefs(&s);
    gone.sort();
    assert_eq!(gone, ["I2", "S1"]);
    assert!(left(&s).is_empty());
}

/// A series that keeps as many deleted occurrences as it can: one more stayed in it, yet was
/// answered as deleted, the series' version went up, and the guests of the user's own meeting
/// were told it was off. It's refused, and nothing changes; one deleted already still is.
#[test]
fn an_occurrence_a_full_series_cant_drop_is_refused() {
    let (mut s, first, second) = series("delete-full-series");
    let gone: Vec<i64> = (1..=1000).map(|n| NOW - n * 7 * 86_400).collect();
    let master = s.pim_mut("sample").events.iter_mut().find(|e| e.event.uid == "weekly" && e.event.recurrence_id.is_none()).unwrap();
    master.event.exdates = gone.clone();
    let before = format!("{:?}", left(&s));
    s.take_jobs();
    for at in [first, second, NOW + 21 * 86_400] {
        let r = s.run("event.delete", &json!({"uid": "weekly", "occurrence": at}));
        assert!(matches!(r, Err(CmdError::Failed(_))), "{r:?}");
    }
    assert_eq!(format!("{:?}", left(&s)), before);
    assert!(hrefs(&s).is_empty() && s.take_jobs().is_empty());
    s.run("event.delete", &json!({"uid": "weekly", "occurrence": gone[0]})).unwrap();
    assert_eq!(left(&s).iter().find(|e| e.event.recurrence_id.is_none()).unwrap().event.exdates.len(), 1000);
}

const CAL: &str = "https://dav.example.org/cal/work/";

/// A sync of the calendar `CAL` that stored `pushed` and then read `events` (an Exchange pass
/// stores what changed here, then reads the calendars, for a minute or more).
fn pass(pushed: Vec<StoredEvent>, events: Vec<StoredEvent>) -> DavSync {
    DavSync {
        caldav_home: Some("https://dav.example.org/cal/".into()),
        calendars: Some(vec![CalendarInfo { id: CAL.into(), name: "Work".into(), ctag: "1".into(), ..Default::default() }]),
        pushed_events: pushed,
        events,
        synced_calendars: vec![CAL.into()],
        checked: NOW,
        ..Default::default()
    }
}

/// A session with a calendar account whose calendar `CAL` holds `events`; its account's id.
fn with_calendar(name: &str, events: Vec<StoredEvent>) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let id = s.run("account.add", &json!({"email": "ana@example.org", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(pass(Vec::new(), events)) });
    (s, id)
}

/// Issue #317: an event made here and deleted while the sync storing it still runs. It had no
/// item on the server yet, so nothing was to be deleted there; once stored, it was let go, and
/// the calendar read in the same sync brought it back. The item stored is deleted next time.
#[test]
fn an_event_deleted_while_being_stored_stays_deleted() {
    let (mut s, id) = with_calendar("deleted-while-stored", Vec::new());
    let made = s.run("event.create", &json!({"summary": "Quick chat", "start": "2026-10-20T10:00", "account": id})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let mut stored = s.pim[&id].events.iter().find(|e| e.event.uid == uid).unwrap().clone();
    assert!(stored.href.is_empty() && stored.dirty);
    s.run("event.delete", &json!({"uid": uid})).unwrap();
    assert!(s.pim[&id].deleted.is_empty(), "nothing on the server to delete yet");
    // The sync stored it, then read it back.
    stored.href = format!("{CAL}new.ics");
    stored.etag = "1".into();
    stored.dirty = false;
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(pass(vec![stored.clone()], vec![stored])) });
    assert!(s.pim[&id].events.iter().all(|e| e.event.uid != uid), "back");
    let gone: Vec<(&str, &str)> = s.pim[&id].deleted.iter().map(|t| (t.href.as_str(), t.etag.as_str())).collect();
    assert_eq!(gone, [(format!("{CAL}new.ics").as_str(), "1")]);
}

/// As above, where the server writes the item's address its own way (Radicale lists the
/// `id@mailcraft.ics` MailCraft stored as `id%40mailcraft.ics`): the event came back until the
/// next sync.
#[test]
fn an_event_deleted_while_being_stored_is_known_by_its_encoded_address() {
    let (mut s, id) = with_calendar("deleted-while-stored-encoded", Vec::new());
    let made = s.run("event.create", &json!({"summary": "Quick chat", "start": "2026-10-20T10:00", "account": id})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let mut stored = s.pim[&id].events.iter().find(|e| e.event.uid == uid).unwrap().clone();
    s.run("event.delete", &json!({"uid": uid})).unwrap();
    (stored.href, stored.etag, stored.dirty) = (format!("{CAL}new@mailcraft.ics"), "1".into(), false);
    let listed = StoredEvent { href: format!("{CAL}new%40mailcraft.ics"), ..stored.clone() };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(pass(vec![stored], vec![listed])) });
    assert!(s.pim[&id].events.iter().all(|e| e.event.uid != uid), "back");
}

/// Issue #317: an event moved here, then deleted while the sync storing the move still runs: the
/// server's copy read in that sync came back until a later one deleted it. It stays deleted, and
/// the deletion goes with the version just stored.
#[test]
fn an_event_moved_then_deleted_while_being_stored_stays_deleted() {
    let event = CalEvent { uid: "plan".into(), summary: "Planning".into(), start: NOW + 3600, end: NOW + 7200, ..Default::default() };
    let theirs = StoredEvent { calendar: CAL.into(), href: format!("{CAL}plan.ics"), etag: "1".into(), event, dirty: false };
    let (mut s, id) = with_calendar("moved-then-deleted", vec![theirs.clone()]);
    s.run("event.move", &json!({"uid": "plan", "by": 1800})).unwrap();
    let mut moved = s.pim[&id].events.iter().find(|e| e.event.uid == "plan").unwrap().clone();
    s.run("event.delete", &json!({"uid": "plan"})).unwrap();
    moved.etag = "2".into();
    moved.dirty = false;
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(pass(vec![moved.clone()], vec![moved])) });
    assert!(s.pim[&id].events.iter().all(|e| e.event.uid != "plan"), "back");
    let gone: Vec<(&str, &str)> = s.pim[&id].deleted.iter().map(|t| (t.href.as_str(), t.etag.as_str())).collect();
    assert_eq!(gone, [(theirs.href.as_str(), "2")]);
    // Deleted there by the next sync: gone for good.
    let mut done = pass(Vec::new(), Vec::new());
    done.deleted = vec![theirs.href.clone()];
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(done) });
    assert!(s.pim[&id].deleted.is_empty() && s.pim[&id].events.iter().all(|e| e.event.uid != "plan"));
}

/// One occurrence of a series kept in one item deleted while the series is being stored: the
/// item holds the rest of the series, so it isn't deleted.
#[test]
fn an_occurrence_deleted_while_its_series_is_stored_keeps_the_series() {
    let series = CalEvent {
        uid: "weekly".into(),
        summary: "Stand-up".into(),
        start: NOW + 3600,
        end: NOW + 4500,
        rrule: Some("FREQ=WEEKLY".into()),
        ..Default::default()
    };
    let at = NOW + 3600 + 7 * 86_400;
    let moved = CalEvent { recurrence_id: Some(at), start: at + 600, end: at + 1500, rrule: None, ..series.clone() };
    let item = |event: CalEvent| StoredEvent { calendar: CAL.into(), href: format!("{CAL}weekly.ics"), etag: "1".into(), event, dirty: false };
    let (mut s, id) = with_calendar("occurrence-while-stored", vec![item(series.clone()), item(moved.clone())]);
    s.run("event.delete", &json!({"uid": "weekly", "occurrence": at})).unwrap();
    let mut stored = vec![item(series), item(moved)];
    for x in &mut stored {
        x.etag = "2".into();
    }
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(pass(stored.clone(), Vec::new())) });
    assert!(s.pim[&id].deleted.is_empty(), "{:?}", s.pim[&id].deleted);
    assert!(s.pim[&id].events.iter().any(|e| e.event.uid == "weekly" && e.event.recurrence_id.is_none()));
}

/// A session with an Exchange account; its account's id.
fn with_exchange(name: &str) -> (Session, String) {
    let mut s = Session::open(Some(temp(name)), mailcraft_model::dates::Clock::new(NOW, 0));
    let account = json!({"email": "zoe@contoso.example", "password": "pw", "ews": "https://mail.contoso.example/EWS/Exchange.asmx"});
    let id = s.run("account.add", &account).unwrap()["account"].as_str().unwrap().to_string();
    (s, id)
}

/// Issue #521: a task, and a note, deleted here while a sync that had read them still runs came
/// back with it, the task not done. They stay deleted, and go from the server with the next sync.
#[test]
fn a_task_deleted_during_a_sync_stays_deleted() {
    use mailcraft_model::pim::{Note, StoredNote, StoredTask, Task};
    let (mut s, id) = with_exchange("task-deleted-while-read");
    let task = StoredTask {
        task: Task { uid: "task:A1".into(), title: "Call Max".into(), ..Default::default() },
        href: "task:A1".into(),
        ..Default::default()
    };
    let note = StoredNote {
        href: "note:N1".into(),
        etag: "1".into(),
        note: Note { uid: "note:N1".into(), text: "Paper".into(), ..Default::default() },
        dirty: false,
    };
    let read = DavSync { tasks: Some(vec![task]), notes: Some(vec![note]), checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(read.clone()) });
    s.run("task.delete", &json!({"uid": "task:A1"})).unwrap();
    s.run("note.delete", &json!({"uid": "note:N1"})).unwrap();
    // The sync that had read the two before.
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(read) });
    assert!(s.pim[&id].tasks.is_empty(), "the task came back");
    assert!(s.pim[&id].notes.is_empty(), "the note came back");
    assert!(s.todo_items().is_empty());
    let gone: Vec<&str> = s.pim[&id].deleted.iter().map(|t| t.href.as_str()).collect();
    assert_eq!(gone, ["task:A1", "note:N1"], "still to delete there");
}

/// Issue #521: a task made here, and a note, deleted while the sync storing them still runs: what
/// it stored is deleted by the next one. Nothing said so, and they came back for good.
#[test]
fn a_task_deleted_while_being_stored_stays_deleted() {
    use mailcraft_model::pim::StoredTask;
    let (mut s, id) = with_exchange("task-deleted-while-stored");
    let task = s.run("task.create", &json!({"title": "Call Max", "account": id})).unwrap()["uid"].as_str().unwrap().to_string();
    let note = s.run("note.create", &json!({"text": "Paper", "account": id})).unwrap()["uid"].as_str().unwrap().to_string();
    let mut task = StoredTask {
        href: "task:A1".into(),
        etag: "1".into(),
        dirty: false,
        ..s.pim[&id].tasks.iter().find(|t| t.task.uid == task).unwrap().clone()
    };
    let mut note = s.pim[&id].notes.iter().find(|n| n.note.uid == note).unwrap().clone();
    (note.href, note.etag, note.dirty) = ("note:N1".into(), "1".into(), false);
    s.run("task.delete", &json!({"uid": task.task.uid})).unwrap();
    s.run("note.delete", &json!({"uid": note.note.uid})).unwrap();
    let (pushed_tasks, pushed_notes) = (vec![task.clone()], vec![note.clone()]);
    // Read back, each by the server's own name for it.
    (task.task.uid, note.note.uid) = ("task:A1".into(), "note:N1".into());
    let sync = DavSync { pushed_tasks, pushed_notes, tasks: Some(vec![task]), notes: Some(vec![note]), checked: NOW, ..Default::default() };
    s.apply(Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
    assert!(s.pim[&id].tasks.is_empty() && s.pim[&id].notes.is_empty(), "back");
    let mut gone: Vec<(&str, &str)> = s.pim[&id].deleted.iter().map(|t| (t.href.as_str(), t.etag.as_str())).collect();
    gone.sort_unstable();
    assert_eq!(gone, [("note:N1", "1"), ("task:A1", "1")]);
}
