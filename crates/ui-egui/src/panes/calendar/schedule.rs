//! The Schedule view (Outlook's, issue #141): a day's hours across, a row for each calendar
//! shown under all of them together, to see when several people are free at once, each row's
//! hours not worked shaded (issue #185; on all together's, when not everyone works). A time
//! chosen on a colleague's row (clicked, or dragged across) makes a meeting with them; on the
//! row of all together, with everyone shown; on one's own calendar, an event in it.

use mailcraft_engine::model::pim::shared_calendar_owner;

use super::*;

/// The width of an hour at least (wider when the hours shown fill less than the pane), the
/// height of a row at least (taller as its events' titles need, issue #432) and of the hours'
/// heading.
const HOUR_W: f32 = 60.0;
const ROW_H: f32 = 34.0;
/// The most lines of its title an event's box is made tall for.
const TITLE_LINES: usize = 4;
const HEAD: f32 = 24.0;
/// Events side by side in a row at most: the rest share the last lane.
const LANES: usize = 3;

/// A calendar shown: (account, id, name, colour).
type Cal = (String, String, String, CalColor);

/// A row: a calendar's, or (`None`) all of them together.
type Row = Option<Cal>;

pub(super) fn schedule(s: &Session, st: &mut UiState, ui: &mut Ui, items: &[AgendaItem], d0: i64, acts: &mut Vec<Action>) {
    let t = st.tokens;
    let cals = s.shown_calendars();
    if cals.is_empty() {
        ui.add_space(20.0);
        ui.vertical_centered(|ui| ui.label(RichText::new(tl!("Tick a calendar to show it here")).color(t.dim)));
        return;
    }
    let mut rows: Vec<Row> = Vec::new();
    if cals.len() > 1 {
        rows.push(None);
    }
    rows.extend(cals.iter().cloned().map(Some));
    let rtl = crate::i18n::current().rtl();
    let mut only = s.prefs.schedule_work_hours;
    // From where the interface's text starts, as the rows' names are.
    if crate::bidi::horizontal(ui, |ui| ui.checkbox(&mut only, tl!("Only work hours"))).inner.changed() {
        acts.push(Action::Run("calendar.scheduleWorkHours", json!({ "on": only })));
        // Right to left, shown from the day's start again: where it's scrolled to is counted
        // from the left.
        st.cal_scrolled[2] &= !rtl;
    }
    let (day0, day1) = (s.local_midnight(d0), s.local_midnight(d0 + 1));
    let (day0, day1) = if s.prefs.schedule_work_hours { work_window(s, &cals, day0, day1) } else { (day0, day1) };
    // The day's own length: a change of clocks makes it 23 or 25 hours.
    let hours = ((day1 - day0) as f32 / 3600.0).max(1.0);
    let items: Vec<&AgendaItem> = items.iter().filter(|it| !it.task && it.start < day1 && it.end.max(it.start + 1) > day0).collect();
    let label_w = (ui.available_width() * 0.28).clamp(90.0, 200.0);
    egui::ScrollArea::vertical().auto_shrink(false).id_salt("schedule-rows").show(ui, |ui| {
        // The names at the start, the hours going on from them: from the right in Arabic and
        // Hebrew, as the calendar's days do.
        ui.with_layout(crate::bidi::row_from_start(egui::Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            // The hours shown across the pane's width when they're fewer than fill it (Only work
            // hours): wider boxes, so more titles fit (issue #206: nine hours took half of it,
            // and ten people's meetings were a letter or two each).
            let hour_w = ((ui.available_width() - label_w - 2.0) / hours).floor().max(HOUR_W);
            let heights = Rows::of(ui, &rows, &items, (day0, day1, hour_w));
            let height = HEAD + heights.total();
            let (names, _) = ui.allocate_exact_size(vec2(label_w, height), Sense::hover());
            row_names(s, &t, ui, names, &rows, &heights);
            let mut scroll = egui::ScrollArea::horizontal().id_salt("schedule-hours").auto_shrink([false, true]);
            // Opened on the working day the first time it's shown (the whole day's). Right to
            // left, the day starts at the right: scrolled from the left to there.
            if !st.cal_scrolled[2] && (rtl || !s.prefs.schedule_work_hours) {
                let into = if s.prefs.schedule_work_hours { 0.0 } else { hour_w * 7.5 };
                let offset = if rtl { (hour_w * hours - ui.available_width() - into).max(0.0) } else { into };
                scroll = scroll.horizontal_scroll_offset(offset);
                st.cal_scrolled[2] = true;
            }
            scroll.show(ui, |ui| {
                // From the scrolled area's left, whichever way the row runs (right to left, it
                // ran out past the area's left edge, and was scrolled to its end).
                let grid = ui
                    .with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
                        ui.allocate_exact_size(vec2(hour_w * hours, height), Sense::hover()).0
                    })
                    .inner;
                let day = Day { day0, day1, grid, hour_w, m: crate::bidi::Mirror::new(grid) };
                off_hours_rows(s, &t, ui, &day, &rows, &heights);
                hour_lines(s, &t, ui, &day, &heights);
                for (k, row) in rows.iter().enumerate() {
                    let r = heights.rect(grid, k);
                    choose_time(s, &t, ui, &day, r, (row, &spoken_empty(s, d0, Some(&row_label(s, &rows, row)))), &cals, acts);
                    match row {
                        None => together(&t, ui, &day, r, &items),
                        Some((account, id, ..)) => {
                            let mine: Vec<&AgendaItem> = items.iter().copied().filter(|it| it.account == *account && it.calendar == *id).collect();
                            row_items(s, &t, ui, &day, r, &mine, acts);
                        }
                    }
                }
                // The time found free for everyone (issue #186), across every row.
                if let Some((from, to)) = s.free_slot().filter(|(a, b)| *a < day.day1 && *b > day.day0) {
                    let r = day.span(from, to, grid.min.y + HEAD..=grid.max.y, 0.0).shrink2(vec2(1.0, 2.0));
                    if let Some(slot) = marked_slot(s, &t, ui, r, ("free-slot", 0, 0)) {
                        acts.push(slot);
                    }
                }
                now_line(s, &t, ui, &day);
            });
        });
    });
}

/// The hours anyone in `cals` works between `day0` and `day1` (issue #206), in whole hours: from
/// the earliest start to the latest end; the whole day when no one works then.
fn work_window(s: &Session, cals: &[Cal], day0: i64, day1: i64) -> (i64, i64) {
    let spans: Vec<(i64, i64)> = cals.iter().flat_map(|(account, id, ..)| s.calendar_work_spans(account, id, day0, day1)).collect();
    let (Some(from), Some(to)) = (spans.iter().map(|(a, _)| *a).min(), spans.iter().map(|(_, b)| *b).max()) else { return (day0, day1) };
    let from = day0 + (from.max(day0) - day0) / 3600 * 3600;
    let to = (day0 + (to.min(day1) - day0 + 3599) / 3600 * 3600).min(day1);
    if to > from { (from, to) } else { (day0, day1) }
}

/// The day on screen: where it starts and ends, the hours' area and an hour's width. Places are
/// worked out as for left to right and drawn through `m`: mirrored in a right-to-left interface
/// (Arabic, Hebrew), where the day starts at the right.
struct Day {
    day0: i64,
    day1: i64,
    grid: Rect,
    hour_w: f32,
    m: crate::bidi::Mirror,
}

impl Day {
    /// Where the moment `t` is, as for left to right.
    fn ltr_x(&self, t: i64) -> f32 {
        self.grid.min.x + (t.clamp(self.day0, self.day1) - self.day0) as f32 / 3600.0 * self.hour_w
    }

    /// Where the moment `t` is drawn.
    fn x(&self, t: i64) -> f32 {
        self.m.x(self.ltr_x(t))
    }

    /// The time from `a` to `b` over `y`, `least` wide at least, as drawn.
    fn span(&self, a: i64, b: i64, y: impl Into<egui::Rangef>, least: f32) -> Rect {
        let x0 = self.ltr_x(a);
        self.m.rect(Rect::from_x_y_ranges(x0..=self.ltr_x(b).max(x0 + least), y))
    }

    /// The half hour drawn at `x`, counted from the day's start.
    fn half(&self, x: f32) -> i64 {
        let last = ((self.day1 - self.day0) / 1800 - 1).max(0);
        (((self.m.x(x) - self.grid.min.x) / (self.hour_w / 2.0)).floor() as i64).clamp(0, last)
    }

    /// How far along a row `secs` later is drawn: leftward, right to left.
    fn along(&self, secs: i64) -> f32 {
        let x = secs as f32 / 3600.0 * self.hour_w;
        if self.m.on() { -x } else { x }
    }
}

/// A row's name: all together's, or its calendar's (whose, when two share a name).
fn row_label(s: &Session, rows: &[Row], row: &Row) -> String {
    let Some((account, id, name, _)) = row else { return tl!("All together").to_string() };
    let label = calendar_name(id, name);
    if rows.iter().flatten().filter(|(_, _, n, _)| n == name).count() > 1
        && let Some(a) = s.account(account)
    {
        return format!("{label} · {}", s.account_heading(&a.config.id));
    }
    label
}

/// The rows' names: all together, then each calendar in its colour (whose, when two share a
/// name).
fn row_names(s: &Session, t: &Tokens, ui: &mut Ui, names: Rect, rows: &[Row], heights: &Rows) {
    for (k, row) in rows.iter().enumerate() {
        let r = heights.rect(names, k);
        ui.painter().line_segment([r.left_bottom(), r.right_bottom()], egui::Stroke::new(1.0, t.border));
        let (label, c) = match row {
            None => (row_label(s, rows, row), t.dim),
            Some((.., c)) => (row_label(s, rows, row), color(*c, t)),
        };
        // Its colour at the row's start, the name after it: from the right, right to left. By a
        // tall row's top, as its events' titles start (issue #432).
        let r = r.with_max_y(r.min.y + ROW_H);
        let m = crate::bidi::Mirror::new(r);
        ui.painter().circle_filled(m.pos(pos2(r.min.x + 10.0, r.center().y)), 4.0, c);
        let text = r.with_min_x(r.min.x + 20.0).with_max_x(r.max.x - 6.0);
        let font = if row.is_none() { theme::semibold(crate::sizes::CAPTION) } else { theme::regular(crate::sizes::CAPTION) };
        let at = pos2(m.x(text.min.x), text.center().y);
        ui.painter().with_clip_rect(m.rect(text)).text(at, m.align(Align2::LEFT_CENTER), label, font, t.text);
    }
}

/// Each row's hours not worked, shaded: a calendar's owner's (a colleague's as their server gave
/// them, else the user's own); all together's, where not everyone works.
fn off_hours_rows(s: &Session, t: &Tokens, ui: &mut Ui, day: &Day, rows: &[Row], heights: &Rows) {
    let of = |(account, id, ..): &Cal| s.calendar_work_spans(account, id, day.day0, day.day1);
    let everyone = rows.iter().flatten().map(of).reduce(|a, b| overlap(&a, &b)).unwrap_or_default();
    for (k, row) in rows.iter().enumerate() {
        let work = match row {
            Some(cal) => of(cal),
            None => everyone.clone(),
        };
        let y = heights.rect(day.grid, k).y_range();
        for (a, b) in outside(&work, day.day0, day.day1) {
            ui.painter().rect_filled(day.span(a, b, y, 0.0), 0.0, off_hours(t));
        }
    }
}

/// The hours' names on top, their lines down every row, the rows' lines across.
fn hour_lines(s: &Session, t: &Tokens, ui: &mut Ui, day: &Day, heights: &Rows) {
    let g = day.grid;
    let hours = ((day.day1 - day.day0) / 3600).max(1);
    for h in 0..=hours {
        let x = g.min.x + day.hour_w * h as f32;
        let line = day.m.x(x);
        ui.painter().line_segment([pos2(line, g.min.y + HEAD), pos2(line, g.max.y)], egui::Stroke::new(1.0, t.border));
        if h < hours {
            // The local hour the line stands at: the day may start later (Only work hours).
            let hour = s.clock.local(day.day0.saturating_add(h.saturating_mul(3600))).rem_euclid(86_400) / 3600;
            let at = crate::i18n::date(&mailcraft_engine::model::dates::hour_label(u32::try_from(hour).unwrap_or(0), s.clock.style));
            // After its line, the way the hours go.
            let name = pos2(day.m.x(x + 4.0), g.min.y + HEAD / 2.0);
            ui.painter().text(name, day.m.align(Align2::LEFT_CENTER), at, theme::regular(crate::sizes::CAPTION), t.faint);
        }
    }
    for y in heights.lines(g) {
        ui.painter().line_segment([pos2(g.min.x, y), pos2(g.max.x, y)], egui::Stroke::new(1.0, t.border));
    }
}

/// A row's empty time: the half hour under the pointer lights up; clicked, or dragged across,
/// it's the time of a new meeting (or event). `name` is what a screen reader is told of it.
#[expect(clippy::too_many_arguments, reason = "the row, its place and the calendars a meeting invites, each its own")]
fn choose_time(s: &Session, t: &Tokens, ui: &mut Ui, day: &Day, r: Rect, (row, name): (&Row, &str), cals: &[Cal], acts: &mut Vec<Action>) {
    let id = ui.scope_id().with(("schedule-row", row.as_ref().map(|(a, c, ..)| (a.clone(), c.clone()))));
    let resp = ui.interact(r, id, Sense::click_and_drag());
    crate::widgets::named(ui, &resp, name, true, None);
    if pressed_without_pointer(&resp) {
        acts.push(new_meeting(s, at_nine(s, s.clock.local_day(day.day0)), row, cals));
        return;
    }
    let slot = |a: i64, b: i64| day.span(day.day0 + a * 1800, day.day0 + (b + 1) * 1800, r.y_range(), 0.0);
    // Where a drag began, kept while it lasts: the pointer's own record of it is gone by the
    // frame it's let go in.
    if resp.drag_started()
        && let Some(p) = ui.input(|i| i.pointer.press_origin()).or(resp.interact_pointer_pos())
    {
        ui.data_mut(|d| d.insert_temp(id, day.half(p.x)));
    }
    // The half hours from where it was pressed to where the pointer is, in order.
    let range = || {
        let at = day.half(resp.interact_pointer_pos()?.x);
        let from = if resp.clicked() { at } else { ui.data(|d| d.get_temp::<i64>(id)).unwrap_or(at) };
        Some((from.min(at), from.max(at)))
    };
    if resp.dragged()
        && let Some((a, b)) = range()
    {
        ui.painter().rect_filled(slot(a, b).shrink(1.0), 2.0, t.accent.gamma_multiply(0.25));
    } else if let Some(p) = resp.hover_pos() {
        let h = day.half(p.x);
        ui.painter().rect_filled(slot(h, h).shrink(1.0), 2.0, t.hover_row);
    }
    let chosen = if resp.drag_stopped() || resp.clicked() { range() } else { None };
    if let Some((a, b)) = chosen {
        let (from, to) = (day.day0 + a * 1800, day.day0 + (b + 1) * 1800);
        acts.push(new_meeting(s, (from, to), row, cals));
    }
}

/// A new event over `when` from a row: on a colleague's row, a meeting with them; on the row of
/// all together, with everyone whose calendar is shown; on the user's own calendar, an event
/// in it.
pub(super) fn new_meeting(s: &Session, when: (i64, i64), row: &Row, cals: &[Cal]) -> Action {
    let mine: Vec<String> = s.accounts.iter().map(|a| a.config.email.to_ascii_lowercase()).collect();
    let people = |list: &mut dyn Iterator<Item = &Cal>| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for (_, id, ..) in list {
            if let Some(e) = shared_calendar_owner(id).filter(|e| !mine.contains(&e.to_string()))
                && !out.iter().any(|o| o == e)
            {
                out.push(e.to_string());
            }
        }
        out
    };
    let (calendar, guests) = match row {
        None => (None, people(&mut cals.iter())),
        Some(cal) => {
            let guests = people(&mut std::iter::once(cal));
            // A colleague's calendar is theirs: the meeting goes in the account's own.
            let id = if guests.is_empty() { cal.1.as_str() } else { "" };
            (Some((cal.0.as_str(), id)), guests)
        }
    };
    Action::Dialog(Dialog::Event(Box::new(crate::pim_dialogs::EventForm::between(s, when, calendar, &guests))))
}

/// The row of all together: every calendar's time taken, darker where it's busy, purple where
/// someone is away, faint where it's only tentative; free time left clear.
fn together(t: &Tokens, ui: &mut Ui, day: &Day, r: Rect, items: &[&AgendaItem]) {
    let mut taken: Vec<&&AgendaItem> = items.iter().filter(|it| it.show_as != ShowAs::Free && it.status != "CANCELLED").collect();
    // Tentative under busy under away, so the strongest shows where they overlap.
    let weight = |it: &AgendaItem| match it.show_as {
        ShowAs::OutOfOffice => 3,
        ShowAs::Busy => 2,
        _ => 1,
    };
    taken.sort_by_key(|it| weight(it));
    for it in taken {
        let bar = day.span(it.start, it.end.max(it.start + 60), r.min.y + 6.0..=r.max.y - 6.0, 2.0);
        let c = match it.show_as {
            ShowAs::OutOfOffice => AWAY,
            ShowAs::Busy => t.accent,
            _ => t.accent.gamma_multiply(0.4),
        };
        let tentative = it.show_as == ShowAs::Tentative || it.status == "TENTATIVE" || it.needs_reply;
        ui.painter().rect_filled(bar, 2.0, if tentative { c.gamma_multiply(0.35) } else { c.gamma_multiply(0.75) });
    }
}

/// A calendar's events on its row, in lanes where they overlap: those that overlap one another,
/// directly or through others, share the row's height, the rest have all of it, as Outlook draws
/// them (issue #383: one overlap made every event of the day half as tall). A click opens one (a
/// colleague's time taken opens nothing).
fn row_items(s: &Session, t: &Tokens, ui: &mut Ui, day: &Day, r: Rect, items: &[&AgendaItem], acts: &mut Vec<Action>) {
    let mut sorted: Vec<&AgendaItem> = items.to_vec();
    sorted.sort_by_key(|it| (it.start, -(it.end - it.start)));
    // Each taken as long as it's drawn: a minute, 6 points wide, at least.
    let least = ((6.0 / day.hour_w.max(1.0) * 3600.0) as i64).max(60);
    for (it, lane, lanes) in mailcraft_engine::side_by_side(&sorted, least) {
        let (lane, h) = (lane.min(LANES - 1), (r.height() - 4.0) / lanes.clamp(1, LANES) as f32);
        let (x0, x1) = (day.ltr_x(it.start), day.ltr_x(it.end.max(it.start + 60)));
        let cr = day.m.rect(Rect::from_min_size(pos2(x0 + 1.0, r.min.y + 2.0 + h * lane as f32), vec2((x1 - x0 - 2.0).max(6.0), h - 1.0)));
        // Dragged along its row to another time, and by its left and right edges to start or
        // end then (issue #318), as in the other views; not all day (it moves by days), nor a
        // colleague's time taken; one in a calendar that can't be changed is copied alone.
        let grip = if it.all_day { moving::Grip::None } else { moving::grip(s, it) };
        let resp = chip(s, ui, t, cr, it, &shown_title(ui, cr, it), grip);
        let when = if it.all_day { tl!("All day").to_string() } else { format!("{} – {}", hm(it.start, s), hm(it.end, s)) };
        let tip = if it.location.is_empty() { format!("{}\n{when}", title_of(it)) } else { format!("{}\n{when} · {}", title_of(it), it.location) };
        let resp = resp.on_hover_text(tip);
        let ends = moving::Edges {
            across: true,
            leftward: day.m.on(),
            at: &|at: i64| day.x(at),
            hour: day.hour_w,
            ends: (it.start >= day.day0, it.end <= day.day1),
            label: &|a: i64, b: i64| format!("{} – {}", hm(a, s), hm(b, s)),
        };
        let edge_clicked = grip == moving::Grip::Moves && moving::edges(ui, t, it, cr, &ends, acts);
        if (resp.clicked() || edge_clicked)
            && let Some(a) = open(s, it)
        {
            acts.push(a);
        }
        if let Some(drag) = moving::dragged(ui, &resp, cr, grip) {
            let by = moving::quarters((drag.top_left.x - cr.min.x) / day.along(3600) * 3600.0);
            let ghost = cr.translate(vec2(day.along(by), 0.0));
            moving::ghost(ui, t, ghost, &format!("{} – {}", hm(it.start + by, s), hm(it.end + by, s)));
            if drag.done
                && let Some(a) = moving::moved(ui, s, it, by)
            {
                acts.push(a);
            }
        }
    }
}

/// The fewest letters of a word cut short that are worth showing (issue #382): fewer, as `З…`, told
/// nothing (issue #206).
const CUT_LETTERS: usize = 3;

/// An event's title on its row as far as it fits in whole words, on a line of the box, with "…"
/// after them when more is left (issue #206: ten people's meetings were boxes cut to a letter or
/// two, `З…` for Занят). Where not even its first word fits: one's own as much of that word as
/// fits, with "…", when that's three letters at least, as Outlook cuts it (issue #382: long first
/// words, as Russian's, left most of a day's meetings blank); else, and a colleague's time taken,
/// a plain block, its title and time on hover.
fn shown_title(ui: &Ui, cr: Rect, it: &AgendaItem) -> String {
    let font = theme::regular(crate::sizes::CAPTION);
    let line = ui.fonts_mut(|f| f.row_height(&font));
    if cr.height() < line + 2.0 {
        return String::new();
    }
    // On as many lines as the box holds (a row as tall as its titles need, issue #432).
    let lines = (((cr.height() - 4.0) / line.max(1.0)).floor() as usize).clamp(1, TITLE_LINES);
    let whole = title_lines(ui, cr.width(), it, lines);
    if !whole.is_empty() {
        return whole.join("\n");
    }
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), Color32::PLACEHOLDER).size().x <= title_room(cr.width(), it);
    (!it.busy_only).then(|| cut_word(&title_of(it), &fits)).flatten().unwrap_or_default()
}

/// The room for an event's title in a box `w` wide, as `chip` leaves it: its colour strip, and
/// a private one's lock.
fn title_room(w: f32, it: &AgendaItem) -> f32 {
    w - if it.privacy != Privacy::Public && w > 30.0 { 25.0 } else { 11.0 }
}

/// An event's title in whole words on at most `lines` lines of a box `w` wide, by the rule the
/// printed day and week cut their events' titles by; none where not even its first word fits.
fn title_lines(ui: &Ui, w: f32, it: &AgendaItem, lines: usize) -> Vec<String> {
    let font = theme::regular(crate::sizes::CAPTION);
    let room = title_room(w, it);
    let fits = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), Color32::PLACEHOLDER).size().x <= room;
    mailcraft_engine::whole_words(&title_of(it), lines, false, fits)
}

/// Each row's height (issue #432): as tall as its events' titles need, up to [`TITLE_LINES`]
/// lines a box, events side by side sharing it as [`row_items`] draws them; [`ROW_H`] at least,
/// as every row was. The calendars' are all the tallest's, so the rows line up; all together's,
/// which has no titles, is [`ROW_H`].
struct Rows(Vec<f32>);

impl Rows {
    fn of(ui: &Ui, rows: &[Row], items: &[&AgendaItem], (day0, day1, hour_w): (i64, i64, f32)) -> Rows {
        let line = ui.fonts_mut(|f| f.row_height(&theme::regular(crate::sizes::CAPTION)));
        let least = ((6.0 / hour_w.max(1.0) * 3600.0) as i64).max(60);
        let along = |t: i64| (t.clamp(day0, day1) - day0) as f32 / 3600.0 * hour_w;
        let heights = rows.iter().map(|row| {
            let Some((account, id, ..)) = row else { return ROW_H };
            let mut mine: Vec<&AgendaItem> = items.iter().copied().filter(|it| it.account == *account && it.calendar == *id).collect();
            mine.sort_by_key(|it| (it.start, -(it.end - it.start)));
            let need = mailcraft_engine::side_by_side(&mine, least).into_iter().map(|(it, _, lanes)| {
                let w = (along(it.end.max(it.start + 60)) - along(it.start) - 2.0).max(6.0);
                let lines = title_lines(ui, w, it, TITLE_LINES).len().max(1);
                // A box's lines, 4 points over them and some under, a point between boxes; the
                // row's 4 points round them.
                (lines as f32 * line + 7.0) * lanes.clamp(1, LANES) as f32 + 4.0
            });
            need.fold(ROW_H, f32::max).ceil()
        });
        let tallest = heights.fold(ROW_H, f32::max);
        Rows(rows.iter().map(|r| if r.is_some() { tallest } else { ROW_H }).collect())
    }

    /// The rows' height together.
    fn total(&self) -> f32 {
        self.0.iter().sum()
    }

    /// Row `k`'s place across `area` (under the hours' heading).
    fn rect(&self, area: Rect, k: usize) -> Rect {
        let top: f32 = self.0.iter().take(k).sum();
        let h = self.0.get(k).copied().unwrap_or(ROW_H);
        Rect::from_min_size(pos2(area.min.x, area.min.y + HEAD + top), vec2(area.width(), h))
    }

    /// Where the lines between rows go, over `area`: the top of each, and the last one's bottom.
    fn lines(&self, area: Rect) -> impl Iterator<Item = f32> + '_ {
        std::iter::once(0.0)
            .chain(self.0.iter().scan(0.0, |y, h| {
                *y += h;
                Some(*y)
            }))
            .map(move |y| area.min.y + HEAD + y)
    }
}

/// As much of `title`'s first word as fits with "…" after it, when that's [`CUT_LETTERS`] at
/// least. No more than 200 letters are tried: a word of a thousand marks of no width would be
/// laid out a thousand times a frame.
fn cut_word(title: &str, fits: &impl Fn(&str) -> bool) -> Option<String> {
    let word = title.split_whitespace().next()?;
    let mut kept = String::new();
    let mut letters = 0;
    for c in word.chars().take(200) {
        kept.push(c);
        if !fits(&format!("{kept}…")) {
            kept.pop();
            break;
        }
        letters += 1;
    }
    (letters >= CUT_LETTERS).then(|| format!("{kept}…"))
}

/// Now, down every row, when the day shown is today.
fn now_line(s: &Session, t: &Tokens, ui: &mut Ui, day: &Day) {
    let now = s.clock.now;
    if now >= day.day0 && now < day.day1 {
        let x = day.x(now);
        ui.painter().line_segment([pos2(x, day.grid.min.y + HEAD), pos2(x, day.grid.max.y)], egui::Stroke::new(2.0, t.danger));
        ui.painter().circle_filled(pos2(x, day.grid.min.y + HEAD), 4.0, t.danger);
    }
}
