//! An event's window as a meeting someone else organised reads in it (#426, #427, #428): its
//! buttons apart however long their words, the notes' scroll bar at their box's edge, and Edit
//! notes as tall as the buttons beside it.

use super::*;

/// An occurrence of someone else's weekly meeting, its notes to read (short lines, more of them
/// than the box holds), in `lang`.
fn meeting(test: &str, lang: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(&format!("event-window-{test}-{lang}"));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    frame(&ctx, &mut a, vec![]);
    let mut d = Dialog::new_event(&a.session, None);
    if let Dialog::Event(f) = &mut d {
        f.summary = "Weekly review".into();
        f.uid = Some("weekly-review@x".into());
        f.recurring = true;
        f.occurrence = Some(1_795_000_000);
        f.can_forward = true;
        f.can_delegate = true;
        f.reading_notes = true;
        f.description = (1..=40).map(|i| format!("Point {i}")).collect::<Vec<_>>().join("\n");
    }
    a.ui.dialog = Some(d);
    a.ui.language = lang.into();
    crate::i18n::set_current(crate::i18n::Lang::all().find(|l| l.code() == lang).unwrap_or(crate::i18n::Lang::EN));
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

fn button(named: &[Named], label: &str) -> egui::Rect {
    let label = tl!(label);
    named
        .iter()
        .filter(|n| n.role == egui::accesskit::Role::Button && n.name() == Some(&*label))
        .find_map(|n| n.rect)
        .unwrap_or_else(|| panic!("{label}: {:?}", named.iter().filter_map(|n| n.name()).collect::<Vec<_>>()))
}

/// What a window of its own `size` with the form in it tells a screen reader, as it settles
/// (`items.rs` draws it so).
pub(super) fn in_its_window(a: &mut MailApp, size: egui::Vec2) -> Vec<Named> {
    named_in(&window_of_its_own(a, size, None).0)
}

/// The form drawn in a window of its own `size`, as it settles, `at` clicked once it has; and the
/// form after.
pub(super) fn window_of_its_own(a: &mut MailApp, size: egui::Vec2, at: Option<egui::Pos2>) -> (egui::FullOutput, Dialog) {
    let Some(mut d) = a.ui.dialog.take() else { panic!("no form") };
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut out = None;
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for step in 0..8 {
        let events = match (step, at) {
            (4, Some(p)) => vec![Event::PointerMoved(p)],
            (5, Some(p)) => vec![press(p, true)],
            (6, Some(p)) => vec![press(p, false)],
            _ => vec![],
        };
        let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
        let mut full = ctx.run_ui(input, |ui| {
            let t = a.ui.tokens;
            let mut acts = Vec::new();
            let margin = egui::Margin::same(crate::sizes::GAP_L as i8);
            egui::CentralPanel::default()
                .frame(egui::Frame::new().inner_margin(margin))
                .show(ui, |ui| crate::dialogs::show_in_window(ui, &mut d, &a.session, &mut a.ui.pictures, &t, &mut acts));
        });
        full.textures_delta.clear();
        out = Some(full);
    }
    (out.expect("drawn"), d)
}

/// #426: in Russian a series' buttons were wider than a narrow window: Cancel and Save were drawn
/// over Delete the series. None is over another, all in the window; Delete and Print are on the
/// toolbar over the title, as in the view it opens to, Cancel and Save alone at the foot (#517).
#[test]
fn a_forms_buttons_never_overlap_however_long_their_words() {
    for (lang, width) in [("ru", 620.0), ("ru", 1280.0), ("en", 620.0), ("de", 620.0)] {
        let (mut a, _) = meeting(&format!("buttons-{width}"), lang);
        let named = in_its_window(&mut a, egui::vec2(width, 900.0));
        let labels = ["Delete", "Print", "Cancel", "Save"];
        let rects: Vec<egui::Rect> = labels.iter().map(|l| button(&named, l)).collect();
        crate::i18n::set_current(crate::i18n::Lang::EN);
        assert!(rects[..2].iter().all(|r| r.bottom() < 100.0), "{lang} {width}: at the top: {rects:?}");
        assert!(rects[2..].iter().all(|r| r.top() > 800.0), "{lang} {width}: at the foot: {rects:?}");
        for (i, r) in rects.iter().enumerate() {
            assert!(r.left() >= -0.5 && r.right() <= width + 0.5, "{lang} {width}: {} out of the window: {r:?}", labels[i]);
            for (j, o) in rects.iter().enumerate().skip(i + 1) {
                assert!(!r.shrink(1.0).intersects(o.shrink(1.0)), "{lang} {width}: {} over {}: {r:?} {o:?}", labels[i], labels[j]);
            }
        }
    }
}

/// #428: Edit notes is a button as tall as the answer's under it (it was a small one, half their
/// height).
#[test]
fn edit_notes_is_as_tall_as_the_buttons_beside_it() {
    let (mut a, ctx) = meeting("edit-notes", "en");
    if let Some(Dialog::Event(f)) = &mut a.ui.dialog {
        f.needs_reply = true;
    }
    let named = named(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    let edit = button(&named, "Edit notes");
    let accept = button(&named, "Accept");
    assert!((edit.height() - accept.height()).abs() < 1.0, "{edit:?} {accept:?}");
}

/// #427: the notes' scroll bar is at their box's right edge (shrunk to the longest line, it was
/// drawn a short way into the box, over where text could go).
#[test]
fn the_notes_scroll_bar_is_at_their_boxs_edge() {
    let (mut a, ctx) = meeting("scroll-bar", "en");
    let out = sized_frame(&ctx, &mut a, egui::vec2(1280.0, 900.0), vec![]);
    let texts = texts_in(&out.shapes);
    let first = texts.iter().find(|d| d.text == "Point 1").map(|d| d.rect).expect("the notes drawn");
    let rects: Vec<egui::epaint::RectShape> =
        out.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { Some(r.clone()) } else { None }).collect();
    // The notes' box: the framed rectangle around their first line.
    let boxed = rects
        .iter()
        .filter(|r| r.stroke.width > 0.0 && r.rect.contains(first.center()) && r.rect.height() < 400.0)
        .map(|r| r.rect)
        .min_by(|x, y| x.area().total_cmp(&y.area()))
        .expect("the notes' box");
    // Its scroll bar: a narrow, tall bar inside it.
    let bar = rects
        .iter()
        .map(|r| r.rect)
        .filter(|r| boxed.contains_rect(*r) && r.width() < 16.0 && r.height() > 30.0)
        .max_by(|x, y| x.right().total_cmp(&y.right()))
        .expect("a scroll bar in the box");
    assert!(boxed.right() - bar.right() < 6.0, "the bar at the box's edge: {bar:?} in {boxed:?}");
}

/// The sample's meeting Zoe Park organised, Riley (the user) among its guests, as its form opens.
fn zoes_meeting(test: &str) -> (MailApp, crate::pim_dialogs::EventForm) {
    let (mut a, _) = app(&format!("event-window-{test}"));
    a.session.prefs.animations = false;
    let uid = "review@sample.mailcraft";
    let start = a.session.find_event(uid).map(|(_, e)| e.event.start).expect("the sample's meeting");
    let Some(Dialog::Event(mut f)) = Dialog::open_event(&a.session, uid, start) else { panic!("its form") };
    // Its form, past the view it opens to.
    f.reading = false;
    (a, *f)
}

/// #429: a meeting someone else organised offers in its form only what a guest can change (their
/// answer, reminder, Show as, Private, categories and notes): its title, time, repeat and place
/// are read, not fields (a change there was the guest's own copy, its organizer none the wiser),
/// and saving it sends only the guest's part.
#[test]
fn a_guests_form_changes_only_what_is_theirs() {
    let (mut a, f) = zoes_meeting("guest-form");
    assert!(f.is_guest());
    let p = f.save_params();
    for gone in ["summary", "location", "start", "end", "allDay", "repeat", "attendees", "calendar", "onlineMeeting"] {
        assert!(p.get(gone).is_none(), "{gone} sent: {p}");
    }
    for kept in ["uid", "reminders", "showAs", "privacy", "categories", "description"] {
        assert!(p.get(kept).is_some(), "{kept} not sent: {p}");
    }
    let (summary, notes) = (f.summary.clone(), f.description.clone());
    a.ui.dialog = Some(Dialog::Event(Box::new(f)));
    let named = in_its_window(&mut a, egui::vec2(720.0, 900.0));
    let boxes: Vec<&str> = named
        .iter()
        .filter(|n| matches!(n.role, egui::accesskit::Role::TextInput | egui::accesskit::Role::MultilineTextInput))
        .filter_map(Named::name)
        .collect();
    assert!(boxes.iter().all(|b| [tl!("Notes"), notes.as_str()].contains(b)), "only the notes to type in: {boxes:?}");
    assert!(named.iter().any(|n| n.name() == Some(&*summary) && n.role == egui::accesskit::Role::Label), "the title read");
    for kept in ["Reminder", "Show as", "Private", "You accepted"] {
        let there = named.iter().any(|n| n.name().is_some_and(|x| x.starts_with(tl!(kept))));
        assert!(there, "{kept}: {:?}", named.iter().filter_map(Named::name).collect::<Vec<_>>());
    }
    assert!(named.iter().any(|n| n.name() == Some("Screening room")), "the place read");
}

/// #429: who's a guest is the engine's rule (`Session::guest_in`): a meeting with guests that
/// this account doesn't organize, though another of the user's accounts may; someone else's
/// appointment, with no guests, in a calendar shared to change, is all theirs to change. A
/// guest's form saves with no title (an invitation may have none, and a guest can't type one),
/// keeps its calendar to choose, and says the day of an all-day series it was opened at.
#[test]
fn a_guest_is_who_the_engine_says() {
    let uid = "review@sample.mailcraft";
    let (mut a, _) = app("event-window-guest-rule");
    a.session.pim_mut("sample").calendars.push(mailcraft_engine::model::pim::CalendarInfo {
        id: "work".into(),
        name: "Work".into(),
        ..Default::default()
    });
    // A server's calendars, which an event moves between.
    a.session.pim_mut("sample").caldav_home = Some("/calendars/riley/".into());
    let start = a.session.find_event(uid).map(|(_, e)| e.event.start).expect("the sample's meeting");
    let form = |a: &MailApp| crate::pim_dialogs::EventForm::open(&a.session, None, uid, start).expect("its form");
    // Its title gone: Save still there for the guest's own part; their calendar theirs to pick.
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.summary.clear();
    }
    let mut f = form(&a);
    assert!(f.is_guest());
    f.calendar = f.calendars.iter().position(|c| c.1 == "work").expect("Work");
    assert_eq!(f.save_params()["calendar"], "work", "moved, as the user's own are (#279)");
    f.reading = false;
    a.ui.dialog = Some(Dialog::Event(Box::new(f)));
    let named = in_its_window(&mut a, egui::vec2(720.0, 900.0));
    let save = named.iter().find(|n| n.name() == Some("Save")).expect("Save");
    assert!(!save.disabled, "an untitled invitation saved");
    assert!(named.iter().any(|n| n.name().is_some_and(|x| x.starts_with("Calendar"))), "its calendar to choose");
    // Organized by another of the user's accounts: this one's copy is still a guest's.
    let desk = a.session.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).expect("added");
    assert!(desk["account"].is_string());
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_engine::model::ical::Attendee { email: "desk@studio.example".into(), ..Default::default() });
        // That account invited too, not answering: this account's answer is the one said.
        e.event.attendees.push(mailcraft_engine::model::ical::Attendee {
            email: "desk@studio.example".into(),
            partstat: "NEEDS-ACTION".into(),
            ..Default::default()
        });
    }
    let f = form(&a);
    assert!(f.is_guest() && !f.can_invite && f.my_answer == "ACCEPTED" && !f.needs_reply, "{:?}", (f.can_invite, &f.my_answer, f.needs_reply));
    // No guests, someone else's (a colleague's, in their calendar shared to change): an
    // appointment, all of it to change.
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_engine::model::ical::Attendee { email: "zoe@studio.example".into(), ..Default::default() });
        e.event.attendees.clear();
    }
    assert!(!form(&a).is_guest());
    // An all-day series of Zoe's opened at its second day: that day said, not its first.
    let made = a
        .session
        .run("event.create", &json!({"summary": "Retreat", "start": "2026-10-20", "end": "2026-10-20", "allDay": true, "repeat": "weekly", "attendees": "zoe@studio.example"}))
        .expect("made");
    let all_day = made["uid"].as_str().expect("its uid").to_string();
    let me = a.session.account("sample").map(|x| x.config.email.clone()).expect("the sample");
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == all_day) {
        e.event.organizer = Some(mailcraft_engine::model::ical::Attendee { email: "zoe@studio.example".into(), ..Default::default() });
        e.event.attendees.push(mailcraft_engine::model::ical::Attendee { email: me.clone(), partstat: "ACCEPTED".into(), ..Default::default() });
    }
    let first = a.session.find_event(&all_day).map(|(_, e)| e.event.start).expect("kept");
    let second = first + 7 * 86_400;
    let mut f = crate::pim_dialogs::EventForm::open(&a.session, None, &all_day, second).expect("its form");
    assert!(f.is_guest());
    f.reading = false;
    a.ui.dialog = Some(Dialog::Event(Box::new(f)));
    let named = in_its_window(&mut a, egui::vec2(720.0, 900.0));
    let when = |d: i64| format!("{} · {}", mailcraft_engine::model::dates::day_short(d.div_euclid(86_400), &a.session.clock), tl!("All day"));
    let said: Vec<&str> = named.iter().filter_map(Named::name).collect();
    assert!(said.contains(&when(second).as_str()), "{} in {said:?}", when(second));
}

/// One's own meeting saved with its guests as they were sends none: those a sync brought while
/// the form was open (a guest put in from Outlook) stay, where the form's list took them off
/// again on Exchange (found reviewing #522). Changed, they're sent.
#[test]
fn a_meetings_guests_go_with_it_only_when_changed() {
    let (mut a, _) = app("event-window-guests-sent");
    let p = json!({"summary": "Mix", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "attendees": "Ana <ana@x.example>, bo@x.example"});
    let uid = a.session.run("event.create", &p).unwrap()["uid"].as_str().unwrap().to_string();
    let start = a.session.find_event(&uid).map(|(_, e)| e.event.start).expect("made");
    let mut f = crate::pim_dialogs::EventForm::open(&a.session, None, &uid, start).expect("its form");
    f.summary = "Mix, take two".into();
    let p = f.save_params();
    assert!(p.get("attendees").is_none() && p["summary"] == "Mix, take two", "{p}");
    f.guests = format!("{}, cy@x.example", f.guests.trim().trim_end_matches([',', ';']));
    assert!(f.save_params()["attendees"].as_str().is_some_and(|g| g.contains("cy@x.example")));
}
