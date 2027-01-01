//! The reading pane: a laid-out message's table rows, their cells side by side or stacked, and
//! the widths of its columns.

use super::*;

mod measure;
mod sheet;
mod spans;
#[cfg(test)]
pub(crate) use measure::measured;
pub(crate) use measure::{Fit, Held, PictureWidth, fonts_stamp, measured_with};

/// What every row of one table is drawn with.
#[derive(Clone, Copy)]
pub(crate) struct Rows<'a> {
    /// The widths the table's columns ask for (a width set in one row is the whole column's, as
    /// HTML sizes columns).
    pub(super) columns: &'a [Option<ColumnAsks>],
    /// What the columns hold ([`measure`]).
    pub(super) content: &'a [Option<Fit>],
    /// The room across inside the table.
    pub(super) width: f32,
    /// The colour the table is drawn on.
    pub(super) page: [u8; 3],
    pub(super) room: Room,
    /// How deep the table is ([`MAX_NESTED`]).
    pub(super) depth: usize,
    /// The table's values rather than a page's columns ([`values_in_grid`]), or a table of the
    /// message being written ([`CellEdit::own_table`]): its rows don't stack.
    pub(super) values: bool,
    /// Its cells go one under the other, whatever its rows have room for: those of a table with
    /// cells spanning rows do all together ([`spans`]).
    pub(super) stacked: bool,
}

impl Body<'_> {
    /// A table row: its cells side by side, or one under the other when there's no room. Side by
    /// side, the row is as tall as its tallest cell (or the height one asks for, issue #47): each
    /// cell's background fills it, and its content sits at the top, in the middle or at the
    /// bottom, as its `valign` says. Heights are those the
    /// cells' content took the frame before (egui lays out once), so a row settles a frame on.
    pub(crate) fn row(&mut self, st: &mut UiState, ui: &mut Ui, row: &[mime::layout::Cell], rows: Rows) {
        let Rows { columns, content, width, page, room, depth, values, stacked } = rows;
        let (widths, stack) = cell_widths(row, columns, content, width, room.spacing, values);
        let stack = stack || stacked;
        let heights_id = ui.next_auto_id().with("cell-heights");
        let kept: Vec<f32> = ui.ctx().data(|d| d.get_temp(heights_id)).unwrap_or_default();
        // Each cell's padding: its own, else its table's.
        let pads: Vec<[f32; 4]> = row.iter().map(|c| c.padding.map_or([room.padding; 4], |p| p.map(f32::from))).collect();
        // Out of view, a row is laid out to be measured: as its content is now, not as tall as it
        // was when its columns were narrower.
        let was = |i: usize, p: &[f32; 4]| kept.get(i).copied().unwrap_or(0.0) + p[0] + p[2];
        let tall = pads.iter().zip(row).enumerate().map(|(i, (p, c))| was(i, p).max(c.height.map_or(0.0, f32::from))).fold(0.0, f32::max);
        let place = egui::Rangef::new(ui.cursor().top(), ui.cursor().top() + tall);
        let measured = self.own_table() && !ui.clip_rect().y_range().intersects(place);
        let known: &[f32] = if measured { &[] } else { &kept };
        let outer: Vec<f32> = pads.iter().enumerate().map(|(i, p)| known.get(i).copied().unwrap_or(0.0) + p[0] + p[2]).collect();
        let asked: Vec<f32> = row.iter().map(|c| c.height.map_or(0.0, f32::from)).collect();
        let valigns: Vec<mime::layout::VAlign> = row.iter().map(|c| c.valign).collect();
        let (row_h, offsets) = if stack { (0.0, vec![0.0; row.len()]) } else { row_heights(&outer, &asked, &valigns) };
        let cell = |this: &mut Self, st: &mut UiState, ui: &mut Ui, i: usize, w: f32| -> f32 {
            let (Some(c), Some(pad)) = (row.get(i), pads.get(i).copied()) else { return 0.0 };
            // As tall as the row (or as it asks, stacked), its content where it says.
            let tall = if stack { asked.get(i).copied().unwrap_or(0.0) } else { row_h };
            let down = offsets.get(i).copied().unwrap_or(0.0);
            this.cell(st, ui, c, Boxed { width: w, tall, down, pad }, page, depth)
        };
        let mut took = vec![0.0; row.len()];
        // Copied a row to a line and a cell to a tab, side by side or stacked (#393).
        text_selection::row(st);
        if stack {
            for (i, c) in row.iter().enumerate() {
                if i > 0 {
                    text_selection::cell(st);
                }
                if !c.blocks.is_empty()
                    && let Some(t) = took.get_mut(i)
                {
                    *t = cell(self, st, ui, i, width);
                }
            }
        } else {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = room.spacing;
                for (i, w) in widths.iter().enumerate() {
                    if i > 0 {
                        text_selection::cell(st);
                    }
                    let h = cell(self, st, ui, i, *w);
                    if let Some(t) = took.get_mut(i) {
                        *t = h;
                    }
                }
            });
        }
        // Heights that changed (the first frame, a picture come, a narrower window): the row is
        // laid out again with them.
        if !ui.is_sizing_pass() && (took.len() != kept.len() || took.iter().zip(&kept).any(|(a, b)| (a - b).abs() > 0.5)) {
            ui.ctx().data_mut(|d| d.insert_temp(heights_id, took));
            ui.ctx().request_repaint();
        }
    }

    /// Whether what's drawn is a table of the message being written.
    fn own_table(&self) -> bool {
        self.cells.as_deref().is_some_and(CellEdit::own_table)
    }

    /// A cell in the box it's given: how tall its content came out.
    fn cell(&mut self, st: &mut UiState, ui: &mut Ui, c: &mime::layout::Cell, at: Boxed, page: [u8; 3], depth: usize) -> f32 {
        let Boxed { width: w, tall, down, pad } = at;
        let bg = theme::box_color(c.background, page, &st.tokens);
        let fill = bg.map_or(Color32::TRANSPARENT, |b| Color32::from_rgb(b[0], b[1], b[2]));
        let behind = c.background_image.as_deref().and_then(|src| self.background(st, ui.ctx(), src));
        let mut content = 0.0;
        let mut draw = |ui: &mut Ui, w: f32| {
            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                // Its colour (and picture) drawn under its content once its size is known, with its
                // corners as round as it says.
                let framed = egui::Frame::new().inner_margin(room_margin(pad)).show(ui, |ui| {
                    let slot = ui.painter().add(egui::Shape::Noop);
                    let inner = (w - pad[1] - pad[3]).max(1.0);
                    ui.set_width(inner);
                    ui.set_min_height((tall - pad[0] - pad[2]).max(0.0));
                    ui.add_space(down);
                    let top = ui.cursor().top();
                    self.blocks(st, ui, &c.blocks, inner, bg.unwrap_or(page), c.align, depth + 1);
                    content = (ui.cursor().top() - top).max(0.0);
                    slot
                });
                let rect = framed.response.rect;
                ui.painter().set(framed.inner, backdrop(rect, c.radius, fill, behind.as_ref()));
                side_lines(ui, rect, &c.borders, page, &st.tokens);
                // Boxes placed over it; the cell grows to hold any that reach past its end.
                let mut bottom = rect.bottom();
                for o in &c.overlays {
                    bottom = bottom.max(self.overlay(st, ui, o, rect, bg.unwrap_or(page), depth));
                }
                if bottom > rect.bottom() {
                    ui.add_space(bottom - rect.bottom());
                }
            });
        };
        // The room it keeps beside it, outside its line and colour (#445).
        let [right, left] = c.beside.map(f32::from);
        if right + left > 0.0 {
            let left = left.min((w - 1.0).max(0.0));
            let right = right.min((w - 1.0 - left).max(0.0));
            ui.allocate_ui_with_layout(vec2(w, 0.0), egui::Layout::left_to_right(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.set_width(w);
                ui.add_space(left);
                draw(ui, w - left - right);
                ui.add_space(right);
            });
        } else {
            draw(ui, w);
        }
        content
    }
}

/// The box a cell is drawn in: how wide and how tall at least, how far down it its content starts,
/// and the room inside it (top, right, bottom, left).
#[derive(Clone, Copy)]
struct Boxed {
    width: f32,
    tall: f32,
    down: f32,
    pad: [f32; 4],
}

/// A line's colour on `page`: its own where it can be told from the page, else one that can.
pub(super) fn line_color(line: mime::layout::Line, page: [u8; 3], t: &theme::Tokens) -> Color32 {
    theme::highlight_color(Some(line.color), page, t).map_or(t.faint, |c| Color32::from_rgb(c[0], c[1], c[2]))
}

/// The lines along the sides of `rect`: top, right, bottom, left, inside it.
fn side_lines(ui: &Ui, rect: egui::Rect, lines: &[Option<mime::layout::Line>; 4], page: [u8; 3], t: &theme::Tokens) {
    for (i, line) in lines.iter().enumerate() {
        let Some(l) = line else { continue };
        let w = f32::from(l.width);
        let side = match i {
            0 => egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.right(), rect.top() + w)),
            1 => egui::Rect::from_min_max(egui::pos2(rect.right() - w, rect.top()), rect.right_bottom()),
            2 => egui::Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - w), rect.right_bottom()),
            _ => egui::Rect::from_min_max(rect.left_top(), egui::pos2(rect.left() + w, rect.bottom())),
        };
        ui.painter().rect_filled(side, 0.0, line_color(*l, page, t));
    }
}

/// A box's colour and the picture behind it, filling `rect` with corners `radius` round, at most
/// half its shorter side (as CSS draws a radius too big for its box).
pub(super) fn backdrop(rect: egui::Rect, radius: Option<u16>, fill: Color32, behind: Option<&egui::TextureHandle>) -> egui::Shape {
    let round = corner(radius, rect);
    let mut shapes = Vec::new();
    if fill != Color32::TRANSPARENT {
        shapes.push(egui::Shape::Rect(egui::epaint::RectShape::filled(rect, round, fill)));
    }
    if let Some(tex) = behind {
        shapes.push(cover(tex, rect, round));
    }
    egui::Shape::Vec(shapes)
}

/// A radius in pixels as egui draws it on `rect`: no more than half its shorter side.
pub(crate) fn corner(radius: Option<u16>, rect: egui::Rect) -> egui::CornerRadius {
    let most = (rect.width().min(rect.height()) / 2.0).max(0.0);
    let r = radius.map_or(0.0, f32::from).min(most).min(f32::from(u8::MAX));
    egui::CornerRadius::same(r.round() as u8)
}

/// Where a table goes across its room: where it says, else where the cell's content goes.
pub(super) fn table_place(own: mime::layout::Align, content: mime::layout::Align) -> mime::layout::Align {
    if own == mime::layout::Align::Left { content } else { own }
}

/// How wide a table is drawn in `width`: as it asks, or as wide as what it holds (`whole`,
/// measured) when it sets no width and is as wide as that (a `<table>`, a button); the rest of
/// `width` when it says nothing.
pub(crate) fn table_width(table: &mime::layout::Table, whole: Option<Fit>, width: f32) -> f32 {
    use mime::layout::Width;
    match table.width {
        // At least what its cells can't do without, as CSS takes a table's width: Excel's tables
        // ask for the width they had, less than their headings need here, and their rows went
        // one cell to a line (#389).
        Some(Width::Px(px)) => (px as f32).max(whole.map_or(0.0, |f| f.min)).min(width),
        Some(Width::Percent(pc)) => width * f32::from(pc) / 100.0,
        None if table.fit => whole.map_or(width, |f| f.max.min(width)),
        None => width,
    }
    .max(1.0)
}

/// How wide a table too wide for `width` is drawn, scrolled sideways: a grid (rows of two cells
/// or more, one under another) whose columns, each as narrow as its widest word (`whole`,
/// measured), don't fit. As a browser shows it, not one cell to a line, its columns lost (#152).
/// `None`: it fits, or isn't a grid (a page's columns, which go one under the other).
///
/// One in another table (`nested`) only when it's a table of values: its cells hold words and
/// nothing else, no pictures and no boxes. A help desk's table of four columns, in the column of
/// its notice, went one cell to a line, each as wide as the table, a long value past its edge
/// (#389); a newsletter's grid of products, inside its page's table, still goes one under the
/// other in a narrow pane.
pub(crate) fn sideways(table: &mime::layout::Table, whole: Option<Fit>, width: f32, nested: bool) -> Option<f32> {
    let shown = is_grid(table) && (!nested || of_values(table));
    whole.map(|f| f.min).filter(|least| shown && *least > width + 0.5)
}

/// Rows of two cells or more, one under another.
fn is_grid(table: &mime::layout::Table) -> bool {
    table.rows.len() > 1 && spans::side_by_side(&table.rows)
}

/// Whether `table` is a grid of values: side by side they mean something, one under the other
/// nothing.
pub(super) fn values_in_grid(table: &mime::layout::Table) -> bool {
    is_grid(table) && of_values(table)
}

/// Whether every cell of `table` holds words alone (or nothing): no picture, no box of its own.
/// Words centred are words too, though the layout holds them in a cell of their own (#389: Word's
/// table of a help desk's notice, its headings centred, went one cell to a line in the notice's
/// column).
fn of_values(table: &mime::layout::Table) -> bool {
    use mime::layout::Block;
    table.rows.iter().flatten().all(|c| {
        c.background_image.is_none()
            && c.overlays.is_empty()
            && c.blocks.iter().all(|b| match b {
                Block::Text(lines) => lines.iter().flatten().all(|s| s.image.is_none()),
                Block::Table(t) => t.rows.len() == 1 && t.rows.iter().all(|r| r.len() == 1) && of_values(t),
            })
    })
}

/// Wider than this unwrapped, what a cell holds is a paragraph: squeezed into a column narrower
/// than [`MIN_COLUMN`] it reads badly, and the row's cells go one under the other. Shorter (a
/// line of an address), it wraps once at most in a column that holds its widest word.
const PARAGRAPH: f32 = 2.0 * MIN_COLUMN;

/// Each cell's width in a row `width` wide, `spacing` between the cells, `columns` the widths the
/// table's columns ask for and `content` what they hold ([`measure`]); and whether the cells
/// stack instead, one too narrow to read beside the others. What cells ask for (pixels, no fewer
/// than their content can't do without, or a share of the row as a browser takes it); the rest shared out by those that ask for nothing as
/// CSS 2.1's automatic table layout shares it (§17.5.2.2), when what they hold is measured: each
/// as wide as its content unwrapped if they all fit, the room left over in proportion to that,
/// else each as wide as its widest word or picture and what's left in proportion to how much
/// more each would take (a short column narrow, a long one wide); equally when it isn't. All of
/// it in proportion when they ask for more than there is.
///
/// A grid of `values` stacks only where a word doesn't fit its column: its words wrap, as in a
/// browser and Outlook (#389: Word's tables, as wide as the page with no width on any cell, went
/// one cell to a line in a pane under 140 points a column).
pub(crate) fn cell_widths(
    row: &[mime::layout::Cell],
    columns: &[Option<ColumnAsks>],
    content: &[Option<Fit>],
    width: f32,
    spacing: f32,
    values: bool,
) -> (Vec<f32>, bool) {
    use mime::layout::Width;
    // The room between the cells side by side comes out of the row's width.
    let between = spacing * row.len().saturating_sub(1) as f32;
    let width = (width - between).max(1.0);
    let px = |w: Width| match w {
        Width::Px(px) => px as f32,
        Width::Percent(pc) => width * f32::from(pc) / 100.0,
    };
    // Widths: what cells (or their columns) ask for, the rest shared by the others; and what
    // each holds, from its columns' measures (those it spans, and the room between them).
    let mut col = 0usize;
    let mut shares: Vec<bool> = Vec::with_capacity(row.len());
    let (asked, fits): (Vec<Option<f32>>, Vec<Option<Fit>>) = row
        .iter()
        .map(|c| {
            let span = usize::from(c.span.max(1));
            let from_columns = || {
                let parts = columns.get(col..col + span)?;
                (parts.len() == span && parts.iter().all(Option::is_some))
                    .then(|| parts.iter().flatten().map(|a| px(a.width) + a.beside).sum::<f32>())
            };
            // A width it sets is its own, without the room it keeps beside it (#445).
            let beside = f32::from(c.beside[0]) + f32::from(c.beside[1]);
            let w = c.width.map(|w| px(w) + beside).or_else(from_columns);
            let share = match c.width {
                Some(w) => matches!(w, Width::Percent(_)),
                None => columns
                    .get(col..col + span)
                    .is_some_and(|parts| parts.iter().any(|p| matches!(p, Some(ColumnAsks { width: Width::Percent(_), .. })))),
            };
            shares.push(share);
            let gaps = spacing * span.saturating_sub(1) as f32;
            let fit = content.get(col..col.saturating_add(span)).filter(|parts| parts.len() == span).and_then(|parts| {
                parts.iter().try_fold(Fit { min: gaps, max: gaps }, |a, p| p.map(|p| Fit { min: a.min + p.min, max: a.max + p.max }))
            });
            col = col.saturating_add(span);
            // A width asked (but a share of the row) is at least what the cell can't do without,
            // as CSS takes it: Excel's cells ask for the width they had, a column of a heading
            // over an amount less than its words, and a row of them went one cell to a line in
            // any pane (#389).
            let w = if share { w } else { w.map(|w| fit.map_or(w, |f| w.max(f.min))) };
            (w, fit)
        })
        .unzip();
    let fixed: f32 = asked.iter().flatten().sum();
    let free = asked.iter().filter(|a| a.is_none()).count();
    let room = width - fixed;
    // CSS's automatic layout, when every cell that asks for nothing is measured.
    let auto = free > 0 && asked.iter().zip(&fits).all(|(a, f)| a.is_some() || f.is_some());
    let unasked = || asked.iter().zip(&fits).filter(|(a, _)| a.is_none()).filter_map(|(_, f)| *f);
    let least: f32 = if auto { unasked().map(|f| f.min).sum() } else { MIN_COLUMN * free as f32 };
    // What the cells that don't ask for a share can't do without: their width, or their content.
    let base = |a: &Option<f32>, f: &Option<Fit>| {
        a.unwrap_or_else(|| match f {
            Some(f) if auto || f.min > 0.0 => f.min.max(1.0),
            _ => MIN_COLUMN,
        })
    };
    let held: f32 = asked.iter().zip(&fits).zip(&shares).filter(|(_, s)| !**s).map(|((a, f), _)| base(a, f)).sum();
    let shared: f32 = asked.iter().zip(&shares).filter(|(_, s)| **s).filter_map(|(a, _)| *a).sum();
    let over = fixed > width || (free > 0 && room < least);
    let mut widths: Vec<f32> = if over && shared > 0.0 && held < width {
        // Shares of the row that come to more than is left: the other cells keep what they
        // ask for or can't do without, and the shares split the rest, as browsers do (issue #47:
        // a dot of 18 pixels between bars of 50% each was squeezed, and the row stacked; a logo
        // beside a cell of 100% went above it).
        asked.iter().zip(&fits).zip(&shares).map(|((a, f), s)| if *s { a.unwrap_or(0.0) / shared * (width - held) } else { base(a, f) }).collect()
    } else if over {
        // Asked for more than there is: shared out in proportion (by what those that ask for
        // nothing can't do without, measured).
        let total: f32 = asked.iter().zip(&fits).map(|(a, f)| base(a, f)).sum::<f32>().max(1.0);
        let even: Vec<f32> = asked.iter().zip(&fits).map(|(a, f)| base(a, f) / total * width).collect();
        // One left narrower than its widest word while others have more than theirs: each its
        // widest word, and the rest in proportion to how much more it asks, as CSS shares a row
        // too narrow for what it asks (§17.5.2.2).
        let mins: Option<Vec<f32>> = fits.iter().map(|f| f.map(|f| f.min)).collect();
        match mins {
            Some(mins) if even.iter().zip(&mins).any(|(w, m)| w + 0.5 < *m) && mins.iter().sum::<f32>() <= width => {
                let more: Vec<f32> =
                    asked.iter().zip(&fits).zip(&mins).map(|((a, f), m)| (a.or(f.map(|f| f.max)).unwrap_or(*m) - m).max(0.0)).collect();
                let (spread, left) = (more.iter().sum::<f32>(), width - mins.iter().sum::<f32>());
                mins.iter().zip(&more).map(|(m, x)| m + if spread > 0.0 { left * x / spread } else { left / row.len().max(1) as f32 }).collect()
            }
            _ => even,
        }
    } else if auto {
        let (most, least_sum) = unasked().fold((0.0f32, 0.0f32), |(m, l), f| (m + f.max, l + f.min));
        let spread = most - least_sum;
        asked
            .iter()
            .zip(&fits)
            .map(|(a, f)| match (a, f) {
                (Some(a), _) => *a,
                // All of them unwrapped, and the room left over in proportion to that.
                (None, Some(f)) if most <= room => f.max + if most > 0.0 { (room - most) * f.max / most } else { (room - most) / free as f32 },
                // Each its widest word, and the rest in proportion to how much more it would take.
                (None, Some(f)) => {
                    f.min + if spread > 0.0 { (room - least_sum) * (f.max - f.min) / spread } else { (room - least_sum) / free as f32 }
                }
                (None, None) => 0.0,
            })
            .collect()
    } else {
        let each = if free > 0 { room / free as f32 } else { 0.0 };
        asked.iter().map(|a| a.unwrap_or(each)).collect()
    };
    // Room left over: shared by the cells that ask for a share of the row, in proportion, as a
    // browser shares it (three cells of 33% fill it equally); else the last cell's (a spacer next
    // to a wider cell asks for nothing more).
    let used: f32 = widths.iter().sum();
    let sharing: f32 = row.iter().zip(&widths).filter(|(c, _)| matches!(c.width, Some(Width::Percent(_)))).map(|(_, w)| *w).sum();
    if used < width && sharing > 0.0 {
        let grow = (width - used) / sharing;
        for (w, c) in widths.iter_mut().zip(row) {
            if matches!(c.width, Some(Width::Percent(_))) {
                *w += *w * grow;
            }
        }
    } else if used < width
        && let Some(last) = widths.last_mut()
    {
        *last += width - used;
    }
    // Stacked when a column is squeezed too narrow to read; one as narrow as it asks (a
    // business card's photo, issue #11), or as its content (measured), stays beside the others:
    // one measured is squeezed when it can't hold its widest word, or when the row has less room
    // than an even share of it would need and it would take more. Beside cells that say how
    // wide they are (columns their writer set out), that's only for a paragraph, which would
    // take much more: short lines (an address beside a name and a logo, issue #90) wrap a
    // little and stay. A signature in three columns went one under the other in a pane of the
    // usual width, its dividing line with it, where a browser keeps the columns. A cell that
    // says how wide it is, narrower than that, is squeezed only when it can't hold its widest
    // word, measured: a table written in Outlook or pasted from Excel (its columns 124 pixels
    // each, five in all) went one cell to a line in any pane narrower than it (#152).
    let even = if free > 0 { room / free as f32 } else { f32::INFINITY };
    let squeezed = |w: f32, asked: Option<f32>, fit: Option<Fit>, share: bool| {
        w < MIN_COLUMN
            && match (asked, fit) {
                // A share is as much of the row as it can have: too little only for what it holds.
                (Some(_), f) if share => f.is_some_and(|f| w + 0.5 < f.min),
                (Some(a), f) => f.map_or(w + 0.5 < a, |f| w + 0.5 < f.min),
                (None, Some(f)) if auto => {
                    w + 0.5 < f.min || (!values && even < MIN_COLUMN && w + 0.5 < f.max && (f.max > PARAGRAPH || fixed <= 0.0))
                }
                (None, _) => true,
            }
    };
    let stack = row.len() > 1
        && widths
            .iter()
            .zip(row)
            .zip(asked.iter().zip(&fits))
            .zip(&shares)
            .any(|(((w, c), (a, f)), s)| squeezed(*w, *a, *f, *s) && !c.blocks.is_empty());
    (widths, stack)
}

/// A row's height and how far down each cell's content starts: `outer` each cell's height with
/// its padding as last laid out, `asked` the height each asks for at least. The row is as tall as
/// the tallest of either; content sits at the top, in the middle or at the bottom of what's left.
pub(crate) fn row_heights(outer: &[f32], asked: &[f32], valign: &[mime::layout::VAlign]) -> (f32, Vec<f32>) {
    use mime::layout::VAlign;
    let tallest = outer.iter().chain(asked).fold(0.0f32, |a, b| a.max(*b));
    let offsets = outer
        .iter()
        .zip(valign)
        .map(|(h, v)| match v {
            VAlign::Top => 0.0,
            VAlign::Middle => ((tallest - h) / 2.0).max(0.0),
            VAlign::Bottom => (tallest - h).max(0.0),
        })
        .collect();
    (tallest, offsets)
}

/// A table's room: between and around its cells, and inside those that set none of their own.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Room {
    pub(super) spacing: f32,
    pub(super) padding: f32,
}

/// Room in pixels (top, right, bottom, left) as a frame's margin, held to what one takes.
pub(super) fn room_margin(p: [f32; 4]) -> Margin {
    let m = |v: f32| v.round().clamp(0.0, 120.0) as i8;
    Margin { top: m(p[0]), right: m(p[1]), bottom: m(p[2]), left: m(p[3]) }
}

/// What a column of a table asks for: a width, and past it the room the cell that sets it keeps
/// beside it, in pixels (#445), which the column's cells in the other rows leave too.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ColumnAsks {
    width: mime::layout::Width,
    beside: f32,
}

/// The width each column of a table asks for: the first cell of one column that sets one, in any
/// row (HTML sizes a whole column so; only the first row set it in a report whose other rows then
/// lined up elsewhere).
pub(crate) fn column_widths(rows: &[Vec<mime::layout::Cell>]) -> Vec<Option<ColumnAsks>> {
    let mut out: Vec<Option<ColumnAsks>> = Vec::new();
    for (row, places) in rows.iter().zip(mime::layout::places(rows)) {
        for (c, col) in row.iter().zip(places) {
            if c.span <= 1 && col < MAX_COLUMNS {
                if out.len() <= col {
                    out.resize(col + 1, None);
                }
                if let (Some(slot), Some(w)) = (out.get_mut(col), c.width)
                    && slot.is_none()
                {
                    *slot = Some(ColumnAsks { width: w, beside: f32::from(c.beside[0]) + f32::from(c.beside[1]) });
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
