use super::*;

/// A reply to Excel's cells of many rows (issue #603): the original is its table, a cell of it
/// typed into where it stands, and typed on with the view elsewhere (its row stays laid out).
#[test]
fn a_cell_of_a_long_sheet_is_typed_into() {
    let (mut a, _) = app("quote-sheet");
    a.session.prefs.reply_window = false;
    let ctx = egui::Context::default();
    let rows: String = (0..200).map(|r| format!("<tr>{}</tr>", (0..10).map(|c| format!("<td>r{r}c{c}</td>")).collect::<String>())).collect();
    let raw = format!(
        "From: Ann <ann@shop.example>\r\nSubject: Sheet\r\nContent-Type: text/html\r\n\r\n<html><body><table border=1>{rows}</table></body></html>"
    );
    let k = with_raw(&mut a, 9803, raw.as_bytes());
    a.run("list.open", json!({"key": k.to_id()}));
    frame(&ctx, &mut a, vec![]);
    a.run("mail.reply", json!({}));
    frame(&ctx, &mut a, vec![]);
    let c = a.session.compose.as_ref().expect("the reply");
    let id = c.id;
    let q = c.quote.clone().expect("the original");
    let find = |text: &str| (0..q.cells()).find(|n| q.cell(*n).is_some_and(|(t, _)| t == text)).expect("its cell");
    // One far below the view.
    let n = find("r150c3");
    let cell = mailcraft_engine::Compose { id: crate::reading::cell_id(id, n), ..Default::default() };
    let there = |ctx: &egui::Context| ctx.memory(|m| m.has_focus(crate::rich_edit::body_id(&cell)));
    ctx.memory_mut(|m| m.request_focus(crate::rich_edit::body_id(&cell)));
    for text in ["1", "2", "3"] {
        frame(&ctx, &mut a, vec![Event::Text(text.into())]);
        assert!(there(&ctx), "the box keeps the keyboard after {text}");
    }
    let q = a.session.compose.as_ref().and_then(|c| c.quote.clone()).unwrap();
    let (text, _) = q.cell(n).unwrap();
    assert!(text.contains("123") && text.contains("r150c3"), "{text}");
    assert_eq!(q.edits.len(), 1, "that cell alone");
}

/// Up, Down and Enter in a tall cell of an original's table too wide for the message keep the
/// cursor in view: the table's sideways scrolling kept them from the message.
#[test]
fn the_cursor_stays_in_view_in_a_wide_originals_tall_cell() {
    let (mut a, _) = app("quote-wide-tall");
    a.session.prefs.reply_window = false;
    let ctx = egui::Context::default();
    let tall = (0..60).map(|i| format!("line{i}")).collect::<Vec<_>>().join("<br>");
    let wide = "<td>1,234,567.89</td>".repeat(14);
    let raw = format!(
        "From: Ann <ann@shop.example>\r\nSubject: Wide\r\nContent-Type: text/html\r\n\r\n<html><body><table border=1><tr><td>{tall}</td>{wide}</tr><tr><td>x</td>{wide}</tr></table><p>After it</p></body></html>"
    );
    let k = with_raw(&mut a, 9804, raw.as_bytes());
    a.run("list.open", json!({"key": k.to_id()}));
    frame(&ctx, &mut a, vec![]);
    a.run("mail.reply", json!({}));
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    let id = a.session.compose.as_ref().expect("the reply").id;
    a.ui.quote_editors.get_mut(&(id, 0)).expect("the cell").refocus = Some(0..0);
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert!(a.ui.quote_editors[&(id, 0)].sideways, "too wide for the message");
    let last = a.session.compose.as_ref().and_then(|c| c.quote.as_ref()).expect("the original").cells() - 1;
    a.ui.quote_editors.get_mut(&(id, last)).expect("the text after it").sideways = true;
    frame(&ctx, &mut a, vec![]);
    assert!(!a.ui.quote_editors[&(id, last)].sideways, "the text after it isn't in it");
    for (k, n) in [(Key::ArrowDown, 50), (Key::Enter, 8), (Key::ArrowUp, 50)] {
        for i in 0..n {
            frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
            for _ in 0..30 {
                frame(&ctx, &mut a, vec![]);
            }
            let ed = &a.ui.quote_editors[&(id, 0)];
            let (caret, view) = (ed.caret_rect().expect("a cursor"), ed.view.expect("the message's view"));
            assert!(caret.top() >= view.min && caret.bottom() <= view.max, "{k:?} {i}: {caret:?} in {view:?}");
        }
    }
}
