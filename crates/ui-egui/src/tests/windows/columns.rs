//! Issue #345: the single-line list's columns: named over the rows, a border dragged to make one
//! wider (kept to the next start, a double click putting it back), chosen with a right-click,
//! the list arranged by the name clicked, from the right in Hebrew, and never overlapping however
//! narrow the list; #358: moved by a name dragged, or a place at a time from its menu, and the
//! checkboxes' column.

use super::*;
use mailcraft_engine::ListColumn;

const SIZE: egui::Vec2 = egui::vec2(1280.0, 800.0);
const NAME: &str = "Alexandra Whitfield";
const SUBJECT: &str = "Quarterly figures for the board";

/// The sample with a message of ours first in its Inbox, in the single-line list (the reading
/// pane under it, so the list has the window's width).
fn single_line(name: &str) -> (MailApp, egui::Context) {
    let (mut a, _) = app(name);
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.prefs.animations = false;
    let d = mailcraft_engine::mime::Draft { subject: SUBJECT.into(), body: "Attached.".into(), ..Default::default() };
    let from = mailcraft_engine::model::EmailAddress::new(NAME, "alexandra@example.com");
    let raw = mailcraft_engine::mime::build(&d, &from, NOW, "<columns@x>").unwrap();
    with_raw(&mut a, 9903, &raw);
    a.session.prefs.reading_pane = ReadingPane::Bottom;
    a.run("view.singleLine", json!({"on": true}));
    (a, ctx)
}

/// What's drawn, the frame before it drawn too (an Area shows from its second).
fn drawn(ctx: &egui::Context, a: &mut MailApp, size: egui::Vec2) -> Vec<Drawn> {
    drawn_text(ctx, a, size);
    drawn_text(ctx, a, size)
}

/// Where `text` is drawn (the first seen).
fn at(drawn: &[Drawn], text: &str) -> egui::Rect {
    drawn
        .iter()
        .find(|d| d.text == text && d.seen())
        .map(|d| d.rect)
        .unwrap_or_else(|| panic!("{text} isn't drawn: {:?}", drawn.iter().map(|d| d.text.as_str()).collect::<Vec<_>>()))
}

fn press(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE }
}

/// The border at `x` on the header's line `y` dragged `dx` points, a frame a step.
fn drag(ctx: &egui::Context, a: &mut MailApp, from: egui::Pos2, dx: f32) {
    sized_frame(ctx, a, SIZE, vec![Event::PointerMoved(from)]);
    sized_frame(ctx, a, SIZE, vec![press(from, true)]);
    for step in 1..=4 {
        sized_frame(ctx, a, SIZE, vec![Event::PointerMoved(from + egui::vec2(dx * step as f32 / 4.0, 0.0))]);
    }
    sized_frame(ctx, a, SIZE, vec![press(from + egui::vec2(dx, 0.0), false)]);
    sized_frame(ctx, a, SIZE, vec![]);
}

/// The names of the columns over the single-line list's rows, on one line above them, each where
/// its part of a row is; the two-line list has none.
#[test]
fn the_single_line_list_names_its_columns() {
    let (mut a, ctx) = single_line("columns-named");
    a.run("view.singleLine", json!({"on": false}));
    let two = drawn(&ctx, &mut a, SIZE);
    assert!(!two.iter().any(|d| d.text.starts_with("Received") || d.text == "Size"), "the two-line list has no columns");

    a.run("view.singleLine", json!({"on": true}));
    let one = drawn(&ctx, &mut a, SIZE);
    let (from, subject, received, size) = (at(&one, "From"), at(&one, "Subject"), at(&one, "Received ↓"), at(&one, "Size"));
    for r in [subject, received, size] {
        assert!((r.center().y - from.center().y).abs() < 1.0, "on one line: {from:?} {r:?}");
    }
    assert!(from.right() < subject.left() && subject.right() < received.left() && received.right() < size.left(), "in order");
    let (who, what) = (at(&one, NAME), at(&one, SUBJECT));
    assert!(from.bottom() <= who.top(), "over the rows: {from:?} {who:?}");
    // Each name over its part of a row.
    assert!((from.left() - who.left()).abs() < 1.0, "{from:?} {who:?}");
    assert!((subject.left() - what.left()).abs() < 1.0, "{subject:?} {what:?}");
    let time = crate::i18n::date(&mailcraft_engine::model::dates::list_time(NOW, &a.session.clock));
    assert!((received.left() - at(&one, &time).left()).abs() < 1.0, "the time under its name");
    // A message's size in its column (ours has none known: nothing for it).
    let sized = a.session.list.iter().find(|m| m.size > 0).map(|m| crate::widgets::human_bytes(u64::from(m.size))).unwrap();
    assert!((at(&one, &sized).left() - size.left()).abs() < 1.0, "the size under its name");

    // To a screen reader, buttons named by their columns, the one the list is arranged by saying so.
    let names: Vec<String> =
        named(&ctx, &mut a, SIZE).into_iter().filter(|n| n.role == egui::accesskit::Role::Button).filter_map(|n| n.label).collect();
    for name in ["From", "Subject", "Received, sorted descending", "Size"] {
        assert!(names.iter().any(|n| n == name), "{name} in {names:?}");
    }
    // The columns are chosen from the keyboard too: in the list's arrangement menu.
    click_named(&ctx, &mut a, "By Date");
    let menu: Vec<String> = named(&ctx, &mut a, SIZE).into_iter().filter_map(|n| n.label).collect();
    assert!(menu.iter().any(|n| n == "Columns"), "{menu:?}");
}

/// A click on a column's name arranges the list by it; again, the other way; the arrow says
/// which way it's sorted.
#[test]
fn a_columns_name_arranges_the_list_by_it() {
    let (mut a, ctx) = single_line("columns-sorted");
    let from = at(&drawn(&ctx, &mut a, SIZE), "From");
    click(&ctx, &mut a, from.center());
    assert_eq!((a.session.prefs.arrange, a.session.prefs.reverse_sort), (mailcraft_engine::Arrange::From, false));
    let shown = drawn(&ctx, &mut a, SIZE);
    at(&shown, "From ↑");
    at(&shown, "Received");
    click(&ctx, &mut a, from.center());
    assert!(a.session.prefs.reverse_sort, "clicked again, the other way");
    at(&drawn(&ctx, &mut a, SIZE), "From ↓");
    let received = at(&drawn(&ctx, &mut a, SIZE), "Received");
    click(&ctx, &mut a, received.center());
    assert_eq!((a.session.prefs.arrange, a.session.prefs.reverse_sort), (mailcraft_engine::Arrange::Date, false));
    // The categories' column too, A to Z (issue #456).
    let categories = at(&drawn(&ctx, &mut a, SIZE), "Categories");
    click(&ctx, &mut a, categories.center());
    assert_eq!((a.session.prefs.arrange, a.session.prefs.reverse_sort), (mailcraft_engine::Arrange::Categories, false));
    at(&drawn(&ctx, &mut a, SIZE), "Categories ↑");
}

/// The border after the sender's column dragged 60 points: the column 60 wider, the subject's
/// names and rows moved with it; kept to the next start; a double click puts it back.
#[test]
fn a_border_dragged_widens_its_column_and_is_kept() {
    let (mut a, ctx) = single_line("columns-dragged");
    let before = drawn(&ctx, &mut a, SIZE);
    let (from, subject, row) = (at(&before, "From"), at(&before, "Subject"), at(&before, SUBJECT));
    let own = subject.left() - crate::sizes::GAP_S - from.left();
    // The border, between the two columns.
    let border = egui::pos2(subject.left() - crate::sizes::GAP_S / 2.0, subject.center().y);
    drag(&ctx, &mut a, border, 60.0);
    let kept = a.session.prefs.list_columns.widths.get(&ListColumn::From).copied().map(f32::from);
    assert!(kept.is_some_and(|w| (w - own - 60.0).abs() <= 1.0), "kept {kept:?}, from {own}");
    let after = drawn(&ctx, &mut a, SIZE);
    assert!((at(&after, "Subject").left() - subject.left() - 60.0).abs() <= 1.0, "the name moved");
    assert!((at(&after, SUBJECT).left() - row.left() - 60.0).abs() <= 1.0, "the rows followed");
    assert_eq!(a.session.prefs.arrange, mailcraft_engine::Arrange::Date, "a drag doesn't sort");

    // Started again with the settings kept: as dragged.
    let (mut b, _) = app("columns-dragged-again");
    b.restore_state(&a.saved_state());
    assert_eq!(b.session.prefs.list_columns, a.session.prefs.list_columns);

    // A double click on the border: its own width again.
    let border = egui::pos2(at(&after, "Subject").left() - crate::sizes::GAP_S / 2.0, subject.center().y);
    let mut time = 100.0;
    let mut timed = |a: &mut MailApp, events: Vec<Event>| {
        time += 0.05;
        let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, SIZE)), time: Some(time), events, ..Default::default() };
        let mut out = ctx.run_ui(input, |ui| a.ui(ui));
        out.textures_delta.clear();
    };
    timed(&mut a, vec![Event::PointerMoved(border)]);
    for _ in 0..2 {
        timed(&mut a, vec![press(border, true)]);
        timed(&mut a, vec![press(border, false)]);
    }
    timed(&mut a, vec![]);
    assert!(a.session.prefs.list_columns.widths.is_empty(), "{:?}", a.session.prefs.list_columns);
    assert!((at(&drawn(&ctx, &mut a, SIZE), "Subject").left() - subject.left()).abs() <= 1.0, "back where it was");
}

/// A column unticked in the header's right-click menu is gone from the header and the rows; the
/// last of the sender and the subject can't be unticked.
#[test]
fn a_column_hidden_is_gone_from_header_and_rows() {
    let (mut a, ctx) = single_line("columns-hidden");
    let shown = drawn(&ctx, &mut a, SIZE);
    let sized = a.session.list.iter().find(|m| m.size > 0).map(|m| crate::widgets::human_bytes(u64::from(m.size))).unwrap();
    at(&shown, &sized);
    click_at(&ctx, &mut a, at(&shown, "Size").center(), egui::PointerButton::Secondary, Modifiers::NONE);
    let menu = named(&ctx, &mut a, SIZE);
    let size_box = menu.iter().find(|n| n.role == egui::accesskit::Role::CheckBox && n.name() == Some("Size")).and_then(Named::centre);
    click(&ctx, &mut a, size_box.expect("Size in the menu"));
    assert!(!a.session.prefs.list_columns.shown(ListColumn::Size));
    let hidden = drawn(&ctx, &mut a, SIZE);
    assert!(!hidden.iter().any(|d| d.text == "Size" || d.text == sized), "gone from the header and the rows");
    at(&hidden, SUBJECT);

    // The sender hidden: the subject's box can't be unticked.
    a.run("view.listColumns", json!({"column": "from", "shown": false}));
    let shown = drawn(&ctx, &mut a, SIZE);
    assert!(!shown.iter().any(|d| d.text == NAME || d.text == "From"), "the sender gone");
    click_at(&ctx, &mut a, at(&shown, "Subject").center(), egui::PointerButton::Secondary, Modifiers::NONE);
    let menu = named(&ctx, &mut a, SIZE);
    let boxes = |label: &str| menu.iter().find(|n| n.role == egui::accesskit::Role::CheckBox && n.name() == Some(label)).map(|n| n.disabled);
    assert_eq!((boxes("Subject"), boxes("Received")), (Some(true), Some(false)));
}

/// In Hebrew the columns run from the right: the sender's name right of the subject's, the
/// time's left of it, in the header and the rows alike.
#[test]
fn in_hebrew_the_columns_run_from_the_right() {
    use crate::i18n::{Lang, set_current};
    let (mut a, ctx) = single_line("columns-hebrew");
    a.ui.language = "he".into();
    set_current(Lang::from_code("he").unwrap());
    let shown = drawn(&ctx, &mut a, SIZE);
    // Where the letters are: a right-to-left text's place starts at its right.
    let ink = |text: &str| {
        at(&shown, text);
        shown.iter().find(|d| d.text == text && d.seen()).map(|d| d.ink).unwrap()
    };
    let (from, subject) = (ink(tl!("From")), ink(tl!("Subject")));
    let received = shown.iter().find(|d| d.text.starts_with(tl!("Received")) && d.seen()).map(|d| d.ink).unwrap();
    let (who, what) = (ink(NAME), ink(SUBJECT));
    // The border between the sender and the subject, at the subject's right, dragged 60 points
    // to the left: the sender's column 60 wider, as the pointer went.
    let rect = |text: &str| shown.iter().find(|d| d.text == text).map(|d| d.rect).unwrap();
    let (from_name, subject_name) = (rect(tl!("From")), rect(tl!("Subject")));
    let own = from_name.right() - subject_name.right() - crate::sizes::GAP_S;
    drag(&ctx, &mut a, egui::pos2(subject_name.right() + crate::sizes::GAP_S / 2.0, subject_name.center().y), -60.0);
    let kept = a.session.prefs.list_columns.widths.get(&ListColumn::From).copied().map(f32::from);
    a.ui.language = "en".into();
    set_current(Lang::EN);
    assert!(from.left() > subject.right() && subject.left() > received.right(), "{from:?} {subject:?} {received:?}");
    assert!(who.left() > what.right(), "the row too: {who:?} {what:?}");
    // Each name over its part, from the right.
    assert!((from.right() - who.right()).abs() < 1.5, "{from:?} {who:?}");
    assert!(kept.is_some_and(|w| (w - own - 60.0).abs() <= 1.5), "kept {kept:?}, from {own}");
}

/// However narrow the list (the window narrowed, the reading pane beside it), the names never
/// overlap and stay in the list, as a row's sender and subject don't; the subject gives way
/// first, and the columns left out go in order, the sender and the subject staying.
#[test]
fn narrow_columns_give_way_and_never_overlap() {
    let (mut a, ctx) = single_line("columns-narrow");
    // Widths dragged absurdly wide, as a hand-edited file may have them.
    for c in ["from", "received", "size", "categories"] {
        a.run("view.listColumns", json!({"column": c, "width": 5000}));
    }
    for pane in [ReadingPane::Bottom, ReadingPane::Right, ReadingPane::Off] {
        a.session.prefs.reading_pane = pane;
        for w in [1920.0, 1280.0, 900.0, 640.0, 520.0] {
            let size = egui::vec2(w, 800.0);
            let shown = drawn(&ctx, &mut a, size);
            let line = at(&shown, "Subject");
            // The list: from the folder pane's edge to the reading pane's, or the window's.
            let left = a.ui.pane_sizes.folders.unwrap_or(0.0);
            let right = a.ui.pane_sizes.list.filter(|_| pane == ReadingPane::Right).map_or(w, |l| left + l);
            let mut names: Vec<egui::Rect> = shown
                .iter()
                .filter(|d| d.seen() && (d.rect.center().y - line.center().y).abs() < 1.0 && (left..right).contains(&d.rect.center().x))
                .map(|d| d.ink)
                .collect();
            names.sort_by(|x, y| x.left().total_cmp(&y.left()));
            assert!(names.len() >= 2, "{pane:?} at {w}: {names:?}");
            for pair in names.windows(2) {
                assert!(pair[0].right() <= pair[1].left(), "{pane:?} at {w}: {names:?}");
            }
            assert!(names.iter().all(|r| r.left() >= left && r.right() <= right), "{pane:?} at {w}: in the list {left}..{right}: {names:?}");
            let (who, what) = (at(&shown, NAME), at(&shown, SUBJECT));
            assert!(who.right() <= what.left() + 0.5, "{pane:?} at {w}: {who:?} {what:?}");
        }
    }
}

/// The columns laid out over any width: every one shown has its place, in order, apart, inside
/// the width; the widest list keeps every column, the narrowest the sender and the subject, and
/// both hidden in a hand-edited file show the subject.
#[test]
fn the_columns_lay_out_over_any_width() {
    use crate::list::Columns;
    let (mut a, _) = app("columns-laid-out");
    let ctx = egui::Context::default();
    let mut out = ctx.run_ui(RawInput::default(), |ui| {
        let p = ui.painter().clone();
        let s = &mut a.session;
        for widths in [json!({}), json!({"from": 1200, "received": 1200, "size": 16, "flag": 1200})] {
            s.prefs.list_columns = serde_json::from_value(json!({"widths": widths})).unwrap();
            for w in [-5.0, 0.0, 30.0, 200.0, 390.0, 700.0, 1400.0, 4000.0, f32::NAN, f32::INFINITY] {
                let cols = Columns::lay_out(s, &p, w, None);
                let room = if w.is_finite() { w.max(0.0) } else { 0.0 };
                assert!(cols.get(ListColumn::From).is_some() && cols.get(ListColumn::Subject).is_some(), "{w}: {cols:?}");
                let mut end = 0.0;
                for sp in &cols.spans {
                    assert!(sp.x0 >= end && sp.x1 >= sp.x0 && sp.x0.is_finite() && sp.x1.is_finite(), "{w}: {cols:?}");
                    end = sp.x1;
                }
                // Only a list too narrow for the sender's least runs past its end (cut there).
                assert!(end <= room.max(100.0), "{w}: {cols:?}");
            }
        }
        s.prefs.list_columns = Default::default();
        assert_eq!(Columns::lay_out(s, &p, 4000.0, None).spans.len(), ListColumn::ALL.len() - 1, "room for all but the checkboxes, not shown");
        s.prefs.list_columns.checkboxes = true;
        assert_eq!(Columns::lay_out(s, &p, 4000.0, None).spans.len(), ListColumn::ALL.len(), "room for all");
        s.prefs.list_columns = serde_json::from_value(json!({"hidden": ["from", "subject"]})).unwrap();
        assert!(Columns::lay_out(s, &p, 800.0, None).get(ListColumn::Subject).is_some(), "the subject shown");
    });
    // No renderer here: the fonts' texture isn't uploaded.
    out.textures_delta.clear();
}

/// Issue #358: a column's name dragged moves its column, in the header and the rows: the time
/// dragged before the sender stands first, and the order is kept to the next start. A click on
/// the name still sorts.
#[test]
fn a_columns_name_dragged_moves_it() {
    let (mut a, ctx) = single_line("columns-moved");
    let before = drawn(&ctx, &mut a, SIZE);
    let (from, received) = (at(&before, "From"), at(&before, "Received ↓"));
    assert!(received.left() > from.left());
    // Taken by its name and let go before the sender's.
    drag(&ctx, &mut a, received.center(), from.left() - received.center().x - 4.0);
    let order = a.session.prefs.list_columns.ordered();
    let place = |c: ListColumn| order.iter().position(|x| *x == c);
    assert!(place(ListColumn::Received) < place(ListColumn::From), "{order:?}");
    let after = drawn(&ctx, &mut a, SIZE);
    assert!(at(&after, "Received ↓").left() < at(&after, "From").left(), "the name moved");
    let time = crate::i18n::date(&mailcraft_engine::model::dates::list_time(a.session.list.first().map(|m| m.when()).unwrap(), &a.session.clock));
    assert!(at(&after, &time).left() < at(&after, NAME).left(), "the rows followed");
    assert_eq!(a.session.prefs.arrange, mailcraft_engine::Arrange::Date, "a drag doesn't sort");

    // Started again with the settings kept: as moved.
    let (mut b, _) = app("columns-moved-again");
    b.restore_state(&a.saved_state());
    assert_eq!(b.session.prefs.list_columns.ordered(), order);
}

/// Without the mouse: a name's right-click menu moves its column a place left or right (none
/// past the end), and puts them all back in their own order.
#[test]
fn a_columns_menu_moves_it_a_place() {
    let (mut a, ctx) = single_line("columns-menu-moved");
    let shown = drawn(&ctx, &mut a, SIZE);
    click_at(&ctx, &mut a, at(&shown, "From").center(), egui::PointerButton::Secondary, Modifiers::NONE);
    let menu = named(&ctx, &mut a, SIZE);
    let item = |label: &str| menu.iter().find(|n| n.name() == Some(label)).map(|n| n.disabled);
    assert_eq!((item("Move left"), item("Move right")), (Some(false), Some(false)));
    click_named(&ctx, &mut a, "Move right");
    let order = a.session.prefs.list_columns.ordered();
    let place = |c: ListColumn| order.iter().position(|x| *x == c);
    assert_eq!(place(ListColumn::From), place(ListColumn::Subject).map(|p| p + 1), "{order:?}");
    let moved = drawn(&ctx, &mut a, SIZE);
    assert!(at(&moved, "From").left() > at(&moved, "Subject").left());
    // The first laid out (the leftmost name on the header's line) can't go further left.
    let line = at(&moved, "Subject").center().y;
    let names = named(&ctx, &mut a, SIZE);
    let first = names
        .iter()
        .filter(|n| ListColumn::ALL.iter().any(|c| n.name().is_some_and(|name| name.starts_with(c.label()))))
        .filter_map(Named::centre)
        .filter(|p| (p.y - line).abs() < 4.0)
        .min_by(|p, q| p.x.total_cmp(&q.x))
        .expect("the header's names");
    click_at(&ctx, &mut a, first, egui::PointerButton::Secondary, Modifiers::NONE);
    let menu = named(&ctx, &mut a, SIZE);
    let item = |label: &str| menu.iter().find(|n| n.name() == Some(label)).map(|n| n.disabled);
    assert_eq!((item("Move left"), item("Move right")), (Some(true), Some(false)));
    // All back in their own order.
    a.run("view.listColumns", json!({"resetOrder": true}));
    assert_eq!(a.session.prefs.list_columns.ordered(), ListColumn::ALL);
}

/// Issue #358: the checkboxes' column, not shown until it's chosen. A row's box ticks its message
/// into the selection beside those ticked already (it opens nothing in its place); the header's
/// box selects every message, and with all of them selected, none.
#[test]
fn checkboxes_select_messages_and_all_of_them() {
    let (mut a, ctx) = single_line("columns-checkboxes");
    let boxes = |ctx: &egui::Context, a: &mut MailApp, label: &str| -> Vec<Named> {
        named(ctx, a, SIZE).into_iter().filter(|n| n.role == egui::accesskit::Role::CheckBox && n.name() == Some(label)).collect()
    };
    assert!(boxes(&ctx, &mut a, "Select all").is_empty(), "none at first");
    a.run("view.listColumns", json!({"column": "select", "shown": true}));
    drawn(&ctx, &mut a, SIZE);
    let rows = boxes(&ctx, &mut a, "Select this message");
    assert!(rows.len() >= 3, "a box a row: {}", rows.len());
    let header = boxes(&ctx, &mut a, "Select all");
    assert_eq!(header.len(), 1);
    // The boxes stand first: left of the sender's name.
    assert!(header[0].centre().unwrap().x < at(&drawn(&ctx, &mut a, SIZE), "From").left());

    a.session.selection.clear();
    let (first, second) = (rows[0].centre().unwrap(), rows[1].centre().unwrap());
    click(&ctx, &mut a, first);
    assert_eq!(a.session.selection.len(), 1);
    click(&ctx, &mut a, second);
    assert_eq!(a.session.selection.len(), 2, "ticked beside the first, not in its place");
    let ticked = boxes(&ctx, &mut a, "Select this message").iter().filter(|n| n.selected).count();
    assert_eq!(ticked, 2, "the two boxes say so");
    click(&ctx, &mut a, first);
    assert_eq!(a.session.selection.len(), 1, "ticked out again");

    // The header's: every message, then none.
    click(&ctx, &mut a, header[0].centre().unwrap());
    assert_eq!(a.session.selection.len(), a.session.list.len());
    assert!(boxes(&ctx, &mut a, "Select all").first().is_some_and(|n| n.selected));
    click(&ctx, &mut a, header[0].centre().unwrap());
    assert!(a.session.selection.is_empty(), "{:?}", a.session.selection.len());
}
