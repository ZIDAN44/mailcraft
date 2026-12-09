//! Calendars subscribed to by their link, in the Calendar's side pane, and the menu each
//! calendar there has (its colour, issue #337).

use super::*;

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
