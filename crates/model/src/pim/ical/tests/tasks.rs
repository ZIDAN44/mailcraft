//! To-dos (`VTODO`): read, written and read back, with what MailCraft doesn't read kept.

use super::*;
use crate::pim::{Task, TaskPriority, TaskStatus};

const TODOS: &str = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Example//EN\r\n\
BEGIN:VTODO\r\nUID:t-1\r\nDTSTAMP:20261101T090000Z\r\nSUMMARY:Send the grading notes\r\nDESCRIPTION:Reel 2\\, then 3\r\n\
DTSTART;VALUE=DATE:20261102\r\nDUE;VALUE=DATE:20261105\r\nSTATUS:IN-PROCESS\r\nPERCENT-COMPLETE:40\r\nPRIORITY:1\r\n\
CATEGORIES:Work,Clients\r\nRRULE:FREQ=WEEKLY;BYDAY=TH\r\nATTACH;FMTTYPE=text/plain;ENCODING=BASE64;VALUE=BINARY:aGk=\r\n\
X-UNKNOWN:kept\r\nBEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;VALUE=DATE-TIME:20261105T080000Z\r\nEND:VALARM\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:t-2\r\nSUMMARY:Renew the domain\r\nSTATUS:COMPLETED\r\nCOMPLETED:20261020T101500Z\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:t-3\r\nSUMMARY:Ask about the venue\r\nX-MAILCRAFT-TASK-STATUS:waiting\r\nPRIORITY:9\r\nEND:VTODO\r\n\
BEGIN:VEVENT\r\nUID:e-1\r\nDTSTART:20261103T100000Z\r\nDTEND:20261103T110000Z\r\nSUMMARY:Review\r\nEND:VEVENT\r\n\
END:VCALENDAR\r\n";

/// A to-do's fields come in; a task with no date is a task all the same; events are read beside.
#[test]
fn todos_are_read() {
    let cal = parse(TODOS, 0);
    assert_eq!(cal.events.len(), 1);
    assert_eq!(cal.tasks.len(), 3);
    let t = &cal.tasks[0];
    assert_eq!((t.uid.as_str(), t.title.as_str(), t.notes.as_str()), ("t-1", "Send the grading notes", "Reel 2, then 3"));
    assert_eq!((t.start, t.due), (Some(at(2026, 11, 2, 0, 0)), Some(at(2026, 11, 5, 0, 0))));
    assert_eq!((t.status, t.percent, t.priority), (TaskStatus::InProgress, 40, TaskPriority::High));
    assert_eq!(t.categories, ["Work", "Clients"]);
    assert_eq!(t.rrule.as_deref(), Some("FREQ=WEEKLY;BYDAY=TH"));
    assert_eq!(t.reminder, Some(at(2026, 11, 5, 8, 0)));
    assert!(t.extra.iter().any(|l| l.starts_with("ATTACH;")) && t.extra.iter().any(|l| l == "X-UNKNOWN:kept"));
    assert!(!t.extra.iter().any(|l| l.contains("VALARM")), "the alarm is the reminder");
    let done = &cal.tasks[1];
    assert_eq!((done.status, done.percent, done.completed, done.due), (TaskStatus::Completed, 100, Some(at(2026, 10, 20, 10, 15)), None));
    let waiting = &cal.tasks[2];
    assert_eq!((waiting.status, waiting.priority), (TaskStatus::Waiting, TaskPriority::Low));
}

/// What's written reads back the same; Waiting stays Waiting, a repeating task without a start
/// repeats from its due day, and a due day before the start isn't written.
#[test]
fn todos_read_back_as_written() {
    let cal = parse(TODOS, 0);
    let written = write_calendar(&cal.events, &cal.tasks, at(2026, 11, 3, 0, 0));
    assert!(written.contains("BEGIN:VTODO") && written.contains("X-MAILCRAFT-TASK-STATUS:waiting"), "{written}");
    let back = parse(&written, 0);
    assert_eq!(back.events.len(), 1);
    assert_eq!(back.tasks, cal.tasks);
    let odd = Task {
        uid: "o".into(),
        title: "Odd".into(),
        start: Some(at(2026, 11, 9, 0, 0)),
        due: Some(at(2026, 11, 2, 0, 0)),
        rrule: None,
        ..Default::default()
    };
    let repeating =
        Task { uid: "r".into(), title: "Weekly".into(), due: Some(at(2026, 11, 2, 0, 0)), rrule: Some("FREQ=WEEKLY".into()), ..Default::default() };
    let text = write_calendar(&[], &[odd, repeating], 0);
    let back = parse(&text, 0);
    assert_eq!(back.tasks[0].due, Some(at(2026, 11, 9, 0, 0)));
    assert_eq!(back.tasks[1].start, Some(at(2026, 11, 2, 0, 0)));
    // A file with no tasks writes none.
    assert!(!write(&back.events, None, 0).contains("VTODO"));
}

/// Times for dates fall on the viewer's day; a relative alarm counts from the start (or the due
/// day); a to-do inside an event isn't one of the file's; one with junk in it still comes in.
#[test]
fn todo_times_and_junk() {
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:a\r\nDUE:20261105T230000Z\r\nBEGIN:VALARM\r\nTRIGGER;RELATED=END:-PT1H\r\nEND:VALARM\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:b\r\nDTSTART;VALUE=DATE:20261102\r\nDURATION:P2D\r\nPERCENT-COMPLETE:900\r\nPRIORITY:x\r\nBEGIN:VALARM\r\nTRIGGER:-P1D\r\nEND:VALARM\r\nEND:VTODO\r\n\
BEGIN:VEVENT\r\nUID:e\r\nDTSTART:20261103T100000Z\r\nBEGIN:VTODO\r\nUID:inside\r\nEND:VTODO\r\nEND:VEVENT\r\n\
BEGIN:VTODO\r\nUID:c\r\nDUE:garbage\r\nSTATUS:\r\nBEGIN:X-THING\r\nX-A:1\r\nEND:X-THING\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    let cal = parse(text, 2 * 3600);
    let ids: Vec<&str> = cal.tasks.iter().map(|t| t.uid.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"]);
    let a = &cal.tasks[0];
    assert_eq!(a.due, Some(at(2026, 11, 6, 0, 0)), "23:00 UTC is the next day two hours east");
    assert_eq!(a.reminder, Some(at(2026, 11, 6, 0, 0) - 2 * 3600 - 3600));
    let b = &cal.tasks[1];
    assert_eq!(b.due, Some(at(2026, 11, 4, 0, 0)));
    assert_eq!((b.percent, b.status, b.priority), (100, TaskStatus::Completed, TaskPriority::Normal));
    assert_eq!(b.reminder, Some(at(2026, 11, 1, 0, 0) - 2 * 3600));
    let c = &cal.tasks[2];
    assert_eq!(c.due, None);
    assert_eq!(c.extra, ["BEGIN:X-THING", "X-A:1", "END:X-THING"]);
    // Cut off mid-task: nothing half-read.
    assert!(parse("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:z\r\n", 0).tasks.is_empty());
}

/// A to-do with more lines than are kept: a component nested past the limit is left out whole,
/// so the task written back still ends what it begins and the to-dos after it come back.
#[test]
fn todo_past_the_kept_lines_stays_whole() {
    let mut text = String::from("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:a\r\n");
    for i in 0..199 {
        text.push_str(&format!("X-L{i}:v\r\n"));
    }
    text.push_str("BEGIN:X-THING\r\nX-IN:1\r\nEND:X-THING\r\nBEGIN:X-MORE\r\nEND:X-MORE\r\nEND:VTODO\r\n");
    text.push_str("BEGIN:VTODO\r\nUID:b\r\nEND:VTODO\r\nEND:VCALENDAR\r\n");
    let cal = parse(&text, 0);
    assert_eq!(cal.tasks.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(), ["a", "b"]);
    let extra = &cal.tasks[0].extra;
    let begins = extra.iter().filter(|l| l.starts_with("BEGIN:")).count();
    assert_eq!(begins, extra.iter().filter(|l| l.starts_with("END:")).count());
    let back = parse(&write_calendar(&[], &cal.tasks, 0), 0);
    assert_eq!(back.tasks.iter().map(|t| t.uid.as_str()).collect::<Vec<_>>(), ["a", "b"]);
}

/// The tasks and events in a calendar written and read back.
fn round_trip(text: &str) -> (usize, usize, usize, usize) {
    let cal = parse(text, 3600);
    let back = parse(&write_calendar(&cal.events, &cal.tasks, 0), 3600);
    (cal.tasks.len(), back.tasks.len(), cal.events.len(), back.events.len())
}

/// A to-do inside an event is the event's, whatever stray `END`s come before it (found by
/// fuzzing: it was read as the file's too, and written inside the event and after it).
#[test]
fn todo_in_an_event_is_the_events() {
    let text = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:e\r\nEND:VTODO\r\nBEGIN:VTODO\r\nUID:t\r\nEND:VTODO\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
    let cal = parse(text, 0);
    assert!(cal.tasks.is_empty());
    assert_eq!(cal.events[0].extra, ["BEGIN:VTODO", "UID:t", "END:VTODO"]);
    assert_eq!(round_trip(text), (0, 0, 1, 1));
}

/// What an event or a zone keeps as written never swallows the to-dos written after it: an
/// `END` with another name that ends what an event holds, a zone cut off at the end of the file,
/// a CR inside a line (found by fuzzing: the to-do after them was lost).
#[test]
fn todos_after_kept_lines_come_back() {
    let in_event = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:e\r\nBEGIN:X\r\nEND:VCALENDAR\r\nEND:VEVENT\r\nBEGIN:VTODO\r\nUID:t\r\nEND:VTODO\r\n";
    assert_eq!(round_trip(in_event), (1, 1, 1, 1));
    assert!(parse(in_event, 0).events[0].extra.contains(&"END:VCALENDAR".to_string()));
    assert!(write_calendar(&parse(in_event, 0).events, &[], 0).contains("BEGIN:X\r\nEND:X\r\n"));
    let zone_cut = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:e\r\nDTSTART;TZID=Nowhere:20261103T100000\r\nEND:VEVENT\r\n\
BEGIN:VTODO\r\nUID:t\r\nEND:VTODO\r\nBEGIN:VTIMEZONE\r\nTZID:Nowhere\r\nBEGIN:STANDARD\r\nTZOFFSETTO:+0100\r\nBEGIN:VTODO\r\n";
    assert_eq!(round_trip(zone_cut), (1, 1, 1, 1));
    let cr =
        "BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:t\r\nX-A:1\rBEGIN:VEVENT\r\nEND:VTODO\r\nBEGIN:VTODO\r\nUID:u\r\nX-B:\rEND:VTODO\r\nEND:VTODO\r\n";
    assert_eq!(round_trip(cr), (2, 2, 0, 0));
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(2000))]

    /// Any calendar, however its components begin and end, writes back with as many to-dos and
    /// events as it was read with.
    #[test]
    fn todos_and_events_survive_writing(picks in proptest::collection::vec(0usize..PIECES.len(), 0..40)) {
        let text: String = picks.iter().filter_map(|i| PIECES.get(*i)).copied().collect();
        let (tasks, tasks_back, events, events_back) = round_trip(&text);
        proptest::prop_assert_eq!((tasks, events), (tasks_back, events_back), "{:?}", text);
    }

    /// Issue #325: any message id a task is linked to reads back the same from what's written
    /// (or, with a character no id has, links nothing), and its other lines stay.
    #[test]
    fn a_message_link_survives_writing(id in "\\PC{0,60}") {
        let mut t = Task { uid: "t".into(), title: "x".into(), extra: vec!["X-KEPT:1".into()], ..Default::default() };
        t.set_message(&id);
        let back = parse(&write_calendar(&[], &[t.clone()], 1_800_000_000), 0).tasks.remove(0);
        let want = id.trim_matches(|c: char| c.is_whitespace() || c == '<' || c == '>').to_string();
        proptest::prop_assert_eq!(back.message_id(), t.message_id(), "{:?}", id);
        if let Some(read) = t.message_id() {
            proptest::prop_assert_eq!(back.message_id(), Some(want));
            // Linked again to the id it reads back, it writes the same link.
            let mut again = t.clone();
            again.set_message(&read);
            proptest::prop_assert_eq!(&again.extra, &t.extra, "{:?}", id);
        }
        proptest::prop_assert!(back.extra.iter().any(|l| l == "X-KEPT:1"));
    }
}

/// What the proptest builds calendars of.
const PIECES: &[&str] = &[
    "BEGIN:VCALENDAR\r\n",
    "END:VCALENDAR\r\n",
    "BEGIN:VEVENT\r\n",
    "END:VEVENT\r\n",
    "BEGIN:VTODO\r\n",
    "END:VTODO\r\n",
    "BEGIN:VALARM\r\n",
    "END:VALARM\r\n",
    "BEGIN:VTIMEZONE\r\n",
    "END:VTIMEZONE\r\n",
    "BEGIN:STANDARD\r\n",
    "END:STANDARD\r\n",
    "BEGIN:X\r\n",
    "END:X\r\n",
    "UID:a\r\n",
    "TZID:Z\r\n",
    "DTSTART;TZID=Z:20261103T100000\r\n",
    "DUE:20261105\r\n",
    "TRIGGER:-PT1H\r\n",
    "TZOFFSETTO:+0100\r\n",
    "X-A:\r",
    "BEG\rIN:VTODO\r\n",
    " IN:VEVENT\r\n",
    "\u{0}\r\n",
    "BEGIN:VTARY:x;RELATED=END:-PT1H\r\n",
];

/// Found in review (issue #201): a server's to-do changed here went back with what MailCraft
/// keeps of it alone: its due time of day as a day, its second alarm gone, `CANCELLED` as
/// needing action, `CREATED` dropped. What a task keeps less of now goes back as it was while
/// it's unchanged here; what's changed here is written as MailCraft writes it.
#[test]
fn a_servers_todo_keeps_what_a_task_keeps_less_of() {
    let todo = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Nextcloud Tasks//EN\r\n\
BEGIN:VTIMEZONE\r\nTZID:Europe/Berlin\r\nBEGIN:STANDARD\r\nDTSTART:19701025T030000\r\nTZOFFSETFROM:+0200\r\nTZOFFSETTO:+0100\r\nRRULE:FREQ=YEARLY;BYMONTH=10;BYDAY=-1SU\r\nEND:STANDARD\r\n\
BEGIN:DAYLIGHT\r\nDTSTART:19700329T020000\r\nTZOFFSETFROM:+0100\r\nTZOFFSETTO:+0200\r\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=-1SU\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\n\
BEGIN:VTODO\r\nUID:nc-1\r\nCREATED:20261101T090000Z\r\nSEQUENCE:3\r\nSUMMARY:Submit the report\r\nSTATUS:CANCELLED\r\n\
DTSTART;TZID=Europe/Berlin:20261123T090000\r\nDUE;TZID=Europe/Berlin:20261125T170000\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER;RELATED=END:-PT1H\r\nEND:VALARM\r\nBEGIN:VALARM\r\nACTION:AUDIO\r\nTRIGGER;RELATED=END:-P1D\r\nEND:VALARM\r\n\
END:VTODO\r\nEND:VCALENDAR\r\n";
    let task = parse(todo, 0).tasks.remove(0);
    assert_eq!((task.status, task.due.map(|d| d % 86_400)), (TaskStatus::Deferred, Some(0)), "a day, and Deferred, here");
    // 17:00 in Berlin, 16:00 UTC; and its start, 09:00 there.
    assert_eq!((task.due_at().map(|t| t % 86_400), task.start_at().map(|t| t % 86_400)), (Some(16 * 3600), Some(8 * 3600)));
    // Unchanged here but its title: everything else as it was.
    let mut changed = task.clone();
    changed.title = "Submit the final report".into();
    let back = write_calendar(&[], &[changed], 1_800_000_000);
    for kept in [
        "DUE:20261125T160000Z",
        "DTSTART:20261123T080000Z",
        "STATUS:CANCELLED",
        "CREATED:20261101T090000Z",
        "SEQUENCE:3",
        "TRIGGER;RELATED=END:-PT1H",
        "TRIGGER;RELATED=END:-P1D",
        "ACTION:AUDIO",
        "SUMMARY:Submit the final report",
    ] {
        assert!(back.contains(kept), "{kept}: {back}");
    }
    assert_eq!(back.matches("BEGIN:VALARM").count(), 2, "{back}");
    assert!(!back.contains("NEEDS-ACTION") && !back.contains("VALUE=DATE:"), "{back}");
    // Read back: the same task.
    let again = parse(&back, 0).tasks.remove(0);
    assert_eq!((again.due, again.start, again.status, again.reminder), (task.due, task.start, task.status, task.reminder));

    // Changed here: its status and reminder written as MailCraft writes them; its due day moved,
    // at the time it had (issue #294: it went back as a day alone, the time set elsewhere lost).
    let mut moved = task.clone();
    moved.due = moved.due.map(|d| d + 86_400);
    moved.set_done(true, 1_800_000_000);
    moved.reminder = Some(1_800_000_000);
    assert_eq!(moved.due_at(), Some(task.due_at().unwrap() + 86_400), "the time it had, a day on");
    let back = write_calendar(&[], &[moved], 1_800_000_000);
    assert!(back.contains("DUE:20261126T160000Z") && back.contains("STATUS:COMPLETED"), "{back}");
    assert!(back.contains("DTSTART:20261123T080000Z"), "its start unchanged: {back}");
    assert_eq!(back.matches("BEGIN:VALARM").count(), 1, "the new reminder alone: {back}");
    assert!(!back.contains("CANCELLED") && !back.contains("ACTION:AUDIO"), "{back}");
}

/// Issue #325: a subtask, as Nextcloud's Tasks and Thunderbird write one, keeps its parent when
/// it's changed here; a `RELATED-TO` that names a child or a sibling, or one inside an alarm,
/// isn't its parent, nor is the task itself.
#[test]
fn a_subtask_keeps_its_parent() {
    let todos = "BEGIN:VCALENDAR\r\nVERSION:2.0\r\nPRODID:-//Nextcloud Tasks v0.16.1\r\n\
BEGIN:VTODO\r\nUID:parent-1\r\nSUMMARY:Plan the trip\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:child-1\r\nSUMMARY:Book flights\r\nRELATED-TO;RELTYPE=PARENT:parent-1\r\nX-APPLE-SORT-ORDER:2\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:child-2\r\nSUMMARY:Pack\r\nRELATED-TO:parent-1\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:other\r\nSUMMARY:Sibling\r\nRELATED-TO;RELTYPE=SIBLING:parent-1\r\nRELATED-TO;RELTYPE=CHILD:child-1\r\n\
BEGIN:VALARM\r\nACTION:DISPLAY\r\nTRIGGER:-PT1H\r\nRELATED-TO:parent-1\r\nEND:VALARM\r\nEND:VTODO\r\n\
BEGIN:VTODO\r\nUID:self\r\nSUMMARY:Itself\r\nRELATED-TO;RELTYPE=\"PARENT\":self\r\nEND:VTODO\r\nEND:VCALENDAR\r\n";
    let cal = parse(todos, 0);
    let parents: Vec<Option<String>> = cal.tasks.iter().map(Task::parent).collect();
    assert_eq!(parents, [None, Some("parent-1".into()), Some("parent-1".into()), None, None]);
    // Changed here, done: its parent and what else it said go back as they were.
    let mut child = cal.tasks[1].clone();
    child.title = "Book the flights".into();
    child.set_done(true, 1_800_000_000);
    let back = write_calendar(&[], &[child], 1_800_000_000);
    assert!(back.contains("RELATED-TO;RELTYPE=PARENT:parent-1") && back.contains("X-APPLE-SORT-ORDER:2"), "{back}");
    assert_eq!(parse(&back, 0).tasks[0].parent().as_deref(), Some("parent-1"));
}

/// Issue #325: a task made from a message links to it by its `Message-ID`, as a `mid:` address
/// in its `URL` (RFC 2392), which reads back as the id; another task's `URL` (a web page) isn't
/// a message, and a link set again replaces the one it had.
#[test]
fn a_task_links_to_its_message() {
    let mut t = Task { uid: "t".into(), title: "Answer Sam".into(), ..Default::default() };
    assert_eq!(t.message_id(), None);
    t.set_message("<CAF=x7 r@mail.example>");
    assert_eq!(t.extra, ["URL:mid:CAF=x7%20r@mail.example"]);
    let back = write_calendar(&[], &[t.clone()], 1_800_000_000);
    assert!(back.contains("URL:mid:CAF=x7%20r@mail.example"), "{back}");
    let read = parse(&back, 0).tasks.remove(0);
    assert_eq!(read.message_id().as_deref(), Some("CAF=x7 r@mail.example"));
    t.set_message("second@mail.example");
    assert_eq!((t.extra.len(), t.message_id().as_deref()), (1, Some("second@mail.example")));
    // Nothing to link: as it was.
    for bad in ["", "<>", &"x".repeat(2000), "a\r\nURL:https://evil.example"] {
        let mut u = t.clone();
        u.set_message(bad);
        assert_eq!(u.extra, t.extra, "{bad:?}");
    }
    let web = parse("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:w\r\nURL:https://tracker.example/1\r\nEND:VTODO\r\nEND:VCALENDAR\r\n", 0);
    assert_eq!(web.tasks[0].message_id(), None);
    let part = parse("BEGIN:VCALENDAR\r\nBEGIN:VTODO\r\nUID:w\r\nURL:MID:abc%40mail.example/part2\r\nEND:VTODO\r\nEND:VCALENDAR\r\n", 0);
    assert_eq!(part.tasks[0].message_id().as_deref(), Some("abc@mail.example"));
}
