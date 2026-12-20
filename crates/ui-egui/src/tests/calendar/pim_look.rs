//! People, Tasks, Notes and the event, task and contact forms as they read (audit C12 to C20):
//! rows with room, one place for a filter, a note picked before it's written on, grouped fields,
//! categories from a drop-down, the event form's details where they belong.

use egui::accesskit::Role;

use super::*;

mod assistant_page;
mod event_read;
mod event_window;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 900.0);

fn settled(name: &str, module: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": module}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

/// C12: a person's row in the side list has room for two lines (it was 40 points).
#[test]
fn peoples_rows_have_room() {
    let (mut a, ctx) = settled("people-rows", "people");
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let y = |name: &str| texts.iter().find(|d| d.text == name).map(|d| d.rect.top()).unwrap_or_else(|| panic!("{name}"));
    assert!(y("Jun Watanabe") - y("Ana Lima") >= 52.0 + 20.0, "a row and a letter's heading apart");
}

/// Issue #324: a person's details show what the contact form has: the department with the job
/// title and company, web pages as links with their kind, the IM address, the anniversary, the
/// nickname and profession, each lined up with the rows above and saying what it is.
#[test]
fn a_persons_details_show_the_contact_forms_fields() {
    let (mut a, ctx) = settled("people-details", "people");
    let uid = "zoe@sample.mailcraft";
    let more = json!({"uid": uid, "department": "Story", "nickname": "Zo", "profession": "Producer", "anniversary": "2010-06-05",
        "webPages": [{"value": "https://zoe.example", "kind": "home"}], "ims": ["xmpp:zoe@chat.example"]});
    a.session.run("contact.update", &more).unwrap();
    a.ui.person = Some(uid.into());
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_text(&ctx, &mut a, SIZE);
    // The one in the details (the side list names the address too), the rightmost.
    let at = |s: &str| {
        texts.iter().filter(|d| d.text == s).map(|d| d.rect).max_by(|x, y| x.left().total_cmp(&y.left())).unwrap_or_else(|| panic!("{s} isn't drawn"))
    };
    at("Director · Story · Studio Lantern");
    for (value, what) in [("https://zoe.example", "Home"), ("xmpp:zoe@chat.example", "IM address"), ("Zo", "Nickname"), ("Producer", "Profession")] {
        let v = at(value);
        // What it is, on its line after it (the ribbon has a Home too).
        let said = texts.iter().any(|d| d.text == what && (d.rect.center().y - v.center().y).abs() < 4.0 && d.rect.left() > v.right());
        assert!(said, "{what} after {value}");
        assert!((v.left() - at("zoe@studio.example").left()).abs() < 1.0, "{value} lined up with the address");
    }
}

/// C13: hiding what's done has one place, the side pane's Active tasks (a row across it); the
/// ribbon's Hide completed is gone; a priority is drawn, not a "!".
#[test]
fn tasks_have_one_filter() {
    let (mut a, ctx) = settled("tasks-filter", "tasks");
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(!texts.iter().any(|t| t == "Hide completed" || t == "!"), "{texts:?}");
    let rows = named(&ctx, &mut a, SIZE);
    let active = rows.iter().find(|n| n.label.as_deref() == Some("Active tasks")).and_then(|n| n.rect).expect("Active tasks");
    assert!(active.width() > 150.0, "across the side pane: {active:?}");
    click_named(&ctx, &mut a, "Active tasks");
    assert!(a.session.prefs.tasks_hide_done);
}

/// C14: a click picks a note (Delete and Color take it), a double click writes on it; the side
/// pane is the strip alone.
#[test]
fn a_note_is_picked_then_written_on() {
    let (mut a, ctx) = settled("notes-pick", "notes");
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let note = texts.iter().find(|d| d.text.starts_with("Festival poster")).map(|d| d.rect.center()).expect("a note");
    let off =
        |ctx: &egui::Context, a: &mut MailApp| named(ctx, a, SIZE).iter().find(|n| n.label.as_deref() == Some("Delete")).is_none_or(|n| n.disabled);
    assert!(off(&ctx, &mut a), "nothing picked");
    click(&ctx, &mut a, note);
    assert!(a.ui.note_picked.is_some() && a.ui.note_edit.is_none(), "picked, not written on");
    assert!(!off(&ctx, &mut a), "Delete takes it");
    click(&ctx, &mut a, note);
    assert!(a.ui.note_edit.is_some(), "a double click writes on it");
    assert!(!named(&ctx, &mut a, SIZE).iter().any(|n| n.label.as_deref() == Some("Show the folder pane")), "no pane to open");
}

/// C15 and C16: the contact form shows one email and "+ Add email" for another; a task's
/// categories are picked from Categorize, not a row of pills.
#[test]
fn forms_ask_for_what_they_need() {
    let (mut a, ctx) = settled("forms-ask", "people");
    a.ui.dialog = Some(Dialog::new_contact());
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|t| t == "Email") && !texts.iter().any(|t| t == "Email 2"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Name and work"), "in groups");
    // Scrolled down to it, under the picture and the name's rows.
    let (over, wheel) = (egui::pos2(640.0, 450.0), egui::vec2(0.0, -20.0));
    for _ in 0..10 {
        let e = Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: wheel,
            modifiers: Modifiers::NONE,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        };
        frame(&ctx, &mut a, vec![Event::PointerMoved(over), e]);
    }
    for _ in 0..20 {
        frame(&ctx, &mut a, vec![Event::PointerMoved(over)]);
    }
    click_named(&ctx, &mut a, "+ Add email");
    frame(&ctx, &mut a, vec![]);
    assert!(drawn_strings(&ctx, &mut a, SIZE).iter().any(|t| t == "Email 2"), "another, asked for");
    a.run("view.module", json!({"name": "tasks"}));
    a.ui.dialog = Some(Dialog::new_task(&a.session, None));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|t| t == "Categorize") && !texts.iter().any(|t| t == "● Important"), "{texts:?}");
}

/// C20: All day sits on the When row (with the date and both times, #429), Private is a toggle
/// on the form's toolbar.
#[test]
fn the_event_forms_details_are_where_they_belong() {
    let (mut a, ctx) = settled("event-details", "calendar");
    a.ui.dialog = Some(Dialog::new_event(&a.session, None));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let y = |w: &str| texts.iter().find(|d| d.text == w).map(|d| d.rect.center().y).unwrap_or_else(|| panic!("{w}"));
    // (The day view behind it has an "All day" of its own.)
    let when = y("When");
    assert!(texts.iter().any(|d| d.text == "All day" && (d.rect.center().y - when).abs() < 6.0), "on the When row");
    let private = named(&ctx, &mut a, SIZE).into_iter().find(|n| n.label.as_deref() == Some("Private"));
    assert!(private.is_some_and(|n| n.role == Role::Button && !n.selected), "a toggle, off");
}

/// In Arabic and Hebrew the event form's rows run from the right, as the dialog does: When at
/// the right, its date left of it, the times left of that and All day after them; the toolbar's
/// Reminder left of Show as. They ran from the left, as in English.
#[test]
fn the_event_forms_rows_run_from_the_right_in_hebrew() {
    for (lang, rtl) in [("en", false), ("he", true), ("ar", true)] {
        let (mut a, ctx) = settled(&format!("event-rtl-{lang}"), "calendar");
        a.ui.language = lang.into();
        let d = Dialog::new_event(&a.session, None);
        let Dialog::Event(f) = &d else { panic!("an event's form") };
        let (date, time, end) = (f.date.clone(), f.start.clone(), f.end.clone());
        a.ui.dialog = Some(d);
        for _ in 0..4 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_text(&ctx, &mut a, SIZE);
        // The form's own: the last drawn (the calendar behind it has an All day too), where its
        // letters are (a right-to-left galley's rect starts at its right).
        let at = |w: &str| {
            texts
                .iter()
                .rev()
                .find(|d| d.text == w)
                .map(|d| d.ink)
                .unwrap_or_else(|| panic!("{lang}: no {w:?} in {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>()))
        };
        let row = [at(tl!("When")), at(&date), at(&time), at(&end)];
        for pair in row.windows(2) {
            let after = if rtl { pair[1].max.x < pair[0].min.x } else { pair[1].min.x > pair[0].max.x };
            assert!(after, "{lang}: {:?} after {:?}", pair[1], pair[0]);
        }
        // The label by the form's edge (its icon's room before it), as the title is; All day just
        // after the end's time (it was at the row's far end), or where the row goes on under it
        // when its words don't fit beside them (Arabic's, in a dialog's width).
        let title = at(tl!("New event"));
        let (label, date, time, all_day) = (row[0], row[1], row[3], at(tl!("All day")));
        let inset = if rtl { title.max.x - label.max.x } else { label.min.x - title.min.x };
        assert!(inset < 40.0, "{lang}: the label {inset} from the edge: {label:?} {title:?}");
        if (all_day.center().y - time.center().y).abs() < 6.0 {
            let gap = if rtl { time.min.x - all_day.max.x } else { all_day.min.x - time.max.x };
            assert!(gap > 0.0 && gap < 90.0, "{lang}: All day {gap} after the time: {all_day:?} {time:?}");
        } else {
            let from = if rtl { (date.max.x - all_day.max.x).abs() } else { (all_day.min.x - date.min.x).abs() };
            assert!(all_day.top() > time.bottom() && from < 40.0, "{lang}: All day under the date: {all_day:?} {date:?}");
        }
        let (show_as, reminder) = (at(crate::calendar::show_as_label(Default::default())), at(&crate::pim_dialogs::reminder_label(Some(15))));
        assert_eq!(reminder.center().x < show_as.center().x, rtl, "{lang}: the toolbar's Reminder after Show as");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #384: a meeting someone else organized lists its guests by their answers, above its
/// notes: the organizer first (once, though Exchange lists them among the guests too), then
/// those who accepted, said maybe, declined and haven't answered, each group with how many, each
/// guest by name. They were one line of text under the notes.
#[test]
fn a_meetings_guests_are_listed_by_their_answers() {
    let (mut a, ctx) = settled("guest-answers", "calendar");
    let made = a.session.run(
        "event.create",
        &json!({"summary": "Grading", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "description": "Bring the reels.",
            "attendees": "riley@studio.example"}),
    );
    let uid = made.ok().and_then(|r| r["uid"].as_str().map(str::to_string)).expect("made");
    let guest = |name: &str, email: &str, partstat: &str| mailcraft_engine::model::ical::Attendee {
        name: name.into(),
        email: email.into(),
        partstat: partstat.into(),
        ..Default::default()
    };
    for e in a.session.pim.get_mut("sample").expect("its calendar").events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(guest("Ann Lowe", "ann@x.example", ""));
        e.event.attendees = vec![
            guest("Ann Lowe", "ann@x.example", "ACCEPTED"),
            guest("Zoe Park", "zoe@studio.example", "ACCEPTED"),
            guest("Riley Moreno", "riley@studio.example", "ACCEPTED"),
            guest("Kim Bo", "kim@x.example", "TENTATIVE"),
            guest("", "ops@x.example", "NEEDS-ACTION"),
        ];
    }
    let start = a.session.find_event(&uid).map(|(_, e)| e.event.start).expect("kept");
    a.ui.dialog = Dialog::open_event(&a.session, &uid, start);
    // Its form, past the view it opens to (issue #429).
    if let Some(Dialog::Event(f)) = a.ui.dialog.as_mut() {
        f.reading = false;
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_text(&ctx, &mut a, SIZE);
    let y = |w: &str| texts.iter().find(|d| d.text == w).map(|d| d.rect.center().y).unwrap_or_else(|| panic!("no {w:?}"));
    assert!((y("Organizer") - y("Guests")).abs() < 12.0, "on the Guests row");
    let heads = ["Organizer", "Ann Lowe", "Accepted: 2", "Zoe Park", "Tentative: 1", "Kim Bo", "No answer yet: 1", "ops@x.example"];
    for pair in heads.windows(2) {
        assert!(y(pair[1]) >= y(pair[0]) - 2.0, "{} under {}", pair[1], pair[0]);
    }
    // A group a line, after its heading.
    let x = |w: &str| texts.iter().find(|d| d.text == w).map(|d| d.rect).unwrap_or_else(|| panic!("no {w:?}"));
    let (head, zoe, riley, kim) = (x("Accepted: 2"), x("Zoe Park"), x("Riley Moreno"), x("Kim Bo"));
    assert!((zoe.center().y - head.center().y).abs() < 4.0 && zoe.left() > head.right(), "{zoe:?} after {head:?}");
    assert!((riley.center().y - zoe.center().y).abs() < 4.0 && kim.top() > zoe.bottom(), "the next group on a line of its own");
    assert_eq!(texts.iter().filter(|d| d.text == "Ann Lowe").count(), 1, "the organizer once");
    // Their initials where there's no photo; one with no name, their address's first letter (it
    // was taken for a name: OE).
    assert!(["AL", "KB", "O"].iter().all(|i| texts.iter().any(|d| d.text == *i)) && !texts.iter().any(|d| d.text == "OE"));
    assert!(!texts.iter().any(|d| d.text.starts_with("Declined")), "no group for no one");
    assert!(y("No answer yet: 1") < y("Bring the reels."), "above the notes");
    assert!(!texts.iter().any(|d| d.text.starts_with("Attendees:") || d.text.starts_with("Organizer:")), "not a line of text any more");
    let said = named(&ctx, &mut a, SIZE);
    assert!(said.iter().any(|n| n.name() == Some("Kim Bo") && n.role == Role::Label), "each guest said to a screen reader");
}

/// Issue #387: the modules' buttons are where they are in every module, Notes too: a row at the
/// foot of the folder pane (in Notes they were a strip down the window's left, the minimized
/// pane's), and down the strip in every module once the pane is minimized.
#[test]
fn the_module_buttons_stay_put_in_notes() {
    let (mut a, ctx) = settled("notes-module-buttons", "tasks");
    let calendar = |ctx: &egui::Context, a: &mut MailApp| {
        let all = named(ctx, a, SIZE);
        let found = all.iter().filter(|n| n.role == Role::Button && n.label.as_deref() == Some("Calendar")).find_map(|n| n.rect);
        found.unwrap_or_else(|| panic!("the Calendar module's button"))
    };
    let tasks = calendar(&ctx, &mut a);
    a.run("view.module", json!({"name": "notes"}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let notes = calendar(&ctx, &mut a);
    assert!((notes.center() - tasks.center()).length() < 1.0, "Notes {notes:?}, Tasks {tasks:?}");
    // The pane minimized: the strip, in Notes as in Tasks.
    a.run("view.folderPane", json!({"minimized": true}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let notes = calendar(&ctx, &mut a);
    a.run("view.module", json!({"name": "tasks"}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let tasks = calendar(&ctx, &mut a);
    assert!((notes.center() - tasks.center()).length() < 1.0, "minimized: Notes {notes:?}, Tasks {tasks:?}");
}
