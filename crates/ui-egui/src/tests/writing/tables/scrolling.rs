//! A message scrolled around its tables: the cell written in stays in view, and the reader's own
//! scrolling is left alone (found in review of #603).

use super::editing::*;
use super::widths::{cursor_at, go, place};
use super::*;

/// The message's lines: `over` of them, a table of `rows` rows whose second column takes more
/// lines as the first gets wider, and `under` lines after it.
fn long(name: &str, over: usize, rows: usize, under: usize) -> (MailApp, egui::Context) {
    let words = "some words that go on ".repeat(9);
    let data: Vec<[String; 2]> = (0..rows).map(|r| [format!("r{r}"), words.clone()]).collect();
    let table: Vec<Vec<&str>> = data.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let (mut a, ctx) = written(&format!("table-scroll-{name}"), &table.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let lines = |n: usize| (0..n).map(|i| format!("Line {i}")).collect::<Vec<_>>().join("\n");
    // With none over it, the table is the first thing in the message.
    let body = if over == 0 { compose(&a).body.replacen("Before\n", "", 1) } else { compose(&a).body.replacen("Before", &lines(over), 1) };
    let body = body.strip_suffix("After").map(|b| format!("{b}{}", lines(under))).expect("the end");
    a.run("compose.update", json!({"body": body}));
    still(&ctx, &mut a, 40);
    assert_eq!(compose(&a).table_places().len(), 1);
    (a, ctx)
}

fn still(ctx: &egui::Context, a: &mut MailApp, frames: usize) {
    for _ in 0..frames {
        frame(ctx, a, vec![]);
    }
}

/// Where the message is scrolled to: how far up its text starts.
fn text_top(ctx: &egui::Context, a: &MailApp) -> f32 {
    a.ui.editor.as_ref().and_then(|e| e.shown(ctx)).expect("drawn").top()
}

fn in_view(r: egui::Rect) -> bool {
    r.top() > 250.0 && r.bottom() < SIZE.y
}

/// The message stays where it is while its table's first or last cell is written in: it moved on
/// by itself till the cell was at the view's edge, and at its own top asked to be drawn forever.
#[test]
fn writing_at_a_tables_edge_leaves_the_message_still() {
    for (name, over, under, first) in [("first", 60, 60, true), ("last", 60, 60, false), ("top", 0, 60, true), ("end", 60, 0, false)] {
        let (mut a, ctx) = long(&format!("edge-{name}"), over, 60, under);
        let n = if first { 0 } else { 118 };
        go(&ctx, &mut a, n);
        still(&ctx, &mut a, 40);
        // To the middle of the view, by the wheel.
        let away = place(&ctx, &a, n).center().y - 520.0;
        wheel(&ctx, &mut a, -away);
        still(&ctx, &mut a, 60);
        let before = place(&ctx, &a, n);
        frame(&ctx, &mut a, vec![Event::Text("Stationery".into())]);
        still(&ctx, &mut a, 60);
        let was = place(&ctx, &a, n);
        // Nothing over the first is another height; over the last, the rows in view are.
        assert!(!first || (was.top() - before.top()).abs() < 1.0, "{name}: from {before:?} to {was:?}");
        assert!(in_view(was), "{name}: {was:?}");
        still(&ctx, &mut a, 60);
        assert!((place(&ctx, &a, n).top() - was.top()).abs() < 0.5, "{name}: from {was:?} to {:?}", place(&ctx, &a, n));
        let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
        assert!(out.viewport_output.values().all(|v| !v.repaint_delay.is_zero()), "{name}: nothing more to draw");
    }
}

fn wheel(ctx: &egui::Context, a: &mut MailApp, y: f32) {
    let turned = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, y),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    };
    frame(ctx, a, vec![Event::PointerMoved(egui::pos2(800.0, 600.0)), turned]);
}

/// The arrows into a table out of view bring it into view: what was typed went in it unseen.
#[test]
fn an_arrow_into_a_table_out_of_view_shows_it() {
    for over in 24..34 {
        for (k, rows) in [(Key::ArrowDown, 3), (Key::ArrowRight, 60)] {
            let (mut a, ctx) = long(&format!("arrow-{over}-{rows}"), over, rows, 60);
            let before = compose(&a).table_places()[0].1.start - 1;
            cursor_at(&ctx, &mut a, before);
            still(&ctx, &mut a, 4);
            press(&ctx, &mut a, k, Modifiers::NONE);
            still(&ctx, &mut a, 40);
            typed(&ctx, &mut a, vec![Event::Text("x".into())]);
            assert_eq!(texts(&a, 0)[0], "xr0", "{over} {k:?}");
            assert!(in_view(place(&ctx, &a, 0)), "{over} {k:?}: {:?}", place(&ctx, &a, 0));
        }
    }
}

/// The scroll bar is the reader's while a long table is measured again: the message went back and
/// forth under it, and back to the cell once it was let go.
#[test]
fn the_scroll_bar_is_followed_while_a_table_is_measured() {
    let (mut a, ctx) = long("bar", 2, 300, 2);
    go(&ctx, &mut a, 300);
    still(&ctx, &mut a, 40);
    frame(&ctx, &mut a, vec![Event::Text("Stationery and pens for the whole of the office upstairs".into())]);
    frame(&ctx, &mut a, vec![]);
    // The bar's handle, at the middle of the view for the table's middle row.
    let bar = |y: f32| egui::pos2(SIZE.x - 21.0, y);
    let button =
        |at: egui::Pos2, pressed: bool| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut a, vec![Event::PointerMoved(bar(550.0))]);
    let was = text_top(&ctx, &a);
    frame(&ctx, &mut a, vec![button(bar(550.0), true)]);
    frame(&ctx, &mut a, vec![Event::PointerMoved(bar(650.0))]);
    frame(&ctx, &mut a, vec![]);
    let mut tops = Vec::new();
    for _ in 0..30 {
        frame(&ctx, &mut a, vec![]);
        tops.push(text_top(&ctx, &a));
    }
    assert!(tops[0] < was - 1_000.0, "dragged: {was}, then {tops:?}");
    // It only ever goes on: the rows still being measured make the message longer.
    assert!(tops.windows(2).all(|w| w[1] <= w[0] + 1.0), "{tops:?}");
    frame(&ctx, &mut a, vec![button(bar(650.0), false)]);
    still(&ctx, &mut a, 40);
    let after = text_top(&ctx, &a);
    assert!((after - tops[29]).abs() < 600.0, "let go at {}, then {after}", tops[29]);
}

/// Up from under two tables one after the other goes into the second, as Left does, from right
/// after it and from the line under it.
#[test]
fn up_from_under_two_tables_goes_into_the_nearer() {
    let row = "<tr><td>e</td><td>f</td></tr>";
    for (rows, k, under) in
        [(1, Key::ArrowUp, 0), (3, Key::ArrowUp, 0), (3, Key::ArrowUp, 1), (1, Key::ArrowLeft, 0), (3, Key::ArrowLeft, 0), (3, Key::ArrowLeft, 1)]
    {
        let (mut a, ctx) = written(&format!("table-two-{rows}-{k:?}-{under}"), &[&["a", "b"], &["c", "d"]]);
        let end = compose(&a).table_places()[0].1.end;
        a.run("compose.pasteHtml", json!({"html": format!("<table border=1>{}</table>", row.repeat(rows)), "at": end}));
        still(&ctx, &mut a, 4);
        let places = compose(&a).table_places();
        assert_eq!(places.len(), 2);
        let (second, at) = places.iter().max_by_key(|(_, r)| r.end).map(|(i, r)| (*i, r.end + under)).expect("two");
        cursor_at(&ctx, &mut a, at);
        still(&ctx, &mut a, 2);
        press(&ctx, &mut a, k, Modifiers::NONE);
        typed(&ctx, &mut a, vec![Event::Text("x".into())]);
        assert_eq!(texts(&a, second).last().map(String::as_str), Some("fx"), "{rows} {k:?} {under}");
    }
}

/// A row whose last few points are in view keeps its cells' colours: a short cell lost its own.
#[test]
fn a_row_nearly_out_of_view_keeps_its_colours() {
    let (mut a, ctx) = written("table-row-colours", &[&["x"]]);
    let tall = (0..8).map(|i| format!("line {i}")).collect::<Vec<_>>().join("<br>");
    let row = format!("<tr><td style='background:#c00000;padding:12px'>short</td><td style='background:#0070c0;padding:12px'>{tall}</td></tr>");
    let lines = "\nmore".repeat(60);
    a.run("compose.update", json!({"body": format!("Before{lines}")}));
    a.run("compose.pasteHtml", json!({"html": format!("<table border=1 cellpadding=0>{}</table>", row.repeat(4)), "at": 6}));
    still(&ctx, &mut a, 6);
    let colours = |ctx: &egui::Context, a: &mut MailApp| -> [Vec<egui::Rect>; 2] {
        let out = sized_frame(ctx, a, SIZE, vec![]);
        [[0xC0, 0, 0], [0, 0x70, 0xC0]].map(|c| {
            let fill = egui::Color32::from_rgb(c[0], c[1], c[2]);
            // A cell's colour is drawn as one of several shapes.
            let cells = out.shapes.iter().filter_map(|s| if let egui::Shape::Vec(v) = &s.shape { Some((s.clip_rect, v)) } else { None });
            let drawn = cells.flat_map(|(clip, v)| {
                v.iter().filter_map(move |s| match s {
                    egui::Shape::Rect(r) if r.fill == fill => Some(r.rect.intersect(clip)),
                    _ => None,
                })
            });
            drawn.filter(|r| r.is_positive()).collect()
        })
    };
    let mut seen = 0;
    for _ in 0..160 {
        wheel(&ctx, &mut a, -3.0);
        let [red, blue] = colours(&ctx, &mut a);
        for b in &blue {
            assert!(red.iter().any(|r| (r.top() - b.top()).abs() < 1.0 && (r.bottom() - b.bottom()).abs() < 1.0), "{b:?} alone: {red:?}");
        }
        seen += usize::from(blue.iter().any(|b| b.height() < 11.0));
    }
    assert!(seen > 0, "no row was nearly out of view");
}

/// A cell too near the message's top to come any further into view: nothing more is drawn once it
/// is written in.
#[test]
fn a_cell_at_the_messages_top_comes_to_rest() {
    let (mut a, ctx) = written("table-top-rest", &[&["x"]]);
    a.run("compose.update", json!({"body": format!("After{}", "\nmore".repeat(60))}));
    let html = "<table cellpadding=0 cellspacing=0><tr><td style='padding:0'>a</td><td style='padding:0'>b</td></tr></table>";
    a.run("compose.pasteHtml", json!({"html": html, "at": 0}));
    still(&ctx, &mut a, 4);
    go(&ctx, &mut a, 0);
    frame(&ctx, &mut a, vec![Event::Text("Stationery".into())]);
    still(&ctx, &mut a, 60);
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    assert!(out.viewport_output.values().all(|v| !v.repaint_delay.is_zero()), "{:?}", place(&ctx, &a, 0));
}

/// Up and Down in a tall cell of a table too wide for the message keep the cursor in view, as in
/// one that fits, in the message's own table and in a reply's original; and once each, not twice.
#[test]
fn the_arrows_in_a_tall_cell_keep_the_cursor_in_view() {
    let tall = (0..60).map(|i| format!("line {i}")).collect::<Vec<_>>().join("<br>");
    for columns in [2, 14] {
        let cells = "<td>Internationalisation</td>".repeat(columns - 1);
        let html = format!("<table border=1><tr><td>{tall}</td>{cells}</tr></table>");
        let (mut a, ctx) = written(&format!("table-tall-arrows-{columns}"), &[&["x"]]);
        a.run("compose.update", json!({"body": format!("Before{}", "\nmore".repeat(60))}));
        a.run("compose.pasteHtml", json!({"html": html, "at": 6}));
        still(&ctx, &mut a, 6);
        go(&ctx, &mut a, 0);
        still(&ctx, &mut a, 40);
        for (k, n) in [(Key::ArrowDown, 50), (Key::ArrowUp, 45)] {
            for i in 0..n {
                press(&ctx, &mut a, k, Modifiers::NONE);
                let was = text_top(&ctx, &a);
                still(&ctx, &mut a, 30);
                let id = compose(&a).id;
                let view = a.ui.table_cards.get(&id).and_then(|v| v.get(&0)).expect("the table");
                let caret = view.cell(crate::reading::table_id(id, 0), 0).and_then(|e| e.caret_rect()).expect("a cursor");
                assert!(caret.top() >= 298.0 && caret.bottom() <= 788.0, "{columns} columns, {k:?} {i}: {caret:?}");
                // A line or so at a time.
                assert!((text_top(&ctx, &a) - was).abs() < 60.0, "{columns} columns, {k:?} {i}");
            }
        }
    }
}

/// A finger moves the message as far while the rows above are measured again as it does at rest:
/// the place kept for the view won over the drag, and most of it was lost.
#[test]
fn a_finger_moves_the_message_while_a_table_is_measured() {
    let finger = |phase, pos| Event::Touch { device_id: egui::TouchDeviceId(1), id: egui::TouchId(1), phase, pos, force: None };
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    let (mut a, ctx) = long("finger", 2, 300, 2);
    go(&ctx, &mut a, 300);
    still(&ctx, &mut a, 40);
    let mut at = egui::pos2(1000.0, 700.0);
    // The screen is known to be one by a touch before.
    frame(&ctx, &mut a, vec![finger(egui::TouchPhase::Start, at), finger(egui::TouchPhase::End, at)]);
    still(&ctx, &mut a, 40);
    frame(&ctx, &mut a, vec![Event::Text("Stationery and pens for the whole of the office upstairs".into())]);
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![finger(egui::TouchPhase::Start, at), Event::PointerMoved(at), button(at, true)]);
    let mut tops = Vec::new();
    for _ in 0..12 {
        at.y -= 10.0;
        frame(&ctx, &mut a, vec![finger(egui::TouchPhase::Move, at), Event::PointerMoved(at)]);
        tops.push(place(&ctx, &a, 300).top());
    }
    assert!((tops[0] - tops[11] - 100.0).abs() < 11.0, "{tops:?}");
}

/// Words marked with the mouse right after typing, down past the view's edge: the message stays
/// (it's followed to what's typed, not to what's marked).
#[test]
fn marking_past_the_edge_leaves_the_message_still() {
    let (mut a, ctx) = written("table-mark-edge", &[&["x"]]);
    let tall = (0..100).map(|i| format!("line {i}")).collect::<Vec<_>>().join("<br>");
    a.run("compose.pasteHtml", json!({"html": format!("<table border=1><tr><td>{tall}</td><td>b</td></tr></table>"), "at": 0}));
    still(&ctx, &mut a, 6);
    go(&ctx, &mut a, 0);
    still(&ctx, &mut a, 40);
    frame(&ctx, &mut a, vec![Event::Text("s".into())]);
    let was = text_top(&ctx, &a);
    let at = place(&ctx, &a, 0).left_top() + egui::vec2(20.0, 150.0);
    let button = |pos, pressed| Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    frame(&ctx, &mut a, vec![Event::PointerMoved(at), button(at, true)]);
    let to = egui::pos2(at.x + 10.0, 796.0);
    frame(&ctx, &mut a, vec![Event::PointerMoved(to)]);
    still(&ctx, &mut a, 20);
    assert_eq!(text_top(&ctx, &a), was);
    frame(&ctx, &mut a, vec![button(to, false)]);
    let id = compose(&a).id;
    let marked = a.ui.table_cards[&id][&0].cell(crate::reading::table_id(id, 0), 0).expect("the cell").sel.clone();
    assert!(marked.len() > 100, "{marked:?}");
}

/// A long table far under the view is measured, and then nothing more is drawn: none of its rows
/// was in view, none was ever measured, and each frame asked for another.
#[test]
fn a_long_table_out_of_view_comes_to_rest() {
    let (mut a, ctx) = written("table-far", &[&["x"]]);
    a.run("compose.update", json!({"body": format!("Before{}", "\nmore".repeat(60))}));
    let at = compose(&a).body.chars().count();
    let rows: String = (0..150).map(|r| format!("<tr><td>r{r}</td><td>words</td></tr>")).collect();
    a.run("compose.pasteHtml", json!({"html": format!("<table border=1>{rows}</table>"), "at": at}));
    still(&ctx, &mut a, 60);
    assert_eq!(text_top(&ctx, &a), 298.0, "the view at the message's top");
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    assert!(out.viewport_output.values().all(|v| !v.repaint_delay.is_zero()), "still drawing: {:?}", ctx.repaint_causes());
}

/// After Undo the cursor is in the cell it was in, whatever came or went before it: a row, a
/// column, or a row of a table in the cell; in the row that came back, when it was deleted just
/// now.
#[test]
fn undo_leaves_the_cursor_in_its_cell() {
    use mailcraft_engine::mime::TableChange as C;
    let inner: String = (0..4).map(|r| format!("<tr><td>i{r}</td><td>j{r}</td></tr>")).collect();
    let rows: String = (0..8).map(|r| format!("<tr><td>a{r}</td><td>b{r}</td><td>c{r}</td></tr>")).collect();
    let html = format!("<table border=1>{rows}<tr><td>x</td><td><table border=1>{inner}</table></td><td>y</td></tr></table>");
    let even = html.as_str();
    let merged = "<table border=1><tr><td colspan=3>Prices</td></tr><tr><td>pens</td><td>1</td><td>x1</td></tr></table>";
    let down = "<table border=1><tr><td>h</td><td>k</td></tr><tr><td rowspan=2>s</td><td>p</td></tr><tr><td>q</td></tr><tr><td>u</td><td>v</td></tr></table>";
    let uneven = "<table border=1><tr><td>a</td><td>b</td><td>c</td></tr><tr><td>d</td></tr><tr><td>e</td><td>f</td><td>g</td></tr></table>";
    let cases = [
        (merged, "pens", C::DeleteRow, "Prices", "Prices"),
        (down, "p", C::DeleteRow, "v", "v"),
        (down, "q", C::DeleteRow, "u", "q"),
        (down, "q", C::DeleteRow, "k", "k"),
        (down, "s", C::DeleteColumn, "v", "u"),
        (uneven, "d", C::DeleteColumn, "g", "g"),
        (uneven, "d", C::DeleteColumn, "c", "c"),
        (even, "a2", C::DeleteRow, "a3", "a2"),
        (even, "b2", C::DeleteColumn, "c2", "b2"),
    ];
    let shifted = [
        ("a2", C::RowBelow, "b6"),
        ("a2", C::RowAbove, "a2"),
        ("a2", C::DeleteRow, "c5"),
        ("b2", C::ColumnLeft, "b3"),
        ("a2", C::ColumnRight, "c4"),
        ("a2", C::DeleteColumn, "c4"),
        ("a2", C::RowBelow, "i2"),
        ("i1", C::RowBelow, "j3"),
        ("i1", C::RowBelow, "c2"),
    ];
    for (html, on, change, then, now) in cases.into_iter().chain(shifted.map(|(on, change, then)| (even, on, change, then, then))) {
        let (mut a, ctx) = written(&format!("table-undo-cell-{}-{on}-{change:?}-{then}", html.len()), &[&["x"]]);
        a.run("compose.pasteHtml", json!({"html": html, "at": 0}));
        still(&ctx, &mut a, 3);
        let id = compose(&a).id;
        let find = |a: &MailApp, t: &str| texts(a, 0).iter().position(|x| x == t).unwrap_or_else(|| panic!("{t}: {:?}", texts(a, 0)));
        let n = find(&a, on);
        go(&ctx, &mut a, n);
        let view = a.ui.table_cards.get_mut(&id).and_then(|v| v.get_mut(&0)).expect("the table");
        view.cell_mut(crate::reading::table_id(id, 0), n).expect("the cell").table_asked = Some(crate::rich_edit::TableAsk::Change(change));
        still(&ctx, &mut a, 3);
        let n = find(&a, then);
        go(&ctx, &mut a, n);
        press(&ctx, &mut a, Key::Z, Modifiers::COMMAND);
        still(&ctx, &mut a, 3);
        typed(&ctx, &mut a, vec![Event::Text("!".into())]);
        let is = texts(&a, 0);
        let there: Vec<_> = is.iter().filter(|t| t.contains('!')).collect();
        assert_eq!(there, [&format!("{now}!")], "{change:?} in {on} undone from {then}");
    }
}

/// The heights of small tables are kept apart from those of long texts, of which only the latest
/// are: a mail being read beside a message of many small tables lost its own.
#[test]
fn small_tables_keep_no_long_text() {
    let (mut a, ctx) = written("table-many-small", &[&["x"]]);
    for _ in 0..9 {
        a.run("compose.pasteHtml", json!({"html": "<table border=1><tr><td>a</td><td>b</td></tr></table>", "at": 0}));
    }
    still(&ctx, &mut a, 3);
    assert!(compose(&a).tables.len() > 8 && a.ui.long_text.is_empty(), "{} tables", compose(&a).tables.len());
}

/// A row or a column put in or taken out of a long table, and that undone, leave what's in view
/// where it is: every row's height was guessed again, and the message was thrown thousands of
/// points about before it settled.
#[test]
fn a_change_to_a_long_table_leaves_the_message_still() {
    changed("lines", "", 2, &"some words that go on ".repeat(9));
}

/// One of short words, which a long word typed makes too wide for the message.
#[test]
fn a_change_to_a_long_table_of_words_leaves_the_message_still() {
    changed("words", "", 2, "words");
}

/// One too wide for the message.
#[test]
fn a_change_to_a_long_wide_table_leaves_the_message_still() {
    changed("wide", "", 7, "words");
}

/// One with cells over two rows, drawn on a grid of its own.
#[test]
fn a_change_to_a_long_table_with_merged_cells_leaves_the_message_still() {
    let top = "<tr><td rowspan=2>top</td><td>a</td></tr><tr><td>b</td></tr>";
    changed("merged", top, 2, &"some words that go on ".repeat(9));
}

/// One of a hundred rows, which is drawn as a long one with one more.
#[test]
fn a_table_growing_long_leaves_the_message_still() {
    changed_in("hundred", "", 2, &"some words that go on ".repeat(9), 100, 50);
}

fn changed(name: &str, top: &str, columns: usize, words: &str) {
    changed_in(name, top, columns, words, 200, 100);
}

fn changed_in(name: &str, top: &str, columns: usize, words: &str, of: usize, at: usize) {
    use mailcraft_engine::mime::TableChange as C;
    let more = "<td>Internationalisation</td>".repeat(columns - 2);
    let rows: String = (0..of).map(|r| format!("<tr><td>r{r}</td><td>{}</td>{more}</tr>", if r % 3 == 0 { "short" } else { words })).collect();
    let (mut a, ctx) = written(&format!("table-change-{name}"), &[&["x"]]);
    a.run("compose.pasteHtml", json!({"html": format!("<table border=1>{top}{rows}</table>"), "at": 0}));
    still(&ctx, &mut a, 12);
    let id = compose(&a).id;
    // The row over the one that's changed.
    let over = |a: &MailApp| texts(a, 0).iter().position(|t| *t == format!("r{}", at - 1)).expect("its row");
    let shown = |a: &MailApp, n: usize| {
        let cell = a.ui.table_cards[&id][&0].cell(crate::reading::table_id(id, 0), n);
        cell.and_then(|e| e.shown(&ctx)).map(|r| r.top())
    };
    let watched = |a: &mut MailApp, was: f32, what: &str| {
        let n = over(a);
        for i in 0..12 {
            frame(&ctx, a, vec![]);
            let is = shown(a, n).unwrap_or(f32::INFINITY);
            assert!((is - was).abs() < 60.0, "{what}: {was}, and {i} later {is}");
        }
    };
    // (Beside a long word the lines would be one word wide, every row another height.)
    let long_word = "w".repeat(60);
    let changes = [Some(C::RowBelow), Some(C::RowAbove), Some(C::DeleteRow), Some(C::ColumnRight), None];
    for change in changes.into_iter().filter(|c| c.is_some() || words.len() < 10) {
        let cell = over(&a) + columns;
        go(&ctx, &mut a, cell);
        still(&ctx, &mut a, 12);
        let was = shown(&a, over(&a)).expect("drawn");
        match change {
            Some(change) => {
                let view = a.ui.table_cards.get_mut(&id).and_then(|v| v.get_mut(&0)).expect("the table");
                let cell = view.cell_mut(crate::reading::table_id(id, 0), cell).expect("the cell");
                cell.table_asked = Some(crate::rich_edit::TableAsk::Change(change));
                // (It's done once this frame is drawn.)
                frame(&ctx, &mut a, vec![]);
            }
            None => frame(&ctx, &mut a, vec![Event::Text(long_word.clone())]),
        }
        watched(&mut a, was, &format!("{change:?}"));
        still(&ctx, &mut a, 12);
        let was = shown(&a, over(&a)).expect("drawn");
        frame(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
        watched(&mut a, was, &format!("{change:?} undone"));
    }
}

/// Long tables in a message open as the app starts, cells over two rows or none: their rows out of
/// view were as short as egui's own text boxes, those of the first frame.
#[test]
fn a_long_table_open_at_the_start_is_measured_again() {
    let rows: String = (0..150).map(|r| format!("<tr><td>r{r}</td><td>words</td></tr>")).collect();
    for top in ["", "<tr><td rowspan=2>top</td><td>a</td></tr><tr><td>b</td></tr>"] {
        let (mut a, _) = app(&format!("table-at-start-{}", top.len()));
        a.session.prefs.new_mail_window = false;
        a.run("mail.new", json!({}));
        a.run("compose.pasteHtml", json!({"html": format!("<table border=1>{top}{rows}</table>"), "at": 0}));
        let ctx = egui::Context::default();
        still(&ctx, &mut a, 30);
        let tall: f32 = a.ui.editor.as_ref().expect("the text").cards.iter().map(|k| k.size.y).sum();
        // A pane's control in each, with the cell's room over and under it.
        let row = crate::sizes::PANE_CONTROL_H + 12.0;
        let count = if top.is_empty() { 150.0 } else { 152.0 };
        assert!((tall - count * row).abs() < 1.0, "{tall} for {count} rows of {row}");
    }
}
