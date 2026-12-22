//! UI tests: a reply written beside the main window, which stays where it was (issue #461).

use super::own_passes::{desktop, main_pass};
use super::stepping::window_pass;
use super::*;

/// What the main window's middle shows: the list, or a message (written or read).
fn shows_list(a: &MailApp) -> bool {
    a.ui.panes.iter().any(|(p, _)| *p == crate::Pane::List)
}

/// Issue #461: with the reading pane off, a reply written in the main window takes the list's
/// place; popped out into a window of its own, the list comes back, and the main window isn't
/// held on the message it answers until the reply is closed.
#[test]
fn a_reply_popped_out_gives_the_list_back_with_the_reading_pane_off() {
    let (mut a, _) = app("reply-pane-off");
    let (ctx, _) = desktop();
    a.session.prefs.reading_pane = mailcraft_engine::ReadingPane::Off;
    // The first pass loads the fonts alone.
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert!(shows_list(&a), "the list at first");
    let k = a.session.row_keys().first().cloned().unwrap();
    a.run("list.open", json!({"key": k.to_id()}));
    a.run("mail.reply", json!({}));
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.as_ref().is_some_and(|c| !c.window));
    assert!(!shows_list(&a), "the reply written where the list was");
    a.act(crate::Action::Run("compose.popOut", json!({})));
    frame(&ctx, &mut a, vec![]);
    assert!(a.session.compose.as_ref().is_some_and(|c| c.window), "still written, in its own window");
    assert!(shows_list(&a), "the list back in the main window");
}

/// Issue #461: Reply in a message window's toolbar writes the answer in a window of its own, as
/// Outlook's does; the main window isn't opened on the message (with the reading pane off, the
/// answer took the list's place). The message's window stays, to read while answering, unless
/// it's chosen to close (Outlook's option).
#[test]
fn reply_in_a_message_window_is_written_in_a_window_of_its_own() {
    for closes in [false, true] {
        replied_from_its_window(closes);
    }
}

fn replied_from_its_window(closes: bool) {
    let (mut a, _) = app("reply-from-window");
    if closes {
        a.run("view.replyClosesWindow", json!({"on": true}));
    }
    a.session.prefs.reading_pane = mailcraft_engine::ReadingPane::Off;
    let rows = a.session.row_keys();
    a.run("message.popOut", json!({"key": rows[0].to_id()}));
    let app = a.shared();
    let (ctx, _) = desktop();
    ctx.enable_accesskit();
    let window = egui::ViewportId::from_hash_of(("message-window", rows[0].to_id()));
    // The first pass loads the fonts alone.
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    let drawn = window_pass(&ctx, &out, window, vec![]);
    let at = named_in(&drawn).iter().find(|n| n.label.as_deref() == Some("Reply")).and_then(Named::centre).expect("Reply in its toolbar");
    let press = |pressed| Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    for event in [Event::PointerMoved(at), press(true), press(false)] {
        let out = main_pass(&ctx, &app);
        window_pass(&ctx, &out, window, vec![event]);
    }
    main_pass(&ctx, &app);
    let a = MailApp::lock(&app);
    let reply = a.session.compose.as_ref().expect("an answer being written");
    assert!(reply.window, "in a window of its own");
    assert_eq!(reply.source.as_ref(), Some(&rows[0]));
    let open: Vec<_> = a.session.windows.iter().map(|w| w.key.clone()).collect();
    assert_eq!(open, if closes { vec![] } else { vec![rows[0].clone()] }, "the message's window (closes: {closes})");
    assert!(a.session.reading.is_none(), "the main window not opened on the message");
    assert!(shows_list(&a), "the list still shown there");
}
