//! A message's table as its columns change width with what's written in it, and what its cells
//! share with the message's text: its Undo and its spelling (found in review of #603).

use super::editing::*;
use super::*;

/// The box of block `n` of table 0 as it's drawn.
pub(super) fn place(ctx: &egui::Context, a: &MailApp, n: usize) -> egui::Rect {
    let id = compose(a).id;
    let cell = a.ui.table_cards.get(&id).and_then(|v| v.get(&0)).and_then(|v| v.cell(crate::reading::table_id(id, 0), n));
    cell.and_then(|e| e.shown(ctx)).expect("drawn")
}

/// The keyboard to block `n` of table 0, the cursor at its start.
pub(super) fn go(ctx: &egui::Context, a: &mut MailApp, n: usize) {
    a.ui.table_go.insert(compose(a).id, crate::reading::TableGo { table: 0, cell: n, sel: Some(0..0) });
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
}

/// The cursor at character `at` of the message's text.
pub(super) fn cursor_at(ctx: &egui::Context, a: &mut MailApp, at: usize) {
    a.ui.editor.as_mut().expect("the text").refocus = Some(at..at);
    frame(ctx, a, vec![]);
}

/// How tall the message's text is with table 0 in it.
fn tall(a: &MailApp) -> f32 {
    a.ui.editor.as_ref().expect("the text").cards.iter().map(|k| k.size.y).sum()
}

/// A list, an indent or a picture in one cell leaves the row's cells side by side: every row went
/// one cell under another.
#[test]
fn a_list_in_a_cell_leaves_the_columns_side_by_side() {
    let words = "Some words that wrap a little in a column of six";
    let two = [[words; 6], [words; 6]];
    // Its words don't fit beside each other: scrolled sideways.
    let one = [["Internationalisation of stationery"; 7]];
    for (name, rows) in [("two", two.iter().map(|r| &r[..]).collect::<Vec<_>>()), ("one", one.iter().map(|r| &r[..]).collect())] {
        for (what, k, m) in [
            ("nothing", Key::ArrowRight, Modifiers::NONE),
            ("list", Key::L, Modifiers::COMMAND | Modifiers::SHIFT),
            ("indent", Key::T, Modifiers::COMMAND),
        ] {
            let (mut a, ctx) = written(&format!("table-side-{name}-{what}"), &rows);
            go(&ctx, &mut a, 0);
            press(&ctx, &mut a, k, m);
            for _ in 0..3 {
                frame(&ctx, &mut a, vec![]);
            }
            let cells: Vec<egui::Rect> = (0..rows[0].len()).map(|n| place(&ctx, &a, n)).collect();
            assert!(cells.windows(2).all(|w| w[0].right() <= w[1].left()), "{name} {what}: {cells:?}");
        }
        let (mut a, ctx) = written(&format!("table-side-{name}-picture"), &rows);
        a.services = Box::new(Recorder(Default::default()));
        go(&ctx, &mut a, 0);
        typed(&ctx, &mut a, vec![Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::RED)))]);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        assert!(place(&ctx, &a, 0).right() <= place(&ctx, &a, 1).left(), "{name} picture");
    }
}

/// A long table's rows out of view are as tall as their columns make them now, wider or narrower,
/// and the cell being written in stays in view meanwhile.
#[test]
fn a_long_tables_rows_are_measured_again() {
    let words = "some words that go on ".repeat(9);
    let data: Vec<[String; 2]> = (0..300).map(|r| [format!("r{r}"), words.clone()]).collect();
    let rows: Vec<Vec<&str>> = data.iter().map(|r| r.iter().map(String::as_str).collect()).collect();
    let (mut a, ctx) = written("table-long-widths", &rows.iter().map(Vec::as_slice).collect::<Vec<_>>());
    let settle = |a: &mut MailApp| {
        for _ in 0..40 {
            frame(&ctx, a, vec![]);
        }
    };
    let anew = |a: &mut MailApp| {
        let had = tall(a);
        a.ui.long_text.clear();
        settle(a);
        (had, tall(a))
    };
    settle(&mut a);
    let first = tall(&a);
    let seen = |a: &MailApp, n: usize| {
        let r = place(&ctx, a, n);
        r.top() > 0.0 && r.bottom() < SIZE.y
    };
    // In a cell far down, and in the last row, a letter at a time.
    for n in [400, 598] {
        go(&ctx, &mut a, n);
        settle(&mut a);
        assert!(seen(&a, n), "{n} come to: {:?}", place(&ctx, &a, n));
        for ch in "Stationery and pens".chars() {
            frame(&ctx, &mut a, vec![Event::Text(ch.into())]);
            for _ in 0..3 {
                frame(&ctx, &mut a, vec![]);
                assert!(seen(&a, n), "{n} in view at {ch:?}: {:?}", place(&ctx, &a, n));
            }
        }
        // Wide enough for the words beside it to take another line.
        typed(&ctx, &mut a, vec![Event::Text(" for the whole of the office upstairs".into())]);
        settle(&mut a);
        assert!(seen(&a, n), "{n}: {:?}", place(&ctx, &a, n));
        assert!(tall(&a) > first + 300.0, "{first}, then {}", tall(&a));
        go(&ctx, &mut a, n);
        press(&ctx, &mut a, Key::A, Modifiers::COMMAND);
        press(&ctx, &mut a, Key::Delete, Modifiers::NONE);
        settle(&mut a);
        let (had, is) = anew(&mut a);
        assert!((had - is).abs() < 1.0, "{had} once it's narrow again, measured anew {is}");
    }
    // A long word at once; the wheel is the reader's all the same.
    go(&ctx, &mut a, 400);
    typed(&ctx, &mut a, vec![Event::Text("w".repeat(60))]);
    for k in 0..40 {
        frame(&ctx, &mut a, vec![]);
        assert!(k < 4 || seen(&a, 400), "frame {k}: {:?}", place(&ctx, &a, 400));
    }
    assert!(seen(&a, 400), "{:?}", place(&ctx, &a, 400));
    let (had, is) = anew(&mut a);
    assert!((had - is).abs() < 1.0 && is > first + 300.0, "{first}, then {had}, measured anew {is}");
    // Its columns wide again.
    go(&ctx, &mut a, 400);
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    let wheel = Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        // (Over rows still as tall as the word made them.)
        delta: egui::vec2(0.0, 20_000.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    };
    frame(&ctx, &mut a, vec![Event::PointerMoved(egui::pos2(800.0, 600.0)), wheel]);
    settle(&mut a);
    assert!(!seen(&a, 400), "{:?}", place(&ctx, &a, 400));
    assert!((tall(&a) - first).abs() < 1.0, "{} undone, {first} before", tall(&a));
    // In a bigger font.
    a.session.compose.as_mut().unwrap().size = Some(24);
    settle(&mut a);
    let (had, is) = anew(&mut a);
    assert!((had - is).abs() < 1.0 && is > first * 2.0, "{had}, measured anew {is}");
    // And nothing more to draw once it is.
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    assert!(out.viewport_output.values().all(|v| !v.repaint_delay.is_zero()));
}

/// The same of a long table with a cell over two rows.
#[test]
fn a_long_table_with_a_tall_cell_is_measured_again() {
    let words = "some words that go on ".repeat(9);
    let rows: String = (0..300).map(|r| format!("<tr><td>r{r}</td><td>{words}</td></tr>")).collect();
    let open = |name: &str, top: &str| {
        let (mut a, ctx) = written(&format!("table-long-tall-{name}"), &[&["x"]]);
        a.run("compose.update", json!({"body": "Before"}));
        let html = format!("<table border=1><tr><td rowspan=2>{top}</td><td>a</td></tr><tr><td>b</td></tr>{rows}</table>");
        a.run("compose.pasteHtml", json!({"html": html, "at": 6}));
        for _ in 0..6 {
            frame(&ctx, &mut a, vec![]);
        }
        (a, ctx)
    };
    // Beside the words, and scrolled sideways.
    for (name, long) in [("words", "Stationery and pens for the whole of the office upstairs".to_string()), ("word", "w".repeat(60))] {
        let as_pasted = tall(&open(&format!("pasted-{name}"), &long).0);
        let (mut a, ctx) = open(&format!("typed-{name}"), "");
        let first = tall(&a);
        go(&ctx, &mut a, 0);
        typed(&ctx, &mut a, vec![Event::Text(long)]);
        for _ in 0..6 {
            frame(&ctx, &mut a, vec![]);
        }
        assert!((tall(&a) - as_pasted).abs() < 3.0 && as_pasted > first + 300.0, "{name}: {first}, then {}, as pasted {as_pasted}", tall(&a));
    }
}

/// A look given to a cell and a new line in it are steps of their own to undo, however
/// soon after what was typed: Undo took the words with the look.
#[test]
fn a_look_in_a_cell_is_undone_alone() {
    let shift = Modifiers::COMMAND | Modifiers::SHIFT;
    let ways: [(&str, Event); 3] =
        [("centred", key(Key::E, Modifiers::COMMAND)), ("list", key(Key::L, shift)), ("line", key(Key::Enter, Modifiers::NONE))];
    for (name, event) in ways {
        let (mut a, ctx) = written(&format!("table-undo-{name}"), &[&["", "b"]]);
        go(&ctx, &mut a, 0);
        for ch in "hello".chars() {
            frame(&ctx, &mut a, vec![Event::Text(ch.into())]);
        }
        let before = compose(&a).tables.clone();
        frame(&ctx, &mut a, vec![event]);
        frame(&ctx, &mut a, vec![]);
        assert_ne!(compose(&a).tables, before, "{name}");
        typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(texts(&a, 0)[0], "hello", "{name} undone");
        typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
        assert_eq!(texts(&a, 0)[0], "", "{name}, and the word in one");
    }
}

/// A word misspelled after a table of many words no dictionary has is marked: the marks there are
/// at most all went to the table's own text, unseen.
#[test]
fn a_word_after_a_big_table_is_marked() {
    let rows = [["qwzxa", "qwzxb", "qwzxc", "qwzxd"]; 260];
    let (mut a, ctx) = written("table-spelling-after", &rows.iter().map(|r| &r[..]).collect::<Vec<_>>());
    let body = compose(&a).body.replace("After", "After tomorow");
    a.run("compose.update", json!({"body": body}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(compose(&a).table_places().len(), 1);
    let marks = a.ui.editor.as_ref().expect("the text").misspelled();
    let words: Vec<String> = marks.iter().map(|r| compose(&a).body.chars().skip(r.start).take(r.len()).collect()).collect();
    assert_eq!(words, ["tomorow"]);
}

/// A draft in a font, its table with an empty cell as it was pasted, opens again in that font.
#[test]
fn a_draft_opens_again_with_an_empty_cell_in_its_font() {
    let (mut a, ctx) = written("table-draft-empty", &[&["Paper", "12.50"], &["Ink", ""]]);
    {
        let c = a.session.compose.as_mut().unwrap();
        (c.font, c.size) = (Some("Georgia".into()), Some(14));
    }
    a.run("compose.update", json!({"subject": "Prices of paper"}));
    a.run("compose.saveDraft", json!({}));
    a.session.compose = None;
    a.run("folder.open", json!({"account": "sample", "folder": "Drafts"}));
    let draft = a.session.list.iter().find(|m| m.subject == "Prices of paper").map(|m| m.key.to_id()).expect("the draft");
    a.run("list.open", json!({"key": draft}));
    frame(&ctx, &mut a, vec![]);
    a.run("draft.edit", json!({"key": draft}));
    let cells = mailcraft_engine::mime::TableCells::of(&compose(&a).tables[0]).expect("a table");
    let looks: Vec<_> = cells.texts().iter().take(3).map(|(t, s)| (t.as_str(), s.style(0).font, s.style(0).size)).collect();
    assert_eq!(looks, ["Paper", "12.50", "Ink"].map(|t| (t, Some("Georgia".to_string()), Some(14))));
}

/// A table is right under what's written before it, and what's after it right under the table,
/// however many its rows and long its last one: a gap as tall as the table was under it when that
/// row's words didn't fit on one line, and one of a pixel a row over it.
#[test]
fn no_gap_around_a_long_table() {
    let long = "some words that go on ".repeat(20);
    let word = "w".repeat(900);
    for (name, last) in [("short", "x"), ("long", long.as_str()), ("word", word.as_str()), ("empty", "")] {
        for columns in [2, 3] {
            let row = ["Paper"; 3];
            let end = [last; 3];
            let mut rows = vec![&row[..columns]; 60];
            rows.push(&end[..columns]);
            let (mut a, ctx) = written(&format!("table-gap-{name}-{columns}"), &rows);
            let end = compose(&a).table_places()[0].1.end;
            cursor_at(&ctx, &mut a, end + 1);
            for _ in 0..4 {
                frame(&ctx, &mut a, vec![]);
            }
            let ed = a.ui.editor.as_ref().expect("the text");
            let table = ed.card_rects[0].1;
            let text = ed.shown(&ctx).expect("drawn");
            let (over, under) = (table.top() - text.top(), text.bottom() - table.bottom());
            assert!((15.0..25.0).contains(&over) && (15.0..25.0).contains(&under), "{name}, {columns}: {table:?} in {text:?}");
        }
    }
}

/// In the dark theme, the light page a table is drawn on covers none of the text above it, nor
/// under it: the tails of its letters were cut.
#[test]
fn a_tables_light_page_covers_no_text() {
    let (mut a, ctx) = written("table-dark-page", &[&["Paper", "12"]]);
    a.ui.dark = Some(true);
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.tokens.dark);
    let out = sized_frame(&ctx, &mut a, SIZE, vec![]);
    let table = a.ui.editor.as_ref().expect("the text").card_rects[0].1;
    let white = crate::theme::Tokens::light().surface;
    let pages: Vec<egui::Rect> = out
        .shapes
        .iter()
        .filter_map(|s| if let egui::Shape::Rect(r) = &s.shape { (r.fill == white && r.rect.top() <= table.top()).then_some(r.rect) } else { None })
        .filter(|r| r.contains(table.left_top()))
        .collect();
    let text = out.shapes.iter().find_map(|s| match &s.shape {
        egui::Shape::Text(t) if t.galley.text().starts_with("Before") => Some((t.pos, t.galley.clone())),
        _ => None,
    });
    let (at, galley) = text.expect("the message's text");
    let above = at.y + galley.rows[0].rect().bottom();
    assert_eq!(pages.len(), 1, "{pages:?}");
    assert!(pages[0].top() >= above, "{:?} over the line ending at {above}", pages[0]);
    let after = at.y + galley.rows.last().expect("a row").rect().top();
    assert!(pages[0].bottom() <= after, "{:?} over the line from {after}", pages[0]);
}
