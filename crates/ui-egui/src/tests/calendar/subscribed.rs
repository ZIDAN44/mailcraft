//! Calendars subscribed to by their link, in the Calendar's side pane, and the menu each
//! calendar there has (its colour, issue #337).

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);

/// A frame of the Calendar with `events`: the texts it draws.
fn texts(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) -> Vec<Drawn> {
    drawn_with(ctx, a, windows::layout::SIZE.with(std::cell::Cell::get), events)
}

/// Where the text `what` is drawn, seen.
fn at(texts: &[Drawn], what: &str) -> egui::Pos2 {
    texts.iter().find(|d| d.text == what && d.seen()).map(|d| d.rect.center()).unwrap_or_else(|| {
        panic!("{what} drawn: {:?}", texts.iter().map(|d| d.text.as_str()).collect::<Vec<_>>());
    })
}

fn subscribed(a: &MailApp) -> usize {
    a.session.pim.values().map(|p| p.subscribed.len()).sum()
}

/// The Calendar with one calendar subscribed to, named Holidays (never read: there's no network
/// here), where its name is drawn, and the right end of the pane it's in.
fn with_holidays(name: &str) -> (MailApp, egui::Context, egui::Pos2, f32) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.run("view.calendar", json!({}));
    a.run("calendar.subscribe", json!({"url": "https://calendar.example/holidays.ics", "name": "Holidays"}));
    assert_eq!(subscribed(&a), 1);
    for _ in 0..2 {
        texts(&ctx, &mut a, vec![]);
    }
    let drawn = texts(&ctx, &mut a, vec![]);
    let pane = drawn.iter().find(|d| d.text == "Holidays").map_or(0.0, |d| d.clip.right());
    (a, ctx, at(&drawn, "Holidays"), pane)
}

/// Issue #602: a long calendar name used to widen the pane shared by Calendar and Mail.
#[test]
fn a_long_calendar_name_keeps_the_folder_pane_resizable() {
    let (mut a, _) = app("long-calendar-name");
    let ctx = egui::Context::default();
    a.session.prefs.animations = false;
    a.ui.pane_sizes.folders = Some(230.0);
    let name = "long-calendar-address-without-spaces@calendar.example";
    a.answer("calendar.subscribe", json!({"url": "https://calendar.example/long.ics", "name": name})).unwrap();
    let folder_pane = |a: &MailApp| a.ui.panes.iter().find(|(p, _)| *p == crate::Pane::Folders).expect("the folder pane was drawn").1;
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let mail = folder_pane(&a);
    a.run("view.calendar", json!({}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let calendar = folder_pane(&a);
    assert!((calendar.width() - mail.width()).abs() <= 1.0, "Calendar widened the pane from {mail:?} to {calendar:?}");

    let edge = egui::pos2(calendar.right(), calendar.center().y);
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut a, vec![Event::PointerMoved(edge)]);
    frame(&ctx, &mut a, vec![press(edge, true)]);
    let narrower = edge - egui::vec2(30.0, 0.0);
    frame(&ctx, &mut a, vec![Event::PointerMoved(edge.lerp(narrower, 0.5))]);
    frame(&ctx, &mut a, vec![Event::PointerMoved(narrower)]);
    frame(&ctx, &mut a, vec![press(narrower, false)]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let resized = folder_pane(&a);
    assert!((resized.width() - calendar.width() + 30.0).abs() <= 2.0, "resized from {calendar:?} to {resized:?}");
    let label = drawn.iter().find(|d| d.text == name && d.seen()).unwrap();
    let badge = drawn.iter().find(|d| d.text == "read-only" && d.seen()).unwrap();
    assert!(label.rect.right() <= badge.rect.left() && badge.rect.right() <= resized.right(), "{label:?}, {badge:?}, {resized:?}");

    a.run("view.mail", json!({}));
    frame(&ctx, &mut a, vec![]);
    assert!((folder_pane(&a).width() - resized.width()).abs() <= 1.0, "Mail kept the resized width");
}

/// As #602, of everything in the side panes named by people or servers: no name, however long,
/// widens the pane, in any module or direction.
#[test]
fn no_long_name_widens_the_side_pane() {
    use mailcraft_engine::model::pim::{BookInfo, CalendarInfo, DavSync, TaskList};
    let long = "a-very-long-name-without-any-spaces-in-it-at-all-that-goes-on-and-on";
    let spaced = "A very long name with its spaces that goes on and on for longer than the pane is wide";
    for lang in ["en", "de", "he"].into_iter().filter_map(crate::i18n::Lang::from_code) {
        let (mut a, _) = app(&format!("long-names-{}", lang.code()));
        a.ui.language = lang.code().into();
        crate::i18n::set_current(lang);
        let ctx = egui::Context::default();
        a.session.prefs.animations = false;
        a.ui.pane_sizes.folders = Some(230.0);
        a.run("account.add", json!({"email": format!("{long}@example.org"), "username": "zoe", "password": "pw", "dav": "https://dav.example.org/"}));
        let id = a.session.accounts.iter().find(|x| x.config.is_calendar_only()).map(|x| x.config.id.clone()).expect("the account");
        let lists = [long, spaced].map(|n| TaskList {
            id: format!("https://dav.example.org/{}/", n.len()),
            name: n.into(),
            tasks_only: true,
            ..Default::default()
        });
        let sync = DavSync { task_lists: Some(lists.to_vec()), checked: a.session.clock.now, ..Default::default() };
        a.session.apply(mailcraft_engine::model::Event::DavSynced { account: id.clone(), sync: Box::new(sync) });
        for (n, name) in [long, spaced].into_iter().enumerate() {
            a.answer("calendar.subscribe", json!({"url": format!("https://calendar.example/{n}.ics"), "name": name})).unwrap();
            let pim = a.session.pim.get_mut(&id).unwrap();
            pim.calendars.push(CalendarInfo { id: format!("https://dav.example.org/c{n}/"), name: name.into(), ..Default::default() });
            pim.books.push(BookInfo { id: format!("https://dav.example.org/b{n}/"), name: name.into(), ..BookInfo::local() });
        }
        for view in ["view.calendar", "view.people", "view.tasks", "view.notes", "view.mail"] {
            a.run(view, json!({}));
            for _ in 0..4 {
                frame(&ctx, &mut a, vec![]);
            }
            let pane = a.ui.panes.iter().find(|(p, _)| *p == crate::Pane::Folders).expect("the folder pane").1;
            assert!((pane.width() - 230.0).abs() <= 1.0, "{} {view}: {pane:?}", lang.code());
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #119: a subscribed calendar couldn't be removed. Remove is on its
/// right-click menu, but its name, a text that could be selected, took the right-click, and the
/// row was only as wide as its name and tag: the menu opened from nowhere one would click. It
/// opens from the name and from the rest of the row, and Remove takes the calendar away.
#[test]
fn a_right_click_on_a_subscribed_calendar_removes_it() {
    let (mut a, ctx, name, pane) = with_holidays("calendar-unsubscribe");
    // The row's far end, past its name and tag, then its name.
    assert!(pane > name.x + 100.0, "{pane}");
    for p in [egui::pos2(pane - 12.0, name.y), name] {
        click_at(&ctx, &mut a, p, egui::PointerButton::Secondary, Modifiers::NONE);
        let menu = texts(&ctx, &mut a, vec![]);
        at(&menu, "Refresh");
        at(&menu, "Remove this calendar");
        assert_eq!(subscribed(&a), 1, "the menu is open, nothing done yet");
        if p != name {
            texts(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
            texts(&ctx, &mut a, vec![]);
        }
    }
    let remove = at(&texts(&ctx, &mut a, vec![]), "Remove this calendar");
    click(&ctx, &mut a, remove);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(subscribed(&a), 0, "removed");
    let left: Vec<String> = texts(&ctx, &mut a, vec![]).into_iter().map(|d| d.text).collect();
    assert!(!has(&left, "Holidays"), "{left:?}");
}

/// On a Mac, a Control-click is the right-click (issue #119: the reporter's was a Mac). It came as
/// a click, so no right-click menu opened on a Mac with no second button or two-finger click; now
/// it opens the calendar's, its release read with it though Control was let go first.
#[test]
fn a_control_click_on_a_mac_opens_a_calendars_menu() {
    let (mut a, ctx, name, _) = with_holidays("calendar-control-click");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    // A frame whose input is read as each window's is on a Mac.
    let mac = |a: &mut MailApp, events: Vec<Event>| {
        let mut raw = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), events, ..Default::default() };
        crate::control_click(&ctx, &mut raw, true);
        let mut out = ctx.run_ui(raw, |ui| a.ui(ui));
        out.textures_delta.clear();
        texts_in(&out.shapes)
    };
    let control = Modifiers { ctrl: true, ..Default::default() };
    let press = |pressed, modifiers| Event::PointerButton { pos: name, button: egui::PointerButton::Primary, pressed, modifiers };
    mac(&mut a, vec![Event::ModifiersChanged(control), Event::PointerMoved(name)]);
    mac(&mut a, vec![press(true, control)]);
    mac(&mut a, vec![Event::ModifiersChanged(Modifiers::NONE)]);
    mac(&mut a, vec![press(false, Modifiers::NONE)]);
    let menu = mac(&mut a, vec![]);
    at(&menu, "Remove this calendar");
    assert_eq!(subscribed(&a), 1, "the menu is open, nothing done yet");
}

/// Issue #337: a calendar's colour couldn't be chosen. Its right-click menu has Colour, as
/// Outlook's: Automatic (its own) and the palette's colours by name, the one it has ticked; one
/// picked is its box's colour, and Automatic gives it its own again.
#[test]
fn a_calendars_colour_is_chosen_from_its_menu() {
    let (mut a, ctx, name, _) = with_holidays("calendar-colour-menu");
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    // The fill of its box, at the start of its row.
    let fill = |a: &mut MailApp| {
        let out = sized_frame(&ctx, a, size, vec![]);
        out.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Rect(r) if (r.rect.width() - 14.0).abs() < 0.5 && (r.rect.center().y - name.y).abs() < 8.0 && r.rect.max.x < name.x => {
                Some(r.fill)
            }
            _ => None,
        })
    };
    let chosen = |a: &MailApp| a.session.pim.values().find_map(|p| p.chosen_colors.values().next().copied());
    let own = fill(&mut a);
    let teal = crate::theme::category_color(6, a.ui.tokens.dark);
    assert_ne!(own, Some(teal));
    let pick = |a: &mut MailApp, colour: &str| {
        click_at(&ctx, a, name, egui::PointerButton::Secondary, Modifiers::NONE);
        let colour_item = at(&texts(&ctx, a, vec![]), "Colour");
        click(&ctx, a, colour_item);
        let menu = texts(&ctx, a, vec![]);
        for n in ["Automatic", "Red", "Orange", "Green", "Blue", "Purple", "Yellow", "Teal", "Pink"] {
            at(&menu, n);
        }
        click(&ctx, a, at(&menu, colour));
        frame(&ctx, a, vec![]);
    };
    pick(&mut a, "Teal");
    assert_eq!(chosen(&a), Some(6));
    assert_eq!(fill(&mut a), Some(teal), "its box in the colour chosen");
    pick(&mut a, "Automatic");
    assert_eq!(chosen(&a), None);
    assert_eq!(fill(&mut a), own, "its own again");
}

/// Issue #420: the calendar of a Gmail account with an app password was empty, and nothing said
/// why. The side pane says it isn't synced; Show it here opens the subscription with how to find
/// its private address, which goes to that account; Hide puts the note away.
#[test]
fn a_calendar_not_synced_is_said_with_the_way_to_show_it() {
    let (mut a, _) = app("calendar-not-synced");
    let ctx = egui::Context::default();
    a.session.oauth_available = vec!["microsoft".into()];
    for (email, more) in [("zoe@gmail.com", json!({"password": "pw"})), ("zoe@hotmail.com", json!({"oauth": "microsoft"}))] {
        let mut v = more;
        v["email"] = json!(email);
        a.run("account.add", v);
    }
    a.run("view.calendar", json!({}));
    let note = |email: &str| format!("The calendar of {email} isn't synced");
    let drawn = |a: &mut MailApp| {
        for _ in 0..3 {
            texts(&ctx, a, vec![]);
        }
        texts(&ctx, a, vec![])
    };
    let all = drawn(&mut a);
    let gmail = at(&all, &note("zoe@gmail.com"));
    // Each note's own link: the first one under it, where its letters are (a wrapped row's text
    // begins at the row's start).
    let under = |all: &[Drawn], what: &str, y: f32| {
        all.iter().filter(|d| d.text == what && d.seen() && d.rect.center().y > y).map(|d| d.ink.center()).min_by(|a, b| a.y.total_cmp(&b.y)).unwrap()
    };
    click(&ctx, &mut a, under(&all, "Show it here…", gmail.y));
    let id = a.session.accounts.iter().find(|x| x.config.email == "zoe@gmail.com").map(|x| x.config.id.clone()).unwrap();
    assert!(matches!(&a.ui.dialog, Some(Dialog::SubscribeCalendar { google: Some(g), .. }) if *g == id), "{:?}", a.ui.dialog);
    at(&drawn(&mut a), "Open Google Calendar's settings");
    a.ui.dialog = None;
    let all = drawn(&mut a);
    let outlook = at(&all, &note("zoe@hotmail.com"));
    click(&ctx, &mut a, under(&all, "Show it here…", outlook.y));
    assert!(matches!(&a.ui.dialog, Some(Dialog::GraphCalendar { email, .. }) if email == "zoe@hotmail.com"), "{:?}", a.ui.dialog);
    a.ui.dialog = None;
    let all = drawn(&mut a);
    click(&ctx, &mut a, under(&all, "Hide", at(&all, &note("zoe@hotmail.com")).y));
    let all = drawn(&mut a);
    assert!(!all.iter().any(|d| d.text == note("zoe@hotmail.com")));
    at(&all, &note("zoe@gmail.com"));
}

/// Issue #506: a calendar file opened (handed over by the system, or with Open) asks which
/// calendar its events go to when there's more than one, the one they'd have gone to picked, or
/// the one they're in; nothing is added before that's answered. With one calendar, it's added as
/// ever.
#[test]
fn an_opened_calendar_file_asks_which_calendar() {
    let (mut a, dir) = app("ics-asks");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let file = dir.join("train.ics");
    let event =
        "BEGIN:VEVENT\r\nUID:train@rail.example\r\nSUMMARY:Train to Lyon\r\nDTSTART:20261112T120000Z\r\nDTEND:20261112T150000Z\r\nEND:VEVENT\r\n";
    std::fs::write(&file, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{event}END:VCALENDAR\r\n")).unwrap();
    let path = file.to_string_lossy().into_owned();
    let of = |a: &MailApp| a.session.pim["sample"].events.iter().find(|e| e.event.uid == "train@rail.example").map(|e| e.calendar.clone());
    let studio = mailcraft_engine::sample::STUDIO_CALENDAR;

    a.open_handed(&path);
    let Some(Dialog::CalendarFile(f)) = &mut a.ui.dialog else { panic!("asked: {:?}", a.ui.dialog) };
    let default = f.at;
    let other = (0..2).find(|i| *i != default).unwrap();
    f.at = other;
    assert_eq!(of(&a), None, "nothing yet");
    let texts = drawn_text(&ctx, &mut a, SIZE);
    assert!(
        texts.iter().any(|t| t.text == "Train to Lyon") && texts.iter().any(|t| t.text.contains("Nov 12")),
        "{:?}",
        texts.iter().map(|t| &t.text).collect::<Vec<_>>()
    );
    click_named(&ctx, &mut a, "Add");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    let put = of(&a).expect("added");
    assert!(put == studio || put == a.session.pim["sample"].calendars[other].id, "{put}");
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar, "and shown");

    // Opened again: where it is, said to be changed there.
    a.open_handed(&path);
    let Some(Dialog::CalendarFile(f)) = &a.ui.dialog else { panic!("{:?}", a.ui.dialog) };
    assert_eq!(f.at, other);
    assert!(drawn_text(&ctx, &mut a, SIZE).iter().any(|t| t.text.starts_with("In this calendar already")));
    a.ui.dialog = None;

    // One occurrence of a series sent alone is asked about too; and a calendar left out of the
    // list is offered only for what's in it.
    let alone = std::fs::read_to_string(&file).unwrap().replace("UID:train@", "RECURRENCE-ID:20261112T120000Z\r\nUID:one@");
    std::fs::write(&file, alone).unwrap();
    let asked = |a: &MailApp| crate::dialogs::CalendarFileForm::of(&a.session, &path, None).is_some();
    assert!(asked(&a));
    a.run("calendar.list", json!({"account": "sample", "calendar": studio, "listed": false}));
    assert!(!asked(&a), "one calendar listed: nothing to ask");
    a.run("calendar.list", json!({"account": "sample", "calendar": studio}));
    std::fs::write(&file, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{event}END:VCALENDAR\r\n")).unwrap();

    // One calendar alone: nothing to ask.
    let p = a.session.pim_mut("sample");
    p.events.clear();
    p.calendars.truncate(1);
    a.open_handed(&path);
    assert!(a.ui.dialog.is_none() && of(&a).is_some(), "{:?}", a.ui.dialog);
}

/// Issue #506: a calendar file opened from a message goes by that message's account, whichever
/// account is first or on screen (in a list of every account's mail it was the first's).
#[test]
fn an_attached_calendar_file_goes_by_its_message() {
    let (mut a, dir) = app("ics-attached");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let id =
        a.session.run("account.add", &json!({"email": "ann@studio.example", "password": "pw"})).unwrap()["account"].as_str().unwrap().to_string();
    let mut own = a.session.pim["sample"].default_calendar().unwrap().clone();
    own.id = "https://dav.studio.example/ann/".into();
    a.session.pim_mut(&id).calendars = vec![own];
    let file = dir.join("ticket.ics");
    let event = "BEGIN:VEVENT\r\nUID:ticket@x\r\nSUMMARY:Concert\r\nDTSTART:20261112T120000Z\r\nDTEND:20261112T150000Z\r\nEND:VEVENT\r\n";
    std::fs::write(&file, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{event}END:VCALENDAR\r\n")).unwrap();
    let path = file.to_string_lossy().into_owned();
    let picked = |a: &MailApp| match &a.ui.dialog {
        Some(Dialog::CalendarFile(f)) => f.calendars[f.at].0.clone(),
        d => panic!("{d:?}"),
    };
    a.open_handed(&path);
    assert_eq!(picked(&a), "sample", "from elsewhere: the account on screen");
    let key = mailcraft_engine::model::MessageKey { account: id.clone(), folder: "INBOX".into(), validity: 1, uid: 4 };
    a.ui.opened_files.insert(file, format!("{}#0", key.to_id()));
    a.open_handed(&path);
    assert_eq!(picked(&a), id);
    // Not asked: there too.
    a.ui.dialog = None;
    a.run("calendar.askForFiles", json!({"on": false}));
    a.open_handed(&path);
    let has = |a: &MailApp, id: &str| a.session.pim.get(id).is_some_and(|p| p.events.iter().any(|e| e.event.uid == "ticket@x"));
    assert!(has(&a, &id) && !has(&a, "sample"));
}

/// Issue #506: a file's events are ticked to be added, each with when it is; those unticked stay
/// out, and with none ticked there's nothing to add. Not asked for at all, they go to the
/// account's default calendar.
#[test]
fn a_calendar_files_events_are_picked() {
    let (mut a, dir) = app("ics-picks");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let event = |uid: &str, title: &str, day: u32| {
        format!("BEGIN:VEVENT\r\nUID:{uid}\r\nSUMMARY:{title}\r\nDTSTART:202611{day}T120000Z\r\nDTEND:202611{day}T130000Z\r\nEND:VEVENT\r\n")
    };
    let file = dir.join("term.ics");
    let events = event("one@x", "First class", 12) + &event("two@x", "Second class", 13) + &event("three@x", "Third class", 14);
    std::fs::write(&file, format!("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n{events}END:VCALENDAR\r\n")).unwrap();
    let path = file.to_string_lossy().into_owned();
    let there = |a: &MailApp| {
        let of = |uid: &str| a.session.pim["sample"].events.iter().any(|e| e.event.uid == uid);
        ["one@x", "two@x", "three@x"].map(of)
    };
    a.open_handed(&path);
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Select all");
    frame(&ctx, &mut a, vec![]);
    let add = named(&ctx, &mut a, SIZE).into_iter().any(|n| n.label.as_deref() == Some("Add") && !n.disabled);
    assert!(!add, "nothing ticked: nothing to add");
    click_named(&ctx, &mut a, "Select all");
    click_named(&ctx, &mut a, "Second class");
    click_named(&ctx, &mut a, "Add");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none());
    assert_eq!(there(&a), [true, false, true]);

    a.run("calendar.askForFiles", json!({"on": false}));
    a.open_handed(&path);
    assert!(a.ui.dialog.is_none(), "not asked");
    assert_eq!(there(&a), [true; 3]);
}

/// Issue #496: an account just added asks which of its calendars are listed once they're known,
/// when there are several, and once only.
#[test]
fn a_new_accounts_calendars_are_asked_about() {
    let (mut a, _) = app("calendars-new-account");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let ann = json!({"email": "ann@studio.example", "deferSignIn": true, "imapHost": "mail.studio.example", "smtpHost": "mail.studio.example"});
    a.act(crate::Action::Submit("account.add", ann));
    let ann = a.ui.new_accounts.first().cloned().expect("added");
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none() && a.ui.new_accounts.len() == 1, "not known yet");
    let mut two = a.session.pim["sample"].calendars.clone();
    for (i, c) in two.iter_mut().enumerate() {
        c.id = format!("https://dav.studio.example/ann/{i}/");
    }
    let p = a.session.pim_mut(&ann);
    p.calendars = two;
    p.dav_checked = Some(1);
    // Not over the File page, nor a message being written.
    a.act(crate::Action::Backstage(crate::backstage::Page::Info));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "over the File page");
    a.ui.backstage = None;
    a.run("mail.new", json!({}));
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "over a message being written");
    a.run("compose.discard", json!({}));
    frame(&ctx, &mut a, vec![]);
    assert!(matches!(&a.ui.dialog, Some(Dialog::ChooseCalendars { account }) if *account == ann), "{:?}", a.ui.dialog);
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none(), "once");
    // One calendar, or an account gone: nothing to choose.
    a.session.pim_mut(&ann).calendars.truncate(1);
    a.ui.new_accounts = vec!["gone".into(), ann];
    frame(&ctx, &mut a, vec![]);
    assert!(a.ui.dialog.is_none() && a.ui.new_accounts.is_empty());
}

/// Issue #496: the side pane shows as many months as fit over its calendars (three at most),
/// fewer in a low window, and as many as asked for once they're asked for.
#[test]
fn the_side_pane_shows_the_months_that_fit() {
    let (mut a, _) = app("months-fit");
    let ctx = egui::Context::default();
    a.run("view.calendar", json!({}));
    let months = |a: &mut MailApp, tall: f32| {
        let size = egui::vec2(1200.0, tall);
        for _ in 0..4 {
            drawn_text(&ctx, a, size);
        }
        let year = |t: &&Drawn| t.rect.left() < 60.0 && t.text.ends_with(" 2026") && t.text.split(' ').count() == 2;
        drawn_text(&ctx, a, size).iter().filter(year).count()
    };
    assert_eq!(months(&mut a, 420.0), 1);
    assert!(months(&mut a, 1300.0) > 1);
    a.run("calendar.months", json!({"count": 1}));
    assert_eq!(months(&mut a, 1300.0), 1, "as asked");
    a.run("calendar.months", json!({"fit": true}));
    assert!(months(&mut a, 1300.0) > 1);
}

/// Issue #496: an account's calendars never looked at fill the side pane. Left out with Choose
/// calendars they're in neither the list nor the views, and come back from there; the one new
/// events go to can't be.
#[test]
fn calendars_left_out_are_not_listed() {
    let (mut a, _) = app("calendars-unlisted");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.run("view.calendar", json!({}));
    frame(&ctx, &mut a, vec![]);
    let studio = mailcraft_engine::sample::STUDIO_CALENDAR;
    let name = a.session.pim["sample"].calendars.iter().find(|c| c.id == studio).map(|c| c.name.clone()).unwrap();
    // Its name with a tick box of its own in the pane, at the left.
    let listed = |a: &mut MailApp| {
        // The months make room for it in the frame after (in the app, before it's shown).
        drawn_text(&ctx, a, SIZE);
        drawn_text(&ctx, a, SIZE).iter().any(|t| t.text == name && t.rect.left() < 300.0)
    };
    assert!(listed(&mut a));
    a.ui.dialog = Some(Dialog::ChooseCalendars { account: "sample".into() });
    frame(&ctx, &mut a, vec![]);
    let boxes: Vec<_> = named(&ctx, &mut a, SIZE).into_iter().filter(|n| n.role == egui::accesskit::Role::CheckBox).collect();
    let own = boxes.iter().find(|n| n.label.as_deref() == Some(name.as_str())).and_then(Named::centre).unwrap_or_else(|| panic!("{boxes:?}"));
    click(&ctx, &mut a, own);
    frame(&ctx, &mut a, vec![]);
    a.ui.dialog = None;
    frame(&ctx, &mut a, vec![]);
    assert!(!listed(&mut a));
    assert!(!a.session.calendar_shown("sample", studio), "nor shown");
    assert!(!a.session.shown_calendars().iter().any(|c| c.1 == studio));
    // Nothing new goes there, where it wouldn't be seen; nor do its reminders come.
    assert!(!crate::pim_dialogs::EventForm::new(&a.session, None).calendars.iter().any(|c| c.1 == studio));
    let now = a.session.clock.now;
    let mut due = mailcraft_engine::model::ical::CalEvent {
        uid: "due@x.example".into(),
        summary: "Due".into(),
        start: now,
        end: now + 600,
        ..Default::default()
    };
    mailcraft_engine::model::ical::set_reminder(&mut due, Some(5));
    a.session.pim_mut("sample").events.push(mailcraft_engine::model::pim::StoredEvent { calendar: studio.into(), event: due, ..Default::default() });
    let reminded = |a: &MailApp| a.session.due_reminders(now).iter().any(|r| r.summary == "Due");
    assert!(!reminded(&a));
    // Back, ticked as it was.
    a.run("calendar.list", json!({"account": "sample", "calendar": studio}));
    assert!(listed(&mut a) && a.session.calendar_shown("sample", studio));
    assert!(reminded(&a));
    // Where new events go: kept.
    let default = a.session.pim["sample"].default_calendar().unwrap().id.clone();
    assert!(a.session.run("calendar.list", &json!({"account": "sample", "calendar": default, "listed": false})).is_err());
    assert!(a.session.calendar_listed("sample", &default));
    // One left out that new events go to since (picked elsewhere, or by the server): listed.
    a.run("calendar.list", json!({"account": "sample", "calendar": studio, "listed": false}));
    a.session.pim_mut("sample").chosen_calendar = Some(studio.into());
    assert!(a.session.calendar_shown("sample", studio) && listed(&mut a));
}

/// Issue #567: a calendar's menu turns its reminders off, and on again; one subscribed to by its
/// link never reminds, and its menu doesn't offer it.
#[test]
fn a_calendars_menu_turns_its_reminders_off() {
    let (mut a, ctx, holidays, _) = with_holidays("calendar-reminders-off");
    click_at(&ctx, &mut a, holidays, egui::PointerButton::Secondary, Modifiers::NONE);
    let menu = texts(&ctx, &mut a, vec![]);
    assert!(!menu.iter().any(|d| d.text.contains("reminders")));
    texts(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    let p = &a.session.pim["sample"];
    let own = p.default_calendar().unwrap().clone();
    let row = at(&texts(&ctx, &mut a, vec![]), &own.name);
    for (label, on) in [("Turn off reminders", false), ("Turn on reminders", true)] {
        click_at(&ctx, &mut a, row, egui::PointerButton::Secondary, Modifiers::NONE);
        let item = at(&texts(&ctx, &mut a, vec![]), label);
        click_at(&ctx, &mut a, item, egui::PointerButton::Primary, Modifiers::NONE);
        texts(&ctx, &mut a, vec![]);
        assert_eq!(a.session.calendar_reminds("sample", &own.id), on);
    }
}
