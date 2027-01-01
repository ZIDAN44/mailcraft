//! The calendar's dates: month names, days written out, and the actions that show a day, as
//! each place wrote them by hand before they shared one helper.

use mailcraft_engine::model::dates::{self, civil_from_days, days_from_civil};

use super::*;

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// `long_date` as it was written: its own weekday names and `(day + 3).rem_euclid(7)`.
fn long_date_as_it_was(day: i64) -> String {
    let (y, m, d) = civil_from_days(day);
    let month = crate::i18n::tc("month", MONTHS.get(m as usize - 1).copied().unwrap_or("")).to_string();
    let wd = (day + 3).rem_euclid(7) as usize;
    let day_name = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"].get(wd).copied().unwrap_or("");
    tf!("{weekday}, {day} {month} {year}", weekday = tl!(day_name), day = d, month = month, year = y)
}

/// The actions' ids and parameters, to compare.
fn runs(acts: &[crate::Action]) -> Vec<(&'static str, serde_json::Value)> {
    acts.iter().filter_map(|a| if let crate::Action::Run(id, v) = a { Some((*id, v.clone())) } else { None }).collect()
}

#[test]
fn month_names_and_days_written_out_as_before() {
    for lang in ["en", "de", "ar", "ja"] {
        crate::i18n::set_current(crate::i18n::Lang::from_code(lang).unwrap());
        for m in 1..=12u32 {
            assert_eq!(crate::calendar::month_name(m), crate::i18n::tc("month", MONTHS[m as usize - 1]), "{lang} {m}");
        }
        let (first, last) = (days_from_civil(1, 1, 1), days_from_civil(9999, 12, 31));
        for day in (first..=last).step_by(997).chain([-1, 0, 1, first - 1, last + 1, -1_000_000_000, 1_000_000_000]) {
            assert_eq!(crate::calendar::long_date(day), long_date_as_it_was(day), "{lang} {day}");
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert_eq!(crate::calendar::long_date(days_from_civil(2026, 10, 22)), "Thursday, 22 October 2026");
    assert_eq!((crate::calendar::month_name(0), crate::calendar::month_name(13)), ("", ""));
}

/// An all-day invitation's card says its day as the follow-up dates do: its weekday as the
/// language writes it (whatever that has in it: the card cut a date and time at its second
/// space) and its date in the order chosen (by its month's name in the viewer's year, as the lists
/// write a day: audit S12), the day the event is on wherever the viewer is. A timed one says its
/// start and end, its start as the reading pane writes a moment.
#[test]
fn an_invitation_says_its_day() {
    const WEEKDAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    use mailcraft_engine::model::dates::{DateOrder, DateStyle, zone::Zone};
    let orders = [DateOrder::Iso, DateOrder::DayMonthYear, DateOrder::MonthDayYear, DateOrder::DayMonthYearDots, DateOrder::YearMonthDayDots];
    let zones =
        [Clock::new(NOW, 0), Clock::new(NOW, -14 * 3600), Clock::new(NOW, 14 * 3600), Clock::new(NOW, 0).in_zone(Zone::named("America/New_York"))];
    let mut checked = 0;
    for lang in crate::i18n::Lang::all() {
        crate::i18n::set_current(lang);
        for zone in &zones {
            for order in orders {
                for hours12 in [false, true] {
                    let mut clock = *zone;
                    clock.style = DateStyle { order, hours12, full_in_list: false };
                    let s = Session::open(None, clock);
                    for day in (-800_000i64..3_000_000).step_by(9_973).chain([-1, 0, 1, 20_740]) {
                        let mut e = mailcraft_engine::model::ical::CalEvent {
                            all_day: true,
                            start: day * 86_400,
                            end: (day + 1) * 86_400,
                            ..Default::default()
                        };
                        let (y, m, d) = civil_from_days(day);
                        let date = match order {
                            DateOrder::Iso => format!("{y:04}-{m:02}-{d:02}"),
                            DateOrder::DayMonthYear => format!("{d:02}/{m:02}/{y:04}"),
                            DateOrder::MonthDayYear => format!("{m:02}/{d:02}/{y:04}"),
                            DateOrder::DayMonthYearDots => format!("{d:02}.{m:02}.{y:04}"),
                            DateOrder::YearMonthDayDots => format!("{y:04}.{m:02}.{d:02}"),
                        };
                        // 1 January 1970 was a Thursday.
                        let weekday = crate::i18n::t(WEEKDAYS[(day + 3).rem_euclid(7) as usize]);
                        let this_year = y == civil_from_days(dates::today(&s.clock)).0;
                        let said = if this_year { crate::i18n::date(&dates::day_short(day, &s.clock)) } else { format!("{weekday} {date}") };
                        assert_eq!(crate::reading::invite_when(&e, &s), said, "{} {day}", lang.code());
                        e.all_day = false;
                        e.start = day * 86_400 + 13 * 3600 + 5 * 60;
                        e.end = e.start + 3600;
                        let was = format!("{} – {}", crate::i18n::date(&dates::when_text(e.start, &clock)), crate::calendar::hm(e.end, &s));
                        assert_eq!(crate::reading::invite_when(&e, &s), was, "{} {day}", lang.code());
                        checked += 1;
                    }
                }
            }
        }
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    assert!(checked > 100_000, "{checked}");
    let s = Session::open(None, Clock::new(NOW, 0));
    let e = mailcraft_engine::model::ical::CalEvent { all_day: true, start: 20_740 * 86_400, end: 20_741 * 86_400, ..Default::default() };
    assert_eq!(crate::reading::invite_when(&e, &s), "Wed Oct 14");
}

/// Showing a day (from an invitation, the To-Do Bar's month) and going to one (the calendar's
/// "more", a search result) ask for what they asked before, the date as `civil` wrote it.
#[test]
fn a_day_is_shown_as_before() {
    for clock in [Clock::new(NOW, 0), Clock::new(NOW, -14 * 3600), Clock::new(NOW, 14 * 3600)] {
        for t in (-62_000_000_000i64..253_000_000_000).step_by(99_999_989) {
            let c = dates::civil(t, &clock);
            let date = format!("{:04}-{:02}-{:02}", c.year, c.month, c.day);
            let mut acts = Vec::new();
            crate::calendar::show_day(clock.local_day(t), &mut acts);
            assert_eq!(
                runs(&acts),
                vec![
                    ("view.module", json!({"name": "calendar"})),
                    ("calendar.view", json!({"mode": "day"})),
                    ("calendar.goto", json!({"date": date})),
                ],
                "{t}"
            );
            assert_eq!(runs(&[crate::calendar::goto(clock.local_day(t))]), vec![("calendar.goto", json!({"date": date}))]);
        }
    }
}

/// Audit #476: in the smallest window MailCraft goes to, the month view shows all six of its
/// weeks: each day's number inside the calendar's pane (the last weeks were drawn below its edge,
/// out of reach). And in a roomy window its rows aren't squeezed.
#[test]
fn the_month_view_shows_every_week_in_a_small_window() {
    let (mut a, _) = app("month-small");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "month"}));
    // The classic ribbon, taller, leaves the least room.
    for (size, classic) in [(egui::vec2(760.0, 480.0), false), (egui::vec2(760.0, 480.0), true), (egui::vec2(1280.0, 800.0), false)] {
        a.run("view.classicRibbon", json!({ "on": classic }));
        for _ in 0..3 {
            let _ = drawn_with(&ctx, &mut a, size, vec![]);
        }
        let texts = drawn_with(&ctx, &mut a, size, vec![]);
        // The grid's heading (its first weekday) and its days' numbers, in the same room.
        let head = texts.iter().filter(|d| d.text == tl!(dates::WEEKDAYS[0])).max_by(|x, y| x.rect.min.y.total_cmp(&y.rect.min.y)).unwrap();
        // Its number, alone or before its month's name ("1 December" on a month's first; not
        // "2 more").
        let number = |d: &Drawn| {
            let (n, rest) = d.text.split_once(' ').unwrap_or((d.text.as_str(), ""));
            n.parse::<u32>().is_ok_and(|n| (1..=31).contains(&n)) && rest.chars().next().is_none_or(char::is_uppercase)
        };
        let days: Vec<&Drawn> = texts.iter().filter(|d| d.clip == head.clip && number(d)).collect();
        assert_eq!(days.len(), 42, "{size:?}: {:?}", days.iter().map(|d| &d.text).collect::<Vec<_>>());
        let hidden: Vec<String> = days.iter().filter(|d| d.rect.max.y > d.clip.max.y).map(|d| format!("{} at {:?}", d.text, d.rect)).collect();
        assert!(hidden.is_empty(), "{size:?}: below the pane's edge ({:?}): {hidden:?}", head.clip);
    }
}

/// The main Month view and the side date navigator carry ISO-8601 week numbers in the gutter,
/// once for each Monday-starting row.
#[test]
fn month_views_show_iso_week_numbers() {
    let (mut a, _) = app("month-week-numbers");
    // One month beside the calendar: a second has week 44 as well.
    a.session.prefs.months_fit = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "month"}));
    // Off by default, as before: the week has no extra gutter until the user asks.
    for _ in 0..2 {
        let _ = drawn_with(&ctx, &mut a, egui::vec2(1280.0, 800.0), vec![]);
    }
    let off = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    assert!(!off.iter().any(|text| text.as_str() == "40"), "week numbers start hidden: {off:?}");

    a.run("calendar.weekNumbers", json!({"on": true}));
    for _ in 0..3 {
        let _ = drawn_with(&ctx, &mut a, egui::vec2(1280.0, 800.0), vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    // October 2026's six Monday-based rows run from week 40 to week 45. Both the side
    // navigator and the main Month view draw each of them.
    for week in 40..=45 {
        let shown = texts.iter().filter(|text| text.as_str() == week.to_string()).count();
        assert_eq!(shown, 2, "week {week} in the navigator and Month view: {texts:?}");
    }
    // In the Month view, on its week's line of day numbers, as the navigator's are: week 41 beside
    // Monday the 5th (it was halfway down the row, below them).
    let drawn = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    let week = drawn.iter().filter(|d| d.text == "41").max_by(|x, y| x.rect.left().total_cmp(&y.rect.left())).expect("week 41 in the Month view");
    let monday = drawn
        .iter()
        .filter(|d| d.text == "5" && d.rect.left() > week.rect.right() && d.rect.left() < week.rect.right() + 60.0)
        .min_by(|x, y| (x.rect.center().y - week.rect.center().y).abs().total_cmp(&(y.rect.center().y - week.rect.center().y).abs()))
        .expect("Monday the 5th beside it");
    assert!((monday.rect.center().y - week.rect.center().y).abs() < 1.0, "on the day numbers' line: week {:?}, day {:?}", week.rect, monday.rect);

    a.run("calendar.weekNumbers", json!({"on": false}));
    for _ in 0..2 {
        let _ = drawn_with(&ctx, &mut a, egui::vec2(1280.0, 800.0), vec![]);
    }
    let hidden = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    assert!(!hidden.iter().any(|text| text.as_str() == "40"), "week numbers hide again");
}

/// Issue #215: a month after its day takes the form a language gives it there, Russian's and
/// Slovak's genitive (`четверг, 17 декабря 2026`), the month alone as it was (`Декабрь 2026`),
/// the others as before; and the message list's date headings start with a capital, a weekday's
/// too (`Понедельник`, under `Сегодня`), as a heading does.
#[test]
fn a_month_in_a_date_and_a_weekday_heading() {
    let dec17 = days_from_civil(2026, 12, 17);
    let lang = |code: &str| crate::i18n::set_current(crate::i18n::Lang::from_code(code).unwrap());
    lang("ru");
    assert_eq!(crate::calendar::long_date(dec17), "четверг, 17 декабря 2026");
    assert_eq!(crate::calendar::month_name(12), "Декабрь", "alone");
    assert_eq!((crate::calendar::date_month_name(5), crate::calendar::month_name(5)), ("мая", "Май"));
    assert_eq!(crate::i18n::heading(tl!("Monday")), "Понедельник");
    lang("sk");
    assert_eq!(crate::calendar::long_date(dec17), "štvrtok 17. decembra 2026");
    lang("cs");
    assert_eq!(crate::calendar::long_date(dec17), "čtvrtek 17. prosince 2026");
    lang("hr");
    assert_eq!(crate::calendar::long_date(dec17), "četvrtak, 17. prosinca 2026.");
    lang("tr");
    assert_eq!(crate::i18n::heading("ikindi"), "İkindi");
    for code in ["fr", "es", "nl", "pt-br", "it"] {
        lang(code);
        assert_eq!(crate::calendar::long_date(dec17), long_date_as_it_was(dec17), "{code}");
    }

    lang("ru");
    let (mut a, _) = app("ru-headings");
    let ctx = egui::Context::default();
    // Mail from Monday (NOW is a Wednesday): under a weekday's heading.
    let store = a.session.store.clone().unwrap();
    let mut inbox = store.load_folder("sample", "INBOX").unwrap();
    let key = MessageKey { account: "sample".into(), folder: "INBOX".into(), validity: inbox.validity, uid: 9971 };
    let raw = b"From: Ana <ana@studio.example>\r\nSubject: Monday's cut\r\n\r\nHi";
    inbox.messages.insert(0, mailcraft_engine::mime::summary_from_full(raw, key, Default::default(), 0, NOW - 2 * 86_400).into());
    store.save_folder("sample", "INBOX", &inbox).unwrap();
    a.session.apply(MailEvent::FolderChanged { account: "sample".into(), folder: "INBOX".into() });
    a.run("folder.open", json!({"account": "sample", "folder": "INBOX"}));
    a.ui.language = "ru".into();
    let headings: Vec<&'static str> =
        a.session.rows().iter().filter_map(|r| if let mailcraft_engine::Row::Header(h) = r { Some(*h) } else { None }).collect();
    let mut drawn = Vec::new();
    for _ in 0..3 {
        drawn = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    let weekdays = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    let shown: Vec<&String> = drawn.iter().filter(|d| headings.iter().any(|h| weekdays.contains(h) && d.to_lowercase() == tl_ru(h))).collect();
    assert!(!shown.is_empty(), "a weekday heading in the list: {headings:?}");
    assert!(shown.iter().all(|d| d.chars().next().is_some_and(char::is_uppercase)), "{shown:?}");
}

/// A weekday as Russian writes it inside a sentence.
fn tl_ru(day: &str) -> String {
    let ru = ["понедельник", "вторник", "среда", "четверг", "пятница", "суббота", "воскресенье"];
    let en = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    en.iter().position(|d| *d == day).and_then(|i| ru.get(i)).map(|s| s.to_string()).unwrap_or_default()
}

/// The month view's events show their titles whole: in boxes 17 points tall, the text started 2
/// points down and its lower part was cut off at the box's edge ("Storyboard" read "Storvboard",
/// in the system's font, whose lines are taller).
#[test]
fn the_month_view_shows_whole_lines_in_its_events() {
    let (mut a, _) = app("month-chips");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "month"}));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        let _ = drawn_with(&ctx, &mut a, size, vec![]);
    }
    let texts = drawn_with(&ctx, &mut a, size, vec![]);
    // The events' titles: each cut to its own box, a short one.
    let chips: Vec<&Drawn> =
        texts.iter().filter(|d| d.seen() && d.clip.height() < 40.0 && d.clip.width() < 200.0 && d.text.chars().any(char::is_alphabetic)).collect();
    assert!(!chips.is_empty(), "the sample's month has events");
    let font = crate::theme::regular(12.0);
    let row = ctx.fonts_mut(|f| f.row_height(&font));
    for c in chips {
        // A whole line, with room above and below it.
        assert!(c.clip.height() >= row + 2.0, "{:?}: a box {} tall for a line {row} tall", c.text, c.clip.height());
        assert!(c.rect.top() >= c.clip.top() && c.rect.top() + row <= c.clip.bottom() + 0.01, "{:?} at {:?} in {:?}", c.text, c.rect, c.clip);
    }
}

/// The month view names the month on its first day ("1 December"): a "1" alone was the first of
/// both months shown.
#[test]
fn the_month_view_names_a_months_first_day() {
    let (mut a, _) = app("month-first");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "month"}));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    let texts = drawn_strings(&ctx, &mut a, size);
    let firsts: Vec<&String> = texts.iter().filter(|t| t.starts_with("1 ") && t.split(' ').count() == 2).collect();
    assert!(!firsts.is_empty(), "{texts:?}");
}

/// The Schedule view's "Only work hours" starts where the header's **Today** does (it was 14
/// points further out, 2 from the pane's edge), and outside Mail the side pane's contents are 12
/// points in from the window's edge (6, closer than anything in the panes beside it).
#[test]
fn the_calendar_keeps_its_margins() {
    let (mut a, _) = app("cal-margins");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.view", json!({"mode": "schedule"}));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        let _ = drawn_text(&ctx, &mut a, size);
    }
    ctx.enable_accesskit();
    let all = named(&ctx, &mut a, size);
    let left = |name: &str| {
        let found = all.iter().find(|n| n.label.as_deref() == Some(tl!(name)) && n.rect.is_some());
        found.and_then(|n| n.rect).map(|r| r.min.x).unwrap_or_else(|| panic!("{name}"))
    };
    let (today, hours) = (left("Today"), left("Only work hours"));
    assert!((today - hours).abs() <= 1.0, "Today at {today}, Only work hours at {hours}");
    let link = left("Subscribe to a calendar…");
    assert!(link >= 12.0, "the side pane's link {link} from the window's edge");
}

/// Issue #206: the Day and Schedule views' heading starts with a capital where the language writes
/// a weekday small (`Понедельник, 30 ноября 2026`; it read `понедельник`), as the message list's
/// headings do since #215; the week's and the month's as they were.
#[test]
fn the_days_heading_starts_with_a_capital() {
    let (mut a, _) = app("ru-day-heading");
    let ctx = egui::Context::default();
    a.run("view.calendar", json!({}));
    a.run("calendar.goto", json!({"date": "2026-11-30"}));
    crate::i18n::set_current(crate::i18n::Lang::from_code("ru").unwrap());
    a.ui.language = "ru".into();
    let mut shown = Vec::new();
    for mode in ["schedule", "day", "week"] {
        a.run("calendar.view", json!({"mode": mode}));
        drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let drawn = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 800.0));
        let title = crate::calendar::title(&a.session);
        shown.push((title.clone(), drawn.contains(&title)));
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    let heading = "Понедельник, 30 ноября 2026".to_string();
    assert_eq!(shown, [(heading.clone(), true), (heading, true), ("30 ноября – 6 декабря 2026".to_string(), true)]);
}

/// A small month's weekday letters tell the days apart in every language: in Arabic they were all
/// ا (every day's name starts with the article, الاثنين), in Chinese all 周 or 週.
#[test]
fn a_small_months_letters_tell_the_days_apart() {
    for lang in crate::i18n::Lang::all() {
        crate::i18n::set_current(lang);
        let letters: std::collections::BTreeSet<String> =
            mailcraft_engine::model::dates::WEEKDAYS.iter().map(|d| crate::calendar::weekday_letter(d)).collect();
        assert!(letters.len() >= 4, "{}: {letters:?}", lang.code());
    }
    crate::i18n::set_current(crate::i18n::Lang::from_code("ar").unwrap_or(crate::i18n::Lang::EN));
    let arabic: Vec<String> = mailcraft_engine::model::dates::WEEKDAYS.iter().map(|d| crate::calendar::weekday_letter(d)).collect();
    assert_eq!(arabic.concat(), "نثرخجسح", "Monday to Sunday");
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Issue #444: with Sunday as the first day of the week, the Month view, its heading and the
/// side navigator start each week on Sunday, and October 2026 starts on Sunday 27 September.
#[test]
fn weeks_start_on_sunday_when_chosen() {
    let (mut a, _) = app("first-day-sunday");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("view.module", json!({"name": "calendar"}));
    a.run("calendar.goto", json!({"date": "2026-10-14"}));
    a.run("calendar.view", json!({"mode": "month"}));
    a.run("calendar.firstDay", json!({"day": 6}));
    let size = egui::vec2(1280.0, 800.0);
    for _ in 0..3 {
        let _ = drawn_with(&ctx, &mut a, size, vec![]);
    }
    let texts = drawn_text(&ctx, &mut a, size);
    // The Month view's heading: its weekdays' short names (the navigator's are letters).
    let head = |name: &str| texts.iter().find(|d| d.text == tl!(name)).map(|d| d.rect.center().x).unwrap_or_else(|| panic!("no {name}"));
    let heads: Vec<f32> = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"].into_iter().map(head).collect();
    assert!(heads.windows(2).all(|w| w[0] < w[1]), "Sunday to Saturday: {heads:?}");
    // The grid: 27 September (a Sunday) under Sunday, first; 4 October under it too.
    let cw = heads[1] - heads[0];
    let column = |r: &egui::Rect| ((r.left() - (heads[0] - cw / 2.0)) / cw).floor();
    let in_grid = |r: &egui::Rect| r.left() > heads[0] - cw / 2.0 && r.left() < heads[6] + cw / 2.0;
    let numbers: Vec<&Drawn> =
        texts.iter().filter(|d| in_grid(&d.rect) && d.text.split(' ').next().is_some_and(|n| n.parse::<u32>().is_ok())).collect();
    let top = numbers.iter().map(|d| d.rect.top()).fold(f32::MAX, f32::min);
    let first_row: Vec<(String, f32)> =
        numbers.iter().filter(|d| (d.rect.top() - top).abs() < 2.0).map(|d| (d.text.clone(), column(&d.rect))).collect();
    assert!(first_row.contains(&("27".to_string(), 0.0)), "27 September first: {first_row:?}");
    assert!(first_row.iter().any(|(n, c)| n.starts_with("1 ") && *c == 4.0), "1 October a Thursday: {first_row:?}");
    assert_eq!(a.session.cal_days().0, days_from_civil(2026, 9, 27));
    // The navigator's weekday letters start with Sunday's too: the first of them is Sunday's.
    let letters: Vec<&Drawn> = texts.iter().filter(|d| d.text.chars().count() <= 2 && d.rect.left() < heads[0] - 100.0).collect();
    let first_letter = letters
        .iter()
        .filter(|d| d.text == crate::calendar::weekday_letter("Sun") || d.text == crate::calendar::weekday_letter("Mon"))
        .min_by(|x, y| x.rect.left().total_cmp(&y.rect.left()));
    assert_eq!(first_letter.map(|d| d.text.clone()), Some(crate::calendar::weekday_letter("Sun")), "the navigator from Sunday");
}
