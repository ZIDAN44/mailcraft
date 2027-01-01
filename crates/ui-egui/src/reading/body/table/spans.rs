//! Tables whose cells span rows (`rowspan`, #275, #544): the whole table's columns are as wide in
//! every row, and each row starts where the one above it ends, so that a cell spanning rows
//! stands beside all of them and the numbers beside it under their headings.

use mailcraft_engine::model::grid;
use mime::layout::{Block, Cell};

use super::*;

impl Body<'_> {
    /// A table's rows: one after another, or, when cells span rows, on the table's own grid.
    pub(crate) fn rows(&mut self, st: &mut UiState, ui: &mut Ui, table: &[Vec<Cell>], rows: Rows) {
        if !mime::layout::spans_rows(table) {
            if self.sheet(st, ui, table, rows) {
                return;
            }
            self.every_row(st, ui, table, rows);
            return;
        }
        let places = mime::layout::places(table);
        match column_sizes(table, &places, &rows) {
            Some(widths) => self.grid(st, ui, table, &places, &widths, rows),
            // No room for them side by side: every cell under the one before it.
            None => {
                for row in table {
                    self.row(st, ui, row, Rows { stacked: true, ..rows });
                }
            }
        }
    }

    /// The rows of a table whose columns are as wide as `widths` says. Heights are those the
    /// cells' content took the frame before, as a row's are ([`Body::row`]); the first time, each
    /// row's as it's drawn.
    fn grid(&mut self, st: &mut UiState, ui: &mut Ui, table: &[Vec<Cell>], places: &[Vec<usize>], widths: &[f32], rows: Rows) {
        let Rows { page, room, depth, .. } = rows;
        let gap = room.spacing;
        let heights_id = ui.next_auto_id().with("grid-heights");
        let known: Vec<f32> = ui.ctx().data(|d| d.get_temp(heights_id)).unwrap_or_default();
        // A sheet of the message's own whose columns changed is measured anew: its rows out of
        // view kept the height they had.
        let own = self.own_table() && mime::layout::is_sheet(table);
        let (columns_id, columns) = (heights_id.with("columns"), rows.columns_stamp(ui));
        let changed = own && ui.ctx().data(|d| d.get_temp::<u64>(columns_id)).is_some_and(|was| was != columns);
        let first_time = changed || known.len() != table.iter().map(Vec::len).sum::<usize>();
        let pad = |c: &Cell| c.padding.map_or([room.padding; 4], |p| p.map(f32::from));
        // Every cell as tall as its content with its padding, or as it asks; by rows.
        let mut content = known.iter().copied();
        let needs: Vec<Vec<(f32, usize)>> = table
            .iter()
            .map(|row| row.iter().map(|c| (tall(c, content.next().unwrap_or(0.0), pad(c)), usize::from(c.rows.max(1)))).collect())
            .collect();
        let heights = grid::heights(&needs, gap);
        let origin = ui.cursor().min;
        let across = widths.iter().sum::<f32>() + gap * widths.len().saturating_sub(1) as f32;
        let mut took = Vec::with_capacity(known.len());
        let mut y = origin.y;
        // The first time: where each cell spanning down to a row still to come ends, by that row.
        let mut ends: std::collections::HashMap<usize, f32> = std::collections::HashMap::new();
        let mut bottom = origin.y;
        // A sheet's cells away from the view keep their room (issue #603), once all are measured.
        let sheet = if ui.is_sizing_pass() { None } else { self.sheet_rows(st, ui, table) };
        for (r, (row, starts)) in table.iter().zip(places).enumerate() {
            let mut tallest = 0.0f32;
            if let Some(s) = &sheet {
                s.marks.row(st, r);
            }
            // Copied a row to a line, each cell under the heading it's under (#393).
            text_selection::row(st);
            let mut copied = 0usize;
            for (c, at) in row.iter().zip(starts) {
                for _ in copied..*at {
                    text_selection::cell(st);
                }
                copied = *at;
                let span = usize::from(c.span.max(1));
                let x = origin.x + widths.iter().take(*at).sum::<f32>() + gap * (*at).min(widths.len()) as f32;
                let w = (widths.iter().skip(*at).take(span).sum::<f32>() + gap * span.saturating_sub(1) as f32).max(1.0);
                let h = grid::height(&heights, r, usize::from(c.rows.max(1)), gap);
                let held = known.get(took.len()).copied().unwrap_or(0.0);
                let pad = pad(c);
                let (_, down) = row_heights(&[held + pad[0] + pad[2]], &[h], &[c.valign]);
                let down = if first_time { 0.0 } else { down.first().copied().unwrap_or(0.0) };
                let place = egui::Rect::from_min_size(egui::pos2(x, y), vec2(w, h));
                if !first_time && sheet.as_ref().is_some_and(|s| !s.lays_out(r, place)) {
                    self.passed_over(std::slice::from_ref(c));
                    bottom = bottom.max(place.bottom());
                    took.push(held);
                    continue;
                }
                let inside = ui.scope_builder(egui::UiBuilder::new().max_rect(place).layout(egui::Layout::top_down(Align::Min)), |ui| {
                    self.cell(st, ui, c, Boxed { width: w, tall: h, down, pad }, page, depth)
                });
                bottom = bottom.max(inside.response.rect.bottom());
                if first_time {
                    let need = tall(c, inside.inner, pad);
                    match usize::from(c.rows.max(1)) {
                        1 => tallest = tallest.max(need),
                        n => {
                            // (Not from 0: what's scrolled past is above it.)
                            let end = ends.entry(r + n - 1).or_insert(f32::NEG_INFINITY);
                            *end = end.max(y + need);
                        }
                    }
                }
                took.push(inside.inner);
            }
            // Not all the rows' heights over again after each row: that froze the window for
            // seconds on a table of many.
            let h = if first_time { ends.get(&r).map_or(tallest, |end| tallest.max(end - y)) } else { heights.get(r).copied().unwrap_or(0.0) };
            y += h + gap;
        }
        if let Some(s) = sheet {
            s.marks.end(st);
        }
        // Under it all: what the table's box is as tall as.
        ui.advance_cursor_after_rect(egui::Rect::from_min_max(origin, egui::pos2(origin.x + across, bottom.max(y - gap))));
        if own && !ui.is_sizing_pass() {
            ui.ctx().data_mut(|d| d.insert_temp(columns_id, columns));
            if changed {
                self.settling(Default::default());
            }
        }
        if !ui.is_sizing_pass() && (first_time || took.iter().zip(&known).any(|(a, b)| (a - b).abs() > 0.5)) {
            ui.ctx().data_mut(|d| d.insert_temp(heights_id, took));
            ui.ctx().request_repaint();
        }
    }
}

/// Whether every row of `table` has two cells or more side by side, those spanning down into it
/// from above among them (one with no cell of its own aside).
pub(super) fn side_by_side(table: &[Vec<Cell>]) -> bool {
    // How many cells of the rows above reach each row: added where they start, taken off after.
    let mut from = vec![0i64; table.len() + 1];
    for (r, row) in table.iter().enumerate() {
        for c in row.iter().filter(|c| c.rows > 1) {
            if let Some(n) = from.get_mut(r + 1) {
                *n += 1;
            }
            if let Some(n) = from.get_mut(r + usize::from(c.rows)) {
                *n -= 1;
            }
        }
    }
    let mut above = 0i64;
    table.iter().zip(from).all(|(row, n)| {
        above += n;
        row.is_empty() || row.len() > 1 || above > 0
    })
}

/// How tall a cell is: its content with the room inside it, or as it asks.
fn tall(c: &Cell, content: f32, pad: [f32; 4]) -> f32 {
    (content + pad[0] + pad[2]).max(c.height.map_or(0.0, f32::from))
}

/// How wide each of the table's columns is, by what all its rows ask and hold; `None` when they
/// don't fit side by side, or are too many to.
pub(super) fn column_sizes(table: &[Vec<Cell>], places: &[Vec<usize>], rows: &Rows) -> Option<Vec<f32>> {
    let ends = table.iter().zip(places).flat_map(|(row, starts)| row.iter().zip(starts).map(|(c, at)| at + usize::from(c.span.max(1))));
    let count = ends.max().unwrap_or(0);
    if count > MAX_COLUMNS {
        return None;
    }
    // One row with a cell for each column, asking for what the column does.
    let row: Vec<Cell> = (0..count)
        .map(|i| {
            let asks = rows.columns.get(i).copied().flatten();
            let beside = asks.map_or(0, |a| a.beside as u16);
            Cell { blocks: vec![Block::Text(Vec::new())], width: asks.map(|a| a.width), span: 1, beside: [beside, 0], ..Default::default() }
        })
        .collect();
    let (widths, stack) = cell_widths(&row, rows.columns, rows.content, rows.width, rows.room.spacing, rows.values);
    (!stack).then_some(widths)
}

/// What cells over several columns hold more than those do, shared among them (`over`: from which
/// column, how many, and what it holds); a column that only they are in has its share of it.
pub(super) fn share(columns: &mut Vec<Option<Fit>>, seen: &mut Vec<bool>, over: &[(usize, usize, Option<Fit>)], spacing: f32) {
    for (at, span, fit) in over {
        let to = at.saturating_add(*span);
        if columns.len() < to {
            columns.resize(to, Some(Fit::default()));
            seen.resize(to, false);
        }
        let (Some(fit), Some(under)) = (fit, columns.get_mut(*at..to)) else { continue };
        let Some(have) = under.iter().try_fold(Fit::default(), |a, c| c.map(|c| Fit { min: a.min + c.min, max: a.max + c.max })) else { continue };
        let (room, n) = (spacing * span.saturating_sub(1) as f32, *span as f32);
        let (min, max) = (((fit.min - room - have.min) / n).max(0.0), ((fit.max - room - have.max) / n).max(0.0));
        for c in under.iter_mut().flatten() {
            *c = Fit { min: c.min + min, max: c.max + max };
        }
        for s in seen.get_mut(*at..to).into_iter().flatten() {
            *s = true;
        }
    }
}
