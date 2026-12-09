//! A meeting as it opens, to read (#429): its essentials, the guests in a column, a toolbar for
//! the rest, and Edit (or a double-click) for the form.

use super::event_window::in_its_window;
use super::*;

const UID: &str = "review@sample.mailcraft";

/// The sample's meeting Zoe Park organised, Riley (the user) among its guests, opened.
fn zoes_meeting(test: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(&format!("event-read-{test}"));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    a.run("view.module", json!({"name": "calendar"}));
    let start = a.session.find_event(UID).map(|(_, e)| e.event.start).expect("the sample's meeting");
    a.ui.dialog = Dialog::open_event(&a.session, UID, start);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

fn find<'a>(named: &'a [Named], name: &str) -> &'a Named {
    named
        .iter()
        .find(|n| n.name().is_some_and(|x| x.starts_with(name)) && n.rect.is_some())
        .unwrap_or_else(|| panic!("no {name:?} in {:?}", named.iter().filter_map(Named::name).collect::<Vec<_>>()))
}

fn rect(named: &[Named], name: &str) -> egui::Rect {
    find(named, name).rect.unwrap_or(egui::Rect::NOTHING)
}

/// #429: a meeting someone else organised opens to read, as Outlook's does: its title, when it
/// is, the user's answer with Change response, the place and the notes, nothing to type in; the
/// guests in a column at the right (the organizer first, each guest Required or Optional), under
/// the details in a narrow window, at the left from right to left; a toolbar for the rest, and
/// Edit. It opened into its form, every field to change.
#[test]
fn a_meeting_someone_else_organised_opens_to_read() {
    for (lang, rtl) in [("en", false), ("he", true)] {
        let (mut a, _) = zoes_meeting(&format!("opens-{lang}"));
        let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("its window") };
        assert!(f.reading, "opened to read");
        let d = a.ui.dialog.clone();
        a.ui.language = lang.into();
        let language = crate::i18n::Lang::all().find(|l| l.code() == lang).unwrap_or(crate::i18n::Lang::EN);
        crate::i18n::set_current(language);
        let wide = in_its_window(&mut a, egui::vec2(900.0, 900.0));
        a.ui.dialog = d;
        let narrow = in_its_window(&mut a, egui::vec2(620.0, 900.0));
        crate::i18n::set_current(crate::i18n::Lang::EN);
        let typed: Vec<_> = wide.iter().filter(|n| matches!(n.role, Role::TextInput | Role::MultilineTextInput)).filter_map(Named::name).collect();
        assert!(typed.is_empty(), "{lang}: nothing to type in: {typed:?}");
        let said = |w: &str| crate::i18n::tr(language, w).to_string();
        for there in ["Storyboard review", "Screening room", "Revised frames for scenes 4 to 7"] {
            find(&wide, there);
        }
        for there in ["You accepted", "Change response", "Delete", "Reply", "Private", "More actions", "Edit", "Close"] {
            find(&wide, &said(there));
        }
        assert_eq!(find(&wide, &said("Change response")).role, Role::Button);
        // The guests: the organizer, then each by their place.
        let (title, zoe, sam) = (rect(&wide, "Storyboard review"), rect(&wide, "Zoe Park"), rect(&wide, "Sam Okafor"));
        assert_eq!(find(&wide, "Sam Okafor").name(), Some(format!("Sam Okafor, {}", said("Required")).as_str()));
        assert!(zoe.top() < sam.top(), "{lang}: the organizer first");
        if rtl {
            assert!(sam.right() < title.left(), "{lang}: the guests at the left: {sam:?} {title:?}");
        } else {
            assert!(sam.left() > title.right(), "{lang}: the guests at the right: {sam:?} {title:?}");
        }
        // Narrow: under the details, from the same side.
        let (place, sam) = (rect(&narrow, "Screening room"), rect(&narrow, "Sam Okafor"));
        assert!(sam.top() > place.bottom(), "{lang}: under the details: {sam:?} {place:?}");
        let edge = |r: egui::Rect| if rtl { r.right() } else { r.left() };
        assert!(
            (edge(sam) - edge(rect(&narrow, "Storyboard review"))).abs() < 2.0,
            "{lang}: from the details' side: {sam:?} {:?}",
            rect(&narrow, "Storyboard review")
        );
    }
}

/// #429: Edit opens the form; so does a double-click on the details.
#[test]
fn edit_and_a_double_click_open_the_form() {
    let (mut a, ctx) = zoes_meeting("edit");
    click_named(&ctx, &mut a, "Edit");
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading), "the form");
    let (mut a, ctx) = zoes_meeting("double-click");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let at = rect(&named(&ctx, &mut a, size), "Screening room").center();
    click(&ctx, &mut a, at);
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading), "the form");
}

/// #429: what's the user's own changes at once from the toolbar, as a setting does (Private
/// here), and their answer from Change response; the view stays open, saying it.
#[test]
fn the_toolbar_and_the_answer_change_at_once() {
    let (mut a, ctx) = zoes_meeting("at-once");
    click_named(&ctx, &mut a, "Private");
    let stored = || a.session.find_event(UID).map(|(_, e)| e.event.clone()).expect("kept");
    let e = stored();
    assert_eq!(mailcraft_engine::model::ical::privacy(&e), mailcraft_engine::model::ical::Privacy::Private);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if f.reading && f.privacy != mailcraft_engine::model::ical::Privacy::Public));
    click_named(&ctx, &mut a, "Change response");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Tentative");
    let me = "riley@studio.example";
    let answer = a.session.find_event(UID).and_then(|(_, e)| e.event.attendees.iter().find(|g| g.email == me).map(|g| g.partstat.clone()));
    assert_eq!(answer.as_deref(), Some("TENTATIVE"));
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    assert!(has(&texts, "You accepted tentatively"), "{texts:?}");
}

/// #429: Reminder None leaves none (the calendar's others went on firing while it said None);
/// in a calendar the user may only read, their answer is said, not offered to change (the
/// server refuses it there).
#[test]
fn none_is_no_reminder_and_a_colleagues_copy_isnt_answered() {
    let (mut a, _) = app("event-read-none");
    a.session.run("event.update", &json!({"uid": UID, "reminders": [15, 60]})).expect("two reminders");
    let start = a.session.find_event(UID).map(|(_, e)| e.event.start).expect("the sample's meeting");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    a.ui.dialog = Dialog::open_event(&a.session, UID, start);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "1 hour");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "None");
    let e = a.session.find_event(UID).map(|(_, e)| e.event.clone()).expect("kept");
    assert!(mailcraft_engine::model::ical::reminders_minutes(&e).is_empty(), "{:?}", mailcraft_engine::model::ical::reminders_minutes(&e));
    // Its calendar one the user may only read.
    let calendar = a.session.find_event(UID).map(|(_, e)| e.calendar.clone()).expect("kept");
    for c in a.session.pim_mut("sample").calendars.iter_mut().filter(|c| c.id == calendar) {
        c.read_only = true;
    }
    a.ui.dialog = Dialog::open_event(&a.session, UID, start);
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let said = named(&ctx, &mut a, size);
    find(&said, "You accepted");
    assert!(!said.iter().any(|n| matches!(n.name(), Some("Change response" | "Respond"))), "not to answer there");
}

/// #429: the view by keys alone: Tab goes through its toolbar, Change response and its buttons,
/// each named (the double-click's place over the details took a stop of its own, with no name);
/// Enter opens the form, as its main button, Edit; Esc closes it.
#[test]
fn the_view_by_keys() {
    let (mut a, ctx) = zoes_meeting("keys");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let mut stops = Vec::new();
    for _ in 0..12 {
        frame(&ctx, &mut a, vec![key(Key::Tab, Modifiers::NONE)]);
        let out = sized_frame(&ctx, &mut a, size, vec![]);
        let tree = out.platform_output.accesskit_update.as_ref().expect("AccessKit is on");
        let name = tree.nodes.iter().find(|(id, _)| *id == tree.focus).and_then(|(_, n)| n.label().map(str::to_string));
        stops.push(name.unwrap_or_default());
    }
    assert!(stops.iter().all(|s| !s.is_empty()), "each stop named: {stops:?}");
    for want in ["Delete", "Busy", "Private", "Reply", "Forward", "More actions", "Change response", "Close", "Edit"] {
        assert!(stops.iter().any(|s| s == want), "{want} in {stops:?}");
    }
    let (mut a, ctx) = zoes_meeting("enter");
    frame(&ctx, &mut a, vec![key(Key::Enter, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading), "Enter: the form");
    let (mut a, ctx) = zoes_meeting("esc");
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "Esc: closed");
}

/// #429: the user's answer is this account's: another account of theirs invited too, not
/// answering, doesn't make it "You haven't answered" with Respond. Answered here, the guests'
/// column says the new answer at once (it kept the old one until opened again).
#[test]
fn the_answer_is_this_accounts() {
    let (mut a, ctx) = zoes_meeting("this-account");
    a.session.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).expect("added");
    for e in a.session.pim.values_mut().flat_map(|p| p.events.iter_mut()).filter(|e| e.event.uid == UID) {
        e.event.attendees.push(mailcraft_engine::model::ical::Attendee {
            email: "desk@studio.example".into(),
            partstat: "NEEDS-ACTION".into(),
            ..Default::default()
        });
    }
    let start = a.session.find_event(UID).map(|(_, e)| e.event.start).expect("the sample's meeting");
    a.ui.dialog = Dialog::open_event(&a.session, UID, start);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let said = named(&ctx, &mut a, size);
    find(&said, "You accepted");
    find(&said, "Change response");
    assert!(!said.iter().any(|n| n.name() == Some("Respond")), "answered here");
    click_named(&ctx, &mut a, "Change response");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Decline");
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("still open") };
    let me = f.attendees.iter().find(|g| g.email == "riley@studio.example").map(|g| g.answer.clone());
    assert_eq!(me.as_deref(), Some("DECLINED"), "the column's");
}
