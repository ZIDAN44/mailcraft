//! A meeting's Scheduling Assistant, a page of its form (issues #277, #525), as Outlook has one:
//! over the meeting's day and as many after it as fit side by side, a row of everyone together, one for the user and one for each guest, their
//! times taken drawn as the Schedule view draws them (#141), the hours they don't work shaded
//! (#206), and the meeting's own time across them all. A click moves the meeting there, its
//! length kept. The guests' times come from the account's server (#242), asked for by the form.

use mailcraft_engine::GuestTimes;

use super::showing::AWAY;
use super::*;

/// A row's height, each heading's (the days', the hours' under it), and the names' column's
/// width.
const ROW_H: f32 = 26.0;
const LINE: f32 = 20.0;
const HEAD: f32 = 2.0 * LINE;
const NAMES_W: f32 = 140.0;
/// The narrowest an hour is drawn: as many days as that leaves room for, a week at most (the
/// guests' times are asked for that far past the meeting's day).
const HOUR_W: f32 = 22.0;
const DAYS_MAX: i64 = 7;
/// What's kept under it for the line over the form's buttons.
const FOOT: f32 = 24.0;

/// The days drawn side by side, each the same hours long, within `grid`.
struct Days {
    /// Each day's first moment and last, as drawn.
    spans: Vec<(i64, i64)>,
    grid: Rect,
}

impl Days {
    fn width(&self) -> f32 {
        self.grid.width() / self.spans.len().max(1) as f32
    }

    /// What's drawn of `a..b`: where it starts and ends in each day it's in.
    fn within(&self, a: i64, b: i64) -> impl Iterator<Item = (f32, f32)> + '_ {
        let w = self.width();
        self.spans.iter().enumerate().filter(move |(_, (d0, d1))| a < *d1 && b > *d0).map(move |(k, (d0, d1))| {
            let span = (d1 - d0).max(1) as f32;
            let x = |t: i64| self.grid.min.x + w * k as f32 + (t.clamp(*d0, *d1) - d0) as f32 / span * w;
            (x(a), x(b))
        })
    }

    /// The moment drawn at `x`.
    fn at(&self, x: f32) -> Option<i64> {
        let past = (x - self.grid.min.x) / self.width();
        let (d0, d1) = self.spans.get(past.max(0.0) as usize)?;
        Some(d0 + (past.fract() * (d1 - d0) as f32) as i64)
    }
}

/// The meeting being written, as the assistant needs it.
pub(crate) struct Meeting<'a> {
    /// The account whose server is asked for the guests' times.
    pub account: &'a str,
    /// Its guests: (name shown, address).
    pub guests: &'a [(String, String)],
    /// The addresses (lower case) of the rooms and equipment among them (issue #293): their rows
    /// marked with a place's pin.
    pub rooms: &'a [String],
    pub start: i64,
    pub end: i64,
    /// The meeting being moved, its own time not taken.
    pub uid: Option<&'a str>,
}

/// What a row shows: its name, its times taken, the hours worked (`None`: not known), why its
/// times aren't there (still coming, or can't be had), and whether it's a room's.
struct Row {
    name: String,
    taken: Vec<(i64, i64, ShowAs)>,
    work: Option<Vec<(i64, i64)>>,
    missing: Option<String>,
    /// The times shown that its known times don't reach (asked for, not come yet): not free.
    unknown: Vec<(i64, i64)>,
    room: bool,
}

/// The rows: the user's, then each guest's, over `day0..day1`.
fn rows(s: &Session, m: &Meeting<'_>, (day0, day1): (i64, i64)) -> Vec<Row> {
    let mine = s
        .agenda(day0, day1)
        .into_iter()
        .filter(|it| !it.busy_only && it.show_as != ShowAs::Free && it.status != "CANCELLED" && Some(it.uid.as_str()) != m.uid)
        .map(|it| (it.start, it.end.max(it.start + 60), it.show_as))
        .collect();
    let mut out = vec![Row {
        name: tl!("You").to_string(),
        taken: mine,
        work: Some(s.work_spans(day0, day1)),
        missing: None,
        unknown: Vec::new(),
        room: false,
    }];
    for (name, email) in m.guests {
        let name = if name.is_empty() { email.clone() } else { name.clone() };
        let room = m.rooms.iter().any(|r| r.eq_ignore_ascii_case(email));
        out.push(match s.guest_times(m.account, email) {
            GuestTimes::Known { from, to, busy, work } => Row {
                unknown: [(day0, from.min(day1)), (to.max(day0), day1)].into_iter().filter(|(a, b)| a < b).collect(),
                name,
                taken: busy
                    .iter()
                    .filter(|b| b.start < day1 && b.end > day0 && b.show_as != ShowAs::Free)
                    .map(|b| (b.start, b.end, b.show_as))
                    .collect(),
                work: work.map(|w| w.spans(day0, day1)),
                missing: None,
                room,
            },
            GuestTimes::Asking => {
                Row { name, taken: Vec::new(), work: None, missing: Some(tl!("Asking their server…").to_string()), unknown: Vec::new(), room }
            }
            GuestTimes::Unknown(why) => {
                let missing = Some(tf!("Their times can't be had: {why}", why = why));
                Row { name, taken: Vec::new(), work: None, missing, unknown: Vec::new(), room }
            }
        });
    }
    out
}

/// How many of the user and the guests are free for the meeting's time, and how many there are
/// (those whose times aren't known counted as free, as Next free time counts them).
pub(crate) fn free_count(s: &Session, m: &Meeting<'_>) -> (usize, usize) {
    let all = rows(s, m, (m.start, m.end.max(m.start + 60)));
    let free = all.iter().filter(|r| !r.taken.iter().any(|(a, b, _)| *a < m.end && *b > m.start)).count();
    (free, all.len())
}

/// The assistant: its rows over the meeting's day and those after it, down to the window's foot
/// in a window of its own. Returns a new start chosen by a click.
pub(crate) fn draw(ui: &mut Ui, s: &Session, t: &Tokens, m: &Meeting<'_>) -> Option<i64> {
    let day = s.clock.local_day(m.start);
    let midnight = s.clock.midnight(day);
    // Office hours, widened to the meeting's own (all of the day, when it ends on another).
    let hour = |t: i64| (t - midnight).div_euclid(3600);
    let overnight = s.clock.local_day(m.end.max(m.start + 1) - 1) > day;
    let first = if overnight { 0 } else { hour(m.start).clamp(0, 23).min(8) };
    let last = (hour(m.end.max(m.start + 1) - 1) + 1).clamp(1, 24).max(18);
    let width = ui.available_width().max(NAMES_W + 120.0);
    let shown = (((width - NAMES_W) / ((last - first) as f32 * HOUR_W)) as i64).clamp(1, DAYS_MAX);
    let spans: Vec<(i64, i64)> = (day..day + shown)
        .map(|d| {
            let (from, next) = (s.clock.midnight(d), s.clock.midnight(d + 1));
            // To the next midnight when it goes on to the day's end: a day of 23 or 25 hours, as
            // the clocks change, whole.
            // The hours by the day's own clock: 08:00 is 08:00 on the day the clocks go forward.
            let hour = |h: i64| s.clock.utc(d * 86_400 + h * 3600).clamp(from, next);
            let end = if last >= 24 { next } else { hour(last) };
            (hour(first), end.max(hour(first) + 3600))
        })
        .collect();
    let (day0, day1) = (spans.first()?.0, spans.last()?.1);
    let all = rows(s, m, (day0, day1));
    // The rows, and in its own window the days' lines on down to the form's foot.
    let used = ui.cursor().top() - ui.max_rect().top();
    let room = crate::dialogs::body_room(ui).filter(|_| crate::dialogs::in_a_window(ui)).map_or(0.0, |r| r - used - FOOT);
    let height = (HEAD + ROW_H * (all.len() + 1) as f32).max(room);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let grid = Rect::from_min_max(pos2(rect.min.x + NAMES_W, rect.min.y), rect.max);
    let days = Days { spans, grid };
    let foot = grid.min.y + HEAD + ROW_H * (all.len() + 1) as f32;
    let row_y = |k: usize| grid.min.y + HEAD + ROW_H * k as f32;
    let p = ui.painter_at(rect);
    // Placed as for left to right, drawn mirrored in a right-to-left interface (Arabic, Hebrew):
    // the names at the right, the hours going leftward from them, as the Schedule view's.
    let mm = crate::bidi::Mirror::new(rect);
    // The days' names, and the hours' and their lines: every hour named, or every second or
    // third where that's all there's room for.
    let caption = theme::regular(crate::sizes::CAPTION);
    // An hour as wide as in the longest day drawn (the clocks going back give one 25 hours).
    let hours = |(d0, d1): (i64, i64)| ((d1 - d0) / 3600).max(1);
    let hour_w = days.width() / days.spans.iter().map(|s| hours(*s)).max().unwrap_or(1) as f32;
    let widest = p.layout_no_wrap(crate::i18n::date(&dates::hour_label(10, s.clock.style)), caption.clone(), t.faint).size().x + 4.0;
    let every = [1, 2, 3, 4, 6].into_iter().find(|n| hour_w * *n as f32 >= widest).unwrap_or(12);
    for (k, (d, (d0, d1))) in (day..).zip(&days.spans).enumerate() {
        let left = grid.min.x + days.width() * k as f32;
        // Each hour where its time is drawn ([`Days::within`]), in a day as long as it is.
        let hour_w = days.width() / hours((*d0, *d1)) as f32;
        let name = crate::i18n::date(&dates::day_short(d, &s.clock));
        let at = pos2(mm.x(left + 3.0), grid.min.y + LINE / 2.0);
        p.text(at, mm.align(Align2::LEFT_CENTER), name, theme::semibold(crate::sizes::CAPTION), t.text);
        for h in 0..hours((*d0, *d1)) {
            let at = left + hour_w * h as f32;
            let (top, line) = if h == 0 { (grid.min.y, t.faint) } else { (grid.min.y + HEAD, t.border) };
            p.line_segment([pos2(mm.x(at), top), pos2(mm.x(at), grid.max.y)], egui::Stroke::new(1.0, line));
            if h % every == 0 {
                let local = u32::try_from(s.clock.local(d0 + h * 3600).rem_euclid(86_400) / 3600).unwrap_or(0);
                let label = crate::i18n::date(&dates::hour_label(local, s.clock.style));
                p.text(pos2(mm.x(at + 3.0), grid.min.y + LINE * 1.5), mm.align(Align2::LEFT_CENTER), label, caption.clone(), t.faint);
            }
        }
    }
    // Everyone together first, then each row.
    let names: Vec<(String, bool)> =
        std::iter::once((tl!("All together").to_string(), false)).chain(all.iter().map(|r| (r.name.clone(), r.room))).collect();
    for (k, (name, room)) in names.iter().enumerate() {
        let y = row_y(k);
        p.line_segment([pos2(rect.min.x, y), pos2(grid.max.x, y)], egui::Stroke::new(1.0, t.border));
        // A room's or equipment's row (issue #293): the place's pin before its name.
        let indent = if *room {
            let pin = Rect::from_center_size(pos2(rect.min.x + 11.0, y + ROW_H / 2.0), vec2(14.0, 14.0));
            crate::icons::paint(&p, mm.rect(pin), crate::icons::Icon::Location, t.dim);
            18.0
        } else {
            0.0
        };
        let text = Rect::from_min_max(pos2(rect.min.x + 4.0 + indent, y), pos2(rect.min.x + NAMES_W - 6.0, y + ROW_H));
        let font = if k == 0 { theme::semibold(crate::sizes::CAPTION) } else { theme::regular(crate::sizes::CAPTION) };
        p.with_clip_rect(mm.rect(text)).text(pos2(mm.x(text.min.x), text.center().y), mm.align(Align2::LEFT_CENTER), name, font, t.text);
    }
    for (k, row) in all.iter().enumerate() {
        let (y0, y1) = (row_y(k + 1), row_y(k + 2));
        if let Some(work) = &row.work {
            for (a, b) in outside(work, day0, day1).into_iter().flat_map(|(a, b)| days.within(a, b)) {
                p.rect_filled(mm.rect(Rect::from_min_max(pos2(a, y0), pos2(b, y1))), 0.0, off_hours(t));
            }
        }
        if let Some(why) = &row.missing {
            let r = Rect::from_min_max(pos2(grid.min.x, y0), pos2(grid.max.x, y1));
            let at = pos2(mm.x(r.left() + 6.0), r.center().y);
            p.text(at, mm.align(Align2::LEFT_CENTER), why, theme::regular(crate::sizes::CAPTION), t.faint);
            ui.interact(mm.rect(r), egui::Id::unique(("assist-missing", k)), Sense::hover()).on_hover_text(why);
        }
        for (a, b) in row.unknown.iter().flat_map(|(a, b)| days.within(*a, *b)) {
            let r = mm.rect(Rect::from_min_max(pos2(a, y0), pos2(b, y1)));
            p.rect_filled(r, 0.0, t.faint.gamma_multiply(0.25));
            ui.interact(r, egui::Id::unique(("assist-unknown", k, a as i64)), Sense::hover()).on_hover_text(tl!("Asking their server…"));
        }
        for (a, b, show_as) in &row.taken {
            days.within(*a, *b).for_each(|at| bar(&p, t, mm, at, (y0, y1), *show_as));
        }
    }
    // All together: everyone's time taken.
    let (y0, y1) = (row_y(0), row_y(1));
    for (a, b, show_as) in all.iter().flat_map(|r| r.taken.iter()) {
        days.within(*a, *b).for_each(|at| bar(&p, t, mm, at, (y0, y1), *show_as));
    }
    // The meeting, across every row.
    for (a, b) in days.within(m.start, m.end) {
        let band = mm.rect(Rect::from_min_max(pos2(a, row_y(0)), pos2(b.max(a + 2.0), foot)));
        p.rect_filled(band, 2.0, t.accent.gamma_multiply(0.18));
        p.rect_stroke(band, 2.0, egui::Stroke::new(2.0, t.accent), egui::StrokeKind::Inside);
    }
    p.line_segment([pos2(rect.min.x, foot), pos2(grid.max.x, foot)], egui::Stroke::new(1.0, t.border));
    // A click on the hours: the meeting moves there, to the half hour (read where it's drawn).
    let resp = resp.on_hover_text(tl!("Click a time to move the meeting there"));
    let at = resp.interact_pointer_pos().filter(|_| resp.clicked()).map(|p| mm.pos(p)).filter(|p| p.x >= grid.min.x && p.y >= grid.min.y + HEAD)?;
    let t0 = days.at(at.x)?;
    Some(t0 - (s.clock.local(t0)).rem_euclid(1800))
}

/// A time taken from `x0` to `x1` (as for left to right, drawn through `m`), in a row between
/// `y0` and `y1`: darker where busy, purple where away, faint where only tentative.
fn bar(p: &egui::Painter, t: &Tokens, m: crate::bidi::Mirror, (x0, x1): (f32, f32), (y0, y1): (f32, f32), show_as: ShowAs) {
    let c = match show_as {
        ShowAs::OutOfOffice => AWAY.gamma_multiply(0.75),
        ShowAs::Busy => t.accent.gamma_multiply(0.75),
        _ => t.accent.gamma_multiply(0.3),
    };
    p.rect_filled(m.rect(Rect::from_min_max(pos2(x0, y0 + 5.0), pos2(x1.max(x0 + 2.0), y1 - 5.0))), 2.0, c);
}
