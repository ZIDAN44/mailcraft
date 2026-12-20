//! Issue #141: the Schedule view, a day's hours across with a row for each calendar shown, and
//! a time chosen there making a meeting with the people whose row it is.

use mailcraft_engine::model::Event as NetEvent;
use mailcraft_engine::model::ical::ShowAs;
use mailcraft_engine::model::pim::free_busy::{Busy, FreeBusyAnswer};
use mailcraft_engine::model::pim::{CalendarInfo, shared_calendar_id};

use super::*;

const ANA: &str = "ana@contoso.example";
/// Her, as a meeting's guests have her: a chip, nothing still being typed after it (issue #378).
const ANA_INVITED: &str = "ana@contoso.example; ";

fn texts(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) -> Vec<Drawn> {
    drawn_with(ctx, a, windows::layout::SIZE.with(std::cell::Cell::get), events)
}

fn at(drawn: &[Drawn], what: &str) -> egui::Rect {
    drawn.iter().find(|d| d.text == what && d.seen()).map(|d| d.rect).unwrap_or_else(|| {
        panic!("{what} drawn: {:?}", drawn.iter().map(|d| d.text.as_str()).collect::<Vec<_>>());
    })
}

/// Where a row's name is drawn: in the Schedule, right of the side pane (which names the
/// calendars too).
fn row(drawn: &[Drawn], name: &str) -> egui::Rect {
    let found = drawn.iter().filter(|d| d.text == name && d.seen()).max_by(|a, b| a.rect.min.x.total_cmp(&b.rect.min.x)).map(|d| d.rect);
    found.unwrap_or_else(|| panic!("{name}'s row"))
}

/// The Schedule view on the sample's day, with Ana's calendar (shared for its times alone)
/// beside the sample's own, her morning taken.
fn with_ana(name: &str) -> (MailApp, egui::Context, Vec<Drawn>) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    let account = a.session.accounts[0].config.id.clone();
    a.session.pim_mut(&account).calendars.push(CalendarInfo {
        id: shared_calendar_id(ANA),
        name: ANA.into(),
        read_only: true,
        free_busy: true,
        ..Default::default()
    });
    a.run("view.calendar", json!({}));
    a.run("calendar.view", json!({"mode": "schedule"}));
    let day = a.session.local_midnight(a.session.cal_days().0);
    let busy = vec![Busy { start: day + 8 * 3600, end: day + 9 * 3600, show_as: ShowAs::Busy, subject: "Budget".into(), ..Default::default() }];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, error: None, work: None }];
    a.session.apply(NetEvent::FreeBusy { account, from: day - 86_400, to: day + 2 * 86_400, answers });
    for _ in 0..2 {
        texts(&ctx, &mut a, vec![]);
    }
    let drawn = texts(&ctx, &mut a, vec![]);
    (a, ctx, drawn)
}

/// A drag with the primary button from `from` to `to`, a frame at each step.
fn drag(ctx: &egui::Context, a: &mut MailApp, from: egui::Pos2, to: egui::Pos2) {
    let press = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    texts(ctx, a, vec![Event::PointerMoved(from)]);
    texts(ctx, a, vec![press(from, true)]);
    for k in 1..=4 {
        let p = from + (to - from) * (k as f32 / 4.0);
        texts(ctx, a, vec![Event::PointerMoved(p)]);
    }
    texts(ctx, a, vec![press(to, false)]);
    texts(ctx, a, vec![]);
}

#[test]
fn each_calendar_shown_has_a_row_on_one_days_hours() {
    let (a, _, drawn) = with_ana("schedule-rows");
    let strings: Vec<&str> = drawn.iter().map(|d| d.text.as_str()).collect();
    // A row for all together, then each calendar's, Ana's among them, on the hours.
    for row in ["All together", ANA, "Budget", "09:00", "10:00"] {
        at(&drawn, row);
    }
    assert!(strings.contains(&"Schedule"), "the view's button: {strings:?}");
    let (d0, d1) = a.session.cal_days();
    assert_eq!(d1 - d0, 1, "one day");
    // The rows one under another, all together on top.
    assert!(at(&drawn, "All together").center().y < row(&drawn, ANA).center().y);
    // Her time taken on her row, at its hour.
    let (review, nine) = (at(&drawn, "Budget"), at(&drawn, "09:00"));
    assert!((review.center().y - row(&drawn, ANA).center().y).abs() < 20.0, "{review:?} {:?}", row(&drawn, ANA));
    assert!(review.max.x <= nine.min.x + 2.0, "08:00 – 09:00: {review:?} {nine:?}");
}

/// Dragged across free time on Ana's row: a meeting then, with her invited, in the account's
/// own calendar. On the row of all together: with everyone shown (Ana, the user's own calendars
/// inviting no one).
#[test]
fn a_time_dragged_across_makes_a_meeting_with_those_people() {
    let (mut a, ctx, drawn) = with_ana("schedule-meeting");
    // The hours' names stand just right of their line.
    let x = |h: &str| at(&drawn, h).min.x - 4.0;
    let y = row(&drawn, ANA).center().y;
    drag(&ctx, &mut a, egui::pos2(x("10:00") + 5.0, y), egui::pos2(x("11:00") - 5.0, y));
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("a meeting: {:?}", a.ui.dialog.as_ref().map(std::mem::discriminant)) };
    assert_eq!((f.start.as_str(), f.end.as_str()), ("10:00", "11:00"));
    assert_eq!(f.guests, ANA_INVITED);
    let (account, calendar, _) = &f.calendars[f.calendar];
    assert_eq!(account, &a.session.accounts[0].config.id);
    assert_ne!(calendar, &shared_calendar_id(ANA), "her calendar is hers");

    a.ui.dialog = None;
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let together = at(&drawn, "All together").center().y;
    click(&ctx, &mut a, egui::pos2(x("13:00") + 40.0, together));
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("a meeting") };
    assert_eq!((f.start.as_str(), f.end.as_str(), f.guests.as_str()), ("13:30", "14:00", ANA_INVITED), "a click: its half hour");
}

/// The Schedule view moves a day at a time.
#[test]
fn the_schedule_moves_a_day_at_a_time() {
    let (mut a, _, _) = with_ana("schedule-days");
    let (d0, _) = a.session.cal_days();
    a.run("calendar.goto", json!({"step": 1}));
    assert_eq!(a.session.cal_days(), (d0 + 1, d0 + 2));
}

/// Issue #185: each row shades the hours its owner doesn't work: the user's own, 08:00 to 17:00;
/// Ana's as her server gave them (09:00 to 17:00 an hour east, 08:00 to 16:00 here); all
/// together's where not everyone works.
#[test]
fn each_row_shades_the_hours_not_worked() {
    use mailcraft_engine::model::pim::work_hours::{WorkHours, WorkPeriod, WorkZone};
    let (mut a, ctx, _) = with_ana("schedule-work-hours");
    // A Wednesday.
    a.run("calendar.goto", json!({"date": "2026-11-04"}));
    let account = a.session.accounts[0].config.id.clone();
    let day = a.session.local_midnight(a.session.cal_days().0);
    let work = WorkHours { periods: vec![WorkPeriod { start: 9 * 60, ..Default::default() }], zone: WorkZone { bias: -60, ..Default::default() } };
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy: Vec::new(), error: None, work: Some(work) }];
    a.session.apply(NetEvent::FreeBusy { account, from: day - 86_400, to: day + 2 * 86_400, answers });
    texts(&ctx, &mut a, vec![]);
    let out = sized_frame(&ctx, &mut a, windows::layout::SIZE.with(std::cell::Cell::get), vec![]);
    let drawn = texts_in(&out.shapes);
    // The hours' places, from their names (just right of their line).
    let name = |h: &str| drawn.iter().find(|d| d.text == h).map(|d| d.rect.min.x - 4.0).unwrap();
    let w = name("10:00") - name("09:00");
    let hour = |x: f32| ((x - name("09:00")) / w + 9.0).round() as i64;
    let shade = if a.ui.tokens.dark { egui::Color32::from_black_alpha(70) } else { egui::Color32::from_black_alpha(13) };
    let shaded = |y: f32| {
        let mut hours: Vec<(i64, i64)> = out
            .shapes
            .iter()
            .filter_map(|s| match &s.shape {
                egui::Shape::Rect(r) if r.fill == shade && r.rect.min.y <= y && r.rect.max.y >= y => Some((hour(r.rect.min.x), hour(r.rect.max.x))),
                _ => None,
            })
            .collect();
        hours.sort_unstable();
        hours
    };
    let own = a.session.pim[&a.session.accounts[0].config.id].calendars.iter().find(|c| !c.free_busy).map(|c| c.name.clone()).unwrap();
    let own = if own.is_empty() || own == mailcraft_engine::model::pim::LOCAL { "Calendar".to_string() } else { own };
    assert_eq!(shaded(row(&drawn, &own).center().y), [(0, 8), (17, 24)], "the user's own");
    assert_eq!(shaded(row(&drawn, ANA).center().y), [(0, 8), (16, 24)], "Ana's");
    assert_eq!(shaded(at(&drawn, "All together").center().y), [(0, 8), (16, 24)], "when not everyone works");
}

/// Issue #186: Next free time finds when everyone shown is free and marks it; clicked, it's a
/// meeting then with them.
#[test]
fn the_next_free_time_is_marked_and_makes_the_meeting() {
    let (mut a, ctx, _) = with_ana("schedule-free-time");
    ctx.enable_accesskit();
    texts(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Next free time");
    let (from, to) = a.session.free_slot().unwrap_or_else(|| panic!("found: {:?}", a.session.notices));
    assert_eq!(to - from, 1800, "half an hour, as it starts");
    assert!(from >= a.session.clock.now);
    // In the day view, tall enough for every hour: marked, and clicked, the meeting.
    a.run("calendar.view", json!({"mode": "day"}));
    let size = egui::vec2(1200.0, 1600.0);
    for _ in 0..3 {
        sized_frame(&ctx, &mut a, size, vec![]);
    }
    let all = named(&ctx, &mut a, size);
    let at = all.iter().filter(|n| n.label.as_deref() == Some("Free for everyone")).find_map(Named::centre);
    let at = at.unwrap_or_else(|| panic!("marked: {:?}", all.iter().filter_map(Named::name).collect::<Vec<_>>()));
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for events in [vec![Event::PointerMoved(at)], vec![press(true)], vec![press(false)], vec![]] {
        sized_frame(&ctx, &mut a, size, events);
    }
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("a meeting: {:?}", a.ui.dialog.as_ref().map(std::mem::discriminant)) };
    assert_eq!(
        (f.start.as_str(), f.end.as_str(), f.guests.as_str()),
        (crate::calendar::hm(from, &a.session).as_str(), crate::calendar::hm(to, &a.session).as_str(), ANA_INVITED)
    );
    // Moved by hand, it's gone.
    a.ui.dialog = None;
    a.run("calendar.goto", json!({"step": 1}));
    assert_eq!(a.session.free_slot(), None);
}

/// Issue #206: Only work hours narrows the time line to the hours anyone shown works (here the
/// default, eight to five), whole hours; off, it's the whole day as before. Their meetings are
/// where they were.
#[test]
fn only_work_hours_narrows_the_day() {
    let (mut a, ctx, drawn) = with_ana("schedule-only-work-hours");
    assert!(drawn.iter().any(|d| d.text == "06:00"), "the whole day, at first");
    let switch = at(&drawn, "Only work hours");
    click(&ctx, &mut a, switch.center());
    assert!(a.session.prefs.schedule_work_hours, "switched on");
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    assert!(!drawn.iter().any(|d| d.text == "06:00" || d.text == "07:00"), "before work: not drawn");
    let hours: Vec<&Drawn> = drawn.iter().filter(|d| d.seen() && d.text.len() == 5 && d.text.as_bytes().get(2) == Some(&b':')).collect();
    let first = hours.iter().min_by(|x, y| x.rect.min.x.total_cmp(&y.rect.min.x)).map(|d| d.text.as_str());
    assert_eq!(first, Some("08:00"), "{:?}", hours.iter().map(|d| &d.text).collect::<Vec<_>>());
    let (review, nine) = (at(&drawn, "Budget"), at(&drawn, "09:00"));
    assert!(review.max.x <= nine.min.x + 2.0, "her 08:00 – 09:00 still there: {review:?} {nine:?}");
    // Issue #206: the nine hours across the pane, wider than the whole day's (60 points).
    let hour = at(&drawn, "10:00").min.x - nine.min.x;
    let last = hours.iter().map(|d| d.rect.max.x).fold(0.0, f32::max);
    assert!(hour > 60.0, "{hour}");
    assert!(last + hour > at(&drawn, "Schedule").max.x - 10.0, "to the pane's end: the last hour at {last}, {hour} wide");
}

/// Issue #206: a colleague's time too short for a word of its title is a plain block, no stub of
/// letters (`З…` for Занят, in ten people's rows); its title and time on hover. A title that fits
/// is drawn.
#[test]
fn time_too_short_for_its_title_is_a_plain_block() {
    let (mut a, ctx, _) = with_ana("schedule-plain-blocks");
    let account = a.session.accounts[0].config.id.clone();
    let day = a.session.local_midnight(a.session.cal_days().0);
    let block = |from: i64, to: i64, subject: &str| Busy {
        start: day + from,
        end: day + to,
        show_as: ShowAs::Busy,
        subject: subject.into(),
        ..Default::default()
    };
    let titles = ["Budget", "Занят", "Обучение персонала"];
    let busy =
        vec![block(8 * 3600, 9 * 3600, titles[0]), block(10 * 3600, 10 * 3600 + 1800, titles[1]), block(11 * 3600, 12 * 3600 + 1800, titles[2])];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, error: None, work: None }];
    a.session.apply(NetEvent::FreeBusy { account, from: day - 86_400, to: day + 2 * 86_400, answers });
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    assert!(!drawn.iter().any(|d| d.text.contains("Занят")), "a plain block");
    // The others in whole words, with "…" when more is left (`Обучение…`, never `Обуч…`), on
    // as many lines as they need (issue #432).
    let her = row(&drawn, ANA);
    let on_her_row: Vec<&Drawn> = drawn
        .iter()
        .filter(|d| d.seen() && d.rect.min.x > her.max.x && (d.rect.min.y - her.min.y).abs() < 12.0 && !d.text.is_empty() && d.text != ANA)
        .collect();
    assert_eq!(on_her_row.len(), 2, "{on_her_row:?}");
    for shown in on_her_row {
        let text = shown.text.replace('\n', " ");
        let words = text.strip_suffix('…').unwrap_or(&text);
        assert!(titles.iter().any(|t| *t == text || (t.starts_with(words) && t[words.len()..].starts_with(' '))), "{shown:?}");
        // All of it drawn: none of its letters left out for a "…" of the box's own.
        let font = crate::theme::regular(crate::sizes::CAPTION);
        let whole = ctx.fonts_mut(|f| f.layout_no_wrap(shown.text.clone(), font, egui::Color32::WHITE).size().x);
        assert!(shown.ink.width() >= whole - 2.0, "{shown:?}: {whole} wide");
    }
    // Its title and time on hover.
    let p = egui::pos2(at(&drawn, "10:00").min.x + 10.0, row(&drawn, ANA).center().y);
    let mut tip = texts(&ctx, &mut a, vec![Event::PointerMoved(p)]);
    for _ in 0..40 {
        tip = texts(&ctx, &mut a, vec![]);
    }
    assert!(tip.iter().any(|d| d.text == "Занят\n10:00 – 10:30"), "{:?}", tip.iter().map(|d| &d.text).collect::<Vec<_>>());
}

/// Issue #382: one's own meeting whose first word is too long for its box shows as much of that
/// word as fits, with "…", three letters at least (it was a plain block, a Russian day's meetings
/// mostly blank); fewer, a plain block still, as a colleague's time taken is.
#[test]
fn ones_own_meeting_shows_its_first_word_cut_short() {
    let (mut a, ctx, _) = with_ana("schedule-cut-word");
    let day = a.session.cal_days().0;
    let date = mailcraft_engine::model::dates::day_string(day);
    for (summary, start, end) in [("Синхронизация команды", "T10:00", "T11:00"), ("Обучение", "T12:00", "T12:10")] {
        a.session.run("event.create", &json!({"summary": summary, "start": format!("{date}{start}"), "end": format!("{date}{end}")})).unwrap();
    }
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let x = |h: &str| at(&drawn, h).min.x - 4.0;
    let in_hour = |d: &&Drawn, h: &str, next: &str| d.seen() && d.rect.min.x > x(h) && d.rect.max.x < x(next);
    let ten: Vec<&Drawn> = drawn.iter().filter(|d| in_hour(d, "10:00", "11:00") && d.text.ends_with('…')).collect();
    let [shown] = ten.as_slice() else { panic!("one title at 10:00: {:?}", drawn.iter().map(|d| &d.text).collect::<Vec<_>>()) };
    let letters = shown.text.strip_suffix('…').unwrap_or_default();
    assert!(letters.chars().count() >= 3 && "Синхронизация".starts_with(letters), "{shown:?}");
    // All of it drawn, in its box: none of its letters left out for a "…" of the box's own.
    let whole = ctx.fonts_mut(|f| f.layout_no_wrap(shown.text.clone(), crate::theme::regular(crate::sizes::CAPTION), egui::Color32::WHITE).size().x);
    assert!(shown.ink.width() >= whole - 2.0 && shown.ink.max.x < x("11:00"), "{shown:?}: {whole} wide");
    // Ten minutes: no room for three letters, a plain block.
    assert!(!drawn.iter().any(|d| in_hour(&d, "12:00", "13:00") && d.text.starts_with("Об")), "a plain block");
}

/// Issue #383: two events that overlap share their row's height; one that overlaps nothing keeps
/// all of it, its title drawn (one overlap made every event of the row half as tall). Issue
/// #432: the row is as tall as both their titles need, one over the other.
#[test]
fn only_events_that_overlap_share_their_rows_height() {
    let (mut a, ctx, _) = with_ana("schedule-lanes");
    let day = a.session.cal_days().0;
    let date = mailcraft_engine::model::dates::day_string(day);
    for (summary, start, end) in [("Grade", "T10:00", "T11:00"), ("Mix", "T10:30", "T11:30"), ("Colour", "T15:00", "T16:00")] {
        a.session.run("event.create", &json!({"summary": summary, "start": format!("{date}{start}"), "end": format!("{date}{end}")})).unwrap();
    }
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let own = row(&drawn, "Calendar");
    let alone = at(&drawn, "Colour");
    assert!((alone.center().y - own.center().y).abs() < 8.0, "on its row: {alone:?} {own:?}");
    // Those that overlap: each with its title, one over the other, in a row taller than one.
    let (grade, mix) = (at(&drawn, "Grade"), at(&drawn, "Mix"));
    assert!(grade.max.y <= mix.min.y + 1.0, "{grade:?} {mix:?}");
    assert!(mix.max.y - own.min.y > 34.0, "a taller row: {own:?} {mix:?}");
}

/// Frames at the window's own size after the form was drawn bigger (`drawn_strings`): centred
/// again, it has stopped moving before a click is aimed at it. With the craft-fonts fallbacks
/// built in, as CI builds, it moves for a frame longer than without.
fn settle(ctx: &egui::Context, a: &mut MailApp) {
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
}

/// Issue #277: a meeting's form shows its guests' times while it's written, as Outlook's
/// Scheduling Assistant: asked for as they're named, how many are free at its time, Next free
/// time moving it to when all are free (its length kept), and everyone's rows over its day.
#[test]
fn a_meetings_form_has_a_scheduling_assistant() {
    let (mut a, _) = app("assistant");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for p in a.session.pim.values_mut() {
        p.events.clear();
    }
    // The next Monday, 10:00 to 11:00.
    let today = a.session.clock.local_day(NOW);
    let monday = today + 7 - i64::from(mailcraft_engine::model::dates::weekday_index(today));
    let midnight = a.session.clock.midnight(monday);
    let at = |h: i64| midnight + h * 3600;
    let (ten, eleven) = (at(10), at(11));
    let mut d = Dialog::new_event(&a.session, Some(ten));
    if let Dialog::Event(f) = &mut d {
        f.summary = "Planning".into();
        f.guests = format!("Ana Lima <{ANA}>");
    }
    a.ui.dialog = Some(d);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.session.guest_times("sample", ANA), mailcraft_engine::GuestTimes::Asking, "asked for as named");
    let busy = vec![Busy { start: ten, end: eleven, show_as: ShowAs::Busy, ..Default::default() }];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, ..Default::default() }];
    a.session.apply(NetEvent::FreeBusy { account: "sample".into(), from: at(-24 * 7), to: at(24 * 14), answers });
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    assert!(texts.iter().any(|t| t == "1 of 2 free"), "{texts:?}");
    settle(&ctx, &mut a);
    click_named(&ctx, &mut a, "Next free time");
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::Event(f)) = a.ui.dialog.as_ref() else { panic!("the form stays") };
    let clock = a.session.clock;
    let moment =
        |date: &str, time: &str| mailcraft_engine::parse_local(&format!("{date}T{}", crate::pim_dialogs::time_param(time)), &clock).map(|(t, _)| t);
    assert_eq!((moment(&f.date, &f.start), moment(&f.end_date, &f.end)), (Some(eleven), Some(at(12))), "after Ana's hour, an hour long");
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    assert!(texts.iter().any(|t| t == "2 of 2 free"), "{texts:?}");
    settle(&ctx, &mut a);
    click_named(&ctx, &mut a, "Scheduling Assistant");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    for want in ["All together", "You", "Ana Lima", "Hide Scheduling Assistant"] {
        assert!(texts.iter().any(|t| t == want), "{want}: {texts:?}");
    }
    // The user's own address among the guests (issue #523): they have their row, "You", and no
    // other, whose times no server is asked for.
    if let Some(Dialog::Event(f)) = a.ui.dialog.as_mut() {
        f.guests = format!("Ana Lima <{ANA}>, Riley <riley@studio.example>");
    }
    let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    assert!(texts.iter().any(|t| t == "2 of 2 free") && !texts.iter().any(|t| t.contains("Asking their server")), "{texts:?}");
    // Open, it finds the next time too: all free now, so the half hour after.
    settle(&ctx, &mut a);
    click_named(&ctx, &mut a, "Next free time");
    frame(&ctx, &mut a, vec![]);
    let Some(Dialog::Event(f)) = a.ui.dialog.as_ref() else { panic!("the form stays") };
    assert_eq!(moment(&f.date, &f.start), Some(eleven + 1800));
}

/// Issue #318: in the Schedule view an event of one's own is dragged along its row to another
/// time, in quarter hours, as long as it was; its right edge to end later, its left to start
/// sooner. A colleague's time taken isn't dragged: across it, the time of a meeting with them is
/// chosen, as before.
#[test]
fn an_event_is_dragged_along_its_row_and_by_its_ends() {
    let (mut a, ctx, _) = with_ana("schedule-drag");
    let day = a.session.cal_days().0;
    let date = mailcraft_engine::model::dates::day_string(day);
    let made = a.session.run("event.create", &json!({"summary": "Grade", "start": format!("{date}T10:00"), "end": format!("{date}T11:00")})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let when = |a: &MailApp| a.session.find_event(&uid).map(|(_, e)| (e.event.start, e.event.end)).unwrap();
    let (start, end) = when(&a);
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    // The hours' lines, from their names (just right of their line); the row from the title.
    let x = |h: &str| at(&drawn, h).min.x - 4.0;
    let hour = x("11:00") - x("10:00");
    let y = at(&drawn, "Grade").center().y;
    // An hour later, from its middle.
    let from = egui::pos2(x("10:00") + hour / 2.0, y);
    drag(&ctx, &mut a, from, from + egui::vec2(hour, 0.0));
    assert_eq!(when(&a), (start + 3600, end + 3600), "an hour later, as long");
    assert!(a.ui.dialog.is_none(), "moved, not a new meeting");
    // Its right edge half an hour on: it ends at 12:30.
    drag(&ctx, &mut a, egui::pos2(x("12:00") - 3.0, y), egui::pos2(x("12:00") - 3.0 + hour / 2.0, y));
    assert_eq!(when(&a), (start + 3600, end + 5400), "ends later");
    // Its left edge a quarter of an hour back: it starts at 10:45.
    drag(&ctx, &mut a, egui::pos2(x("11:00") + 3.0, y), egui::pos2(x("11:00") + 3.0 - hour / 4.0, y));
    assert_eq!(when(&a), (start + 2700, end + 5400), "starts sooner");
    assert!(a.ui.dialog.is_none());

    // Ana's time taken stays where it is; dragged across, it's a meeting's time with her.
    let drawn = texts(&ctx, &mut a, vec![]);
    let review = at(&drawn, "Budget");
    let her = a.session.agenda(start - 3 * 3600, end).into_iter().filter(|i| i.busy_only).map(|i| (i.start, i.end)).collect::<Vec<_>>();
    drag(&ctx, &mut a, review.center(), review.center() + egui::vec2(hour, 0.0));
    let now = a.session.agenda(start - 3 * 3600, end).into_iter().filter(|i| i.busy_only).map(|i| (i.start, i.end)).collect::<Vec<_>>();
    assert_eq!(now, her, "hers, as it was");
    assert!(matches!(&a.ui.dialog, Some(Dialog::Event(f)) if f.guests == ANA_INVITED), "a meeting with her");
}

/// In Hebrew the Schedule runs from the right, as its calendar does: the rows' names and Only
/// work hours at the right, the day's hours going leftward from them, opened on the working day,
/// a time taken between its hours there. A time dragged across, an event dragged along its row
/// and by its ends go by the hours drawn (it all ran from the left, as in English).
#[test]
fn the_schedule_runs_from_the_right_in_hebrew() {
    let (mut a, ctx, _) = with_ana("schedule-rtl");
    a.ui.language = "he".into();
    let day = a.session.cal_days().0;
    let date = mailcraft_engine::model::dates::day_string(day);
    let made = a.session.run("event.create", &json!({"summary": "Grade", "start": format!("{date}T10:00"), "end": format!("{date}T11:00")})).unwrap();
    let uid = made["uid"].as_str().unwrap().to_string();
    let when = |a: &MailApp| a.session.find_event(&uid).map(|(_, e)| (e.event.start, e.event.end)).unwrap();
    let (start, end) = when(&a);
    for _ in 0..3 {
        texts(&ctx, &mut a, vec![]);
    }
    let drawn = texts(&ctx, &mut a, vec![]);
    // Where Hebrew's letters are (a right-to-left galley's rect starts at its right).
    let ink = |w: &str| drawn.iter().find(|d| d.text == w && d.seen()).map(|d| d.ink).unwrap_or_else(|| panic!("{w} drawn"));
    let together = ink(tl!("All together"));
    let (nine, ten) = (at(&drawn, "09:00"), at(&drawn, "10:00"));
    assert!(together.min.x > nine.max.x, "the names right of the hours: {together:?} {nine:?}");
    assert!(ten.max.x < nine.min.x, "10:00 left of 09:00: {ten:?} {nine:?}");
    assert!(!drawn.iter().any(|d| d.text == "00:00" && d.seen()), "opened on the working day, at the right");
    let only = ink(tl!("Only work hours"));
    assert!(only.min.x > nine.max.x, "Only work hours at the right: {only:?}");
    // Her 08:00 – 09:00, right of 09:00's line, which is right of its name.
    let budget = at(&drawn, "Budget");
    assert!(budget.min.x >= nine.max.x - 2.0, "08:00 – 09:00: {budget:?} {nine:?}");
    // Her row: the one level with her time taken.
    let y = budget.center().y;
    // The hours' lines, from their names (just left of their line).
    let x = |h: &str| at(&drawn, h).max.x + 4.0;
    let hour = x("10:00") - x("11:00");
    assert!(hour > 50.0, "{hour}");

    // An hour later: a step to the left.
    let gy = at(&drawn, "Grade").center().y;
    let from = egui::pos2(x("10:00") - hour / 2.0, gy);
    drag(&ctx, &mut a, from, from - egui::vec2(hour, 0.0));
    assert_eq!(when(&a), (start + 3600, end + 3600), "an hour later, as long");
    assert!(a.ui.dialog.is_none(), "moved, not a new meeting");
    // Its end at its left edge, half an hour on: it ends at 12:30.
    drag(&ctx, &mut a, egui::pos2(x("12:00") + 3.0, gy), egui::pos2(x("12:00") + 3.0 - hour / 2.0, gy));
    assert_eq!(when(&a), (start + 3600, end + 5400), "ends later");
    // Its start at its right edge, a quarter of an hour back: it starts at 10:45.
    drag(&ctx, &mut a, egui::pos2(x("11:00") - 3.0, gy), egui::pos2(x("11:00") - 3.0 + hour / 4.0, gy));
    assert_eq!(when(&a), (start + 2700, end + 5400), "starts sooner");
    assert!(a.ui.dialog.is_none());

    // 13:00 to 14:00 dragged across her row: a meeting with her then.
    drag(&ctx, &mut a, egui::pos2(x("13:00") - 5.0, y), egui::pos2(x("14:00") + 5.0, y));
    let Some(Dialog::Event(f)) = &a.ui.dialog else { panic!("a meeting: {:?}", a.ui.dialog.as_ref().map(std::mem::discriminant)) };
    assert_eq!((f.start.as_str(), f.end.as_str(), f.guests.as_str()), ("13:00", "14:00", ANA_INVITED));
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// In Hebrew a meeting's Scheduling Assistant runs from the right, as the Schedule view does: its
/// names at the right, the hours going leftward from them, and a click moves the meeting to the
/// time drawn there (it ran from the left, as in English).
#[test]
fn the_scheduling_assistant_runs_from_the_right_in_hebrew() {
    let (mut a, _) = app("assistant-rtl");
    a.ui.language = "he".into();
    a.session.prefs.animations = false;
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 1000.0)));
    let ctx = egui::Context::default();
    for p in a.session.pim.values_mut() {
        p.events.clear();
    }
    let today = a.session.clock.local_day(NOW);
    let monday = today + 7 - i64::from(mailcraft_engine::model::dates::weekday_index(today));
    let midnight = a.session.clock.midnight(monday);
    let at = |h: i64| midnight + h * 3600;
    let mut d = Dialog::new_event(&a.session, Some(at(10)));
    if let Dialog::Event(f) = &mut d {
        f.summary = "Planning".into();
        f.guests = format!("Ana Lima <{ANA}>");
        f.assist = true;
    }
    a.ui.dialog = Some(d);
    for _ in 0..4 {
        texts(&ctx, &mut a, vec![]);
    }
    let drawn = texts(&ctx, &mut a, vec![]);
    // Where the letters are (a right-to-left galley's rect starts at its right).
    let together = drawn.iter().rev().find(|d| d.text == tl!("All together") && d.clip.intersects(d.ink)).map(|d| d.ink).expect("all together");
    // The hours' names over the rows (the form's own times are elsewhere).
    let hour = |h: &str| {
        let over =
            |d: &&Drawn| d.text == h && d.clip.intersects(d.ink) && d.ink.center().y < together.min.y && d.ink.center().y > together.min.y - 30.0;
        drawn.iter().find(over).map(|d| d.ink).unwrap_or_else(|| panic!("{h} over the rows"))
    };
    let (ten, eleven) = (hour("10:00"), hour("11:00"));
    assert!(together.min.x > ten.max.x, "the names right of the hours: {together:?} {ten:?}");
    assert!(eleven.max.x < ten.min.x, "11:00 left of 10:00: {eleven:?} {ten:?}");
    // The hours' lines, just right of their names; a click three quarters into 13:00's hour.
    let line = |h: &str| hour(h).max.x + 3.0;
    let width = line("10:00") - line("11:00");
    click(&ctx, &mut a, egui::pos2(line("13:00") - width * 0.75, together.center().y));
    texts(&ctx, &mut a, vec![]);
    let Some(Dialog::Event(f)) = a.ui.dialog.as_ref() else { panic!("the form stays") };
    let clock = a.session.clock;
    let moment = mailcraft_engine::parse_local(&format!("{}T{}", f.date, crate::pim_dialogs::time_param(&f.start)), &clock).map(|(t, _)| t);
    assert_eq!(moment, Some(at(13) + 1800), "moved to the half hour clicked");
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 800.0)));
    crate::i18n::set_current(crate::i18n::Lang::EN);
}

/// Where an event form's title box, its Rooms… and Invite… buttons (those it has) and the button
/// at its last row's end (Cancel on Windows, Save elsewhere) end: (name, right edge), the title
/// box's first.
fn form_ends(ctx: &egui::Context, a: &mut MailApp) -> Vec<(String, f32)> {
    let all = named(ctx, a, egui::vec2(1280.0, 1000.0));
    let title = all
        .iter()
        .filter(|n| n.role == egui::accesskit::Role::TextInput && n.label.is_none())
        .filter_map(|n| n.rect)
        .filter(|r| r.width() > 400.0)
        .min_by(|x, y| x.top().total_cmp(&y.top()))
        .expect("the title box");
    let mut ends = vec![("title".to_string(), title.right())];
    for w in ["Rooms…", "Invite…", if crate::dialogs::MAIN_FIRST { "Cancel" } else { "Save" }] {
        if let Some(r) = all.iter().find(|n| n.label.as_deref() == Some(w)).and_then(|n| n.rect) {
            ends.push((w.to_string(), r.right()));
        }
    }
    ends
}

/// The Invite row ends where the form does: Invite… was laid out for less room than the button
/// takes (its words and 10 points a side, where a dialog's buttons have 12), so it ran 4 points
/// past the form's edge, and everything under it with it (the notes, Save and Cancel); with
/// Rooms… over it, 8. In Hebrew too, from the other side. The row's last button is the system's:
/// Cancel on Windows, Save on a Mac and Linux.
#[test]
fn the_invite_row_ends_where_the_form_does() {
    let (mut a, _) = app("invite-edge");
    a.session.prefs.animations = false;
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 1000.0)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    for lang in ["en", "he"] {
        a.ui.language = lang.into();
        crate::i18n::set_current(crate::i18n::Lang::from_code(lang).unwrap_or(crate::i18n::Lang::EN));
        let mut d = Dialog::new_event(&a.session, None);
        if let Dialog::Event(f) = &mut d {
            f.summary = "Planning".into();
            f.guests = format!("Ana Lima <{ANA}>");
        }
        a.ui.dialog = Some(d);
        settle(&ctx, &mut a);
        let all = named(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
        let title = all
            .iter()
            .filter(|n| n.role == egui::accesskit::Role::TextInput && n.label.is_none())
            .filter_map(|n| n.rect)
            .filter(|r| r.width() > 400.0)
            .min_by(|x, y| x.top().total_cmp(&y.top()))
            .expect("the title box");
        let book = all.iter().find(|n| n.label.as_deref() == Some(tl!("Invite…"))).and_then(|n| n.rect).expect("Invite…");
        let end = if crate::dialogs::MAIN_FIRST { tl!("Cancel") } else { tl!("Save") };
        let last = all.iter().find(|n| n.label.as_deref() == Some(end)).and_then(|n| n.rect).expect("the row's last button");
        // From the right in English, from the left in Hebrew: the button at the row's end.
        let (book_end, last_end, title_end) =
            if lang == "he" { (book.left(), last.left(), title.left()) } else { (book.right(), last.right(), title.right()) };
        assert!((book_end - title_end).abs() <= 0.5, "{lang}: Invite… {book:?}, the title box {title:?}");
        assert!((last_end - title_end).abs() <= 0.5, "{lang}: {end} {last:?}, the title box {title:?}");
    }
    crate::i18n::set_current(crate::i18n::Lang::EN);
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 800.0)));
}

/// Issue #293: Rooms… beside a meeting's place lists the rooms and equipment the account's server
/// has, as Outlook's: a room picked is a guest, and its name the place; equipment is a guest
/// alone. In the Scheduling Assistant their rows have a place's pin before their names, and the
/// meeting saved invites them as a room and as equipment. An account whose server lists none
/// has no button.
#[test]
fn a_room_is_picked_from_those_the_server_lists() {
    let (mut a, _) = app("rooms");
    a.session.prefs.animations = false;
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 1000.0)));
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let today = a.session.clock.local_day(NOW);
    let monday = today + 7 - i64::from(mailcraft_engine::model::dates::weekday_index(today));
    let ten = a.session.clock.midnight(monday) + 10 * 3600;
    let open = |a: &mut MailApp| {
        let mut d = Dialog::new_event(&a.session, Some(ten));
        if let Dialog::Event(f) = &mut d {
            f.summary = "Planning".into();
            f.guests = format!("Ana Lima <{ANA}>");
        }
        a.ui.dialog = Some(d);
    };
    open(&mut a);
    let shown = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    assert!(!shown.iter().any(|t| t == "Rooms…"), "a server that lists none: {shown:?}");
    a.session.pim_mut("sample").auto_schedule = true;
    a.session.pim_mut("sample").caldav_home = Some("https://dav.contoso.example/calendars/riley/".into());
    open(&mut a);
    settle(&ctx, &mut a);
    // Rooms… at its row's end, over Invite…, both where the form's title box ends.
    let ends = form_ends(&ctx, &mut a);
    assert!(ends.iter().all(|(_, x)| (x - ends[0].1).abs() <= 0.5), "{ends:?}");
    click_named(&ctx, &mut a, "Rooms…");
    frame(&ctx, &mut a, vec![]);
    let shown = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 1000.0));
    assert!(shown.iter().any(|t| t == "Finding rooms…"), "{shown:?}");
    assert!(a.session.directory.rooms.get("sample").is_some_and(|k| k.at.is_none()), "asked for");
    let room = |email: &str, name: &str, cutype: &str| mailcraft_engine::model::pim::rooms::Room {
        email: email.into(),
        name: name.into(),
        cutype: cutype.into(),
    };
    let rooms = vec![room("harbour@contoso.example", "Harbour room", "ROOM"), room("projector@contoso.example", "Projector", "RESOURCE")];
    a.session.apply(NetEvent::Rooms { account: "sample".into(), rooms, error: None });
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Harbour room");
    frame(&ctx, &mut a, vec![]);
    let form = |a: &MailApp| match a.ui.dialog.as_ref() {
        Some(Dialog::Event(f)) => (f.guests.clone(), f.location.clone()),
        _ => panic!("the form stays"),
    };
    let (guests, place) = form(&a);
    let invited = |g: &str| mailcraft_engine::model::addr::parse_list(g).unwrap().into_iter().map(|x| x.email).collect::<Vec<_>>();
    assert_eq!((invited(&guests), place.as_str()), (vec![ANA.to_string(), "harbour@contoso.example".to_string()], "Harbour room"), "{guests}");
    settle(&ctx, &mut a);
    click_named(&ctx, &mut a, "Rooms…");
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Projector (equipment)");
    frame(&ctx, &mut a, vec![]);
    let (guests, place) = form(&a);
    assert!(guests.contains("Projector <projector@contoso.example>"), "{guests}");
    assert_eq!(place, "Harbour room", "equipment isn't a place");

    // The Scheduling Assistant: the room's name a pin's width further in than a person's.
    if let Some(Dialog::Event(f)) = a.ui.dialog.as_mut() {
        f.assist = true;
    }
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let drawn = texts(&ctx, &mut a, vec![]);
    let name = |w: &str| drawn.iter().rev().find(|d| d.text == w && d.seen()).map(|d| d.rect).unwrap_or_else(|| panic!("{w}'s row"));
    let (person, harbour) = (name("Ana Lima"), name("Harbour room"));
    assert!(harbour.min.x - person.min.x > 15.0, "the pin before the room: {person:?} {harbour:?}");

    // Saved: a room and equipment, the server to answer for them.
    let Some(Dialog::Event(f)) = a.ui.dialog.as_ref() else { panic!("the form stays") };
    let made = a.session.run("event.create", &f.params()).unwrap();
    let uid = made["uid"].as_str().unwrap();
    let kinds: Vec<(String, String)> =
        a.session.find_event(uid).unwrap().1.event.attendees.iter().map(|x| (x.email.clone(), x.cutype.clone())).collect();
    assert_eq!(
        kinds,
        [
            (ANA.to_string(), String::new()),
            ("harbour@contoso.example".to_string(), "ROOM".to_string()),
            ("projector@contoso.example".to_string(), "RESOURCE".to_string())
        ]
    );
    windows::layout::SIZE.with(|s| s.set(egui::vec2(1280.0, 800.0)));
}

/// The row of all together is darker where Ana's meeting is, and clear where everyone is free.
#[test]
fn all_together_shows_the_time_taken() {
    let (mut a, ctx, _) = with_ana("schedule-taken");
    let out = sized_frame(&ctx, &mut a, windows::layout::SIZE.with(std::cell::Cell::get), vec![]);
    let drawn = texts_in(&out.shapes);
    let y = at(&drawn, "All together").center().y;
    let busy = a.ui.tokens.accent.gamma_multiply(0.75);
    let taken = |hour: &str| {
        let p = egui::pos2(at(&drawn, hour).min.x + 6.0, y);
        out.shapes.iter().any(|s| matches!(&s.shape, egui::Shape::Rect(r) if r.fill == busy && r.rect.contains(p)))
    };
    assert!(taken("08:00") && !taken("20:00"));
}

/// Issue #432: an event's title shows on as many lines as it needs (four at most), in a box as
/// tall as that takes; every calendar's row is as tall as the tallest, so they line up (they were
/// each their own titles' height), all together's as it was.
#[test]
fn a_rows_height_is_what_its_titles_need() {
    let (mut a, ctx, _) = with_ana("schedule-tall-rows");
    let sam = "sam@studio.example";
    let account = a.session.accounts[0].config.id.clone();
    let calendar = CalendarInfo { id: shared_calendar_id(sam), name: sam.into(), read_only: true, free_busy: true, ..Default::default() };
    a.session.pim_mut(&account).calendars.push(calendar);
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let top = |drawn: &[Drawn], name: &str| row(drawn, name).min.y;
    let tops = |drawn: &[Drawn]| ["All together", "Calendar", ANA, sam].map(|n| top(drawn, n));
    let before = tops(&drawn);
    // Another of the sample's own between its Calendar and Ana's: two rows there, one to Sam's.
    let alike = |t: [f32; 4]| ((t[2] - t[1]) - 2.0 * (t[3] - t[2])).abs() < 0.5;
    assert!(before[1] - before[0] < before[3] - before[2] && alike(before), "the calendars' rows as tall: {before:?}");
    // Ana's day, a long meeting's title with it.
    let day = a.session.local_midnight(a.session.cal_days().0);
    let title = "Quarterly planning review with the whole design team";
    let busy = vec![
        Busy { start: day + 8 * 3600, end: day + 9 * 3600, show_as: ShowAs::Busy, subject: "Budget".into(), ..Default::default() },
        Busy { start: day + 10 * 3600, end: day + 12 * 3600, show_as: ShowAs::Busy, subject: title.into(), ..Default::default() },
        // Another then, as long a title: the row two boxes tall.
        Busy { start: day + 10 * 3600, end: day + 12 * 3600, show_as: ShowAs::Busy, subject: format!("First {title}"), ..Default::default() },
    ];
    let answers = vec![FreeBusyAnswer { email: ANA.into(), busy, error: None, work: None }];
    a.session.apply(NetEvent::FreeBusy { account, from: day - 86_400, to: day + 2 * 86_400, answers });
    texts(&ctx, &mut a, vec![]);
    let drawn = texts(&ctx, &mut a, vec![]);
    let shown = drawn.iter().find(|d| d.seen() && d.text.starts_with("Quarterly")).expect("its title");
    assert!(shown.text.lines().count() >= 2, "on several lines: {shown:?}");
    assert!(title.starts_with(shown.text.replace('\n', " ").trim_end_matches('…')), "in whole words: {shown:?}");
    // Its box (what the title is drawn within) holds all its lines.
    assert!(shown.clip.max.y >= shown.ink.max.y && shown.clip.min.y <= shown.ink.min.y, "{shown:?}");
    let after = tops(&drawn);
    assert!(after[2] - 12.0 < shown.ink.min.y && shown.ink.max.y < after[3] + 12.0, "on Ana's row: {shown:?} {after:?}");
    assert_eq!(after[..2], before[..2], "all together's row as it was");
    assert!(after[2] - after[1] > before[2] - before[1] + 10.0 && alike(after), "every calendar's as tall as hers: {before:?} {after:?}");
}
