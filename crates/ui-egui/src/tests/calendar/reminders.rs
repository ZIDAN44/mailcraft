//! UI tests: the Reminders window over a large calendar: a change shows on the next frame, and
//! what a frame costs; flagged mail reminding in it.

use super::*;

/// Three meetings whose reminders are due at [`NOW`], then `events` past events (no reminder) and
/// `tasks` tasks (none reminding) put in the sample account's calendar directly.
fn big_calendar(a: &mut MailApp, events: usize, tasks: usize) -> Vec<String> {
    let day = mailcraft_engine::model::dates::day_string(NOW.div_euclid(86_400));
    let hm = |s: i64| format!("{day}T{:02}:{:02}", s.div_euclid(3600).rem_euclid(24), s.div_euclid(60).rem_euclid(60));
    let mut due = Vec::new();
    for n in 0..3 {
        let p = json!({"summary": format!("Review {n}"), "start": hm(NOW + 600 + n * 60), "reminder": 15});
        a.run("event.create", p);
        due.push(format!("Review {n}"));
    }
    a.run("event.create", json!({"summary": "Old", "start": hm(NOW - 7200), "reminder": "none"}));
    a.run("task.create", json!({"title": "Chore"}));
    let p = a.session.pim_mut("sample");
    let (Some(event), Some(task)) =
        (p.events.iter().find(|e| e.event.summary == "Old").cloned(), p.tasks.iter().find(|t| t.task.title == "Chore").cloned())
    else {
        panic!("the event and task made");
    };
    for n in 0..events {
        let mut e = event.clone();
        e.event.uid = format!("old-{n}");
        e.event.start -= 3600 * n as i64;
        e.event.end -= 3600 * n as i64;
        p.events.push(e);
    }
    for n in 0..tasks {
        let mut t = task.clone();
        t.task.uid = format!("chore-{n}");
        p.tasks.push(t);
    }
    a.session.pim_revision = a.session.pim_revision.wrapping_add(1);
    due
}

/// An event's reminder due, renamed (its time, status and everything else the same): the window
/// says the new name on the next frame, not at the next 15-second look.
#[test]
fn a_due_reminder_changed_shows_on_the_next_frame() {
    let (mut a, _) = app("reminder-renamed");
    let ctx = egui::Context::default();
    // Looked at once already: what follows is seen by what changed, not by the time.
    frame(&ctx, &mut a, vec![]);
    let due = big_calendar(&mut a, 10, 10);
    frame(&ctx, &mut a, vec![]);
    let names = |a: &MailApp| a.ui.reminders.due.iter().map(|r| r.summary.clone()).collect::<Vec<_>>();
    assert_eq!(names(&a), due);
    let uid = a.ui.reminders.due[1].uid.clone();
    a.run("event.update", json!({"uid": uid, "summary": "Review X"}));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(names(&a), ["Review 0", "Review X", "Review 2"]);
    // Dismissed: gone on the next frame, the others kept.
    let key = a.ui.reminders.due[0].key.clone();
    a.act(crate::Action::Run("reminders.dismiss", json!({ "key": key })));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(names(&a), ["Review X", "Review 2"]);
    // Snoozed: the same.
    let key = a.ui.reminders.due[0].key.clone();
    a.act(crate::Action::Run("reminders.snooze", json!({ "key": key, "minutes": 5 })));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(names(&a), ["Review 2"]);
    // The account removed: its reminders go with it.
    a.run("account.remove", json!({"account": "sample"}));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.reminders.due.is_empty(), "{:?}", names(&a));
}

/// The window's Snooze: 5 minutes until another is picked, and "0 minutes before start" until
/// the event starts.
#[test]
fn snooze_in_the_window_takes_the_choice_picked() {
    let (mut a, _) = app("reminder-snooze");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    big_calendar(&mut a, 0, 0);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.reminders.snooze, Some(crate::reminders::Snooze::Minutes(5)), "offered first");
    let size = egui::vec2(1280.0, 800.0);
    let snooze = |a: &mut MailApp, ctx: &egui::Context| {
        let r = a.ui.reminders.due[0].clone();
        let texts = drawn_text(ctx, a, size);
        let row = texts.iter().find(|d| d.text.starts_with(&format!("{}  ·", r.summary))).map(|d| d.rect.center()).unwrap();
        click(ctx, a, row);
        let button = texts.iter().filter(|d| d.text == "Snooze").map(|d| d.rect.center()).max_by(|x, y| x.y.total_cmp(&y.y)).unwrap();
        click(ctx, a, button);
        frame(ctx, a, vec![]);
        assert!(a.ui.reminders.due.iter().all(|d| d.key != r.key), "{} snoozed", r.summary);
        (a.session.prefs.reminders.get(&r.key).copied(), r.start)
    };
    let (until, _) = snooze(&mut a, &ctx);
    assert_eq!(until, Some(NOW + 5 * 60));
    a.ui.reminders.snooze = Some(crate::reminders::Snooze::AtStart);
    let (until, start) = snooze(&mut a, &ctx);
    assert_eq!(until, Some(start));
}

/// What the reminders cost a frame with 20,000 events and 5,000 tasks, three of them due (the
/// window up), and a fingerprint of what the window draws (the same before and after a change
/// that only makes it faster). Run in release under the machine's lock:
/// `cargo test --release -p mailcraft-ui-egui --lib measure_reminders -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run in release"]
fn measure_reminders() {
    use std::hash::{Hash, Hasher};
    let (mut a, _) = app("measure-reminders");
    let ctx = egui::Context::default();
    big_calendar(&mut a, 20_000, 5_000);
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    // The work a frame does when nothing changed.
    let mut st = a.ui.reminders.clone();
    let t = std::time::Instant::now();
    for _ in 0..1000 {
        let _ = crate::reminders::refresh(&mut st, &a.session, false);
    }
    let each = t.elapsed().as_secs_f64() * 1_000_000.0 / 1000.0;
    let t = std::time::Instant::now();
    for _ in 0..50 {
        frame(&ctx, &mut a, vec![]);
    }
    let whole = t.elapsed().as_secs_f64() * 1000.0 / 50.0;
    let drawn = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for d in &drawn {
        (&d.text, d.rect.min.x.to_bits(), d.rect.min.y.to_bits()).hash(&mut h);
    }
    let texts = drawn.len();
    for r in &a.ui.reminders.due {
        (&r.summary, r.start, r.due).hash(&mut h);
    }
    println!(
        "MEASURE reminders, 20000 events, 5000 tasks: refresh {each:.2} us a frame; whole frame {whole:.2} ms; {} due, drawn {texts} texts, {:016x}",
        a.ui.reminders.due.len(),
        h.finish()
    );
}

/// Gap 9: a flagged message given a reminder by Follow Up › Add reminder… reminds in the window
/// when its time comes; Open Item opens it in a window of its own; Dismiss takes the reminder
/// off, the message still flagged.
#[test]
fn flagged_mail_reminds_in_the_window() {
    let (mut a, _) = app("reminder-flagged");
    let ctx = egui::Context::default();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let key = a.session.list.iter().find(|m| m.subject == "Character turnarounds").map(|m| m.key.clone()).unwrap();
    a.session.selection = vec![key.clone()];
    let f = crate::pim_dialogs::FollowUpForm::for_selection(&a.session, true).unwrap();
    assert!(f.remind && matches!(&f.target, crate::pim_dialogs::follow_up::FollowUpTarget::Selection(keys) if keys.len() == 1), "{f:?}");
    a.ui.dialog = Some(Dialog::FollowUp(Box::new(f)));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let last = |a: &mut MailApp, what: &str| {
        drawn_text(&ctx, a, size).into_iter().rev().find(|d| d.text == what).map(|d| d.rect.center()).unwrap_or_else(|| panic!("no {what:?}"))
    };
    let ok = last(&mut a, "OK");
    click(&ctx, &mut a, ok);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "the form closed");
    let m = a.session.summary(&key).cloned().unwrap();
    assert!(m.flags.flagged, "flagged with it");
    let at = a.session.message_reminder(&m).expect("a reminder set");
    assert!(a.ui.reminders.due.iter().all(|r| r.message.is_none()), "not yet");

    // Its time comes: in the window, once every folder's flagged mail is read (on a thread of its
    // own: 60 frames weren't always enough while the whole suite ran).
    a.services = Box::new(crate::NullServices(at + 60));
    let waited = std::time::Instant::now();
    let listed = |a: &MailApp| a.ui.reminders.due.iter().find(|r| r.message.as_ref() == Some(&key)).cloned();
    while listed(&a).is_none() && waited.elapsed() < std::time::Duration::from_secs(10) {
        frame(&ctx, &mut a, vec![]);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let r = listed(&a).expect("listed");
    let row = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text.starts_with(&format!("{}  ·", r.summary))).map(|d| d.rect.center());
    click(&ctx, &mut a, row.expect("drawn in the window"));
    let open = last(&mut a, "Open item");
    click(&ctx, &mut a, open);
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.windows.iter().any(|w| w.key == key), "opened in a window of its own");
    let dismiss = last(&mut a, "Dismiss");
    click(&ctx, &mut a, dismiss);
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.reminders.due.iter().all(|r| r.message.is_none()), "dismissed");
    let m = a.session.summary(&key).cloned().unwrap();
    assert!(m.flags.flagged && a.session.message_reminder(&m).is_none());
}

/// The ribbon's Follow Up menu offers a day and a reminder of the selection's own (Custom…, Add
/// reminder…), each in the form, its reminder on for the second.
#[test]
fn the_ribbons_follow_up_menu_gives_a_reminder() {
    let (mut a, _) = app("reminder-ribbon");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let size = egui::vec2(1280.0, 800.0);
    frame(&ctx, &mut a, vec![]);
    let key = a.session.list.iter().find(|m| m.subject == "Character turnarounds").map(|m| m.key.clone()).unwrap();
    for (item, remind) in [("Custom…", false), ("Add reminder…", true)] {
        a.session.selection = vec![key.clone()];
        frame(&ctx, &mut a, vec![]);
        click_named(&ctx, &mut a, "Follow up");
        frame(&ctx, &mut a, vec![]);
        let at = drawn_text(&ctx, &mut a, size).into_iter().rev().find(|d| d.text == item).map(|d| d.rect.center());
        click(&ctx, &mut a, at.unwrap_or_else(|| panic!("no {item:?} in the menu")));
        frame(&ctx, &mut a, vec![]);
        assert!(matches!(&a.ui.dialog, Some(Dialog::FollowUp(f)) if f.remind == remind && f.subject == "Character turnarounds"), "{item}: the form");
        a.ui.dialog = None;
    }
}

/// Issue #220: Follow Up › Custom… is as tall as its fields, OK and Cancel under them at its
/// bottom; it was as tall as the screen, the buttons halfway down. The new contact form's buttons
/// too, on a tall window.
#[test]
fn small_forms_are_as_tall_as_their_fields() {
    let (mut a, _) = app("follow-up-height");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    let size = egui::vec2(1280.0, 2000.0);
    let gap = |a: &mut MailApp, dialog: Dialog, last: &str| {
        a.ui.dialog = Some(dialog);
        let mut shown = Vec::new();
        for _ in 0..4 {
            shown = drawn_text(&ctx, a, size);
        }
        let at = |what: &str| shown.iter().find(|d| d.text == what).map(|d| d.rect).unwrap_or_else(|| panic!("no {what:?}"));
        let (field, ok) = (at(last), at("Cancel"));
        a.ui.dialog = None;
        ok.top() - field.bottom()
    };
    let form = crate::pim_dialogs::FollowUpForm::for_selection(&a.session, false).expect("the form");
    let custom = gap(&mut a, Dialog::FollowUp(Box::new(form)), "Remind me");
    assert!(custom < 120.0, "Cancel {custom} below the reminder");
    let contact = gap(&mut a, Dialog::Contact(Box::default()), "Notes");
    assert!(contact < 400.0, "Cancel {contact} below the notes");
}

/// Issue #239: an online meeting's reminder has Join meeting beside Open Item, which opens its
/// link at once; a meeting with no link, a task or flagged mail has none.
#[test]
fn a_meetings_reminder_joins_it() {
    let (mut a, _) = app("reminder-join");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let day = mailcraft_engine::model::dates::day_string(NOW.div_euclid(86_400));
    let at = |s: i64| format!("{day}T{:02}:{:02}", s.div_euclid(3600).rem_euclid(24), s.div_euclid(60).rem_euclid(60));
    let link = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0";
    a.run("event.create", json!({"summary": "Stand-up", "start": at(NOW + 600), "reminder": 15, "location": link}));
    a.run("event.create", json!({"summary": "Lunch", "start": at(NOW + 660), "reminder": 15}));
    let size = egui::vec2(1280.0, 800.0);
    let joins = |a: &mut MailApp, summary: &str| {
        frame(&ctx, a, vec![]);
        let key = a.ui.reminders.due.iter().find(|r| r.summary == summary).map(|r| r.key.clone()).expect("due");
        a.ui.reminders.selected = Some(key);
        let mut shown = Vec::new();
        for _ in 0..3 {
            shown = drawn_text(&ctx, a, size);
        }
        shown.iter().find(|d| d.text == "Join meeting").map(|d| d.rect.center())
    };
    assert!(joins(&mut a, "Lunch").is_none(), "no link, no Join");
    let at = joins(&mut a, "Stand-up").expect("Join meeting");
    a.session.notices.clear();
    click(&ctx, &mut a, at);
    frame(&ctx, &mut a, vec![]);
    // The test's services open nothing: that they were asked to is the notice they give.
    assert!(a.session.notices.iter().any(|n| n.text.contains("The link couldn't be opened")), "{:?}", a.session.notices);
}

/// Issue #239: in German, Dismiss All was drawn over Join meeting (the buttons wider than the
/// window has room for on one line); and one minute off read "In 1 Minuten". Each button stands
/// clear of the others, in every language, and one of each says so in the singular.
#[test]
fn a_reminders_buttons_stand_clear_and_say_one_minute() {
    let (mut a, _) = app("reminder-buttons");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let day = mailcraft_engine::model::dates::day_string(NOW.div_euclid(86_400));
    let at = |s: i64| format!("{day}T{:02}:{:02}", s.div_euclid(3600).rem_euclid(24), s.div_euclid(60).rem_euclid(60));
    let link = "https://teams.microsoft.com/l/meetup-join/19%3ameeting_abc%40thread.v2/0";
    a.run("event.create", json!({"summary": "Stand-up", "start": at(NOW + 90), "reminder": 15, "location": link}));
    let size = egui::vec2(1280.0, 800.0);
    for lang in crate::i18n::Lang::for_picker() {
        crate::i18n::set_current(lang);
        let mut shown = Vec::new();
        for _ in 0..3 {
            shown = drawn_text(&ctx, &mut a, size);
        }
        let rect = |what: &str| shown.iter().find(|d| d.text == crate::i18n::t(what)).map(|d| d.rect);
        let buttons: Vec<egui::Rect> = ["Join meeting", "Dismiss all", "Open item", "Dismiss"].iter().filter_map(|b| rect(b)).collect();
        assert_eq!(buttons.len(), 4, "{}: every button drawn", lang.code());
        for (i, x) in buttons.iter().enumerate() {
            for y in buttons.iter().skip(i + 1) {
                assert!(!x.intersects(*y), "{}: {x:?} over {y:?}", lang.code());
            }
        }
        assert!(shown.iter().any(|d| d.text.contains(crate::i18n::t("In 1 minute"))), "{}: one minute, in the singular", lang.code());
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #224: an event's several reminders (Google's "an hour before and 2 minutes before") each
/// have a list in its form; Add reminder gives one more and its button takes one away, and the
/// form saves them all. A calendar that keeps one an event (Exchange's) isn't offered more.
#[test]
fn an_events_reminders_each_have_a_list_in_its_form() {
    let (mut a, _) = app("several-reminders");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("event.create", json!({"summary": "Standup", "start": "2026-11-23T10:00", "reminders": [60, 2]}));
    let e = a.session.pim_mut("sample").events.iter().find(|e| e.event.summary == "Standup").map(|e| e.event.clone()).expect("made");
    let f = crate::pim_dialogs::EventForm::open(&a.session, None, &e.uid, e.start).expect("its form");
    assert_eq!((f.reminder, f.more_reminders.clone()), (Some(60), vec![2]));
    a.ui.dialog = Some(Dialog::Event(Box::new(f)));
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "1 hour") && has(&texts, "2 minutes"), "{texts:?}");
    // Add reminder, in the toolbar's reminder list (issue #429: it was a link beside the first).
    click_named(&ctx, &mut a, "Reminder: 1 hour");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let form = |a: &MailApp| match &a.ui.dialog {
        Some(Dialog::Event(f)) => (f.reminder, f.more_reminders.clone()),
        other => panic!("{other:?}"),
    };
    let add = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text.ends_with("Add reminder")).map(|d| d.rect.center()).expect("Add reminder");
    click(&ctx, &mut a, add);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(form(&a), (Some(60), vec![2, 15]), "one more, of Outlook's default");
    // The topmost one's button (a screen reader's list of them isn't in the order they're drawn).
    let first = named(&ctx, &mut a, size)
        .iter()
        .filter(|n| n.label.as_deref() == Some("Remove reminder"))
        .filter_map(crate::tests::Named::centre)
        .min_by(|x, y| x.y.total_cmp(&y.y))
        .expect("Remove reminder");
    click(&ctx, &mut a, first);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(form(&a), (Some(60), vec![15]), "the first after the first gone");
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("no form") };
    let p = f.params();
    assert_eq!(p["reminders"], json!([60, 15]));
    a.act(crate::Action::Submit("event.update", p));
    let back = a.session.find_event(&e.uid).map(|(_, e)| mailcraft_engine::model::ical::reminders_minutes(&e.event));
    assert_eq!(back, Some(vec![60, 15]));
    // On a calendar that keeps one an event: none offered past it.
    let Some(Dialog::Event(f)) = &mut a.ui.dialog else { return };
    f.one_reminder = vec!["sample".into()];
    click_named(&ctx, &mut a, "Reminder: 1 hour");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    assert!(has(&texts, "2 hours") && !has(&texts, "Add reminder"), "the list open, without it: {texts:?}");
}

/// Issue #299: the Reminders window is a window of its own over other apps' windows, as Outlook's
/// can be, shown without taking the keyboard from the app being worked in (drawn in MailCraft's
/// window, it was behind that app). File › Options › Calendar turns it off.
#[test]
fn the_reminders_window_comes_up_over_other_apps() {
    let w = crate::reminders::own_window("1 reminder", 2.0);
    assert_eq!(w.window_level, Some(egui::WindowLevel::AlwaysOnTop));
    assert_eq!(w.active, Some(false), "the keyboard stays where it was");
    assert_eq!(w.title.as_deref(), Some("1 reminder"));
    assert_eq!(w.inner_size, Some(egui::vec2(crate::sizes::DIALOG_M / 2.0, 75.0)), "the same size on the screen at any text size");
    // Its height is its reminders' (issue #299): nothing to resize or maximize.
    assert_eq!((w.resizable, w.maximize_button), (Some(false), Some(false)));

    let tall = egui::vec2(1280.0, 8000.0);
    let _tall = crate::tests::windows::layout::Dressed::new(tall, "");
    let (mut a, _) = app("reminders-on-top");
    assert!(a.session.prefs.reminders_on_top, "on unless turned off");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.ui.backstage = Some(crate::backstage::Backstage::new(crate::backstage::Page::Options));
    options_part(&mut a, crate::backstage::Section::Calendar);
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let nodes = named(&ctx, &mut a, tall);
    let label = "Reminders over other apps' windows";
    let switch = nodes.iter().find(|n| n.label.as_deref() == Some(label) && n.role == egui::accesskit::Role::CheckBox).and_then(Named::centre);
    click(&ctx, &mut a, switch.expect("its switch in Options"));
    frame(&ctx, &mut a, vec![]);
    assert!(!a.session.prefs.reminders_on_top, "turned off in Options");
    a.run("view.remindersOnTop", json!({}));
    assert!(a.session.prefs.reminders_on_top, "and on again");
}

/// Issue #299: with the window minimized, hidden or covered (a Mac's window behind another app's),
/// eframe runs only `logic`: a reminder coming due then is told of at once, not when MailCraft is
/// switched to, and not told again when the window is drawn after.
#[test]
fn a_reminder_is_told_of_with_the_window_minimized() {
    let (mut a, _) = app("reminder-minimized");
    let now = std::sync::Arc::new(std::sync::Mutex::new(NOW));
    let shown = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    a.services = Box::new(Ticking(now.clone(), shown.clone()));
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let day = mailcraft_engine::model::dates::day_string(NOW.div_euclid(86_400));
    let start = NOW + 3600;
    let at = format!("{day}T{:02}:{:02}", start.div_euclid(3600).rem_euclid(24), start.div_euclid(60).rem_euclid(60));
    a.run("event.create", json!({"summary": "Design review", "start": at, "reminder": 15}));
    a.logic(&ctx);
    let told = |shown: &std::sync::Mutex<Vec<(String, String)>>| shown.lock().unwrap().iter().filter(|(t, _)| t == "Design review").count();
    assert_eq!(told(&shown), 0, "not due yet");
    *now.lock().unwrap() = start - 15 * 60;
    a.logic(&ctx);
    assert_eq!(told(&shown), 1, "told with only `logic` running");
    assert!(crate::reminders::showing(&a.ui.reminders));
    frame(&ctx, &mut a, vec![]);
    a.logic(&ctx);
    assert_eq!(told(&shown), 1, "once");
}

/// The Reminders window as a window of its own, as the system would have it: where it is and how
/// big (its title bar 28 points over it), moved and resized as it asks, and what it asked.
#[derive(Default)]
struct OwnWindow {
    /// Its inside, on the screen; none until it opens.
    inner: Option<egui::Rect>,
    /// Where it was asked to open, as it opened.
    opened_at: Option<egui::Pos2>,
    /// Every command it gave.
    said: Vec<egui::ViewportCommand>,
    /// Its close button pressed in the next frame.
    close: bool,
    /// What it drew last: each text's bottom.
    bottom: f32,
}

/// A frame of the main window, `logic` first as eframe runs it, with the Reminders window drawn
/// into `own`.
fn reminders_frame(ctx: &egui::Context, a: &mut MailApp) {
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        a.logic(ui.ctx());
        a.ui(ui);
    });
    out.textures_delta.clear();
}

/// Issue #299 (its comments): the Reminders window, a window of its own, looks as MailCraft does:
/// its title bar told MailCraft's dark each time it opens (it was the system's light one); it's
/// as tall as its reminders, a few or many (it was as tall as a dozen with one); and it opens
/// where it was last left (it opened in the middle of the screen).
#[test]
fn the_reminders_window_is_mailcrafts_own() {
    use std::cell::RefCell;
    use std::rc::Rc;
    const TITLE_BAR: f32 = 28.0;
    let own = Rc::new(RefCell::new(OwnWindow::default()));
    {
        let own = Rc::clone(&own);
        egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
            let egui::ImmediateViewport { ids, builder, mut viewport_ui_cb } = viewport;
            let mut w = own.borrow_mut();
            let inner = *w.inner.get_or_insert_with(|| {
                let at = builder.position.unwrap_or(egui::pos2(730.0, 390.0));
                egui::Rect::from_min_size(at + egui::vec2(0.0, TITLE_BAR), builder.inner_size.unwrap_or(egui::vec2(400.0, 400.0)))
            });
            if w.opened_at.is_none() {
                w.opened_at = builder.position;
            }
            let info = egui::ViewportInfo {
                inner_rect: Some(inner),
                outer_rect: Some(egui::Rect::from_min_max(inner.min - egui::vec2(0.0, TITLE_BAR), inner.max)),
                monitor_size: Some(egui::vec2(1920.0, 1080.0)),
                native_pixels_per_point: Some(1.0),
                events: if std::mem::take(&mut w.close) { vec![egui::ViewportEvent::Close] } else { Vec::new() },
                ..Default::default()
            };
            let mut input = RawInput {
                viewport_id: ids.this,
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, inner.size())),
                ..Default::default()
            };
            input.viewports.insert(ids.this, info);
            drop(w);
            let mut out = ctx.run_ui(input, |ui| viewport_ui_cb(ui));
            out.textures_delta.clear();
            let mut w = own.borrow_mut();
            w.bottom = texts_in(&out.shapes).iter().map(|d| d.rect.bottom()).fold(0.0, f32::max);
            for c in out.viewport_output.into_values().flat_map(|v| v.commands) {
                match c {
                    egui::ViewportCommand::InnerSize(size) => w.inner = Some(egui::Rect::from_min_size(inner.min, size)),
                    egui::ViewportCommand::OuterPosition(at) => {
                        w.inner = w.inner.map(|r| egui::Rect::from_min_size(at + egui::vec2(0.0, TITLE_BAR), r.size()));
                    }
                    _ => {}
                }
                w.said.push(c);
            }
        });
    }
    let (mut a, _) = app("reminders-own-look");
    a.ui.dark = Some(true);
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    reminders_frame(&ctx, &mut a);
    let day = mailcraft_engine::model::dates::day_string(NOW.div_euclid(86_400));
    let at = |s: i64| format!("{day}T{:02}:{:02}", s.div_euclid(3600).rem_euclid(24), s.div_euclid(60).rem_euclid(60));
    a.run("event.create", json!({"summary": "Stand-up", "start": at(NOW + 300), "reminder": 15}));
    for _ in 0..6 {
        reminders_frame(&ctx, &mut a);
    }
    let dark_told = |w: &OwnWindow| w.said.iter().any(|c| matches!(c, egui::ViewportCommand::SetTheme(egui::SystemTheme::Dark)));
    let tall = |w: &OwnWindow| w.inner.map_or(0.0, |r| r.height());
    {
        let w = own.borrow();
        assert!(dark_told(&w), "its title bar told MailCraft's dark: {:?}", w.said);
        // As tall as what it holds: Snooze at its foot (its words in a button's middle), the
        // margin under it.
        let foot = crate::sizes::GAP_L + crate::sizes::CONTROL_H / 2.0;
        assert!(w.bottom <= tall(&w) && tall(&w) - w.bottom < foot, "one reminder: {} tall, drawn to {}", tall(&w), w.bottom);
    }
    let one = tall(&own.borrow());
    // Five due: taller, to a limit, the list scrolling past it.
    for n in 0..4 {
        a.run("event.create", json!({"summary": format!("Review {n}"), "start": at(NOW + 360 + n * 60), "reminder": 15}));
    }
    for _ in 0..6 {
        reminders_frame(&ctx, &mut a);
    }
    let five = tall(&own.borrow());
    assert!(five > one + 60.0 && five < 500.0, "one {one}, five {five}");
    // Moved, then closed: it opens there again, the title bar told again.
    own.borrow_mut().inner = Some(egui::Rect::from_min_size(egui::pos2(1400.0, 600.0 + TITLE_BAR), egui::vec2(460.0, five)));
    reminders_frame(&ctx, &mut a);
    own.borrow_mut().close = true;
    reminders_frame(&ctx, &mut a);
    assert!(!crate::reminders::showing(&a.ui.reminders), "closed");
    *own.borrow_mut() = OwnWindow::default();
    a.run("event.create", json!({"summary": "Lunch", "start": at(NOW + 600), "reminder": 15}));
    for _ in 0..6 {
        reminders_frame(&ctx, &mut a);
    }
    let w = own.borrow();
    assert_eq!(w.opened_at, Some(egui::pos2(1400.0, 600.0)), "where it was left");
    assert!(dark_told(&w), "told again as it opens again: {:?}", w.said);
}

/// Seen on a Mac (the screenshots of a test for #375): the Reminders window was 460 wide (no dialog width), its rows ending where
/// their words did (the reminder picked at 309, Dismiss at 291, Snooze at 284, the snooze time a
/// box of 200), a strip at its right empty; Snooze 64 wide and its buttons 26 tall. It's
/// [`sizes::DIALOG_M`] wide with a dialog's margin now, every row from its start to its end:
/// the reminders, Dismiss all at the start and the reminder's buttons at the end, the snooze
/// time filling the room Snooze leaves; its buttons a dialog's, in every language.
#[test]
fn the_reminders_windows_rows_fill_it() {
    use crate::sizes::{BUTTON_MIN_W, CONTROL_H, DIALOG_M, GAP_L};
    let (mut a, _) = app("reminder-rows");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let titles = big_calendar(&mut a, 0, 0);
    let size = egui::vec2(1280.0, 800.0);
    for lang in ["en", "de"].into_iter().filter_map(crate::i18n::Lang::from_code) {
        crate::i18n::set_current(lang);
        let mut seen = Vec::new();
        for _ in 0..4 {
            seen = named(&ctx, &mut a, size);
        }
        let code = lang.code();
        let button = |what: &str| {
            seen.iter()
                .filter(|n| n.role == egui::accesskit::Role::Button && n.label.as_deref() == Some(crate::i18n::t(what)))
                .filter_map(|n| n.rect)
                .max_by(|x, y| x.bottom().total_cmp(&y.bottom()))
                .unwrap_or_else(|| panic!("{code}: {what}"))
        };
        let (all, open, dismiss, snooze) = (button("Dismiss all"), button("Open item"), button("Dismiss"), button("Snooze"));
        // The drop-down on Snooze's line (it's named by the words over it, a relation).
        let time = seen
            .iter()
            .filter(|n| n.role == egui::accesskit::Role::ComboBox)
            .filter_map(|n| n.rect)
            .find(|r| r.y_range().contains(snooze.center().y))
            .unwrap_or_else(|| panic!("{code}: the snooze time"));
        let rows: Vec<egui::Rect> = titles
            .iter()
            .filter_map(|t| seen.iter().find(|n| n.label.as_deref().is_some_and(|l| l.starts_with(&format!("{t}  ·")))).and_then(|n| n.rect))
            .collect();
        assert_eq!(rows.len(), titles.len(), "{code}: each reminder a row");
        let win = seen
            .iter()
            .find(|n| n.role == egui::accesskit::Role::Window && n.label.as_deref().is_some_and(|l| l.contains(&titles.len().to_string())))
            .and_then(|n| n.rect)
            .unwrap_or_else(|| panic!("{code}: the window"));
        let (start, end) = (all.left(), snooze.right());
        // A dialog's margin inside its edge (and egui's line round it, a point).
        assert!((win.width() - DIALOG_M).abs() < 1.0, "{code}: {DIALOG_M} wide: {win:?}");
        assert!((start - win.left() - GAP_L).abs() < 1.5 && (win.right() - end - GAP_L).abs() < 1.5, "{code}: {start} to {end} in {win:?}");
        for (what, r) in rows.iter().map(|r| ("a reminder", *r)).chain([("the snooze time", time)]) {
            assert!((r.left() - start).abs() < 1.0, "{code}: {what} starts at {start}: {r:?}");
        }
        for (what, r) in rows.iter().map(|r| ("a reminder", *r)).chain([("Dismiss", dismiss.union(open))]) {
            assert!((r.right() - end).abs() < 1.0, "{code}: {what} ends at {end}: {r:?}");
        }
        assert!((snooze.left() - time.right() - crate::sizes::GAP_S).abs() < 1.0, "{code}: the time fills to Snooze: {time:?} {snooze:?}");
        for (what, r) in [("Dismiss all", all), ("Open item", open), ("Dismiss", dismiss), ("Snooze", snooze), ("the snooze time", time)] {
            assert!((r.height() - CONTROL_H).abs() < 1.0, "{code}: {what} {CONTROL_H} tall: {r:?}");
            if what != "the snooze time" {
                assert!(r.width() >= BUTTON_MIN_W - 0.5, "{code}: {what} at least {BUTTON_MIN_W} wide: {r:?}");
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}
