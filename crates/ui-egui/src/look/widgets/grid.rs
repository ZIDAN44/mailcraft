//! A grid of rows and columns (a form's labels and their values, a table) laid out from where the
//! interface's text starts: its first column at the left, or at the right in Arabic and Hebrew.
//! egui's own `Grid` lays its columns from the left whatever the language; every grid is made
//! here (`tests::grids_are_made_here`).

use super::*;

/// What a grid measured the frame before: each column's width and each row's height.
#[derive(Clone, Debug, Default, PartialEq)]
struct Sizes {
    cols: Vec<f32>,
    rows: Vec<f32>,
}

/// A grid: cells added row by row ([`Rows::cell`], then [`Rows::end_row`]), each column as wide
/// as its widest cell, each row as tall as its tallest, at least a control's size (as egui's).
pub(crate) struct Grid {
    salt: egui::IdSalt,
    columns: Option<usize>,
    spacing: egui::Vec2,
    striped: bool,
}

impl Grid {
    pub(crate) fn new(salt: impl egui::AsIdSalt) -> Self {
        Self { salt: egui::IdSalt::new(&salt), columns: None, spacing: vec2(8.0, 4.0), striped: false }
    }

    /// How many columns there are: the last then takes the rest of the width (a form's values).
    pub(crate) fn num_columns(mut self, n: usize) -> Self {
        self.columns = Some(n);
        self
    }

    pub(crate) fn spacing(mut self, spacing: impl Into<egui::Vec2>) -> Self {
        self.spacing = spacing.into();
        self
    }

    /// Every other row on a shade, for a table.
    pub(crate) fn striped(mut self, striped: bool) -> Self {
        self.striped = striped;
        self
    }

    pub(crate) fn show<R>(self, ui: &mut Ui, add: impl FnOnce(&mut Rows<'_>) -> R) -> egui::InnerResponse<R> {
        let id = ui.scope_id().with_salt(self.salt);
        let before: Sizes = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let gaps = |n: usize| self.spacing.x * n.saturating_sub(1) as f32;
        let fills = self.columns.is_some_and(|n| n > 0);
        // A form takes the width there is, its last column the rest; a table is as wide as it was.
        let width = if fills { ui.available_width() } else { before.cols.iter().sum::<f32>() + gaps(before.cols.len()) };
        let height = before.rows.iter().sum::<f32>() + self.spacing.y * before.rows.len().saturating_sub(1) as f32;
        ui.allocate_ui_with_layout(vec2(width, height), egui::Layout::top_down(egui::Align::Min), |ui| {
            let area = egui::Rect::from_min_size(ui.max_rect().min, vec2(width, height));
            let min = ui.spacing().interact_size;
            let mut rows = Rows {
                ui,
                id,
                area,
                mirror: crate::bidi::Mirror::new(area),
                min,
                columns: self.columns,
                spacing: self.spacing,
                striped: self.striped,
                before,
                now: Sizes::default(),
                row: 0,
                col: 0,
                top: area.top(),
                tallest: 0.0,
                stripe: None,
                used: egui::Rect::NOTHING,
            };
            let out = add(&mut rows);
            if rows.col > 0 {
                rows.end_row();
            }
            let used = rows.used;
            let now = std::mem::take(&mut rows.now);
            let before = std::mem::take(&mut rows.before);
            if now != before {
                ui.data_mut(|d| d.insert_temp(id, now));
                ui.ctx().request_discard("a grid was measured");
            }
            if used.is_positive() {
                ui.advance_cursor_after_rect(used);
            }
            out
        })
    }
}

/// The rows of a [`Grid`] being added.
pub(crate) struct Rows<'a> {
    ui: &'a mut Ui,
    id: egui::Id,
    area: egui::Rect,
    mirror: crate::bidi::Mirror,
    /// A cell's least size: a control's (as egui's grid), so a row of words is as tall as one
    /// with a box.
    min: egui::Vec2,
    columns: Option<usize>,
    spacing: egui::Vec2,
    striped: bool,
    before: Sizes,
    now: Sizes,
    row: usize,
    col: usize,
    top: f32,
    tallest: f32,
    stripe: Option<egui::layers::ShapeIdx>,
    used: egui::Rect,
}

impl Rows<'_> {
    /// The next cell of this row: `add` lays it out from where the interface's text starts, in the
    /// middle of the row's height.
    pub(crate) fn cell<R>(&mut self, add: impl FnOnce(&mut Ui) -> R) -> R {
        if self.col == 0 && self.striped && self.row % 2 == 1 {
            self.stripe = Some(self.ui.painter().add(egui::Shape::Noop));
        }
        let col = self.col;
        let left: f32 = self.area.left() + (0..col).map(|c| self.width_of(c) + self.spacing.x).sum::<f32>();
        let last = self.columns.is_some_and(|n| col + 1 >= n);
        let right = if last { self.area.right().max(left + self.min.x) } else { left + self.width_of(col) };
        let height = self.before.rows.get(self.row).copied().unwrap_or(self.min.y).max(self.min.y);
        let place = self.mirror.rect(egui::Rect::from_x_y_ranges(left..=right, self.top..=self.top + height));
        let builder =
            egui::UiBuilder::new().id_salt((self.id, self.row, col)).max_rect(place).layout(crate::bidi::row_from_start(egui::Align::Center));
        let mut child = self.ui.new_child(builder);
        let out = add(&mut child);
        let drawn = child.min_rect();
        // A form's last column is the rest of the width, whatever is in it.
        let wide = if last { right - left } else { drawn.width().max(self.min.x) };
        if self.now.cols.len() <= col {
            self.now.cols.resize(col + 1, 0.0);
        }
        if let Some(w) = self.now.cols.get_mut(col) {
            *w = w.max(wide);
        }
        self.tallest = self.tallest.max(drawn.height()).max(self.min.y);
        self.used = self.used.union(drawn).union(place);
        self.col += 1;
        out
    }

    /// The width column `col` had the frame before (what's measured so far, the first time).
    fn width_of(&self, col: usize) -> f32 {
        self.before.cols.get(col).or_else(|| self.now.cols.get(col)).copied().unwrap_or(self.min.x)
    }

    /// The row's end: the next cell starts the next row, under it.
    pub(crate) fn end_row(&mut self) {
        if let Some(idx) = self.stripe.take() {
            let r = egui::Rect::from_x_y_ranges(self.area.x_range(), self.top..=self.top + self.tallest).expand2(vec2(2.0, self.spacing.y / 2.0));
            let fill = self.ui.visuals().faint_bg_color;
            self.ui.painter().set(idx, egui::Shape::rect_filled(r, 0.0, fill));
        }
        self.now.rows.push(self.tallest);
        self.top += self.tallest + self.spacing.y;
        self.tallest = 0.0;
        self.row += 1;
        self.col = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rust_files(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if p.is_dir() && name != "tests" {
                rust_files(&p, out);
            } else if name.ends_with(".rs") && name != "tests.rs" && name != "grid.rs" {
                out.push(p);
            }
        }
    }

    /// egui's `Grid` lays its columns from the left in Arabic and Hebrew too (Folder properties'
    /// labels were at the left of their values, the dialog's title at its right): every grid is
    /// [`Grid`].
    #[test]
    fn grids_are_made_here() {
        let mut files = Vec::new();
        rust_files(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() > 100, "the window's code found: {}", files.len());
        let mut raw = Vec::new();
        for f in files {
            let text = std::fs::read_to_string(&f).unwrap_or_default();
            for (i, line) in text.lines().enumerate() {
                if line.contains("egui::Grid") || (line.contains("Grid::new(") && !line.contains("widgets::Grid")) {
                    raw.push(format!("{}:{}: {}", f.display(), i + 1, line.trim()));
                }
            }
        }
        assert!(raw.is_empty(), "egui's grids, from the left whatever the language:\n{}", raw.join("\n"));
    }

    /// Two columns laid out from the left, then from the right: the first cell at the start, the
    /// last column the rest of the width.
    #[test]
    fn a_grid_runs_from_where_the_text_starts() {
        for rtl in [false, true] {
            crate::i18n::set_current(crate::i18n::Lang::from_code(if rtl { "he" } else { "en" }).unwrap_or(crate::i18n::Lang::EN));
            let ctx = egui::Context::default();
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(400.0, 300.0));
            let mut cells = (egui::Rect::NOTHING, egui::Rect::NOTHING);
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                    Grid::new("g").num_columns(2).spacing(vec2(10.0, 4.0)).show(ui, |g| {
                        cells.0 = g.cell(|ui| ui.label("Label")).rect;
                        cells.1 = g.cell(|ui| ui.add(egui::Button::new("Value").min_size(vec2(ui.available_width(), 20.0)))).rect;
                        g.end_row();
                    });
                });
                out.textures_delta.clear();
            }
            let (label, value) = cells;
            assert_eq!(label.center().x > value.center().x, rtl, "the label at the start: {label:?} {value:?}");
            let edge = if rtl { screen.right() - label.right() } else { label.left() - screen.left() };
            assert!(edge < 12.0, "the label at the edge: {label:?}");
            assert!(value.width() > 250.0, "the value the rest of the width: {value:?}");
        }
        crate::i18n::set_current(crate::i18n::Lang::EN);
    }
}
