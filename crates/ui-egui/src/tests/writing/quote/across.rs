//! The text of a reply and the blocks of its original, written in as one text.

use super::*;

/// A reply to the sample newsletter in the reading pane, drawn twice: the app, and its id.
fn reply(name: &str) -> (egui::Context, MailApp, u64) {
    let (mut a, _) = app(name);
    a.session.prefs.reply_window = false;
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let open = a.session.list.iter().find(|m| m.subject == "Open call: winter group show").map(|m| m.key.to_id()).expect("the sample newsletter");
    a.run("list.open", json!({"key": open}));
    frame(&ctx, &mut a, vec![]);
    a.run("mail.reply", json!({}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let id = a.session.compose.as_ref().expect("a reply").id;
    (ctx, a, id)
}

fn text(a: &MailApp) -> String {
    a.session.compose.as_ref().unwrap().body.clone()
}

fn cell(a: &MailApp, n: usize) -> String {
    a.session.compose.as_ref().unwrap().quote.as_ref().unwrap().cell(n).unwrap().0
}

/// The keyboard to the text (`None`) or a block of the original, the cursor at `at` there.
fn put(ctx: &egui::Context, a: &mut MailApp, id: u64, n: Option<usize>, at: usize) {
    let ed = match n {
        None => a.ui.editor.as_mut(),
        Some(n) => a.ui.quote_editors.get_mut(&(id, n)),
    };
    ed.expect("drawn").refocus = Some(at..at);
    frame(ctx, a, vec![]);
    frame(ctx, a, vec![]);
}

/// The box with the keyboard and where its cursor is.
fn caret(ctx: &egui::Context, a: &MailApp, id: u64) -> (Option<usize>, usize) {
    let f = ctx.memory(|m| m.focused()).expect("a text box");
    if f == crate::rich_edit::text_id(id) {
        return (None, a.ui.editor.as_ref().unwrap().sel.end);
    }
    let ((_, n), ed) =
        a.ui.quote_editors.iter().find(|((_, n), _)| f == crate::rich_edit::text_id(crate::reading::cell_id(id, *n))).expect("one of its boxes");
    (Some(*n), ed.sel.end)
}

/// Issue #573: Ctrl+Z took back what was typed in the block of the original with the cursor
/// alone. It takes back the last change wherever it was made, Ctrl+Y makes them again in their
/// order, and something typed since, in any of them, leaves nothing to make again.
#[test]
fn undo_takes_back_the_last_change_wherever_it_was_made() {
    let (ctx, mut a, id) = reply("undo-across");
    let was = (text(&a), cell(&a, 0), cell(&a, 1));
    let now = |a: &MailApp| (text(a), cell(a, 0), cell(a, 1));
    put(&ctx, &mut a, id, None, 0);
    frame(&ctx, &mut a, vec![Event::Text("1".into())]);
    put(&ctx, &mut a, id, Some(0), 0);
    frame(&ctx, &mut a, vec![Event::Text("2".into())]);
    put(&ctx, &mut a, id, Some(1), 0);
    frame(&ctx, &mut a, vec![Event::Text("3".into())]);
    frame(&ctx, &mut a, vec![]);
    let all = (format!("1{}", was.0), format!("2{}", was.1), format!("3{}", was.2));
    assert_eq!(now(&a), all);
    let press = |a: &mut MailApp, k: Key| {
        frame(&ctx, a, vec![key(k, Modifiers::COMMAND)]);
        frame(&ctx, a, vec![]);
    };
    press(&mut a, Key::Z);
    assert_eq!(now(&a), (all.0.clone(), all.1.clone(), was.2.clone()));
    press(&mut a, Key::Z);
    assert_eq!(now(&a), (all.0.clone(), was.1.clone(), was.2.clone()));
    assert_eq!(caret(&ctx, &a, id), (Some(0), 0), "the cursor where it was changed");
    press(&mut a, Key::Z);
    assert_eq!(now(&a), was);
    press(&mut a, Key::Z);
    assert_eq!(now(&a), was, "nothing more");
    press(&mut a, Key::Y);
    press(&mut a, Key::Y);
    assert_eq!(now(&a), (all.0.clone(), all.1.clone(), was.2.clone()), "in their order");
    // Typed elsewhere: what was undone isn't made again over it.
    put(&ctx, &mut a, id, None, 0);
    frame(&ctx, &mut a, vec![Event::Text("x".into())]);
    frame(&ctx, &mut a, vec![]);
    let typed = now(&a);
    assert_eq!(typed.0, format!("x{}", all.0));
    let press = |a: &mut MailApp, k: Key| {
        frame(&ctx, a, vec![key(k, Modifiers::COMMAND)]);
        frame(&ctx, a, vec![]);
    };
    press(&mut a, Key::Y);
    assert_eq!(now(&a), typed);
    press(&mut a, Key::Z);
    press(&mut a, Key::Z);
    press(&mut a, Key::Z);
    assert_eq!(now(&a), was, "all of it");
}

/// Issue #574: Undo and Redo on the message's ribbon, grey with nothing to undo, and working on
/// the last change wherever it was made; the text has the keyboard back after.
#[test]
fn the_ribbon_has_undo_and_redo() {
    let (ctx, mut a, id) = reply("undo-buttons");
    let size = crate::tests::windows::layout::SIZE.with(std::cell::Cell::get);
    let was = (text(&a), cell(&a, 0));
    put(&ctx, &mut a, id, None, 0);
    let on = |ctx: &egui::Context, a: &mut MailApp, label: &str| {
        named(ctx, a, size).iter().find(|n| n.label.as_deref() == Some(label)).map(|n| !n.disabled)
    };
    ctx.enable_accesskit();
    assert_eq!(on(&ctx, &mut a, "Redo (Ctrl+Y)"), Some(false), "nothing to do again");
    frame(&ctx, &mut a, vec![Event::Text("1".into())]);
    put(&ctx, &mut a, id, Some(0), 0);
    frame(&ctx, &mut a, vec![Event::Text("2".into())]);
    put(&ctx, &mut a, id, None, 0);
    let ribbon = |a: &MailApp| a.ui.editor.as_ref().unwrap().can_step;
    assert_eq!(ribbon(&a), [true, false]);
    let click = |a: &mut MailApp, label: &str| {
        // The main window's Undo is at its top; the message's is under it.
        let at =
            named(&ctx, a, size).iter().filter(|n| n.label.as_deref() == Some(label)).filter_map(Named::centre).max_by(|a, b| a.y.total_cmp(&b.y));
        click(&ctx, a, at.expect("the button"));
        frame(&ctx, a, vec![]);
        frame(&ctx, a, vec![]);
    };
    click(&mut a, "Undo (Ctrl+Z)");
    assert_eq!((text(&a), cell(&a, 0)), (format!("1{}", was.0), was.1.clone()), "the original's, made last");
    assert_eq!(caret(&ctx, &a, id).0, Some(0), "typing goes on there");
    click(&mut a, "Undo (Ctrl+Z)");
    assert_eq!((text(&a), cell(&a, 0)), was);
    assert_eq!(ribbon(&a), [false, true]);
    click(&mut a, "Redo (Ctrl+Y)");
    assert_eq!(text(&a), format!("1{}", was.0));
}

/// Issue #571: the arrows stopped at the end of the text. They go on into the original's blocks
/// and back, and an arrow in the middle stays the box's own.
#[test]
fn the_arrows_go_from_the_text_into_the_original_and_back() {
    let (ctx, mut a, id) = reply("arrows-across");
    let end = text(&a).chars().count();
    let press = |a: &mut MailApp, k: Key| {
        frame(&ctx, a, vec![key(k, Modifiers::NONE)]);
        frame(&ctx, a, vec![]);
        frame(&ctx, a, vec![]);
        caret(&ctx, a, id)
    };
    put(&ctx, &mut a, id, None, end - 1);
    assert_eq!(press(&mut a, Key::ArrowRight), (None, end), "to its end first");
    assert_eq!(press(&mut a, Key::ArrowRight), (Some(0), 0), "then on");
    assert_eq!(press(&mut a, Key::ArrowLeft), (None, end), "and back");
    let (down, _) = press(&mut a, Key::ArrowDown);
    assert!(down.is_some(), "down into the original");
    // Down to the last of it, then up to the text again.
    let mut seen = vec![down];
    for _ in 0..200 {
        let (at, _) = press(&mut a, Key::ArrowDown);
        if seen.last() != Some(&at) {
            seen.push(at);
        }
    }
    let last = a.session.compose.as_ref().unwrap().quote.as_ref().unwrap().cells() - 1;
    assert!(seen.len() > 2 && seen.last() == Some(&Some(last)), "down to its last block: {seen:?}");
    let mut back = None;
    for _ in 0..200 {
        back = Some(press(&mut a, Key::ArrowUp).0);
        if back == Some(None) {
            break;
        }
    }
    assert_eq!(back, Some(None), "up to the text again");
    // Right goes through every block, in the order they're read.
    put(&ctx, &mut a, id, None, end);
    for n in 0..=last {
        assert_eq!(press(&mut a, Key::ArrowRight), (Some(n), 0));
        let len = cell(&a, n).chars().count();
        put(&ctx, &mut a, id, Some(n), len);
    }
    assert_eq!(press(&mut a, Key::ArrowRight).0, Some(last), "nothing after it");
}

/// Issue #571: with the lines over the original deleted, a gap stayed under what's left, that
/// nothing could take away: the text is as tall as what's in it.
#[test]
fn the_original_stands_right_under_a_short_text() {
    let (ctx, mut a, id) = reply("short-text");
    let c = a.session.compose.as_mut().unwrap();
    c.body = "At 9".into();
    c.styles = mailcraft_engine::mime::rich::Styles::plain("At 9");
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    let text = a.ui.editor.as_ref().unwrap().shown().expect("drawn");
    let top = a.ui.quote_editors.iter().filter(|((of, _), _)| *of == id).filter_map(|(_, ed)| ed.shown()).map(|r| r.min.y).min_by(f32::total_cmp);
    let gap = top.expect("the original") - text.max.y;
    assert!((0.0..40.0).contains(&gap), "{gap} between them");
}
