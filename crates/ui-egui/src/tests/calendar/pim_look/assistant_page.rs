//! Issue #525: the Scheduling Assistant as a page of the meeting's form, as a tab in Outlook: all
//! of the window's room, the days after the meeting's beside it.

use mailcraft_engine::model::Event as NetEvent;
use mailcraft_engine::model::ical::ShowAs;
use mailcraft_engine::model::pim::free_busy::{Busy, FreeBusyAnswer};

use super::event_window::window_of_its_own;
use super::*;

const ANA: &str = "ana@contoso.example";

/// A meeting with Ana on Monday at 10:00, its assistant open, her Tuesday 13:00 to 14:00 taken;
/// Monday.
fn planning(name: &str) -> (MailApp, i64) {
    planning_known(name, 14)
}

/// [`planning`], Ana's times known up to `days` after Monday.
fn planning_known(name: &str, days: i64) -> (MailApp, i64) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    a.session.prefs.animations = false;
    for p in a.session.pim.values_mut() {
        p.events.clear();
    }
    let today = a.session.clock.local_day(NOW);
    let monday = today + 7 - i64::from(mailcraft_engine::model::dates::weekday_index(today));
    let at = |d: i64, h: i64| a.session.clock.midnight(monday + d) + h * 3600;
    let (ten, taken, from, to) = (at(0, 10), (at(1, 13), at(1, 14)), at(-7, 0), at(days, 0));
    let mut d = Dialog::new_event(&a.session, Some(ten));
    if let Dialog::Event(f) = &mut d {
        f.summary = "Planning".into();
        f.guests = format!("Ana Lima <{ANA}>");
        f.assist = true;
    }
    a.ui.dialog = Some(d);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let busy = vec![Busy { start: taken.0, end: taken.1, show_as: ShowAs::Busy, ..Default::default() }];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, ..Default::default() }];
    a.session.apply(NetEvent::FreeBusy { account: "sample".into(), from, to, answers });
    (a, monday)
}

/// Where each of the days from `monday` is named, as many as are.
fn days(texts: &[Drawn], a: &MailApp, monday: i64) -> Vec<egui::Rect> {
    let named = |d: i64| mailcraft_engine::model::dates::day_short(d, &a.session.clock);
    (monday..monday + 7).map_while(|d| texts.iter().find(|t| t.text == named(d)).map(|t| t.rect)).collect()
}

/// It opened under the guests, its day alone, as tall as its rows. It takes the form's place
/// now (what finding a time goes by over it), with as many days as the window is wide for, down
/// to its foot; a time clicked on another day moves the meeting to that day.
#[test]
fn the_assistant_fills_the_window_with_several_days() {
    let mut shown = Vec::new();
    for (k, width) in [620.0, 900.0, 1500.0].into_iter().enumerate() {
        let (mut a, monday) = planning(&format!("assistant-page-{k}"));
        let size = egui::vec2(width, 900.0);
        let (out, _) = window_of_its_own(&mut a, size, None);
        let texts = texts_in(&out.shapes);
        let has = |w: &str| texts.iter().any(|d| d.text == w);
        assert!(["When", "Location", "Invite", "All together", "Ana Lima"].iter().all(|w| has(w)), "{width}");
        assert!(!has("Repeat") && !has("Notes"), "{width}: in the form's place");
        let days = days(&texts, &a, monday);
        assert!(days.iter().all(|r| r.right() <= width - 16.0), "{width}: {days:?}");
        // The days' lines go on down to the buttons.
        let mut foot = 0.0f32;
        for s in &out.shapes {
            if let egui::Shape::LineSegment { points, .. } = &s.shape
                && points[0].x == points[1].x
            {
                foot = foot.max(points[1].y);
            }
        }
        let save = texts.iter().find(|d| d.text == "Save").map(|d| d.rect).expect("Save");
        assert!(foot > save.top() - 60.0 && foot < save.top(), "{width}: {foot} {save:?}");
        // No hour's name runs into the next.
        let top = days[0].bottom();
        let mut hours: Vec<egui::Rect> =
            texts.iter().filter(|d| d.text.contains(':') && (top..top + 24.0).contains(&d.rect.center().y)).map(|d| d.rect).collect();
        hours.sort_by(|a, b| a.left().total_cmp(&b.left()));
        assert!(hours.len() >= 3 && hours.windows(2).all(|w| w[0].right() <= w[1].left()), "{width}: {hours:?}");
        // Nothing past the form's foot: no scroll bar, so Save ends where the form does.
        let named = named_in(&out);
        let end = named.iter().filter(|n| matches!(n.name(), Some("Save" | "Cancel"))).filter_map(|n| n.rect).map(|r| r.right()).fold(0.0, f32::max);
        assert!(end > width - 24.5, "{width}: {end}");
        shown.push(days.len());
    }
    assert!(shown[0] >= 1 && shown[1] >= 2 && shown[2] >= 5 && shown.is_sorted(), "{shown:?}");

    // Wednesday, a little after its first hour named (08:00), across from All together.
    let (mut a, monday) = planning("assistant-page-click");
    let size = egui::vec2(1500.0, 900.0);
    let (out, d) = window_of_its_own(&mut a, size, None);
    a.ui.dialog = Some(d);
    let texts = texts_in(&out.shapes);
    let wednesday = days(&texts, &a, monday)[2];
    let together = texts.iter().find(|d| d.text == "All together").map(|d| d.rect).expect("its row");
    let (_, d) = window_of_its_own(&mut a, size, Some(egui::pos2(wednesday.left() + 2.0, together.center().y)));
    let Dialog::Event(f) = d else { panic!("the form") };
    let day = mailcraft_engine::model::dates::day_string(monday + 2);
    assert_eq!((f.date.as_str(), f.start.as_str(), f.end_date.as_str(), f.end.as_str()), (&*day, "08:00", &*day, "09:00"));
}

/// The last guest taken out doesn't put the page away (another is to be typed), and an all-day
/// meeting, which has no time to find, shows its form.
#[test]
fn the_page_stays_without_guests_and_goes_for_a_whole_day() {
    let (mut a, _) = planning("assistant-page-empty");
    if let Some(Dialog::Event(f)) = &mut a.ui.dialog {
        f.guests.clear();
    }
    let (out, d) = window_of_its_own(&mut a, egui::vec2(900.0, 900.0), None);
    let texts = texts_in(&out.shapes);
    assert!(texts.iter().any(|d| d.text == "All together") && texts.iter().any(|d| d.text == "You"), "{texts:?}");
    a.ui.dialog = Some(d);
    if let Some(Dialog::Event(f)) = &mut a.ui.dialog {
        f.all_day = true;
    }
    let (out, _) = window_of_its_own(&mut a, egui::vec2(900.0, 900.0), None);
    let texts = texts_in(&out.shapes);
    assert!(!texts.iter().any(|d| d.text == "All together") && texts.iter().any(|d| d.text == "Repeat"), "{texts:?}");
}

/// On the day the clocks go forward (23 hours), each hour's line and name is where its time is
/// drawn: an event at 18:00 under 18:00. They were spread over the day as if it were 24 hours
/// long, up to an hour from the times under them.
#[test]
fn the_hours_are_where_their_times_are_as_the_clocks_change() {
    let (mut a, _) = app("assistant-page-dst");
    let zone = mailcraft_engine::model::dates::zone::Zone::named("Europe/Berlin");
    a.session.clock = mailcraft_engine::model::dates::Clock::new(1_805_536_800, 0).in_zone(zone);
    a.session.prefs.animations = false;
    for p in a.session.pim.values_mut() {
        p.events.clear();
    }
    let clock = a.session.clock;
    let at = |when: &str| mailcraft_engine::parse_local(when, &clock).map(|(t, _)| t).expect(when);
    let (late, dinner) = (at("2027-03-27T22:00"), "2027-03-28T18:00");
    a.session.run("event.create", &json!({"summary": "Dinner", "start": dinner, "end": "2027-03-28T19:00"})).unwrap();
    let mut d = Dialog::new_event(&a.session, Some(late));
    if let Dialog::Event(f) = &mut d {
        f.summary = "Late call".into();
        f.guests = format!("Ana Lima <{ANA}>");
        f.assist = true;
    }
    a.ui.dialog = Some(d);
    let (out, _) = window_of_its_own(&mut a, egui::vec2(1500.0, 900.0), None);
    let texts = texts_in(&out.shapes);
    let sunday = texts.iter().find(|d| d.text == mailcraft_engine::model::dates::day_short(clock.local_day(at(dinner)), &clock)).map(|d| d.rect);
    let sunday = sunday.expect("Sunday shown");
    let six =
        texts.iter().filter(|d| d.text == "18:00" && d.rect.left() > sunday.left()).map(|d| d.rect).min_by(|x, y| x.left().total_cmp(&y.left()));
    let six = six.expect("18:00 on Sunday");
    let you = texts.iter().find(|d| d.text == "You").map(|d| d.rect).expect("your row");
    let busy = a.ui.tokens.accent.gamma_multiply(0.75);
    let mut bars = Vec::new();
    for s in &out.shapes {
        if let egui::Shape::Rect(r) = &s.shape
            && r.fill == busy
            && (r.rect.center().y - you.center().y).abs() < 8.0
            && r.rect.left() > sunday.left()
        {
            bars.push(r.rect);
        }
    }
    let [dinner] = bars[..] else { panic!("{bars:?}") };
    assert!((dinner.left() - (six.left() - 3.0)).abs() < 1.5, "{dinner:?} {six:?}");
}

/// Days past the times a guest's server gave (asked for, not come yet) aren't drawn free: they're
/// shaded as not known, said on hover. They looked free.
#[test]
fn days_past_a_guests_known_times_arent_free() {
    let (mut a, monday) = planning_known("assistant-page-unknown", 2);
    let (out, _) = window_of_its_own(&mut a, egui::vec2(1500.0, 900.0), None);
    let texts = texts_in(&out.shapes);
    let ana = texts.iter().find(|d| d.text == "Ana Lima").map(|d| d.rect).expect("her row");
    let wednesday = days(&texts, &a, monday)[2];
    let unknown = a.ui.tokens.faint.gamma_multiply(0.25);
    let shaded: Vec<egui::Rect> = out
        .shapes
        .iter()
        .filter_map(|s| match &s.shape {
            egui::Shape::Rect(r) if r.fill == unknown && (r.rect.center().y - ana.center().y).abs() < 8.0 => Some(r.rect),
            _ => None,
        })
        .collect();
    assert!(!shaded.is_empty() && shaded.iter().all(|r| r.left() >= wednesday.left() - 4.0), "{shaded:?} {wednesday:?}");
}
