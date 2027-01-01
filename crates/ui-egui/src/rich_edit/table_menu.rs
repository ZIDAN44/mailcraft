//! Tables in the message (issue #603): the ribbon's Table button, whose squares give an empty
//! table's size, as Outlook's do, and what a cell's right-click menu does to its rows and columns.

use mailcraft_engine::mime::TableChange;

use super::*;

/// The most rows and columns the squares give (more are added in the table).
const ROWS: usize = 8;
const COLUMNS: usize = 10;
/// A square, and the room between two.
const SQUARE: f32 = 18.0;
const GAP: f32 = 2.0;

/// What a table's cell asks of its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TableAsk {
    Change(TableChange),
    Delete,
}

/// A cell's own items in the right-click menu of its text.
pub(super) fn cell_items(ui: &mut Ui, ed: &mut Editor) {
    use TableChange as C;
    let mut item = |ui: &mut Ui, label: &str, ask: TableAsk| {
        if ui.button(label).clicked() {
            ed.table_asked = Some(ask);
            ui.close();
        }
    };
    item(ui, tl!("Insert row above"), TableAsk::Change(C::RowAbove));
    item(ui, tl!("Insert row below"), TableAsk::Change(C::RowBelow));
    item(ui, tl!("Insert column to the left"), TableAsk::Change(C::ColumnLeft));
    item(ui, tl!("Insert column to the right"), TableAsk::Change(C::ColumnRight));
    ui.separator();
    item(ui, tl!("Delete row"), TableAsk::Change(C::DeleteRow));
    item(ui, tl!("Delete column"), TableAsk::Change(C::DeleteColumn));
    item(ui, tl!("Delete table"), TableAsk::Delete);
}

/// The Table button's menu: squares to point at, the table they make said under them. An empty
/// table of the size pressed goes in place of what's selected.
pub(super) fn insert_menu(ui: &mut Ui, t: &Tokens, ed: &mut Editor, c: &mut Compose) {
    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
    // (A row is as high as its squares, not as a button.)
    ui.spacing_mut().interact_size.y = SQUARE;
    let mut over: Option<(usize, usize)> = None;
    let mut pressed = None;
    let mut squares = Vec::new();
    for row in 1..=ROWS {
        ui.horizontal(|ui| {
            for column in 1..=COLUMNS {
                let (rect, r) = ui.allocate_exact_size(egui::Vec2::splat(SQUARE), egui::Sense::click());
                let label = size_label(row, column);
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &label));
                if r.hovered() || r.has_focus() {
                    over = Some((row, column));
                }
                if r.clicked() {
                    pressed = Some((row, column));
                }
                squares.push((row, column, rect));
            }
        });
    }
    for (row, column, rect) in squares {
        let on = over.is_some_and(|(r, c)| row <= r && column <= c);
        let (fill, line) = if on { (t.accent.gamma_multiply(0.25), t.accent) } else { (Color32::TRANSPARENT, t.border) };
        ui.painter().rect(rect, 2.0, fill, Stroke::new(1.0, line), egui::StrokeKind::Inside);
    }
    ui.add_space(4.0);
    ui.label(RichText::new(over.map_or(tl!("Insert table").to_string(), |(r, c)| size_label(r, c))).color(t.dim));
    if let Some((rows, columns)) = pressed {
        insert(ed, c, rows, columns);
        ui.close();
    }
}

fn size_label(rows: usize, columns: usize) -> String {
    tf!("Table of {columns} × {rows}", columns = columns, rows = rows)
}

/// An empty table in place of what's selected, to write in.
pub(super) fn insert(ed: &mut Editor, c: &mut Compose, rows: usize, columns: usize) {
    c.styles.fit(&c.body);
    let n = c.body.chars().count();
    let sel = ed.sel.start.min(n)..ed.sel.end.min(n);
    ed.remember_table(c);
    // Something to write on after it, when it's put in last.
    let last = sel.end == n;
    ed.table_made = c.insert_table(sel, rows, columns);
    if last && ed.table_made.is_some() {
        let end = c.body.chars().count();
        rich::splice(&mut c.body, &mut c.styles, end..end, "\n", &Styles::plain("\n"));
    }
}
