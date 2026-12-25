//! The keys that scroll a message clicked into, as in Outlook's reading pane (issue #559).

use super::*;

/// Where the message's text has gone up to from `from`, once a scroll is done.
fn scrolled(ctx: &egui::Context, a: &mut MailApp, order: egui::Order, from: f32) -> f32 {
    for _ in 0..3 {
        frame(ctx, a, vec![]);
    }
    from - text_area(a, order).top()
}

/// Issue #559: with a long message's text clicked into, Down and Up scroll it, as Outlook's
/// reading pane does (they opened the next message in the list), and so do the page keys, End and
/// Home; the list clicked, they're the list's again.
#[test]
fn the_arrows_scroll_a_message_clicked_into() {
    let (mut a, _) = app("scroll-by-keys");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    let shown = |a: &MailApp| a.session.reading.as_ref().map(|r| r.key.clone());
    let first = shown(&a);
    click_at(&ctx, &mut a, area.left_top() + egui::vec2(4.0, 8.0), egui::PointerButton::Primary, Modifiers::NONE);
    let press = |a: &mut MailApp, keys: &[Key]| {
        frame(&ctx, a, keys.iter().map(|k| key(*k, Modifiers::NONE)).collect());
        scrolled(&ctx, a, egui::Order::Background, area.top())
    };
    let line = press(&mut a, &[Key::ArrowDown]);
    assert!((20.0..100.0).contains(&line), "a few lines: {line}");
    let more = press(&mut a, &[Key::ArrowDown, Key::ArrowDown]);
    assert!((more - 3.0 * line).abs() < 1.0, "held down, a step for each: {more}");
    assert!((press(&mut a, &[Key::ArrowUp]) - 2.0 * line).abs() < 1.0);
    let page = press(&mut a, &[Key::PageDown]) - 2.0 * line;
    assert!((300.0..800.0).contains(&page), "a page: {page}");
    assert!((press(&mut a, &[Key::PageUp]) - 2.0 * line).abs() < 1.0);
    let end = press(&mut a, &[Key::End]);
    assert!(end > 2000.0, "the end: {end}");
    assert_eq!(press(&mut a, &[Key::ArrowDown]), end, "no further");
    assert_eq!(press(&mut a, &[Key::Home]), 0.0, "the top");
    assert_eq!(shown(&a), first, "the same message");
    assert!(a.ui.text_selection.shown().len() == 1 && a.session.selection.len() == 1);
    // The list pressed (below its rows): the arrows are its own.
    click(&ctx, &mut a, egui::pos2(area.left() - 150.0, 790.0));
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    frame(&ctx, &mut a, vec![]);
    assert_ne!(shown(&a), first, "the next message");
}

/// Issue #559: a message's own window scrolls by the keys without a click in it first; they did
/// nothing there.
#[test]
fn the_arrows_scroll_a_message_window() {
    let (mut a, _) = app("scroll-window-keys");
    let ctx = egui::Context::default();
    let _ = open(&mut a, &ctx, lines(200));
    let k = a.session.reading.as_ref().map(|r| r.key.clone()).unwrap();
    let parsed = a.session.reading.as_ref().and_then(|r| r.parsed.clone());
    a.run("message.popOut", json!({"key": k.to_id()}));
    a.session.windows.iter_mut().for_each(|w| w.parsed = parsed.clone());
    for _ in 0..10 {
        frame(&ctx, &mut a, vec![]);
    }
    let from = text_area(&a, egui::Order::Middle).top();
    frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
    let line = scrolled(&ctx, &mut a, egui::Order::Middle, from);
    assert!((20.0..100.0).contains(&line), "{line}");
    frame(&ctx, &mut a, vec![key(Key::PageDown, Modifiers::NONE)]);
    assert!(scrolled(&ctx, &mut a, egui::Order::Middle, from) > line + 100.0);
    frame(&ctx, &mut a, vec![key(Key::Home, Modifiers::NONE)]);
    assert_eq!(scrolled(&ctx, &mut a, egui::Order::Middle, from), 0.0);
}

/// The keys that scroll a message leave alone what else they're for: one of the user's own
/// (`keymap.json`) runs its command, a dialog over the message keeps it still, and so does a menu
/// open over it.
#[test]
fn the_scrolling_keys_stay_whose_they_are() {
    let (mut a, _) = app("scroll-keys-others");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    let at = area.left_top() + egui::vec2(4.0, 8.0);
    click_at(&ctx, &mut a, at, egui::PointerButton::Primary, Modifiers::NONE);
    let down = || vec![key(Key::ArrowDown, Modifiers::NONE)];
    // Its right-click menu.
    click_at(&ctx, &mut a, at, egui::PointerButton::Secondary, Modifiers::NONE);
    frame(&ctx, &mut a, down());
    assert_eq!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()), 0.0, "a menu is open");
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    // A dialog.
    a.ui.dialog = Some(crate::Dialog::keys(&a.session.registry(), &a.ui.keymap));
    for _ in 0..5 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, down());
    assert_eq!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()), 0.0, "a dialog is open");
    a.ui.dialog = None;
    for _ in 0..5 {
        frame(&ctx, &mut a, vec![]);
    }
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()) > 20.0, "it kept the keys under both");
    // A key of the user's own.
    let first = a.session.reading.as_ref().map(|r| r.key.clone());
    let reg = a.session.registry();
    a.ui.keymap = crate::app::keys::keymap::Keymap::parse(r#"{"Down": "list.next"}"#, &reg).unwrap().0;
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, down());
    frame(&ctx, &mut a, vec![]);
    assert_ne!(a.session.reading.as_ref().map(|r| r.key.clone()), first, "the user's own key");
}

/// Pressed beside its words (its margin, a picture, the scroll bar) or in its header: the keys
/// scroll the message as they do clicked in the words.
#[test]
fn a_press_beside_the_words_gives_the_message_the_keys() {
    let ctx = egui::Context::default();
    for (name, header) in [("margin", false), ("header", true)] {
        let (mut a, _) = app(&format!("scroll-keys-{name}"));
        let area = open(&mut a, &ctx, lines(200));
        let shown = a.session.reading.as_ref().map(|r| r.key.clone());
        let at = if header { egui::pos2(area.right() - 200.0, area.top() - 30.0) } else { egui::pos2(area.left() - 10.0, area.top() + 60.0) };
        click(&ctx, &mut a, at);
        frame(&ctx, &mut a, vec![key(Key::ArrowDown, Modifiers::NONE)]);
        assert!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()) > 20.0, "{name}");
        assert_eq!(a.session.reading.as_ref().map(|r| r.key.clone()), shown, "{name}: the same message");
    }
}

fn down() -> Vec<Event> {
    vec![key(Key::ArrowDown, Modifiers::NONE)]
}

/// The message in the pane in a window of its own too, drawn in the main one as in a browser.
fn popped_out(a: &mut MailApp, ctx: &egui::Context) {
    let r = a.session.reading.clone().unwrap();
    a.run("message.popOut", json!({"key": r.key.to_id()}));
    a.session.windows.iter_mut().for_each(|w| w.parsed = r.parsed.clone());
    for _ in 0..10 {
        frame(ctx, a, vec![]);
    }
}

/// The message list gone to from the message with F6: the arrows are the list's again, where
/// only a click gave them back.
#[test]
fn the_list_gone_to_with_f6_has_the_arrows() {
    let (mut a, _) = app("scroll-keys-f6");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    let list = egui::pos2(area.left() - 150.0, 300.0);
    click(&ctx, &mut a, list);
    let area = open(&mut a, &ctx, lines(200));
    let first = a.session.reading.as_ref().map(|r| r.key.clone());
    click(&ctx, &mut a, area.left_top() + egui::vec2(4.0, 8.0));
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()) > 20.0, "clicked into after a row was");
    let on_row = |a: &MailApp| a.ui.list_stop.is_some() && ctx.memory(|m| m.focused()) == a.ui.list_stop;
    for _ in 0..6 {
        if !on_row(&a) {
            frame(&ctx, &mut a, vec![key(Key::F6, Modifiers::NONE)]);
            frame(&ctx, &mut a, vec![]);
        }
    }
    assert!(on_row(&a), "F6 gets to the list");
    frame(&ctx, &mut a, down());
    frame(&ctx, &mut a, vec![]);
    assert_ne!(a.session.reading.as_ref().map(|r| r.key.clone()), first, "the next message");
}

/// Of a message in the pane and one in a window over it, the one clicked into scrolls.
#[test]
fn the_message_clicked_into_scrolls_not_the_one_behind() {
    let (mut a, _) = app("scroll-keys-behind");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    popped_out(&mut a, &ctx);
    let window = text_area(&a, egui::Order::Middle);
    // Beside the window, in the pane's margin or its text.
    let pane = (0..60)
        .flat_map(|x| (0..60).map(move |y| area.min + egui::vec2(10.0 * x as f32, 10.0 * y as f32)))
        .find(|p| p.x < area.right() && p.y < 790.0 && ctx.layer_id_at(*p).is_none_or(|l| l.order == egui::Order::Background))
        .expect("some of the pane shows");
    click(&ctx, &mut a, pane);
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Background, area.top()) > 20.0, "the pane's");
    assert_eq!(scrolled(&ctx, &mut a, egui::Order::Middle, window.top()), 0.0);
    let behind = text_area(&a, egui::Order::Background).top();
    click(&ctx, &mut a, window.left_top() + egui::vec2(4.0, 30.0));
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Middle, window.top()) > 20.0, "the window's");
    assert_eq!(scrolled(&ctx, &mut a, egui::Order::Background, behind), 0.0);
}

/// In a message's own window the user's own keys for scrolling scroll it, and an arrow they use
/// for something in the main window still does; one taken away does nothing.
#[test]
fn a_message_window_scrolls_by_the_users_own_keys() {
    let (mut a, _) = app("scroll-keys-own");
    let ctx = egui::Context::default();
    let _ = open(&mut a, &ctx, lines(200));
    let reg = a.session.registry();
    let own = r#"{"Down": "reading.scrollDown", "N": {"command": "reading.scrollDown", "params": {"page": true}}, "Up": "list.prev", "End": null}"#;
    let (keymap, left_out) = crate::app::keys::keymap::Keymap::parse(own, &reg).unwrap();
    assert!(left_out.is_empty(), "{left_out:?}");
    a.ui.keymap = keymap;
    popped_out(&mut a, &ctx);
    let from = text_area(&a, egui::Order::Middle).top();
    let mut press = |k: Key| {
        frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
        scrolled(&ctx, &mut a, egui::Order::Middle, from)
    };
    let line = press(Key::ArrowDown);
    assert!((20.0..100.0).contains(&line), "{line}");
    assert!(press(Key::N) > line + 100.0, "a page");
    press(Key::Home);
    press(Key::ArrowDown);
    assert_eq!(press(Key::ArrowUp), 0.0);
    assert_eq!(press(Key::End), 0.0, "taken away");
}

/// A browser's page of one message keeps its keys when its bar is pressed: they went to a message
/// list that isn't there.
#[test]
fn a_page_of_one_message_keeps_the_keys() {
    let (mut a, _) = app("scroll-keys-page");
    let ctx = egui::Context::default();
    let _ = open(&mut a, &ctx, lines(200));
    let r = a.session.reading.clone().unwrap();
    a.show_message_page(&r.key.to_id());
    a.session.windows.iter_mut().for_each(|w| w.parsed = r.parsed.clone());
    for _ in 0..10 {
        frame(&ctx, &mut a, vec![]);
    }
    let from = text_area(&a, egui::Order::Background).top();
    click(&ctx, &mut a, egui::pos2(900.0, 12.0));
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Background, from) > 20.0);
    assert_eq!(a.session.reading.as_ref().map(|r| r.key.clone()), Some(r.key));
}

/// With a screen reader's caret in the text, Page Down and Page Up take it a page on and back,
/// the text with it.
#[test]
fn the_page_keys_move_a_readers_caret() {
    let (mut a, _) = app("scroll-keys-caret");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let area = open(&mut a, &ctx, lines(200));
    let doc = a.ui.reading_stop.expect("the text is a document");
    ctx.memory_mut(|m| m.request_focus(doc));
    frame(&ctx, &mut a, vec![]);
    let mut press = |k: Key| {
        frame(&ctx, &mut a, vec![key(k, Modifiers::NONE)]);
        // It glides to where the caret went.
        for _ in 0..40 {
            frame(&ctx, &mut a, vec![]);
        }
        scrolled(&ctx, &mut a, egui::Order::Background, area.top())
    };
    press(Key::PageDown);
    let two = press(Key::PageDown);
    assert!(two > 300.0, "{two}");
    press(Key::PageUp);
    assert!(press(Key::PageUp) < 10.0, "back at the first line");
    assert_eq!(ctx.memory(|m| m.focused()), Some(doc));
}

/// The pane made wider by its edge: the keys stay the list's.
#[test]
fn a_press_on_the_panes_edge_leaves_the_keys_alone() {
    let (mut a, _) = app("scroll-keys-edge");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    // The text starts 24 points in from it.
    click(&ctx, &mut a, egui::pos2(area.left() - 23.0, area.top() + 100.0));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.text_selection.scrolls, None);
}

/// A click under a short message's last line is one in the message.
#[test]
fn a_press_under_the_text_is_in_the_message() {
    let (mut a, _) = app("scroll-keys-under");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(3));
    click(&ctx, &mut a, egui::pos2(area.center().x, area.bottom() + 200.0));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.text_selection.scrolls, Some(false));
}

/// An attachment shown in place of the text scrolls by the same keys once it's clicked into.
#[test]
fn an_attachment_shown_scrolls_by_the_keys() {
    let (mut a, _) = app("scroll-keys-attachment");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let text: String = (0..300).map(|i| format!("Row {i:03} of the notes.\r\n")).collect();
    let k = with_files(&mut a, 9071, vec![("notes.txt".into(), "text/plain", text.into_bytes())]);
    a.run("list.open", json!({"key": k.to_id()}));
    for _ in 0..30 {
        frame(&ctx, &mut a, vec![]);
    }
    let area = text_area(&a, egui::Order::Background);
    let r = a.session.reading.clone().unwrap();
    let index = r.parsed.as_ref().and_then(|p| p.attachments.first()).map(|x| x.index).unwrap();
    a.ui.attachment_view = Some((r.key.clone(), index));
    let first_row = |a: &mut MailApp| {
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        drawn_text(&ctx, a, egui::vec2(1280.0, 800.0)).into_iter().find(|d| d.text.contains("Row 000")).map(|d| d.rect.top())
    };
    let from = first_row(&mut a).expect("the notes are shown");
    // Not clicked into: the list's.
    assert_eq!(a.ui.text_selection.scrolls, None);
    // Its margin (in its text, the text's own caret has the arrows).
    click(&ctx, &mut a, egui::pos2(area.left() - 10.0, 500.0));
    frame(&ctx, &mut a, down());
    let to = first_row(&mut a).expect("still shown");
    assert!((20.0..100.0).contains(&(from - to)), "{from} to {to}");
    // Clicked in its text, a box with a caret: the page keys still scroll it.
    click(&ctx, &mut a, egui::pos2(area.left() + 20.0, 500.0));
    frame(&ctx, &mut a, vec![key(Key::PageUp, Modifiers::NONE)]);
    assert!(first_row(&mut a).expect("still shown") > to, "a page up");
    assert_eq!(a.session.reading.as_ref().map(|now| now.key.clone()), Some(r.key.clone()));
    // Back to the message with Escape: it still has the keys.
    click(&ctx, &mut a, egui::pos2(area.left() - 10.0, 500.0));
    a.ui.attachment_view = None;
    for _ in 0..3 {
        frame(&ctx, &mut a, vec![]);
    }
    assert_eq!(a.ui.text_selection.scrolls, Some(false));
}

/// A press on an attachment gives the message the keys that scroll it, not those that select in
/// its text: Ctrl+A is all the attachments, and the text stays unselected.
#[test]
fn ctrl_a_on_an_attachment_leaves_the_text_unselected() {
    let (mut a, _) = app("scroll-keys-chip");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    frame(&ctx, &mut a, vec![]);
    let files = vec![("one.txt".into(), "text/plain", b"1".to_vec()), ("two.txt".into(), "text/plain", b"2".to_vec())];
    let k = with_files(&mut a, 9072, files);
    a.run("list.open", json!({"key": k.to_id()}));
    for _ in 0..30 {
        frame(&ctx, &mut a, vec![]);
    }
    let chip = drawn_text(&ctx, &mut a, egui::vec2(1280.0, 800.0)).into_iter().find(|d| d.text == "one.txt").expect("its chip").rect.center();
    frame(&ctx, &mut a, vec![Event::PointerMoved(chip)]);
    click_at(&ctx, &mut a, chip, egui::PointerButton::Primary, Modifiers::COMMAND);
    assert_eq!(a.ui.text_selection.scrolls, Some(false), "clicked into");
    frame(&ctx, &mut a, vec![key(Key::A, Modifiers::COMMAND)]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.attachment_selected.as_ref().map(|(_, v)| v.len()), Some(2));
    assert!(!a.ui.text_selection.all());
}

/// A message's window drawn in the main one has the keys from when it opens, whatever had them,
/// and keeps them with its bar pressed.
#[test]
fn a_window_opened_over_a_message_takes_the_keys() {
    let (mut a, _) = app("scroll-keys-opened");
    let ctx = egui::Context::default();
    let area = open(&mut a, &ctx, lines(200));
    click(&ctx, &mut a, area.left_top() + egui::vec2(4.0, 8.0));
    popped_out(&mut a, &ctx);
    let from = text_area(&a, egui::Order::Middle).top();
    frame(&ctx, &mut a, down());
    let one = scrolled(&ctx, &mut a, egui::Order::Middle, from);
    assert!(one > 20.0, "{one}");
    // Its title bar: the highest place on its layer over the text.
    let x = text_area(&a, egui::Order::Middle).left() + 100.0;
    let bar = (0..200).map(|y| egui::pos2(x, 4.0 * y as f32 + 1.0)).find(|p| ctx.layer_id_at(*p).is_some_and(|l| l.order == egui::Order::Middle));
    let bar = bar.expect("its title bar") + egui::vec2(0.0, 8.0);
    let at = text_area(&a, egui::Order::Middle).top();
    click(&ctx, &mut a, bar);
    frame(&ctx, &mut a, down());
    assert!(scrolled(&ctx, &mut a, egui::Order::Middle, at) > 20.0, "its bar pressed");
}

/// With the pane under the list, its upper edge moves it: the keys stay the list's.
#[test]
fn a_press_on_the_edge_of_a_pane_below_leaves_the_keys_alone() {
    let (mut a, _) = app("scroll-keys-below");
    let ctx = egui::Context::default();
    a.run("view.readingPane", json!({"value": "bottom"}));
    let area = open(&mut a, &ctx, lines(200));
    let pane = a.ui.panes.iter().map(|(_, r)| *r).find(|r| r.contains(area.left_top())).expect("the reading pane");
    let x = pane.right() - 40.0;
    click(&ctx, &mut a, egui::pos2(x, pane.top() + 1.0));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.text_selection.scrolls, None, "its edge");
    click(&ctx, &mut a, egui::pos2(x, pane.top() + 8.0));
    frame(&ctx, &mut a, vec![]);
    assert_eq!(a.ui.text_selection.scrolls, Some(false), "in it");
}

/// A text file previewed in a message's window drawn over the pane's message, clicked in its
/// text: the page keys scroll it, though the pane's message is drawn first.
#[test]
fn an_attachment_shown_in_a_window_scrolls_by_the_page_keys() {
    let (mut a, _) = app("scroll-keys-attachment-window");
    let ctx = egui::Context::default();
    frame(&ctx, &mut a, vec![]);
    let text: String = (0..300).map(|i| format!("Row {i:03} of the notes.\r\n")).collect();
    let k = with_files(&mut a, 9073, vec![("notes.txt".into(), "text/plain", text.into_bytes())]);
    a.run("list.open", json!({"key": k.to_id()}));
    for _ in 0..30 {
        frame(&ctx, &mut a, vec![]);
    }
    popped_out(&mut a, &ctx);
    // Another message in the pane behind it.
    let other = a.session.list.iter().map(|m| m.key.clone()).find(|o| *o != k).expect("another message");
    a.run("list.open", json!({"key": other.to_id()}));
    for _ in 0..10 {
        frame(&ctx, &mut a, vec![]);
    }
    a.ui.attachment_view = Some((k, 0));
    let row = |a: &mut MailApp| {
        for _ in 0..3 {
            frame(&ctx, a, vec![]);
        }
        drawn_text(&ctx, a, egui::vec2(1280.0, 800.0)).into_iter().find(|d| d.text.contains("Row 000")).map(|d| (d.rect, d.clip))
    };
    let (from, clip) = row(&mut a).expect("the notes are shown");
    let at = egui::pos2(from.left() + 20.0, from.intersect(clip).center().y);
    assert!(ctx.layer_id_at(at).is_some_and(|l| l.order == egui::Order::Middle), "in the window");
    click(&ctx, &mut a, at);
    assert!(ctx.text_edit_focused());
    frame(&ctx, &mut a, vec![key(Key::PageDown, Modifiers::NONE)]);
    let (to, _) = row(&mut a).expect("still shown");
    assert!(from.top() - to.top() > 60.0, "{from:?} to {to:?}");
}
