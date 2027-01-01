//! A message's tables at their edges: what's typed beside one, two of them, one longer than the
//! window, one as big as a table gets, and pictures in their cells (found in review of #603).

use super::editing::*;
use super::*;

/// The cursor at character `at` of the message's text, which has the keyboard.
fn cursor(ctx: &egui::Context, a: &mut MailApp, at: usize) {
    let text = crate::rich_edit::body_id(compose(a));
    ctx.memory_mut(|m| m.request_focus(text));
    let mut state = egui::TextEdit::load_state(ctx, text).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::one(egui::text::CCursor::new(at))));
    state.store(ctx, text);
    frame(ctx, a, vec![]);
}

/// The cell of table 0 with the keyboard, of the first `cells`.
fn on(a: &MailApp, ctx: &egui::Context, cells: usize) -> Option<usize> {
    (0..cells).find(|n| ctx.memory(|m| m.has_focus(cell(a, 0, *n))))
}

/// Typed after a table that ends the message, or at the start of one that begins it, words go on
/// a line of their own, and Backspace at the start of the line under it doesn't join them.
#[test]
fn words_beside_a_table_leave_it_a_table() {
    let (mut a, ctx) = written("table-beside", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let end = compose(&a).table_places()[0].1.end;
    let before = compose(&a).body.clone();
    cursor(&ctx, &mut a, end + 1);
    press(&ctx, &mut a, Key::Backspace, Modifiers::NONE);
    assert_eq!((compose(&a).body.as_str(), compose(&a).table_places().len()), (before.as_str(), 1));
    typed(&ctx, &mut a, vec![Event::Text("Z".into())]);
    assert!(compose(&a).body.ends_with("8.00\nZAfter"), "{:?}", compose(&a).body);

    // One with nothing after it: out of its last cell, a line to write on; and typed at its end.
    let n = compose(&a).body.chars().count();
    let c = a.session.compose.as_mut().unwrap();
    mailcraft_engine::mime::rich::splice(&mut c.body, &mut c.styles, end..n, "", &mailcraft_engine::mime::rich::Styles::plain(""));
    frame(&ctx, &mut a, vec![]);
    cursor(&ctx, &mut a, end);
    typed(&ctx, &mut a, vec![Event::Text("Y".into())]);
    typed(&ctx, &mut a, vec![Event::Text("es".into())]);
    assert!(compose(&a).body.ends_with("8.00\nYes"), "{:?}", compose(&a).body);
    let c = a.session.compose.as_mut().unwrap();
    mailcraft_engine::mime::rich::splice(&mut c.body, &mut c.styles, end..end + 4, "", &mailcraft_engine::mime::rich::Styles::plain(""));
    ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 3)));
    typed(&ctx, &mut a, vec![]);
    press(&ctx, &mut a, Key::ArrowDown, Modifiers::NONE);
    typed(&ctx, &mut a, vec![Event::Text("Thanks".into())]);
    assert!(compose(&a).body.ends_with("8.00\nThanks"), "{:?}", compose(&a).body);
    assert!(compose(&a).bodies().1.is_some_and(|h| h.contains("<table") && h.contains("Thanks")));

    // At the start of one that begins the message.
    let c = a.session.compose.as_mut().unwrap();
    mailcraft_engine::mime::rich::splice(&mut c.body, &mut c.styles, 0..7, "", &mailcraft_engine::mime::rich::Styles::plain(""));
    frame(&ctx, &mut a, vec![]);
    cursor(&ctx, &mut a, 0);
    typed(&ctx, &mut a, vec![Event::Text("H".into())]);
    typed(&ctx, &mut a, vec![Event::Text("i".into())]);
    assert!(compose(&a).body.starts_with("Hi\nPaper"), "{:?}", compose(&a).body);
    assert_eq!(compose(&a).table_places().len(), 1);
}

/// Spelling is checked in a table's cells, the wavy line under the word where it's seen: it was
/// under the table's text, unseen above it, and none was in the cells.
#[test]
fn a_misspelled_word_is_marked_in_its_cell() {
    let (mut a, ctx) = written("table-spelling", &[&["Ink", "tomorow"], &["Pens", "Glue"]]);
    let red = a.ui.tokens.danger;
    let waves = |ctx: &egui::Context, a: &mut MailApp| {
        let out = sized_frame(ctx, a, SIZE, vec![]);
        let mut found = Vec::new();
        for s in &out.shapes {
            if let egui::Shape::Path(p) = &s.shape
                && p.stroke.color == egui::epaint::ColorMode::Solid(red)
            {
                found.push(egui::Rect::from_points(&p.points));
            }
        }
        found
    };
    waves(&ctx, &mut a);
    let word = shown(&ctx, &mut a, "tomorow").expand(3.0);
    let found = waves(&ctx, &mut a);
    assert!(found.len() == 1 && word.contains_rect(found[0]), "{found:?} under {word:?}");
}

/// Of two empty tables, Backspace takes out the one it's after.
#[test]
fn backspace_takes_out_the_table_its_after() {
    let (mut a, _) = app("table-two-empty");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "s", "body": "A\nB\nC"}));
    a.run("compose.insertTable", json!({"rows": 2, "columns": 2, "at": 1}));
    a.run("compose.insertTable", json!({"rows": 3, "columns": 5, "at": 5}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let first = compose(&a).table_places()[0].1.clone();
    cursor(&ctx, &mut a, first.end);
    press(&ctx, &mut a, Key::Backspace, Modifiers::NONE);
    assert_eq!((compose(&a).tables.len(), texts(&a, 0).len()), (1, 15), "the 3 × 5 one stays: {:?}", compose(&a).body);
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!((texts(&a, 0).len(), texts(&a, 1).len()), (4, 15), "and Undo brings the other back");
}

/// In a table longer than the window, Down goes to the row under, in view or not; never to one
/// that was drawn there before it was scrolled.
#[test]
fn down_goes_a_row_at_a_time_in_a_long_table() {
    let data: Vec<Vec<String>> = (0..120).map(|r| (0..3).map(|c| format!("r{r}c{c}")).collect()).collect();
    let rows: Vec<Vec<&str>> = data.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let (mut a, ctx) = written("table-long", &rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    for start in [1, 220] {
        // Come to in one go, far from where it was.
        a.ui.table_go.insert(compose(&a).id, crate::reading::TableGo { table: 0, cell: start, sel: Some(0..0) });
        for _ in 0..6 {
            frame(&ctx, &mut a, vec![]);
        }
        assert_eq!(on(&a, &ctx, 360), Some(start));
        for k in 1..=30 {
            press(&ctx, &mut a, Key::ArrowDown, Modifiers::NONE);
            assert_eq!(on(&a, &ctx, 360), Some(start + 3 * k), "from {start}, after {k}");
        }
        for k in (0..30).rev() {
            press(&ctx, &mut a, Key::ArrowUp, Modifiers::NONE);
            assert_eq!(on(&a, &ctx, 360), Some(start + 3 * k), "up from {start}, {k} left");
        }
    }
}

/// The cursor sent to a cell far down a long table is there at once: the one it came from was
/// taken for the one written in as often, and the far one wasn't drawn.
#[test]
fn a_far_cell_is_come_to_at_once() {
    let data: Vec<Vec<String>> = (0..120).map(|r| (0..3).map(|c| format!("r{r}c{c}")).collect()).collect();
    let rows: Vec<Vec<&str>> = data.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let (mut a, ctx) = written("table-far", &rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    for turn in 0..20 {
        let to = if turn % 2 == 0 { 1 } else { 220 };
        a.ui.table_go.insert(compose(&a).id, crate::reading::TableGo { table: 0, cell: to, sel: Some(0..0) });
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        assert_eq!(on(&a, &ctx, 360), Some(to), "turn {turn}");
    }
}

/// Pictures picked together go into the cell in their order, and the text's cursor stays.
#[test]
fn pictures_go_into_a_cell_in_order() {
    let (mut a, ctx) = written("table-pictures", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let rect = shown(&ctx, &mut a, "Ink");
    click(&ctx, &mut a, rect.right_center());
    frame(&ctx, &mut a, vec![]);
    let was = a.ui.editor.as_ref().map(|e| e.sel.clone());
    let mut cids = Vec::new();
    for name in ["one.png", "two.png"] {
        let place = a.picture_place(json!({"name": name, "data": [137, 80, 78, 71]}));
        let put = a.session.run("compose.insertPicture", &place);
        cids.push(put.as_ref().unwrap()["cid"].as_str().unwrap().to_string());
        a.place_picture(put);
    }
    let t = mailcraft_engine::mime::TableCells::of(&compose(&a).tables[0]).unwrap();
    let (text, styles) = &t.texts()[2];
    assert_eq!(mailcraft_engine::mime::rich::pictures(text, styles), cids, "{text:?}");
    assert_eq!(a.ui.editor.as_ref().map(|e| e.sel.clone()), was);
}

/// A list in a cell is one still once Tab makes a row (its table is laid out anew).
#[test]
fn a_list_in_a_cell_stays_one() {
    let (mut a, ctx) = written("table-list", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 0)));
    frame(&ctx, &mut a, vec![]);
    press(&ctx, &mut a, Key::L, Modifiers::COMMAND | Modifiers::SHIFT);
    ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 3)));
    typed(&ctx, &mut a, vec![]);
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    typed(&ctx, &mut a, vec![Event::Text("Pens".into())]);
    assert_eq!(texts(&a, 0), ["Paper", "12.50", "Ink", "8.00", "Pens", ""]);
    assert!(compose(&a).tables[0].code.contains("<ul>"), "{}", compose(&a).tables[0].code);
}

/// A table with the most rows gets no more, and says so: nothing to undo, and what was undone can
/// be done again.
#[test]
fn a_table_as_big_as_it_gets_says_so() {
    let (mut a, ctx) = written("table-full", &[&["Paper", "12.50"]]);
    a.run("compose.insertTable", json!({"rows": 1000, "columns": 1, "at": 0}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let end = compose(&a).body.chars().count();
    cursor(&ctx, &mut a, end);
    typed(&ctx, &mut a, vec![Event::Text("x".into())]);
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    let before = compose(&a).body.clone();
    a.ui.table_go.insert(compose(&a).id, crate::reading::TableGo { table: 0, cell: 999, sel: None });
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    assert_eq!((texts(&a, 0).len(), on(&a, &ctx, 1000)), (1000, Some(999)));
    assert!(a.session.notices.iter().any(|n| n.text == "The table can't be made any bigger"), "{:?}", a.session.notices);
    typed(&ctx, &mut a, vec![key(Key::Y, Modifiers::COMMAND)]);
    assert_ne!(compose(&a).body, before, "Redo is there still");
}

/// Two messages in windows of their own, each with a table: Tab after its last cell makes a row, whichever
/// was drawn last.
#[test]
fn each_messages_table_has_its_own_cursor() {
    let (mut a, _) = app("table-windows");
    a.session.prefs.new_mail_window = true;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    for s in ["One", "Two"] {
        a.run("mail.new", json!({}));
        a.run("compose.update", json!({"to": "ann@x.example", "subject": s, "body": "Before\nAfter"}));
        a.run("compose.pasteHtml", json!({"html": "<table border=1><tr><td>a</td><td>b</td></tr></table>", "at": 6}));
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
    }
    let ids: Vec<u64> = a.session.all_composes().map(|c| c.id).collect();
    let cell = |id: u64, n: usize| crate::rich_edit::text_id(crate::reading::cell_id(crate::reading::table_id(id, 0), n));
    // (One context draws one of them at a time, with one keyboard: what each window's own has is
    // put there before it's drawn.)
    let turn = |a: &mut MailApp, id: u64, events: Vec<Event>| {
        assert!(a.use_compose(id));
        ctx.memory_mut(|m| m.request_focus(cell(id, 1)));
        frame(&ctx, a, events);
    };
    for id in &ids {
        turn(&mut a, *id, vec![]);
        turn(&mut a, *id, vec![]);
    }
    for id in &ids {
        turn(&mut a, *id, vec![key(Key::Tab, Modifiers::NONE)]);
        frame(&ctx, &mut a, vec![]);
        assert_eq!(a.ui.table_focus.get(id), Some(&(0, 2)), "Tab after message {id}'s last cell makes a row");
    }
}

/// What a big table costs a frame, a letter typed in it, and an Undo.
#[test]
#[ignore = "a measurement: cargo test --release -p mailcraft-ui-egui --lib measure_a_big_table -- --ignored --nocapture"]
fn measure_a_big_table() {
    for rows in [60, 300, 600] {
        let data: Vec<Vec<String>> = (0..rows).map(|r| (0..9).map(|c| format!("r{r}c{c}")).collect()).collect();
        let cells: Vec<Vec<&str>> = data.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
        let (mut a, ctx) = written("table-measured", &cells.iter().map(Vec::as_slice).collect::<Vec<_>>());
        let timed = |a: &mut MailApp, events: Vec<Event>| {
            let start = std::time::Instant::now();
            frame(&ctx, a, events);
            start.elapsed()
        };
        for _ in 0..30 {
            frame(&ctx, &mut a, vec![]);
        }
        let median = |mut all: Vec<std::time::Duration>| {
            all.sort();
            all[all.len() / 2]
        };
        let idle = median((0..30).map(|_| timed(&mut a, vec![])).collect());
        ctx.memory_mut(|m| m.request_focus(cell(&a, 0, 3)));
        typed(&ctx, &mut a, vec![]);
        let letter = median((0..15).map(|_| timed(&mut a, vec![Event::Text("x".into())])).collect());
        let undo = timed(&mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
        println!("MEASURE a table of {} cells: a frame {idle:?}, a letter {letter:?}, an undo {undo:?}", rows * 9);
    }
}
