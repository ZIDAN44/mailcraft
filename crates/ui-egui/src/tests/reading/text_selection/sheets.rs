//! Excel's cells in a message, more than are laid out at once (issue #603): only the rows in view
//! are, and what's selected out of view is copied all the same.

use super::*;

const ROWS: usize = 300;

/// A sheet of `ROWS` rows of 12 cells, words before and after it. `merged`: a cell of its first
/// column in four spans two rows.
fn sheet(merged: bool) -> Vec<u8> {
    let row = |r: usize| {
        let cells: String = (0..12)
            .map(|c| match (merged && c == 0, r % 4) {
                (true, 0) => format!("<td rowspan=2>r{r}c0</td>"),
                (true, 1) => String::new(),
                _ => format!("<td>r{r}c{c}</td>"),
            })
            .collect();
        format!("<tr>{cells}</tr>")
    };
    let rows: String = (0..ROWS).map(row).collect();
    html_message(&format!("<html><body><p>Our sheet:</p><table border=1>{rows}</table><p>Thanks</p></body></html>"))
}

/// How a row is copied: a tab between its cells.
fn line(r: usize) -> String {
    (0..12).map(|c| format!("r{r}c{c}")).collect::<Vec<_>>().join("\t")
}

fn rows_drawn(ctx: &egui::Context, a: &mut MailApp) -> usize {
    drawn_text(ctx, a, egui::vec2(1280.0, 800.0)).iter().filter(|d| d.text.ends_with("c1") && d.text.starts_with('r')).count()
}

#[test]
fn a_long_sheet_lays_out_the_rows_in_view_and_copies_all_of_them() {
    for merged in [false, true] {
        let (mut a, _) = app(if merged { "sheet-copy-merged" } else { "sheet-copy" });
        let ctx = egui::Context::default();
        let area = open(&mut a, &ctx, sheet(merged));
        let drawn = rows_drawn(&ctx, &mut a);
        assert!((10..ROWS / 2).contains(&drawn), "{drawn} rows laid out of {ROWS}, merged: {merged}");
        click_at(&ctx, &mut a, area.left_top() + egui::vec2(4.0, 8.0), egui::PointerButton::Primary, Modifiers::NONE);
        // Selected and copied in one frame too, before any other row was laid out.
        let mut got = copied(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND), Event::Copy]);
        if got.is_none() {
            got = copied(&ctx, &mut a, vec![]);
        }
        let got = got.expect("copied");
        assert!(got.starts_with("Our sheet:") && got.ends_with("Thanks"), "{} characters", got.len());
        for r in (0..ROWS).filter(|r| !merged || r % 4 > 1) {
            assert!(got.contains(&format!("\n{}\n", line(r))), "row {r}, merged: {merged}");
        }
        assert!(rows_drawn(&ctx, &mut a) < ROWS / 2, "and only those in view once copied");
    }
}

/// Selected from the sheet's middle to the message's end, then the menu's Copy: every row between
/// (it copied what was laid out alone). A long message of lines too.
#[test]
fn the_menus_copy_takes_what_is_out_of_view() {
    let long: String = (0..3_000).map(|i| format!("<div>Line {i:04}.</div>")).collect();
    let cases = [
        ("sheet-menu", sheet(false), line(150), line(ROWS - 1)),
        ("long-menu", html_message(&format!("<html><body>{long}</body></html>")), "Line 1500.".to_string(), "Line 2999.".to_string()),
    ];
    for (name, raw, middle, last) in cases {
        let (mut a, _) = app(name);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let area = open(&mut a, &ctx, raw);
        let at = area.left_top() + egui::vec2(4.0, 8.0);
        click_at(&ctx, &mut a, at, egui::PointerButton::Primary, Modifiers::NONE);
        // A letter on, so it isn't all of the text.
        frame(&ctx, &mut a, vec![key(Key::ArrowRight, Modifiers::SHIFT), key(Key::ArrowLeft, Modifiers::SHIFT)]);
        let end = Modifiers { shift: true, ctrl: true, command: true, ..Modifiers::NONE };
        frame(&ctx, &mut a, vec![key(Key::End, end)]);
        frame(&ctx, &mut a, vec![]);
        let shown = text_area(&a, egui::Order::Background);
        let on = egui::pos2(shown.left() + 4.0, 500.0);
        click_at(&ctx, &mut a, on, egui::PointerButton::Secondary, Modifiers::NONE);
        let copy = named(&ctx, &mut a, egui::vec2(1280.0, 800.0))
            .into_iter()
            .find(|n| n.name() == Some("Copy") && !n.disabled)
            .and_then(|n| n.centre())
            .expect("the menu's Copy");
        let press = |pressed| Event::PointerButton { pos: copy, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(&ctx, &mut a, vec![Event::PointerMoved(copy)]);
        frame(&ctx, &mut a, vec![press(true)]);
        let got = copied(&ctx, &mut a, vec![press(false)]).or_else(|| copied(&ctx, &mut a, vec![])).expect("copied");
        assert!(got.contains(&middle) && got.contains(&last), "{name}: {} lines", got.lines().count());
    }
}
