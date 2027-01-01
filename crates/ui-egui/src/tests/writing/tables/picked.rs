//! What's put in a message with tables from elsewhere: a signature, a template, what was cut and
//! copied, a picture; and what stays selected (found in review of #603).

use mailcraft_engine::mime::rich::{Style, Styles};

use super::editing::*;
use super::*;

/// Characters `from` to `to` of the message's text selected, with the keyboard in it.
fn select(ctx: &egui::Context, a: &mut MailApp, from: usize, to: usize) {
    let text = crate::rich_edit::body_id(compose(a));
    ctx.memory_mut(|m| m.request_focus(text));
    let mut state = egui::TextEdit::load_state(ctx, text).unwrap_or_default();
    state.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(from), egui::text::CCursor::new(to))));
    state.store(ctx, text);
    frame(ctx, a, vec![]);
}

fn focus(ctx: &egui::Context, a: &mut MailApp, i: usize, n: usize) {
    ctx.memory_mut(|m| m.request_focus(cell(a, i, n)));
    typed(ctx, a, vec![]);
}

/// A column is as wide as what's written in it now, in the message's own size: a longer word
/// typed in a cell was broken in two, and so was every word in a bigger font.
#[test]
fn a_column_grows_with_what_is_written_in_it() {
    let (mut a, ctx) = written("table-widths", &[&["Ink", "8.00"], &["Paper", "12.50"]]);
    let tall = |ctx: &egui::Context, a: &MailApp, n: usize| {
        let id = compose(a).id;
        let r = a.ui.table_cards.get(&id).and_then(|v| v.get(&0)).and_then(|v| v.cell(crate::reading::table_id(id, 0), n)).and_then(|e| e.shown(ctx));
        r.expect("drawn").height()
    };
    let line = tall(&ctx, &a, 0);
    focus(&ctx, &mut a, 0, 0);
    typed(&ctx, &mut a, vec![Event::Text("Stationery".into())]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(tall(&ctx, &a, 0), line, "one line still");
    assert!(shown(&ctx, &mut a, "Paper").left() < shown(&ctx, &mut a, "12.50").left() - 60.0, "what's beside it moved along");
    a.session.compose.as_mut().unwrap().size = Some(24);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let big = tall(&ctx, &a, 1);
    assert!((line * 1.7..line * 2.7).contains(&big), "one line of 24 points: {big}, {line} before");
    assert!((0..4).all(|n| tall(&ctx, &a, n) == big));
}

/// A signature picked with the cursor in a cell goes under the table, and Undo takes it away.
#[test]
fn a_signature_goes_after_the_table_its_picked_in() {
    let (mut a, ctx) = written("table-signature", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    a.run("account.setSignature", json!({"account": "sample", "name": "Short", "signature": "R."}));
    // The text's own cursor was left in the middle of where the table is.
    select(&ctx, &mut a, 0, 3);
    focus(&ctx, &mut a, 0, 2);
    typed(&ctx, &mut a, vec![Event::Text("x".into())]);
    let before = (compose(&a).body.clone(), compose(&a).tables.clone());
    a.insert_signature(Some("Short".into()));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let c = compose(&a);
    assert_eq!((c.table_places().len(), c.tables.clone()), (1, before.1.clone()), "{:?}", c.body);
    let after = c.body.split_once("8.00").expect("the table's text").1;
    assert!(after.contains("R.") && after.ends_with("After"), "{:?}", c.body);
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!((compose(&a).body.clone(), compose(&a).tables.clone()), before, "undone");
    // At a place in the middle of it, asked for by a command: after it too.
    let r = compose(&a).table_places()[0].1.clone();
    a.run("compose.insertSignature", json!({"name": "Short", "at": r.start + 3}));
    assert_eq!(compose(&a).table_places().len(), 1, "{:?}", compose(&a).body);
}

/// All of a message cut and pasted back has its table, and is itself again; pasted as text alone,
/// its words.
#[test]
fn a_table_cut_is_pasted_back() {
    let (mut a, ctx) = written("table-cut", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let (was, tables) = (compose(&a).body.clone(), compose(&a).tables.clone());
    select(&ctx, &mut a, 0, was.chars().count());
    typed(&ctx, &mut a, vec![Event::Cut]);
    assert_eq!((compose(&a).body.as_str(), compose(&a).tables.len()), ("", 0));
    typed(&ctx, &mut a, vec![Event::Paste(was.replace('\n', "\r\n"))]);
    assert_eq!((&compose(&a).body, &compose(&a).tables, compose(&a).table_places().len()), (&was, &tables, 1));
    // And each step back.
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!(compose(&a).body, "");
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    assert_eq!((&compose(&a).body, &compose(&a).tables, compose(&a).table_places().len()), (&was, &tables, 1));
    // Other words on the clipboard since are what's pasted.
    select(&ctx, &mut a, 0, 0);
    typed(&ctx, &mut a, vec![Event::Paste("Paper\t12.50".into())]);
    assert_eq!((compose(&a).tables.len(), compose(&a).body.starts_with("Paper\t12.50Before")), (1, true), "{:?}", compose(&a).body);
}

/// Formatted text and a template put in right beside a table go on a line of their own.
#[test]
fn what_is_put_in_beside_a_table_has_its_own_line() {
    let (mut a, ctx) = written("table-beside-paste", &[&["Paper", "12.50"]]);
    let end = compose(&a).table_places()[0].1.end;
    select(&ctx, &mut a, end, end);
    crate::TEST_CLIPBOARD_HTML.with(|h| *h.borrow_mut() = Some("<b>Bold</b> words".into()));
    typed(&ctx, &mut a, vec![Event::Paste("Bold words".into())]);
    crate::TEST_CLIPBOARD_HTML.with(|h| *h.borrow_mut() = None);
    assert!(compose(&a).body.contains("12.50\nBold words\nAfter"), "{:?}", compose(&a).body);
    assert_eq!(compose(&a).table_places().len(), 1);

    let mut ed = a.ui.editor.take().unwrap();
    ed.sel = end..end;
    let c = a.session.compose.as_mut().unwrap();
    crate::rich_edit::apply(&mut ed, c, crate::rich_edit::Op::Template("Kind regards".into(), Styles::plain("Kind regards")));
    a.ui.editor = Some(ed);
    assert!(compose(&a).body.contains("12.50\nKind regards\nBold"), "{:?}", compose(&a).body);

    // By its command, at the table's end and in the middle of it.
    a.run("templates.save", json!({"title": "Thanks", "text": "Thank you"}));
    for at in [end, end - 2] {
        a.run("compose.insertTemplate", json!({"title": "Thanks", "at": at}));
        assert!(compose(&a).body.contains("12.50\nThank you\n"), "{:?}", compose(&a).body);
        assert_eq!(compose(&a).table_places().len(), 1);
    }
}

/// Ctrl+V of a picture goes into the cell with the cursor.
#[test]
fn a_picture_is_pasted_into_a_cell() {
    let (mut a, ctx) = written("table-paste-picture", &[&["Paper", "12.50"]]);
    a.services = Box::new(Recorder(Default::default()));
    focus(&ctx, &mut a, 0, 0);
    let body = compose(&a).body.clone();
    typed(&ctx, &mut a, vec![Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::RED)))]);
    let c = compose(&a);
    assert_eq!((c.inline.len(), c.tables.len()), (1, 1));
    assert!(c.tables[0].code.contains(&format!("cid:{}", c.inline[0].cid)), "in the cell, of {:?}", c.body);
    assert_ne!(c.body, body);
    assert!(c.own_pictures(), "it goes with the message as a file does");
    // The cursor is after it, there and in the message's own text: "Z" went before the picture.
    let picture = mailcraft_engine::mime::rich::PICTURE;
    typed(&ctx, &mut a, vec![Event::Text("Z".into())]);
    assert!(texts(&a, 0)[0].contains(&format!("{picture}Z")), "{:?}", texts(&a, 0));
    select(&ctx, &mut a, 3, 3);
    typed(&ctx, &mut a, vec![Event::PasteImage(std::sync::Arc::new(egui::ColorImage::filled([2, 2], egui::Color32::RED)))]);
    typed(&ctx, &mut a, vec![Event::Text("Z".into())]);
    assert!(compose(&a).body.starts_with(&format!("Bef{picture}Zore")), "{:?}", compose(&a).body);
}

/// A space typed in an empty cell and undone is gone from its box: it came back with the next
/// letter.
#[test]
fn a_space_undone_in_an_empty_cell_is_gone() {
    let (mut a, ctx) = written("table-space", &[&["Paper", "12.50"], &["Ink", ""]]);
    focus(&ctx, &mut a, 0, 2);
    typed(&ctx, &mut a, vec![Event::Text("s".into())]);
    focus(&ctx, &mut a, 0, 3);
    typed(&ctx, &mut a, vec![Event::Text(" ".into())]);
    typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
    focus(&ctx, &mut a, 0, 3);
    typed(&ctx, &mut a, vec![Event::Text("x".into())]);
    assert_eq!(texts(&a, 0)[3], "x");
}

/// From one table to another right under it, the arrows go by the place between them, back too.
#[test]
fn arrows_go_from_a_table_to_the_next() {
    let (mut a, ctx) = written("table-meet", &[&["a", "b"]]);
    let end = compose(&a).table_places()[0].1.end;
    a.run("compose.pasteHtml", json!({"html": "<table border=1><tr><td>c</td><td>d</td></tr></table>", "at": end}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let places = compose(&a).table_places();
    assert_eq!((places.len(), places[0].1.end + 1), (2, places[1].1.start), "they meet");
    let here = |a: &MailApp| (0..2).flat_map(|i| [(i, 0), (i, 1)]).find(|(i, n)| ctx.memory(|m| m.has_focus(cell(a, *i, *n))));
    focus(&ctx, &mut a, 0, 1);
    for (down, up) in [(Key::ArrowRight, Key::ArrowLeft), (Key::ArrowDown, Key::ArrowUp)] {
        a.ui.table_go.insert(compose(&a).id, crate::reading::TableGo { table: 0, cell: 1, sel: Some(1..1) });
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let mut stops = Vec::new();
        for k in [down, down, up, up] {
            press(&ctx, &mut a, k, Modifiers::NONE);
            for _ in 0..3 {
                frame(&ctx, &mut a, vec![]);
            }
            stops.push(here(&a).map(|(i, _)| i));
        }
        assert_eq!(stops, [None, Some(1), None, Some(0)], "{down:?}, then {up:?}");
    }
}

/// A cell Tab selected isn't left selected once the cursor goes on, nor is the text's once a cell
/// has it.
#[test]
fn one_box_of_a_message_has_a_selection() {
    let (mut a, ctx) = written("table-selected", &[&["Paper", "12.50"], &["Ink", "8.00"]]);
    let sel = |a: &mut MailApp, n: usize| {
        let id = compose(a).id;
        crate::reading::table_cell_editor(&mut a.ui, id, 0, n).map(|e| e.sel.clone()).filter(|s| !s.is_empty())
    };
    select(&ctx, &mut a, 0, 4);
    assert_eq!(a.ui.editor.as_ref().map(|e| e.sel.clone()), Some(0..4));
    focus(&ctx, &mut a, 0, 0);
    assert!(a.ui.editor.as_ref().is_some_and(|e| e.sel.is_empty()), "the text's went");
    press(&ctx, &mut a, Key::Tab, Modifiers::NONE);
    assert_eq!(sel(&mut a, 1), Some(0..5), "Tab selects what's in the cell");
    let end = compose(&a).table_places()[0].1.end;
    select(&ctx, &mut a, end + 1, end + 3);
    assert_eq!(sel(&mut a, 1), None, "and it's let go");
    assert_eq!(a.ui.editor.as_ref().map(|e| e.sel.clone()), Some(end + 1..end + 3));
}

/// Shift+Tab with the cursor at a line's end leaves the line its look and its picture.
#[test]
fn taking_an_indent_leaves_the_line_its_look() {
    let (mut a, _) = app("shift-tab");
    a.session.prefs.new_mail_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    a.run("mail.new", json!({}));
    let text = "\tplain bold \u{FFFC} end";
    a.run("compose.update", json!({"to": "ann@x.example", "subject": "s", "body": text}));
    let c = a.session.compose.as_mut().unwrap();
    (c.body, c.styles) = (text.into(), Styles::plain(text));
    c.styles.restyle(text, 7..11, |s| Style { bold: true, ..s.clone() });
    c.styles.restyle(text, 12..13, |s| Style { picture: Some("p@x".into()), ..s.clone() });
    frame(&ctx, &mut a, vec![]);
    let n = text.chars().count();
    select(&ctx, &mut a, n, n);
    typed(&ctx, &mut a, vec![key(Key::Tab, Modifiers::SHIFT)]);
    let c = compose(&a);
    assert_eq!(c.body, text.trim_start_matches('\t'));
    assert!((6..10).all(|i| c.styles.style(i).bold) && !c.styles.style(5).bold);
    assert_eq!(c.styles.style(11).picture.as_deref(), Some("p@x"));
}

/// Whatever is done around two tables, at random: each stands on lines of its own, none is left
/// that stands nowhere, nothing's text is half a table, and Undo goes back to the start.
#[test]
fn anything_done_around_tables_is_undone() {
    let seeds = std::env::var("MAILCRAFT_TABLE_SEEDS").ok().and_then(|n| n.parse().ok()).unwrap_or(6u64);
    for seed0 in 0..seeds {
        let (mut a, ctx) = written(&format!("table-random-{seed0}"), &[&["ab", "cd"], &["ef", "gh"]]);
        let end = compose(&a).body.chars().count();
        a.run("compose.insertTable", json!({"rows": 2, "columns": 2, "at": end}));
        frame(&ctx, &mut a, vec![]);
        let first = (compose(&a).body.clone(), compose(&a).tables.clone());
        let mut seed = seed0.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
        let mut next = |n: usize| {
            seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
            usize::try_from(seed >> 33).unwrap() % n
        };
        let (mut log, mut copied) = (Vec::new(), String::new());
        for _ in 0..40 {
            let n = compose(&a).body.chars().count();
            let done = match next(16) {
                0 => {
                    let at = next(n + 1);
                    select(&ctx, &mut a, at, at);
                    format!("cursor {at}")
                }
                1 | 2 => {
                    let (p, q) = (next(n + 1), next(n + 1));
                    select(&ctx, &mut a, p.min(q), p.max(q));
                    format!("select {} {}", p.min(q), p.max(q))
                }
                3 | 4 => {
                    let (i, k) = (next(2), next(4));
                    let id = compose(&a).id;
                    if crate::reading::table_cell_editor(&mut a.ui, id, i, k).is_some() && compose(&a).tables.len() > i {
                        focus(&ctx, &mut a, i, k);
                    }
                    format!("cell {i} {k}")
                }
                5 | 6 => {
                    typed(&ctx, &mut a, vec![Event::Text("x".into())]);
                    "x".into()
                }
                7 | 8 => {
                    // As egui has the clipboard: what's selected in the text, when it has the keyboard.
                    let c = compose(&a);
                    let sel = a.ui.editor.as_ref().map(|e| e.sel.clone()).unwrap_or_default();
                    if ctx.memory(|m| m.has_focus(crate::rich_edit::body_id(c))) && !sel.is_empty() {
                        copied = c.body.chars().skip(sel.start).take(sel.len()).collect();
                        let cut = next(2) == 0;
                        typed(&ctx, &mut a, vec![if cut { Event::Cut } else { Event::Copy }]);
                    }
                    "cut or copy".into()
                }
                9 | 10 => {
                    if !copied.is_empty() {
                        typed(&ctx, &mut a, vec![Event::Paste(copied.clone())]);
                    }
                    "paste".into()
                }
                k => {
                    let keys = [Key::Backspace, Key::Delete, Key::Enter, Key::Tab, Key::ArrowLeft, Key::ArrowRight, Key::ArrowUp, Key::ArrowDown];
                    let key = keys[(next(4) + if k > 13 { 4 } else { 0 }) % 8];
                    press(&ctx, &mut a, key, if k == 11 && key == Key::Tab { Modifiers::SHIFT } else { Modifiers::NONE });
                    format!("{key:?}")
                }
            };
            log.push(done);
            let c = compose(&a);
            let (places, chars) = (c.table_places(), c.body.chars().collect::<Vec<_>>());
            let alone =
                |r: &std::ops::Range<usize>| (r.start == 0 || chars.get(r.start - 1) == Some(&'\n')) && chars.get(r.end).is_none_or(|c| *c == '\n');
            assert!(places.iter().all(|(_, r)| alone(r)), "seed {seed0} {log:?}: {:?} {places:?}", c.body);
            assert_eq!((c.tables.len(), c.styles.table_runs().len()), (places.len(), places.len()), "seed {seed0} {log:?}: {:?}", c.body);
        }
        for _ in 0..90 {
            typed(&ctx, &mut a, vec![key(Key::Z, Modifiers::COMMAND)]);
            if ctx.memory(|m| m.focused().is_none()) {
                select(&ctx, &mut a, 0, 0);
            }
        }
        assert_eq!((&compose(&a).body, &compose(&a).tables), (&first.0, &first.1), "seed {seed0} {log:?}");
    }
}
