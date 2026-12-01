//! The single-line list's columns (issue #345), as Outlook's compact list has them: a header
//! naming each over the rows, a click on a name arranging the list by it (again: the other way),
//! the border between two dragged to make one wider (a double click: back to its own width), and
//! a right-click choosing which are shown. The rows lay their parts out in the same columns.

use mailcraft_engine::{Arrange, COLUMN_WIDTH, ListColumn};

use super::*;

/// The header's height: a pane's control.
pub(super) const HEADER_ROW_H: f32 = crate::sizes::PANE_CONTROL_H;

/// The gap between two columns, where the border between them is dragged.
const GAP: f32 = crate::sizes::GAP_S;

/// The least the subject keeps before the other columns give way: room to read some of it, and
/// for a row's buttons under the pointer.
const FLEX_LEAST: f32 = 120.0;

/// The least the sender keeps when it's made narrower for the subject.
const FROM_LEAST: f32 = 60.0;

/// The columns left out of a list too narrow for all of them, the first first, before the
/// sender is made narrower. The sender and the subject never are; the time is last
/// ([`Columns::lay_out`]).
const GIVE_WAY: [ListColumn; 5] = [ListColumn::Size, ListColumn::Categories, ListColumn::Importance, ListColumn::Attachment, ListColumn::Flag];

/// A column as laid out: from `x0` to `x1`, points from where a row's text starts, left to right
/// (mirrored as it's drawn in a right-to-left interface).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub(crate) col: ListColumn,
    pub(crate) x0: f32,
    pub(crate) x1: f32,
}

impl Span {
    pub(crate) fn width(self) -> f32 {
        self.x1 - self.x0
    }
}

/// The columns shown, as laid out over a list's width, and the one that takes what the others
/// leave (the subject; the sender when the subject is hidden).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Columns {
    pub(crate) spans: Vec<Span>,
    pub(crate) flex: ListColumn,
}

/// A border being dragged: the column it makes wider or narrower, that column's width as the drag
/// began and now; `done` once let go (its width is in the settings from the next frame on).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ColumnDrag {
    pub(crate) col: ListColumn,
    pub(crate) from: f32,
    pub(crate) width: f32,
    pub(crate) done: bool,
}

impl Columns {
    /// The columns shown over `width` points (a row's, from where its text starts to where it
    /// ends), each as wide as it was dragged or its own width, `live` the one being dragged. Too
    /// narrow for all of them, the subject gives way first, down to its least, then a column made
    /// wider than its own goes back to it, then columns are left out ([`GIVE_WAY`]), then the
    /// sender is made narrower, and last the time is left out. They never overlap: what's left
    /// for the subject is never less than nothing.
    pub(crate) fn lay_out(s: &Session, p: &egui::Painter, width: f32, live: Option<(ListColumn, f32)>) -> Columns {
        let chosen = &s.prefs.list_columns;
        let mut shown: Vec<ListColumn> = ListColumn::ALL.into_iter().filter(|c| chosen.shown(*c)).collect();
        // Never both hidden (the settings see to it); here too, whatever the settings say.
        if !shown.contains(&ListColumn::From) && !shown.contains(&ListColumn::Subject) {
            shown.push(ListColumn::Subject);
            shown.sort();
        }
        let flex = if shown.contains(&ListColumn::Subject) { ListColumn::Subject } else { ListColumn::From };
        let width = if width.is_finite() { width.max(0.0) } else { 0.0 };
        let (least, most) = (f32::from(*COLUMN_WIDTH.start()), f32::from(*COLUMN_WIDTH.end()));
        let own = |c: ListColumn| own_width(c, s, p, width);
        let mut cols: Vec<(ListColumn, f32)> = shown
            .iter()
            .map(|&c| {
                let dragged = live.filter(|(l, _)| *l == c).map(|(_, w)| w);
                let w = dragged.or_else(|| chosen.widths.get(&c).map(|w| f32::from(*w))).unwrap_or_else(|| own(c));
                (
                    c,
                    if c == flex {
                        0.0
                    } else if w.is_finite() {
                        w.clamp(least, most)
                    } else {
                        own(c)
                    },
                )
            })
            .collect();
        let taken = |cols: &[(ListColumn, f32)]| cols.iter().map(|(_, w)| *w).sum::<f32>() + GAP * cols.len().saturating_sub(1) as f32;
        let short = |cols: &[(ListColumn, f32)]| FLEX_LEAST - (width - taken(cols));
        // The column being dragged grows only into the room the subject has past its least: the
        // others stay as they are (in a list already short of room, it can still be made
        // narrower, and as wide as it was).
        let live = live.map(|(l, _)| l).filter(|l| *l != flex);
        if let Some(l) = live {
            let kept = chosen.widths.get(&l).map(|w| f32::from(*w)).unwrap_or_else(|| own(l)).clamp(least, most);
            let before: Vec<(ListColumn, f32)> = cols.iter().map(|&(c, w)| (c, if c == l { kept.min(w) } else { w })).collect();
            let over = short(&cols) - short(&before).max(0.0);
            if over > 0.0
                && let Some(w) = cols.iter_mut().find(|(c, _)| *c == l).map(|(_, w)| w)
            {
                *w = (*w - over).max(least);
            }
        }
        // Each column made wider than its own back toward it, then columns left out, then the
        // sender narrower, then the time left out (not the column being dragged: it stays where
        // the pointer is).
        let skip = |c: ListColumn| c == flex || Some(c) == live;
        let owns: Vec<f32> = cols.iter().map(|(c, _)| own(*c)).collect();
        for i in 0..cols.len() {
            let over = short(&cols);
            if over <= 0.0 {
                break;
            }
            let floor = owns.get(i).copied().unwrap_or(least);
            if let Some((c, w)) = cols.get_mut(i)
                && !skip(*c)
                && *w > floor
            {
                *w = (*w - over).max(floor);
            }
        }
        for c in GIVE_WAY {
            if short(&cols) <= 0.0 {
                break;
            }
            if !skip(c) {
                cols.retain(|(x, _)| *x != c);
            }
        }
        let over = short(&cols);
        if over > 0.0
            && let Some(w) = cols.iter_mut().find(|(c, _)| *c == ListColumn::From && !skip(*c)).map(|(_, w)| w)
        {
            *w = (*w - over).max(FROM_LEAST.min(*w));
        }
        if short(&cols) > 0.0 && !skip(ListColumn::Received) {
            cols.retain(|(x, _)| *x != ListColumn::Received);
        }
        let flex_w = (width - taken(&cols)).max(0.0);
        let mut x = 0.0;
        let spans = cols
            .into_iter()
            .map(|(col, w)| {
                let w = if col == flex { flex_w } else { w };
                let span = Span { col, x0: x, x1: x + w };
                x += w + GAP;
                span
            })
            .collect();
        Columns { spans, flex }
    }

    /// Where column `c` is, when it's shown.
    pub(crate) fn get(&self, c: ListColumn) -> Option<Span> {
        self.spans.iter().copied().find(|s| s.col == c)
    }
}

/// A column's own width, in a list `width` wide: the sender's a quarter of it (as the
/// single-line list had before it had columns), the time's as wide as a date shows, the size's
/// as a size does, an icon's room for it, four categories' dots (or a name or two).
fn own_width(c: ListColumn, s: &Session, p: &egui::Painter, width: f32) -> f32 {
    let caption = |text: String| p.layout_no_wrap(text, theme::regular(crate::sizes::CAPTION), Color32::WHITE).size().x.ceil();
    // A text's column is as wide as its name too, sorted ("Categories", "Empfangen ↓"), in
    // either list's words.
    let named = |c: ListColumn| {
        [false, true]
            .map(|sent| p.layout_no_wrap(format!("{} ↓", tl!(name(c, sent))), theme::semibold(crate::sizes::CAPTION), Color32::WHITE).size().x.ceil())
            .into_iter()
            .fold(0.0, f32::max)
    };
    let fit = |w: f32| w.max(named(c));
    match c {
        ListColumn::From => (width * 0.26).clamp(96.0, 220.0),
        ListColumn::Subject => FLEX_LEAST,
        // A time of this week ("Wed 22:22") and an older date, the widest.
        ListColumn::Received => {
            let at = |days_ago: i64| {
                let day = s.clock.now.saturating_sub(days_ago.saturating_mul(86_400));
                day - day.rem_euclid(86_400) + 22 * 3_600 + 22 * 60
            };
            fit([3, 400].into_iter().map(|d| caption(crate::i18n::date(&dates::list_time(at(d), &s.clock)))).fold(0.0, f32::max) + 4.0)
        }
        ListColumn::Size => fit(caption(widgets::human_bytes(1_000 * 1_024)) + 4.0),
        // By name, room for a name or two; else four dots.
        ListColumn::Categories if s.prefs.category_names => fit(110.0),
        ListColumn::Categories => fit(4.0 * CATEGORY_DOT + 4.0),
        ListColumn::Importance | ListColumn::Attachment | ListColumn::Flag => ICON_COLUMN,
    }
}

/// An icon's column: its 14 points and some room.
pub(super) const ICON_COLUMN: f32 = 20.0;

/// How far apart a category's dots are.
pub(super) const CATEGORY_DOT: f32 = 13.0;

/// Whether arranging the list by `a` puts the smallest first (A to Z): by date, size, flag and
/// attachments it's the most first.
fn rising(a: Arrange) -> bool {
    matches!(a, Arrange::From | Arrange::To | Arrange::Subject)
}

/// What a click on column `c`'s name arranges the list by: the sender's is who it went to in
/// Sent, Drafts and the Outbox, as the column shows.
fn arranged_by(c: ListColumn, sent_view: bool) -> Option<Arrange> {
    match c.arrange() {
        Some(Arrange::From) if sent_view => Some(Arrange::To),
        a => a,
    }
}

/// A column's name over it: who it went to in Sent, Drafts and the Outbox, and the time's is
/// the date there.
fn name(c: ListColumn, sent_view: bool) -> &'static str {
    match c {
        ListColumn::From if sent_view => "To",
        ListColumn::Received if sent_view => "Date",
        c => c.label(),
    }
}

/// The header over the single-line list's rows: the columns laid out over its width, for the
/// rows to follow.
pub(super) fn header(s: &Session, st: &mut UiState, ui: &mut Ui, sent_view: bool, acts: &mut Vec<Action>) -> Columns {
    let t = st.tokens;
    // A border let go last frame: its width is the settings' now. One whose border went while it
    // was dragged (its column left out of a list narrowed meanwhile) is let go of here.
    if st.column_drag.is_some_and(|d| d.done) {
        st.column_drag = None;
    }
    if let Some(d) = st.column_drag.as_mut().filter(|_| !ui.input(|i| i.pointer.any_down())) {
        d.done = true;
        if (d.width - d.from).abs() >= 1.0 {
            acts.push(Action::Run("view.listColumns", json!({"column": d.col.code(), "width": d.width.round()})));
        }
    }
    let quiet = Sense::click() - Sense::FOCUSABLE;
    let (rect, back) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_ROW_H), quiet);
    let left = rect.min.x + ROW_INSET;
    let width = rect.width() - 2.0 * ROW_INSET;
    let m = crate::bidi::Mirror::new(rect);
    let live = |st: &UiState| st.column_drag.map(|d| (d.col, d.width));
    let cols = Columns::lay_out(s, ui.painter(), width, live(st));
    let locked = s.command_locked("view.listColumns").is_some();
    let id = ui.scope_id().with("list-columns");
    let at = |x: f32, w: f32| m.rect(Rect::from_min_size(pos2(left + x, rect.top()), vec2(w, rect.height())));
    // The borders, each making the column before it wider or narrower (the one after it, when
    // the one before is the subject, which takes what's left).
    for pair in cols.spans.windows(2).filter(|_| !locked) {
        let (Some(&a), Some(&b)) = (pair.first(), pair.get(1)) else { continue };
        let (target, sign) = if a.col == cols.flex { (b, -1.0) } else { (a, 1.0) };
        let handle = at(a.x1, GAP);
        let resp = ui.interact(handle, id.with(("border", a.col)), Sense::click_and_drag() - Sense::FOCUSABLE);
        if resp.hovered() || resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
        }
        if resp.drag_started() {
            st.column_drag = Some(ColumnDrag { col: target.col, from: target.width(), width: target.width(), done: false });
        }
        if resp.dragged()
            && let Some(d) = st.column_drag.as_mut().filter(|d| d.col == target.col && !d.done)
        {
            let dx = resp.drag_delta().x * if m.on() { -1.0 } else { 1.0 };
            d.width += sign * dx;
        }
        if resp.drag_stopped()
            && let Some(d) = st.column_drag.as_mut().filter(|d| d.col == target.col && !d.done)
        {
            d.done = true;
            // Let go where it was taken (a click held a moment): nothing to keep.
            if (d.width - d.from).abs() >= 1.0 {
                acts.push(Action::Run("view.listColumns", json!({"column": target.col.code(), "width": d.width.round()})));
            }
        }
        if resp.double_clicked() {
            acts.push(Action::Run("view.listColumns", json!({"column": target.col.code(), "width": null})));
        }
    }
    // Laid out again as dragged this frame, the width kept as it's shown (dragged past where
    // the subject keeps its least, it stays there).
    let cols = match st.column_drag {
        Some(d) if !d.done => {
            let again = Columns::lay_out(s, ui.painter(), width, live(st));
            if let (Some(shown), Some(d)) = (again.get(d.col), st.column_drag.as_mut()) {
                d.width = shown.width();
            }
            again
        }
        _ => cols,
    };
    // The names, each a button arranging the list by its column.
    for span in &cols.spans {
        let cell = at(span.x0, span.width());
        let by = arranged_by(span.col, sent_view);
        let label = tl!(name(span.col, sent_view));
        let resp = ui.interact(cell, id.with(("name", span.col)), if by.is_some() { quiet } else { Sense::hover() });
        let sorted = by.filter(|a| *a == s.prefs.arrange).map(|a| rising(a) != s.prefs.reverse_sort);
        if resp.hovered() && by.is_some() {
            ui.painter().rect_filled(cell, f32::from(crate::sizes::CONTROL_RADIUS), t.hover);
        }
        let color = if sorted.is_some() { t.text } else { t.dim };
        let arrow = match sorted {
            Some(true) => " ↑",
            Some(false) => " ↓",
            None => "",
        };
        let icon = match span.col {
            ListColumn::Importance => Some(Icon::Priority),
            ListColumn::Attachment => Some(Icon::Attach),
            ListColumn::Flag => Some(Icon::Flag),
            _ => None,
        };
        let x = left + span.x0;
        if let Some(icon) = icon {
            // In the column's middle, as the rows' marks are; the arrow after it when there's room.
            let mid = x + span.width() / 2.0;
            let r = m.rect(Rect::from_center_size(pos2(mid, rect.center().y), vec2(14.0, 14.0)));
            icons::paint(&ui.painter().with_clip_rect(cell), r, icon, color);
            if !arrow.is_empty() && span.width() >= ICON_COLUMN + 10.0 {
                let g = ui.painter().layout_no_wrap(arrow.trim().to_string(), theme::semibold(crate::sizes::CAPTION), color);
                ui.painter().with_clip_rect(cell).galley(pos2(m.start(mid + 8.0, g.size().x), rect.center().y - g.size().y / 2.0), g, color);
            }
        } else {
            let g = widgets::one_line(ui, &format!("{label}{arrow}"), theme::semibold(crate::sizes::CAPTION), color, span.width());
            ui.painter().galley(pos2(m.start(x, g.size().x), rect.center().y - g.size().y / 2.0), g, color);
        }
        // To a screen reader, a button named by its column, saying how it's sorted (the name
        // alone where a click doesn't sort).
        let spoken = match sorted {
            Some(true) => tf!("{column}, sorted ascending", column = label),
            Some(false) => tf!("{column}, sorted descending", column = label),
            None => label.to_string(),
        };
        if by.is_some() {
            crate::widgets::named(ui, &resp, &spoken, true, None);
        } else {
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &spoken));
        }
        if let Some(a) = by
            && resp.clicked()
        {
            acts.push(if a == s.prefs.arrange {
                Action::Run("view.reverseSort", json!({}))
            } else {
                Action::Run("view.arrange", json!({"by": a.code()}))
            });
        }
        let resp = if icon.is_some() { resp.on_hover_text(label) } else { resp };
        resp.context_menu(|ui| columns_menu(ui, s, acts));
    }
    back.context_menu(|ui| columns_menu(ui, s, acts));
    // A line between two names, where they're dragged.
    for a in cols.spans.iter().take(cols.spans.len().saturating_sub(1)) {
        let (x, y) = (m.x(left + a.x1 + GAP / 2.0), rect.center().y);
        ui.painter().line_segment([pos2(x, y - 7.0), pos2(x, y + 7.0)], egui::Stroke::new(1.0, t.border));
    }
    ui.painter().line_segment([rect.left_bottom(), rect.right_bottom()], egui::Stroke::new(1.0, t.border));
    cols
}

/// How far a row's text is in from its edges (and the header's names).
pub(super) const ROW_INSET: f32 = 14.0;

/// The columns to choose (Outlook's View settings › Columns, in its smallest form), for the
/// header's right-click and the list's arrangement menu: each shown or not (the sender and the
/// subject never both hidden), and every width back to its own.
pub(crate) fn columns_menu(ui: &mut Ui, s: &Session, acts: &mut Vec<Action>) {
    let chosen = &s.prefs.list_columns;
    let open = s.command_locked("view.listColumns").is_none();
    for c in ListColumn::ALL {
        let shown = chosen.shown(c);
        // The last of the sender and the subject stays.
        let other = match c {
            ListColumn::From => Some(ListColumn::Subject),
            ListColumn::Subject => Some(ListColumn::From),
            _ => None,
        };
        let last = shown && other.is_some_and(|o| !chosen.shown(o));
        let mut on = shown;
        if ui.add_enabled(open && !last, egui::Checkbox::new(&mut on, tl!(c.label()))).changed() {
            acts.push(Action::Run("view.listColumns", json!({"column": c.code(), "shown": on})));
        }
    }
    ui.separator();
    if ui.add_enabled(open && !chosen.widths.is_empty(), egui::Button::new(tl!("Reset column widths")).frame(false)).clicked() {
        acts.push(Action::Run("view.listColumns", json!({"resetWidths": true})));
        ui.close();
    }
}
