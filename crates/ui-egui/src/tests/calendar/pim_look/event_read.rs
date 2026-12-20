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
    click_named(&ctx, &mut a, "Reminder: 1 hour");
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

/// A meeting of the user's own with `guests`, or an appointment without, opened.
fn own_event(test: &str, guests: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(&format!("event-read-{test}"));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    let made =
        a.session.run("event.create", &json!({"summary": "Grading", "start": "2026-10-20T10:00", "end": "2026-10-20T11:00", "attendees": guests}));
    let uid = made.ok().and_then(|r| r["uid"].as_str().map(str::to_string)).expect("made");
    let start = a.session.find_event(&uid).map(|(_, e)| e.event.start).expect("kept");
    a.ui.dialog = Dialog::open_event(&a.session, &uid, start);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

/// #429: the user's own meeting opens to read too, its toolbar's Reply all to its guests and no
/// answer of the user's to change; Edit opens its whole form. An appointment without guests
/// opens to its form, as it did (it's opened to be changed, and the form shows it all).
#[test]
fn ones_own_meeting_opens_to_read_an_appointment_to_its_form() {
    let (mut a, ctx) = own_event("own-meeting", "Zoe Park <zoe@studio.example>");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if f.reading), "opened to read");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let said = named(&ctx, &mut a, size);
    find(&said, "Reply all");
    find(&said, "Zoe Park, Required");
    assert!(!said.iter().any(|n| n.name() == Some("Change response")), "no answer of the user's own");
    click_named(&ctx, &mut a, "Edit");
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading && !f.is_guest()), "its whole form");
    let (mut a, _) = own_event("appointment", "");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading), "an appointment to its form");
    // A colleague's, without guests, in their calendar shared to change: an appointment too.
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("opened") };
    let (uid, at) = (f.uid.clone().expect("its uid"), f.occurrence.expect("its time"));
    for e in a.session.pim_mut("sample").events.iter_mut().filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_engine::model::ical::Attendee { email: "zoe@studio.example".into(), ..Default::default() });
    }
    a.ui.dialog = Dialog::open_event(&a.session, &uid, at);
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.reading && !f.is_guest()), "a colleague's appointment to its form");
}

/// #429: the form is shorter: its date and both times on one line (the end's day joining them
/// once it ends on another), and Show as, the reminder and Private on a toolbar over its title,
/// saved with it (they were three rows of fields).
#[test]
fn the_forms_times_are_one_line_and_its_choices_a_toolbar() {
    let (mut a, _) = app("event-form-short");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    a.ui.dialog = Some(Dialog::new_event(&a.session, None));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("the form") };
    let (date, start, end) = (f.date.clone(), f.start.clone(), f.end.clone());
    let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    let at = |w: &str| texts.iter().rev().find(|d| d.text == w).map(|d| d.rect).unwrap_or_else(|| panic!("no {w:?}"));
    let line = at(&date).center().y;
    for w in [start.as_str(), end.as_str(), "When", "All day"] {
        assert!((at(w).center().y - line).abs() < 6.0, "{w} on the date's line");
    }
    assert_eq!(texts.iter().filter(|d| d.text == date).count(), 1, "the end's day not shown: it's the same");
    assert!(!texts.iter().any(|d| d.text == "Ends" || d.text == "Starts"), "one row");
    let said = named(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    let title = at("Add a title");
    for w in ["Show as: Busy", "Reminder: 15 minutes", "Private"] {
        let n = find(&said, w);
        assert_eq!(n.role, Role::Button, "{w}");
        assert!(n.rect.is_some_and(|r| r.bottom() <= title.top()), "{w} over the title");
    }
    // Ending the next day: the end's day joins the line.
    if let Some(Dialog::Event(f)) = a.ui.dialog.as_mut() {
        f.end_date = crate::pim_dialogs::pattern_day(&f.date).map(|d| mailcraft_engine::model::dates::day_string(d + 1)).expect("a day");
    }
    let texts = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 900.0));
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("the form") };
    let next = texts.iter().rev().find(|d| d.text == f.end_date).map(|d| d.rect).expect("the end's day");
    // On the line, or where it goes on under it in a dialog's width.
    assert!(next.center().y > line - 6.0 && next.center().y < line + 46.0, "on the line, or the next: {next:?} {line}");
}

/// #429: the user's own meeting changes at once only what its guests don't hear of (Show as,
/// the reminder): Private, theirs to know, is in its form, where Save tells them (a click here
/// mailed every guest an update).
#[test]
fn ones_own_meetings_view_mails_no_one() {
    let (mut a, ctx) = own_event("own-quiet", "Zoe Park <zoe@studio.example>");
    let uid = match &a.ui.dialog {
        Some(Dialog::Event(f)) => f.uid.clone().expect("its uid"),
        _ => panic!("opened"),
    };
    let version = a.session.find_event(&uid).map(|(_, e)| e.event.sequence).expect("kept");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let said = named(&ctx, &mut a, size);
    assert!(!said.iter().any(|n| n.name() == Some("Private")), "Private in its form alone");
    click_named(&ctx, &mut a, "Show as: Busy");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Free");
    let e = a.session.find_event(&uid).map(|(_, e)| e.event.clone()).expect("kept");
    assert_eq!(mailcraft_engine::model::ical::show_as(&e), mailcraft_engine::model::ical::ShowAs::Free);
    assert_eq!(e.sequence, version, "no new version: no update mailed");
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
    for want in ["Delete", "Show as: Busy", "Private", "Reply", "Forward", "More actions", "Change response", "Close", "Edit"] {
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

/// #429: a meeting the user organizes from another of their addresses (an alias of the account)
/// is theirs as one from its own: its guests to change, Delete asking how they're told, Reply
/// all to the guests and not to that address, and it moves when dragged. The alias counted for
/// the guest rule, not the others: the guests couldn't be changed and Delete told no one.
#[test]
fn a_meeting_organised_from_an_alias_is_the_users_own() {
    let (mut a, ctx) = own_event("alias", "Zoe Park <zoe@studio.example>");
    let alias = "desk@studio.example";
    for acc in a.session.accounts.iter_mut() {
        acc.config.identities.push(mailcraft_engine::model::Identity { email: alias.into(), ..Default::default() });
    }
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("opened") };
    let (uid, at) = (f.uid.clone().expect("its uid"), f.occurrence.expect("its time"));
    for e in a.session.pim.values_mut().flat_map(|p| p.events.iter_mut()).filter(|e| e.event.uid == uid) {
        e.event.organizer = Some(mailcraft_engine::model::ical::Attendee { email: "Desk@Studio.example".into(), ..Default::default() });
        e.event.attendees.push(mailcraft_engine::model::ical::Attendee { email: alias.into(), partstat: "ACCEPTED".into(), ..Default::default() });
    }
    assert!(a.session.why_not_movable(&uid).is_none(), "{:?}", a.session.why_not_movable(&uid));
    a.ui.dialog = Dialog::open_event(&a.session, &uid, at);
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("opened") };
    assert!(f.reading && !f.is_guest() && f.can_invite && f.asks_cancel, "{:?}", (f.reading, f.is_guest(), f.can_invite, f.asks_cancel));
    click_named(&ctx, &mut a, "Reply all");
    let to = a.session.compose.as_ref().map(|c| c.to.clone()).unwrap_or_default();
    assert!(to.contains("zoe@studio.example") && !to.contains(alias), "{to}");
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

/// #429: two of the user's accounts each with a copy of the meeting (both invited): the copy
/// opened from the calendar is that account's, and what's changed from its view or its form is
/// changed in that one alone (whichever account's the map gave first was opened and changed).
#[test]
fn each_accounts_copy_opens_and_changes_alone() {
    let (mut a, ctx) = zoes_meeting("two-copies");
    let desk = a.session.run("account.add", &json!({"email": "desk@studio.example", "password": "pw"})).expect("added")["account"]
        .as_str()
        .unwrap_or_default()
        .to_string();
    let mut copy = a.session.find_event_in(Some("sample"), UID).map(|(_, e)| e.clone()).expect("the sample's meeting");
    copy.event.summary = "Storyboard review (desk)".into();
    copy.event.attendees.push(mailcraft_engine::model::ical::Attendee {
        email: "desk@studio.example".into(),
        partstat: "ACCEPTED".into(),
        ..Default::default()
    });
    copy.calendar = a.session.pim.get(&desk).and_then(|p| p.default_calendar()).map(|c| c.id.clone()).unwrap_or_default();
    a.session.pim_mut(&desk).events.push(copy);
    let start = a.session.find_event(UID).map(|(_, e)| e.event.start).expect("there");
    let summary = |a: &MailApp, who: &str| a.session.find_event_in(Some(who), UID).map(|(_, e)| e.event.summary.clone()).unwrap_or_default();
    let private = |a: &MailApp, who: &str| {
        a.session.find_event_in(Some(who), UID).map(|(_, e)| mailcraft_engine::model::ical::privacy(&e.event))
            == Some(mailcraft_engine::model::ical::Privacy::Private)
    };
    for who in [desk.as_str(), "sample"] {
        a.ui.dialog = Dialog::open_item(&a.session, who, UID, start);
        let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("{who}'s copy opens") };
        assert_eq!((f.account.as_str(), f.summary.clone()), (who, summary(&a, who)), "{who}'s copy");
    }
    // Private from the desk copy's view: that copy alone.
    a.ui.dialog = Dialog::open_item(&a.session, &desk, UID, start);
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Private");
    frame(&ctx, &mut a, vec![]);
    assert!(private(&a, &desk) && !private(&a, "sample"), "the desk copy's alone");
    // Saved from the sample copy's form: that copy alone.
    a.ui.dialog = Dialog::open_item(&a.session, "sample", UID, start);
    let Some(Dialog::Event(f)) = &mut a.ui.dialog else { panic!("open") };
    f.description = "Mine".into();
    let p = f.save_params();
    assert_eq!(p["account"], json!("sample"));
    a.session.run("event.update", &p).expect("saved");
    let notes = |a: &MailApp, who: &str| a.session.find_event_in(Some(who), UID).map(|(_, e)| e.event.description.clone()).unwrap_or_default();
    assert_eq!(notes(&a, "sample"), "Mine");
    assert_ne!(notes(&a, &desk), "Mine");
}

/// When a meeting is, in its window and over a guest's form, is in the interface's language, as
/// the list and the calendar write a date: it was in English in every one (`Thu Dec 17`).
#[test]
fn when_it_is_is_in_the_interfaces_language() {
    use mailcraft_engine::model::dates;
    let (mut a, _) = zoes_meeting("when");
    let opened = a.ui.dialog.clone();
    let (start, end) = a.session.find_event(UID).map(|(_, e)| (e.event.start, e.event.end)).expect("the sample's meeting");
    let day = a.session.clock.local_day(start);
    let english = dates::day_short(day, &a.session.clock);
    for code in ["sv", "de", "ja", "en"] {
        a.ui.language = code.into();
        let lang = crate::i18n::Lang::all().find(|l| l.code() == code).expect(code);
        crate::i18n::set_current(lang);
        let short = |d: i64| crate::i18n::date(&dates::day_short(d, &a.session.clock));
        let (today, tomorrow) = (short(day), short(day + 1));
        assert!(code == "en" || today != english, "{code}: {today}");
        let hm = |t: i64| crate::calendar::hm(t, &a.session);
        let (from, to, all_day) = (hm(start), hm(end), crate::i18n::t("All day").to_string());
        // To read, then its form; then one that ends the next day, and one that takes both days.
        for editing in [false, true] {
            for (over, whole, said) in [
                (false, false, format!("{today} {from} – {to}")),
                (true, false, format!("{today} {from} – {tomorrow} {to}")),
                (true, true, format!("{today} – {tomorrow} · {all_day}")),
            ] {
                a.ui.dialog = opened.clone();
                let Some(Dialog::Event(f)) = &mut a.ui.dialog else { panic!("its window") };
                (f.reading, f.all_day) = (!editing, whole);
                if over {
                    f.end_date = dates::day_string(day + 1);
                }
                let shown = in_its_window(&mut a, egui::vec2(900.0, 900.0));
                let names: Vec<_> = shown.iter().filter_map(Named::name).collect();
                assert!(names.contains(&said.as_str()), "{code}, editing {editing}: no {said:?} in {names:?}");
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// #516: a meeting with long notes and many guests: each scrolls on its own, the toolbar, the
/// title and the rest of the details staying (they all scrolled as one page: at the notes' end the
/// guests were gone); in a narrow window, the guests under the notes, with them.
#[test]
fn the_notes_and_the_guests_scroll_on_their_own() {
    let (mut a, _) = zoes_meeting("scrolls");
    let Some(mut d) = a.ui.dialog.take() else { panic!("its window") };
    if let Dialog::Event(f) = &mut d {
        f.description = (0..80).map(|n| format!("Agenda line {n:02}")).collect::<Vec<_>>().join("\n");
        let one = f.attendees.first().cloned().expect("a guest");
        f.attendees.extend((0..40).map(|n| crate::pim_dialogs::Guest {
            name: format!("Guest {n:02}"),
            email: format!("g{n}@studio.example"),
            ..one.clone()
        }));
    }
    for (width, beside) in [(900.0, true), (620.0, false)] {
        let size = egui::vec2(width, 600.0);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut draw = |events: Vec<egui::Event>| {
            let input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
            let mut full = ctx.run_ui(input, |ui| {
                let t = a.ui.tokens;
                let mut acts = Vec::new();
                egui::CentralPanel::default()
                    .show(ui, |ui| crate::dialogs::show_in_window(ui, &mut d, &a.session, &mut a.ui.pictures, &t, &mut acts));
            });
            full.textures_delta.clear();
            named_in(&full)
        };
        for _ in 0..5 {
            draw(vec![]);
        }
        let before = draw(vec![]);
        let top = |named: &[Named], what: &str| rect(named, what).top();
        let mut wheel = |at: egui::Pos2| {
            draw(vec![egui::Event::PointerMoved(at)]);
            draw(vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, -120.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: Modifiers::NONE,
            }]);
            for _ in 0..40 {
                draw(vec![]);
            }
            draw(vec![])
        };
        let (title, notes, guest) = ("Storyboard review", "Agenda line 03", "Guest 01");
        let over_notes = wheel(rect(&before, notes).center());
        assert!(top(&over_notes, notes) < top(&before, notes) - 50.0, "{width}: the notes scrolled");
        for stays in [title, "Delete", "Change response", "Close"] {
            assert_eq!(top(&over_notes, stays), top(&before, stays), "{width}: {stays} stays");
        }
        if !beside {
            assert!(top(&over_notes, guest) < top(&before, guest) - 50.0, "{width}: the guests under them, with them");
            continue;
        }
        assert_eq!(top(&over_notes, guest), top(&before, guest), "the guests stay");
        let over_guests = wheel(rect(&before, guest).center());
        assert!(top(&over_guests, guest) < top(&before, guest) - 50.0, "the guests scrolled");
        assert_eq!(top(&over_guests, notes), top(&over_notes, notes), "the notes where they were");
        assert_eq!(top(&over_guests, title), top(&before, title));
    }
}

/// #517: Edit is the first button of a meeting's toolbar, as Outlook's (it was at the window's far
/// corner), with Close alone at the foot.
#[test]
fn edit_is_first_on_the_toolbar() {
    let (mut a, _) = own_event("edit-first", "Zoe Park <zoe@studio.example>");
    let said = in_its_window(&mut a, egui::vec2(900.0, 700.0));
    let at = |w: &str| rect(&said, w);
    assert!(at("Edit").right() <= at("Delete").left(), "{:?} {:?}", at("Edit"), at("Delete"));
    assert!((at("Edit").center().y - at("Delete").center().y).abs() < 1.0, "on its line");
    assert!(at("Close").top() > 600.0);
    assert_eq!(said.iter().filter(|n| n.name() == Some("Edit")).count(), 1, "once");
}

/// #518: the user's own meeting can be forwarded from its toolbar too; an appointment, with no
/// one's invitation to pass on, isn't (it opens to its form).
#[test]
fn ones_own_meeting_has_forward() {
    let (mut a, ctx) = own_event("own-forward", "Zoe Park <zoe@studio.example>");
    click_named(&ctx, &mut a, "Forward");
    let Some(Dialog::PassMeeting(f)) = &mut a.ui.dialog else { panic!("who to: {:?}", a.ui.dialog) };
    assert_eq!((f.passing, f.summary.as_str()), (crate::pim_dialogs::Passing::Forward, "Grading"));
    let (a, _) = own_event("own-appointment", "");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.can_forward));
}

/// #519: a meeting answered already offers Propose new time under Change response (its invitation,
/// the one place that did, is moved away as it's answered), but where its organizer takes none or
/// it's the user's own; of a series, for the occurrence it was opened at.
#[test]
fn a_new_time_is_proposed_from_the_calendar() {
    let (mut a, ctx) = zoes_meeting("propose");
    click_named(&ctx, &mut a, "Change response");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    click_named(&ctx, &mut a, "Propose new time");
    let start = a.session.find_event(UID).map(|(_, e)| e.event.start).expect("there");
    let Some(Dialog::Propose(f)) = &mut a.ui.dialog else { panic!("the form: {:?}", a.ui.dialog) };
    assert_eq!((f.uid.as_str(), f.account.as_deref(), f.occurrence), (UID, Some("sample"), None));
    f.start = "07:15".into();
    f.end = "08:15".into();
    click_named(&ctx, &mut a, "Send proposal");
    let sent = a.session.store.as_ref().and_then(|s| s.load_folder("sample", "Sent").ok()).expect("Sent");
    assert!(sent.messages.iter().any(|m| m.subject == "New time proposed: Storyboard review"), "{:?}", a.ui.dialog);

    for e in a.session.pim.values_mut().flat_map(|p| p.events.iter_mut()).filter(|e| e.event.uid == UID) {
        e.event.rrule = Some("FREQ=WEEKLY;COUNT=4".into());
    }
    let at = start + 7 * 86_400;
    let opened = |a: &MailApp| match Dialog::open_event(&a.session, UID, at) {
        Some(Dialog::Event(f)) => f,
        d => panic!("opened: {d:?}"),
    };
    let form = crate::pim_dialogs::ProposeForm::from_event(&a.session, &opened(&a)).expect("a form");
    let day = mailcraft_engine::model::dates::day_string(a.session.clock.local_day(at));
    assert_eq!((form.occurrence, form.date), (Some(at), day), "that occurrence's");
    for e in a.session.pim.values_mut().flat_map(|p| p.events.iter_mut()).filter(|e| e.event.uid == UID) {
        e.event.extra.push("X-MICROSOFT-DISALLOW-COUNTER:TRUE".into());
    }
    assert!(!opened(&a).can_propose, "its organizer takes none");
    let (a, _) = own_event("own-propose", "Zoe Park <zoe@studio.example>");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if !f.can_propose), "the user's own is moved, not proposed for");
}
