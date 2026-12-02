//! Printing from Calendar, People and Tasks (issue #329): an event with its guests, a contact,
//! a task, people and tasks as lists, and the calendar's days as a list or as the views show
//! them, each a PDF in the window's words.

use mailcraft_print as print;

use super::*;

/// Every word a block's text holds, a line of runs to a string.
fn texts(blocks: &[print::Block]) -> Vec<String> {
    let mut out = Vec::new();
    for b in blocks {
        match b {
            print::Block::Text(lines) => out.extend(lines.iter().map(|l| l.iter().map(|r| r.text.as_str()).collect::<String>())),
            print::Block::Table(t) => {
                for c in t.rows.iter().flatten() {
                    out.extend(texts(&c.blocks));
                }
            }
            print::Block::Hours(h) => {
                for d in &h.days {
                    out.push(d.heading.clone());
                    out.extend(d.all_day.iter().cloned());
                    out.extend(d.events.iter().flat_map(|e| [e.title.clone(), e.detail.clone()]));
                }
            }
        }
    }
    out
}

/// The rows of the document's one table, each its cells' words.
fn rows(doc: &print::Doc) -> Vec<Vec<String>> {
    let Some(print::Block::Table(t)) = doc.blocks.first() else { panic!("no table: {doc:?}") };
    t.rows.iter().map(|r| r.iter().map(|c| texts(&c.blocks).join(" / ")).collect()).collect()
}

fn header<'a>(doc: &'a print::Doc, name: &str) -> Option<&'a str> {
    doc.header.iter().find(|(k, _)| k == name).map(|(_, v)| v.as_str())
}

fn sample_uid(name: &str) -> String {
    format!("{name}@sample.mailcraft")
}

/// A word in the window's language, as a test sees it: marked, and refused when it isn't one of
/// the words the window is asked for.
fn marked(english: &str) -> String {
    assert!(crate::PRINT_WORDS.contains(&english), "`{english}` isn't in PRINT_WORDS: the window wouldn't translate it");
    format!("«{english}»")
}

#[test]
fn an_event_prints_with_its_guests_and_their_answers() {
    let s = sample_session("print-event");
    let doc = s.event_doc(&json!({"uid": sample_uid("review")})).unwrap();
    assert_eq!(doc.title, "Storyboard review");
    assert!(header(&doc, "Starts").is_some_and(|v| v.contains("14:00")) && header(&doc, "Ends").is_some_and(|v| v.contains("15:30")), "{doc:?}");
    assert_eq!(header(&doc, "Location"), Some("Screening room"));
    assert_eq!(header(&doc, "Organizer"), Some("Zoe Park <zoe@studio.example>"));
    let guests = header(&doc, "Attendees").unwrap();
    assert!(guests.lines().any(|l| l.starts_with("Sam Okafor <sam@studio.example> · Accepted")), "{guests}");
    assert_eq!(guests.lines().count(), 2);
    assert_eq!(header(&doc, "Calendar"), Some("Calendar"));
    assert!(doc.body.contains("Revised frames"));
    assert!(header(&doc, "Repeats").is_none(), "nothing said where there's nothing to say");
    // One waiting for the user's answer says so.
    let mix = s.event_doc(&json!({"uid": sample_uid("mix")})).unwrap();
    assert!(header(&mix, "Attendees").is_some_and(|g| g.ends_with("· No answer yet")));
    // An occurrence of a repeating one: its own day, and how it repeats.
    let (_, standup) = s.find_event(&sample_uid("standup")).unwrap();
    let next = standup.event.start + 7 * 86_400;
    let one = s.event_doc(&json!({"uid": sample_uid("standup"), "occurrence": next})).unwrap();
    assert_eq!(header(&one, "Repeats"), Some("Every week"));
    assert_eq!(header(&one, "Starts"), Some(s.mail_words.time(next, &s.clock).as_str()));
    // All day: its day, not a time.
    let poster = s.event_doc(&json!({"uid": sample_uid("poster")})).unwrap();
    let day = header(&poster, "All day").unwrap();
    assert!(!day.contains(':') && !day.contains('–'), "one day: {day}");
    assert!(s.event_doc(&json!({"uid": "nobody"})).is_err() && s.event_doc(&json!({"uid": sample_uid("review"), "occurrence": 5})).is_err());
    // As its open form has it, not saved (Outlook prints what the form shows).
    let edited = s.event_doc(&json!({"uid": sample_uid("review"), "summary": "Storyboard review, v2", "location": "Room 4"})).unwrap();
    assert_eq!((edited.title.as_str(), header(&edited, "Location")), ("Storyboard review, v2", Some("Room 4")));
    assert_eq!(s.find_event(&sample_uid("review")).map(|(_, e)| e.event.summary.as_str()), Some("Storyboard review"), "nothing saved");
    let new = s.event_doc(&json!({"summary": "Kick-off", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00"})).unwrap();
    assert!(new.title == "Kick-off" && header(&new, "Starts").is_some_and(|v| v.contains("10:00")), "{new:?}");
}

#[test]
fn a_contact_and_people_print() {
    let s = sample_session("print-people");
    let doc = s.contact_doc(&json!({"uid": sample_uid("zoe")})).unwrap();
    assert_eq!(doc.title, "Zoe Park");
    assert_eq!((header(&doc, "Company"), header(&doc, "Job title")), (Some("Studio Lantern"), Some("Director")));
    assert_eq!((header(&doc, "Email"), header(&doc, "Mobile")), (Some("zoe@studio.example"), Some("+1 555 0142")));
    // Everyone, A to Z, under the list's heading; or those asked for, in their order.
    let all = rows(&s.people_doc(&[]));
    assert_eq!(all[0], ["Name", "Company", "Email", "Phone"]);
    assert_eq!(all.len(), s.people("").len() + 1);
    assert_eq!(all[1][0], "Ana Lima");
    let two = rows(&s.people_doc(&[sample_uid("sam"), sample_uid("ana"), "nobody".into()]));
    assert_eq!(two.iter().skip(1).map(|r| r[0].as_str()).collect::<Vec<_>>(), ["Sam Okafor", "Ana Lima"]);
    assert!(s.contact_doc(&json!({"uid": "nobody"})).is_err());
    let edited = s.contact_doc(&json!({"uid": sample_uid("zoe"), "title": "Producer"})).unwrap();
    assert_eq!(header(&edited, "Job title"), Some("Producer"));
    // Every detail the form has (issue #324).
    let more = json!({"uid": sample_uid("zoe"), "nickname": "Zo", "department": "Story", "profession": "Producer",
        "webPages": ["https://zoe.example"], "ims": ["xmpp:zoe@chat.example"], "anniversary": "2010-06-05", "categories": ["Film", "VIP"]});
    let doc = s.contact_doc(&more).unwrap();
    for (word, value) in [
        ("Nickname", "Zo"),
        ("Department", "Story"),
        ("Profession", "Producer"),
        ("Web page", "https://zoe.example"),
        ("IM address", "xmpp:zoe@chat.example"),
        ("Anniversary", "2010-06-05"),
        ("Categories", "Film, VIP"),
    ] {
        assert_eq!(header(&doc, word), Some(value), "{word}");
    }
}

#[test]
fn a_task_and_the_task_list_print() {
    let s = sample_session("print-tasks");
    let doc = s.task_doc(&json!({"uid": sample_uid("task-grade")})).unwrap();
    assert_eq!(doc.title, "Send the grading notes to the client");
    assert_eq!(header(&doc, "Status"), Some("In progress · 50% complete"));
    assert_eq!((header(&doc, "Priority"), header(&doc, "Categories")), (Some("High"), Some("Work")));
    assert!(header(&doc, "Due date").is_some() && doc.body.contains("Reels 2 and 3"));
    assert_eq!(header(&s.task_doc(&json!({"uid": sample_uid("task-backup")})).unwrap(), "Repeats"), Some("Every week"));
    // As the list shows them: the search's, in its order, a done one struck through.
    let list = s.tasks_doc("");
    let shown: Vec<String> = s.tasks("").iter().map(|t| t.task.title.clone()).collect();
    let printed = rows(&list);
    assert_eq!(printed[0], ["Subject", "Due date", "Status", "Priority", "Categories"]);
    assert_eq!(printed.iter().skip(1).map(|r| r[0].clone()).collect::<Vec<_>>(), shown);
    let Some(print::Block::Table(t)) = list.blocks.first() else { panic!() };
    let struck = |title: &str| {
        t.rows
            .iter()
            .flatten()
            .any(|c| matches!(c.blocks.first(), Some(print::Block::Text(l)) if l.iter().flatten().any(|r| r.text == title && r.strike)))
    };
    assert!(struck("Return the camera kit") && !struck("Book the sound stage"));
    assert_eq!(rows(&s.tasks_doc("posters")).len(), 2, "the search's alone");
    assert!(s.task_doc(&json!({"uid": "nobody"})).is_err());
    // As its open form has it, not saved.
    let edited = s.task_doc(&json!({"uid": sample_uid("task-grade"), "title": "Send the notes", "priority": "low"})).unwrap();
    assert_eq!((edited.title.as_str(), header(&edited, "Priority")), ("Send the notes", Some("Low")));
    assert_eq!(s.find_task(&sample_uid("task-grade")).map(|r| r.task.title), Some("Send the grading notes to the client".into()));
}

#[test]
fn the_calendars_days_print_as_a_list_and_as_shown() {
    let mut s = sample_session("print-calendar");
    s.run("calendar.view", &json!({"mode": "week"})).unwrap();
    let (from, to) = s.cal_days();
    let doc = s.calendar_doc(from, to, false);
    assert!(doc.title.contains('–'), "the week's first and last days: {}", doc.title);
    let printed = rows(&doc);
    // A day's heading over its events, each with its times.
    let review = printed.iter().position(|r| r.len() == 2 && r[1].starts_with("Storyboard review")).expect("the review listed");
    assert_eq!(printed[review][0], "14:00 – 15:30");
    assert!(printed[review][1].ends_with("Screening room"));
    assert!(printed[..review].iter().rev().find(|r| r.len() == 1).is_some_and(|h| h[0].contains("Thu")), "under its day");
    // As the week shows them (they were boxes of events, no hours): its seven days side by side
    // with their hours, each event at its time and as long as it lasts, those that overlap side
    // by side, as the window lays them out, the all-day ones apart.
    let shown = s.calendar_doc(from, to, true);
    let Some(print::Block::Hours(week)) = shown.blocks.first() else { panic!("the week with its hours: {shown:?}") };
    assert_eq!(week.days.len(), 7);
    assert!(week.first <= 8 && week.last >= 18 && week.labels.len() == usize::try_from(week.last - week.first).unwrap());
    assert_eq!(week.labels.first().map(String::as_str), Some(format!("{:02}:00", week.first).as_str()));
    let event = |title: &str| week.days.iter().flat_map(|d| &d.events).find(|e| e.title == title).cloned().unwrap();
    let review = event("Storyboard review");
    assert_eq!((review.start, review.end, review.lanes), (14 * 60, 15 * 60 + 30, 1), "{review:?}");
    assert!(review.detail.starts_with("14:00 – 15:30") && review.detail.ends_with("Screening room"));
    // Thursday's render farm (9 to 13) and sound mix (11 to 12) overlap: two lanes.
    let (farm, mix) = (event("Render farm maintenance"), event("Sound mix playback"));
    assert_eq!((farm.lanes, mix.lanes, farm.lane, mix.lane), (2, 2, 0, 1));
    assert!(week.days.iter().any(|d| d.all_day.iter().any(|t| t == "Poster to the print shop")), "all day, in the band");
    assert!(!week.days.iter().flat_map(|d| &d.events).any(|e| e.title == "Poster to the print shop"));
    // A month: the weekdays, then its weeks.
    s.run("calendar.view", &json!({"mode": "month"})).unwrap();
    let (from, to) = s.cal_days();
    let month_doc = s.calendar_doc(from, to, true);
    assert_eq!(month_doc.title, "Oct 2026", "named as the month view names it");
    let month = rows(&month_doc);
    assert_eq!(month.len(), 7);
    assert_eq!(month[0][0], "Mon");
    assert!(month.iter().all(|r| r.len() == 7));
    // An endless span is held to a year; one the wrong way round is refused.
    let doc = s.calendar_doc(0, i64::MAX, false);
    assert!(doc.title.contains("1971"), "{}", doc.title);
    assert!(s.run("calendar.exportPdf", &json!({"from": "2026-11-02", "to": "2026-11-01", "path": "x.pdf"})).is_err());
    assert!(s.run("calendar.exportPdf", &json!({"style": "sideways", "path": "x.pdf"})).is_err());
}

/// Every word of MailCraft's own the PDFs say is one the window is asked for (so it's in every
/// language); written in a language read from the right, the lists' columns run from the right.
#[test]
fn printed_words_are_the_windows() {
    let mut s = sample_session("print-words");
    s.mail_words.print.word = marked;
    s.mail_words.print.rtl = true;
    let event = s.event_doc(&json!({"uid": sample_uid("review")})).unwrap();
    let standup = s.event_doc(&json!({"uid": sample_uid("standup")})).unwrap();
    let mix = s.event_doc(&json!({"uid": sample_uid("mix")})).unwrap();
    let poster = s.event_doc(&json!({"uid": sample_uid("poster")})).unwrap();
    let contact = s.contact_doc(&json!({"uid": sample_uid("zoe")})).unwrap();
    let task = s.task_doc(&json!({"uid": sample_uid("task-grade")})).unwrap();
    let (from, to) = s.cal_days();
    let docs = [
        event,
        standup,
        mix,
        poster,
        contact,
        task,
        s.people_doc(&[]),
        s.tasks_doc(""),
        s.calendar_doc(from - 30, to + 30, false),
        s.calendar_doc(from, to, true),
    ];
    assert!(docs.iter().all(|d| d.rtl));
    assert!(header(&docs[0], "«Starts»").is_some() && header(&docs[0], "«Organizer: »").is_some(), "{:?}", docs[0].header);
    let people = rows(&docs[6]);
    assert_eq!(people[0].last().map(String::as_str), Some("«Name»"), "the first column at the right");
    // The PDF of each, whole.
    let dir = s.store.as_ref().unwrap().root().join("printed");
    std::fs::create_dir_all(&dir).unwrap();
    for (i, d) in docs.iter().enumerate() {
        let bytes = s.pdf_of(d);
        assert!(bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF\n"), "{i}");
    }
    for (id, params) in [
        ("event.exportPdf", json!({"uid": sample_uid("review")})),
        ("contact.exportPdf", json!({"uid": sample_uid("zoe")})),
        ("people.exportPdf", json!({})),
        ("task.exportPdf", json!({"uid": sample_uid("task-grade")})),
        ("tasks.exportPdf", json!({"query": "the"})),
        ("calendar.exportPdf", json!({"from": "2026-10-01", "to": "2026-10-31", "style": "shown"})),
    ] {
        let path = dir.join(format!("{id}.pdf"));
        let mut p = params;
        p["path"] = json!(path.to_string_lossy());
        s.run(id, &p).unwrap();
        assert!(std::fs::read(&path).unwrap().starts_with(b"%PDF-"), "{id}");
    }
}

/// PDFs were A4 whatever the paper: in the US, on Letter, the printer scaled them down. They're
/// laid out on the paper the window says, a message's too.
#[test]
fn pdfs_are_on_the_papers_size() {
    let mut s = sample_session("print-paper");
    let letter = "/MediaBox [0 0 612.00 792.00]";
    let a4 = "/MediaBox [0 0 595.28 841.89]";
    let calendar = |s: &Session| {
        let (from, to) = s.cal_days();
        String::from_utf8_lossy(&s.pdf_of(&s.calendar_doc(from, to, false))).into_owned()
    };
    assert!(calendar(&s).contains(a4), "A4 unless the window says");
    s.print_paper = crate::Paper::LETTER;
    assert!(calendar(&s).contains(letter));
    let k = key_of(&s, "Storyboard review on Thursday");
    s.run("list.open", &k).unwrap();
    assert!(String::from_utf8_lossy(&s.message_pdf().unwrap()).contains(letter), "a message's too");
}
