//! A day, a work week or a week on paper as the calendar shows it (issue #329): the hours down
//! one side, a column for each day under its date, each event where it falls and as long as it
//! lasts, side by side with those it overlaps, and the all-day ones in a band over the hours.

use super::*;

/// Days printed with their hours.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hours {
    pub days: Vec<HoursDay>,
    /// The hours shown: from `first` up to `last` (0 to 24), each labelled as the calendar
    /// labels it (`labels`, from `first`'s on).
    pub first: u32,
    pub last: u32,
    pub labels: Vec<String>,
    /// In a language read from the right: the first day at the right, the hours at the right.
    pub rtl: bool,
}

/// A day's column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HoursDay {
    pub heading: String,
    /// Its all-day events' titles.
    pub all_day: Vec<String>,
    pub events: Vec<HourEvent>,
}

/// An event at its time: from `start` to `end` (minutes since the day's midnight), in `lane` of
/// the `lanes` it and those it overlaps share.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HourEvent {
    pub start: u32,
    pub end: u32,
    pub lane: usize,
    pub lanes: usize,
    pub title: String,
    /// Under the title: its times and place.
    pub detail: String,
}

/// The hours' column, the heading's row, an all-day line, and the hours' room in all.
const GUTTER: f32 = 34.0;
const HEADING: f32 = 26.0;
const ALL_DAY: f32 = 11.0;
const GRID: f32 = 500.0;
/// Most hours tall an hour is (a short span of hours isn't stretched).
const HOUR_MAX: f32 = 40.0;
/// The shortest an event is drawn, and most all-day lines.
const SHORTEST: f32 = 10.0;
const ALL_DAY_LINES: usize = 4;
const LINE: [u8; 3] = [0xC8, 0xC8, 0xC8];
const FAINT: [u8; 3] = [0xE6, 0xE6, 0xE6];
const SHADE: [u8; 3] = [0xEE, 0xEE, 0xEE];
const EVENT: [u8; 3] = [0xE4, 0xEC, 0xF7];
const EDGE: [u8; 3] = [0x4A, 0x72, 0xB0];
const DIM: [u8; 3] = [0x5F, 0x5F, 0x5F];

fn run(text: &str, size: f32, bold: bool, color: Option<[u8; 3]>) -> Run {
    Run { text: text.to_string(), size: Some(size), bold, color, ..Default::default() }
}

impl Lay<'_, '_> {
    /// `h` laid out `width` wide from `x`, down from `*y` (which moves to under it).
    pub(super) fn hours(&self, h: &Hours, x: f32, width: f32, y: &mut f32, ops: &mut Vec<Op>) {
        let n = h.days.len().max(1);
        let span = h.last.saturating_sub(h.first).max(1);
        let hour = (GRID / span as f32).min(HOUR_MAX);
        let col = ((width - GUTTER) / n as f32).max(1.0);
        // Across from the left, or (`rtl`) mirrored: the hours at the right, the first day next.
        let at = |from: f32, w: f32| if h.rtl { x + width - from - w } else { x + from };
        let top = *y;
        // The dates over the days.
        for (i, d) in h.days.iter().enumerate() {
            let cx = GUTTER + col * i as f32;
            ops.push(Op::Fill { x: at(cx, col), y: top, w: col, h: HEADING, color: SHADE, radius: 0.0 });
            self.boxed(&[vec![run(&d.heading, 8.5, true, None)]], (at(cx + 3.0, col - 6.0), col - 6.0), (top + 2.0, HEADING - 2.0), ops);
        }
        // The all-day events, a band over the hours.
        let lines = h.days.iter().map(|d| d.all_day.len().min(ALL_DAY_LINES)).max().unwrap_or(0);
        let band = top + HEADING;
        for (i, d) in h.days.iter().enumerate() {
            let cx = GUTTER + col * i as f32;
            for (k, title) in d.all_day.iter().take(ALL_DAY_LINES).enumerate() {
                let ly = band + 1.0 + ALL_DAY * k as f32;
                ops.push(Op::Fill { x: at(cx + 1.0, col - 2.0), y: ly, w: col - 2.0, h: ALL_DAY - 1.0, color: EVENT, radius: 1.5 });
                self.boxed(&[vec![run(title, 7.0, false, None)]], (at(cx + 3.0, col - 6.0), col - 6.0), (ly, ALL_DAY - 1.0), ops);
            }
        }
        let grid = band + ALL_DAY * lines as f32 + if lines > 0 { 2.0 } else { 0.0 };
        let bottom = grid + hour * span as f32;
        // Each hour: its line across the days, its label beside it.
        for (k, hr) in (h.first..=h.last).enumerate() {
            let ly = grid + hour * k as f32;
            ops.push(Op::Fill { x: at(GUTTER, width - GUTTER), y: ly, w: width - GUTTER, h: 0.5, color: LINE, radius: 0.0 });
            if hr < h.last {
                ops.push(Op::Fill { x: at(GUTTER, width - GUTTER), y: ly + hour / 2.0, w: width - GUTTER, h: 0.3, color: FAINT, radius: 0.0 });
            }
            if let Some(label) = h.labels.get(k).filter(|_| hr < h.last) {
                self.boxed(&[vec![run(label, 7.0, false, Some(DIM))]], (at(0.0, GUTTER - 4.0), GUTTER - 4.0), (ly + 1.0, hour), ops);
            }
        }
        // The days' sides.
        for i in 0..=n {
            ops.push(Op::Fill { x: at(GUTTER + col * i as f32, 0.5), y: top, w: 0.5, h: bottom - top, color: LINE, radius: 0.0 });
        }
        // The events, where they fall.
        let first = h.first * 60;
        let end = h.last * 60;
        for (i, d) in h.days.iter().enumerate() {
            let cx = GUTTER + col * i as f32;
            for e in &d.events {
                let (s, f) = (e.start.clamp(first, end), e.end.clamp(first, end));
                if f <= s && !(e.start >= first && e.start < end) {
                    continue;
                }
                let lanes = e.lanes.max(1) as f32;
                let w = (col - 3.0) / lanes;
                let ex = cx + 1.5 + w * e.lane.min(e.lanes.saturating_sub(1)) as f32;
                let ey = grid + (s - first) as f32 / 60.0 * hour;
                let eh = ((f.saturating_sub(s)) as f32 / 60.0 * hour).max(SHORTEST).min(bottom - ey);
                ops.push(Op::Fill { x: at(ex, w - 1.0), y: ey, w: w - 1.0, h: eh, color: EVENT, radius: 1.5 });
                // Its edge on the side the day starts from.
                let edge = if h.rtl { ex + w - 3.0 } else { ex };
                ops.push(Op::Fill { x: at(edge, 2.0), y: ey, w: 2.0, h: eh, color: EDGE, radius: 0.0 });
                let mut text = vec![vec![run(&e.title, 7.5, true, None)]];
                if !e.detail.is_empty() {
                    text.push(vec![run(&e.detail, 6.5, false, Some(DIM))]);
                }
                self.boxed(&text, (at(ex + 3.5, w - 6.0), w - 6.0), (ey + 0.5, eh), ops);
            }
        }
        *y = bottom + 4.0;
    }

    /// `lines` wrapped in a box (`x`, `width`) from `top`, as many as fit in `height` (the first
    /// always).
    fn boxed(&self, lines: &[Vec<Run>], (x, width): (f32, f32), (top, height): (f32, f32), ops: &mut Vec<Op>) {
        let mut down = 0.0f32;
        let width = width.max(4.0);
        rich::lay(self.faces, lines, width, |_, row, rtl| {
            // As close as small text is set (a line's room is a body line's at least there).
            let lead = row.iter().map(|p| p.size).fold(0.0f32, f32::max) * 1.2;
            if down > 0.0 && down + lead > height {
                return false;
            }
            let used = row.iter().map(|p| p.x + p.width).fold(0.0f32, f32::max);
            let shift = if rtl { (width - used).max(0.0) } else { 0.0 };
            let line_top = top + down;
            let base = line_top + lead * 0.78;
            for mut p in row.into_iter().filter(|p| p.picture.is_none()) {
                p.x += x + shift;
                p.y = base;
                p.link = None;
                ops.push(Op::Text { top: line_top, bottom: line_top + lead, piece: p });
            }
            down += lead;
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Faces;

    fn day(events: Vec<HourEvent>) -> HoursDay {
        HoursDay { heading: "Thu 2026-10-15".into(), all_day: vec!["Poster".into()], events }
    }

    fn event(title: &str, (start, end): (u32, u32), (lane, lanes): (usize, usize)) -> HourEvent {
        HourEvent { start, end, lane, lanes, title: title.into(), detail: String::new() }
    }

    /// The fills `ops` hold, as (x, y, w, h).
    fn boxes(ops: &[Op], color: [u8; 3]) -> Vec<(f32, f32, f32, f32)> {
        ops.iter()
            .filter_map(|o| match o {
                Op::Fill { x, y, w, h, color: c, .. } if *c == color => Some((*x, *y, *w, *h)),
                _ => None,
            })
            .collect()
    }

    fn text_x(ops: &[Op], text: &str) -> f32 {
        ops.iter()
            .find_map(|o| match o {
                Op::Text { piece, .. } if piece.text == text => Some(piece.x),
                _ => None,
            })
            .unwrap_or(-1.0)
    }

    /// A day printed as the view shows it (it was a box of its events, no hours): each event
    /// where it falls, as long as it lasts, two that overlap side by side; the all-day one in a
    /// band over the hours; the hours beside the days, at the right in a language read so.
    #[test]
    fn events_at_their_hours() {
        let faces = Faces::helvetica();
        let lay = Lay { faces: &faces };
        let days = vec![day(vec![event("Farm", (9 * 60, 13 * 60), (0, 2)), event("Mix", (11 * 60, 12 * 60), (1, 2))])];
        let hours = |rtl: bool| Hours { days: days.clone(), first: 8, last: 18, labels: (8..18).map(|h| format!("{h:02}:00")).collect(), rtl };
        let mut ops = Vec::new();
        let mut y = 0.0;
        lay.hours(&hours(false), 0.0, 480.0, &mut y, &mut ops);
        let events = boxes(&ops, EVENT);
        // The all-day one first (in its band), then the two at their hours.
        assert_eq!(events.len(), 3, "{events:?}");
        let (band, farm, mix) = (events[0], events[1], events[2]);
        let hour = (GRID / 10.0).min(HOUR_MAX);
        let grid = HEADING + ALL_DAY + 2.0;
        assert!((farm.1 - (grid + hour)).abs() < 0.01 && (farm.3 - 4.0 * hour).abs() < 0.01, "9 to 13: {farm:?}");
        assert!((mix.1 - (grid + 3.0 * hour)).abs() < 0.01 && (mix.3 - hour).abs() < 0.01, "11 to 12: {mix:?}");
        assert!(mix.0 > farm.0 + farm.2 - 0.01 && (mix.2 - farm.2).abs() < 0.01, "side by side, as wide: {farm:?} {mix:?}");
        assert!(band.1 < grid && band.1 >= HEADING, "the band over the hours");
        assert!((y - (grid + 10.0 * hour + 4.0)).abs() < 0.01, "under the grid: {y}");
        assert!(text_x(&ops, "09:00") < farm.0, "the hours at the left");
        // From the right: the hours at the right, the first lane at the right.
        let mut ops = Vec::new();
        lay.hours(&hours(true), 0.0, 480.0, &mut 0.0, &mut ops);
        let events = boxes(&ops, EVENT);
        let (farm, mix) = (events[1], events[2]);
        assert!(mix.0 + mix.2 < farm.0 + 0.01, "the second lane left of the first: {farm:?} {mix:?}");
        assert!(text_x(&ops, "09:00") > farm.0 + farm.2, "the hours at the right");
    }
}
