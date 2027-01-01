//! Writing in the message's tables (issue #603): each cell a text box of its own, Tab between
//! them, rows and columns changed from the right-click menu, one Undo for the message and its
//! tables, and an empty table from the ribbon.

use mailcraft_engine::Compose;

use super::*;

/// A message with "Before", a table of `rows` and "After", drawn, and its table's cells.
pub(super) fn written(name: &str, rows: &[&[&str]]) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Prices", "body": "Before\nAfter"}));
    let rows: String = rows.iter().map(|r| format!("<tr>{}</tr>", r.iter().map(|c| format!("<td>{c}</td>")).collect::<String>())).collect();
    a.run("compose.pasteHtml", json!({"html": format!("<table border=1>{rows}</table>"), "at": 6}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    (a, ctx)
}

pub(super) fn compose(a: &MailApp) -> &Compose {
    a.session.compose.as_ref().expect("a message is written")
}

/// The box of block `n` of the message's table `i`.
pub(super) fn cell(a: &MailApp, i: usize, n: usize) -> egui::Id {
    let id = crate::reading::cell_id(crate::reading::table_id(compose(a).id, i), n);
    crate::rich_edit::body_id(&Compose { id, ..Default::default() })
}

/// Where the cell reading `text` is drawn (the message's own text, unseen under it, is wider).
pub(super) fn shown(ctx: &egui::Context, a: &mut MailApp, text: &str) -> egui::Rect {
    drawn_text(ctx, a, windows::layout::SIZE.with(std::cell::Cell::get))
        .into_iter()
        .filter(|d| d.text.trim() == text)
        .map(|d| d.rect)
        .min_by(|a, b| a.width().total_cmp(&b.width()))
        .expect("drawn in its cell")
}

fn right_click(ctx: &egui::Context, a: &mut MailApp, at: egui::Pos2) {
    click_at(ctx, a, at, egui::PointerButton::Secondary, Modifiers::NONE);
}

/// Which cell of table 0 has the keyboard.
fn at(a: &MailApp, ctx: &egui::Context) -> Option<usize> {
    (0..12).find(|n| ctx.memory(|m| m.has_focus(cell(a, 0, *n))))
}

pub(super) fn texts(a: &MailApp, i: usize) -> Vec<String> {
    let t = mailcraft_engine::mime::TableCells::of(&compose(a).tables[i]).expect("a table");
    t.texts().iter().map(|(t, _)| t.replace('\u{a0}', "")).collect()
}

pub(super) fn typed(ctx: &egui::Context, a: &mut MailApp, events: Vec<Event>) {
    frame(ctx, a, events);
    frame(ctx, a, vec![]);
    frame(ctx, a, vec![]);
}

pub(super) fn press(ctx: &egui::Context, a: &mut MailApp, k: Key, m: Modifiers) {
    typed(ctx, a, vec![key(k, m)]);
}

/// A click in a cell writes in it, and it's what's sent; Tab goes on, Shift+Tab back, and Tab in
/// the last cell makes a row.
#[test]
fn a_tables_cells_are_typed_into() {
    let (mut a, ctx) = written("table-typed", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let rect = shown(&ctx, &mut a, "Ink");
    click(&ctx, &mut a, rect.right_center());
    frame(&ctx, &mut a, vec![]);
    assert_eq!(at(&a, &ctx), Some(2), "the cell clicked has the keyboard");
    typed(&ctx, &mut a, vec![Event::Text("jet".into())]);
    assert_eq!(texts(&a, 0), ["Paper", "12.50", "Inkjet", "8.00"]);
    assert!(compose(&a).body.contains("Inkjet\t8.00"), "its text too: {:?}", compose(&a).body);
    assert_eq!(compose(&a).table_places().len(), 1, "still a table");
    assert!(compose(&a).bodies().1.is_some_and(|h| h.contains("Inkjet") && h.contains("<table")));

    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), Some(3));
    typed(&ctx, &mut a, vec![Event::Text("9".into())]);
    assert_eq!(texts(&a, 0)[3], "9", "all of the cell come to is selected");
    press(&ctx, &mut a, Key::Tab, Modifiers::SHIFT);
    assert_eq!(at(&a, &ctx), Some(2));
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    assert_eq!((texts(&a, 0).len(), at(&a, &ctx)), (6, Some(4)), "a row more, from its first cell");
    typed(&ctx, &mut a, vec![Event::Text("Pens".into())]);
    assert_eq!(texts(&a, 0)[4], "Pens");
    assert_eq!(compose(&a).tables.len(), 1);
}

/// One Undo for the message: what was typed in a cell, a row taken out and the table itself come
/// back in turn, and go again with Redo.
#[test]
fn what_is_done_to_a_table_is_undone() {
    let (mut a, ctx) = written("table-undone", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let before = compose(&a).body.clone();
    ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 0)));
    typed(&ctx, &mut a, vec![Event::Text("X".into())]);
    let changed = compose(&a).body.clone();
    assert_ne!(changed, before);
    let rect = shown(&ctx, &mut a, "Ink");
    right_click(&ctx, &mut a, rect.center());
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Delete row");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(texts(&a, 0).len(), 2, "its row is gone");
    let (undo, redo) = (key(Key::Z, Modifiers::COMMAND), key(Key::Y, Modifiers::COMMAND));
    typed(&ctx, &mut a, vec![undo.clone()]);
    assert_eq!((compose(&a).body.as_str(), compose(&a).tables.len()), (changed.as_str(), 1), "the row is back");
    assert!(at(&a, &ctx).is_some(), "the cursor still in the table");
    typed(&ctx, &mut a, vec![undo]);
    assert_eq!(compose(&a).body, before, "and what was typed is out");
    assert_eq!(compose(&a).table_places().len(), 1, "a table still");
    typed(&ctx, &mut a, vec![redo]);
    assert_eq!(compose(&a).body, changed);
}

/// Arrows go into the table from the text beside it, from cell to cell, and out at its end.
#[test]
fn arrows_go_through_a_table() {
    let (mut a, ctx) = written("table-arrows", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let text = crate::rich_edit::body_id(compose(&a));
    ctx.memory_mut(|m| m.request_focus(text));
    let mut state = egui::TextEdit::load_state(&ctx, text).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(6))));
    state.store(&ctx, text);
    frame(&ctx, &mut a, vec![]);
    press(&ctx, &mut a, Key::ArrowRight, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), Some(0), "in at its start");
    press(&ctx, &mut a, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), Some(2), "the row under it");
    press(&ctx, &mut a, Key::ArrowLeft, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), Some(1), "the cell before");
    press(&ctx, &mut a, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), Some(3));
    press(&ctx, &mut a, Key::ArrowDown, Modifiers::NONE);
    assert_eq!(at(&a, &ctx), None);
    assert!(ctx.memory(|m| m.has_focus(text)), "out of the table, in the text");
    typed(&ctx, &mut a, vec![Event::Text("Z".into())]);
    assert!(compose(&a).body.ends_with("\nZAfter"), "{:?}", compose(&a).body);
}

/// The ribbon's Table makes an empty table of the size pressed, its first cell ready to write in;
/// a column goes in and the table goes out from the right-click menu.
#[test]
fn an_empty_table_is_made_from_the_ribbon() {
    let (mut a, _) = app("table-made");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "Prices", "body": ""}));
    // Wide enough for the button to stand in the ribbon, not in its menu.
    let size = windows::layout::SIZE.with(|s| s.replace(egui::vec2(1900.0, 900.0)));
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Table");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    // The squares as far apart down as across.
    let boxes = named(&ctx, &mut a, egui::vec2(1900.0, 900.0));
    let square = |label: &str| boxes.iter().find(|n| n.label.as_deref() == Some(label)).and_then(|n| n.rect).expect(label);
    let (first, right, under) = (square("Table of 1 × 1"), square("Table of 2 × 1"), square("Table of 1 × 2"));
    let across = (right.min - first.min).max_elem();
    assert!(((under.min - first.min).max_elem() - across).abs() < 0.5, "{first:?} {right:?} {under:?}");
    click_named(&ctx, &mut a, "Table of 3 × 2");
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(texts(&a, 0).len(), 6);
    assert_eq!(at(&a, &ctx), Some(0), "its first cell to write in");
    typed(&ctx, &mut a, vec![Event::Text("Item".into())]);
    assert_eq!(texts(&a, 0)[0], "Item");
    let rect = shown(&ctx, &mut a, "Item");
    right_click(&ctx, &mut a, rect.center());
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Insert column to the left");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(texts(&a, 0), ["", "Item", "", "", "", "", "", ""]);
    let rect = shown(&ctx, &mut a, "Item");
    right_click(&ctx, &mut a, rect.center());
    frame(&ctx, &mut a, vec![]);
    click_named(&ctx, &mut a, "Delete table");
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    windows::layout::SIZE.with(|s| s.set(size));
    assert!(compose(&a).tables.is_empty() && !compose(&a).body.contains("Item"), "{:?}", compose(&a).body);
}

/// The ribbon's formatting is for the cell written in, not the message's text.
#[test]
fn a_cells_text_is_formatted() {
    let (mut a, ctx) = written("table-bold", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 0)));
    frame(&ctx, &mut a, vec![]);
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    click_named(&ctx, &mut a, "Bold (Ctrl+B)");
    for _ in 0..2 {
        frame(&ctx, &mut a, vec![]);
    }
    let c = compose(&a);
    let t = mailcraft_engine::mime::TableCells::of(&c.tables[0]).expect("a table");
    let bold: Vec<bool> = t.texts().iter().map(|(_, s)| s.style(0).bold).collect();
    assert_eq!(bold, [false, true, false, false]);
    assert!((0..c.body.chars().count()).all(|i| !c.styles.style(i).bold), "the message's own text isn't");
}
