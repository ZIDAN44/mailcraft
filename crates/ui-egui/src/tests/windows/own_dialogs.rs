//! A dialog over one message shows in that message's window alone, and is answered there, with
//! windows of their own as the desktop has them (found in GHSA-j6hp-9m89-5m2c's twenty-eighth
//! review: one over the message in the main window was drawn in every message's window, and
//! Send anyway there sent that window's).

use super::own_passes::{desktop, main_pass, window_pass};
use super::*;
use crate::{Action, SharedApp};

/// A message written in the main window and one in a window of its own: their ids and the
/// window, after the first passes.
fn two_written(name: &str) -> (SharedApp, egui::Context, u64, u64, egui::ViewportId, egui::FullOutput) {
    let (mut a, _) = app(name);
    a.session.prefs.animations = false;
    let write = |a: &mut MailApp, window: bool, to: &str| {
        a.session.prefs.new_mail_window = window;
        a.run("mail.new", json!({}));
        a.run("compose.update", json!({"to": to, "subject": "", "body": "Hello"}));
        a.session.compose.as_ref().map(|c| c.id).unwrap()
    };
    let windowed = write(&mut a, true, "eve@elsewhere.example");
    let mine = write(&mut a, false, "ann@example.org");
    assert!(a.session.all_composes().any(|c| c.id == windowed && c.window) && a.session.all_composes().any(|c| c.id == mine && !c.window));
    let app = a.shared();
    let (ctx, _) = desktop();
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    (app, ctx, mine, windowed, egui::ViewportId::from_hash_of(("compose-window", windowed)), out)
}

fn texts(out: &egui::FullOutput) -> Vec<String> {
    crate::tests::texts_in(&out.shapes).into_iter().map(|d| d.text).collect()
}

/// The question over the main window's message, opened as its window opens it: not in the other's
/// window, where Enter (its main button) answers nothing.
#[test]
fn another_messages_window_neither_shows_nor_answers_a_dialog() {
    let dialogs: [(fn() -> Dialog, &str); 3] = [
        (|| Dialog::EmptySubject, "Send anyway"),
        (|| Dialog::SaveChanges, "No"),
        (|| Dialog::SendCheck(vec![mailcraft_engine::SendCheck::Exposed { count: 12 }]), "Send anyway"),
    ];
    for (i, (dialog, button)) in dialogs.into_iter().enumerate() {
        let (app, ctx, mine, windowed, window, out) = two_written(&format!("own-dialog-{i}"));
        {
            let mut a = MailApp::lock(&app);
            assert!(a.session.activate_compose(mine));
            a.act(Action::Dialog(dialog()));
        }
        for _ in 0..4 {
            let shown = texts(&window_pass(&ctx, &out, window, vec![]));
            assert!(!shown.iter().any(|t| t == button), "{button} in the other's window: {shown:?}");
        }
        window_pass(&ctx, &out, window, vec![key(Key::Enter, Modifiers::NONE)]);
        window_pass(&ctx, &out, window, vec![]);
        {
            let a = MailApp::lock(&app);
            assert!(a.ui.dialog.is_some(), "{button}: waits for its answer");
            let ids: Vec<u64> = a.session.all_composes().filter(|c| !c.sending).map(|c| c.id).collect();
            assert!(ids.contains(&mine) && ids.contains(&windowed), "{button}: {ids:?}");
        }
        main_pass(&ctx, &app);
        let shown = texts(&main_pass(&ctx, &app));
        assert!(shown.iter().any(|t| t == button), "{button} in its own window: {shown:?}");
    }
}

/// Over the one in a window: shown there, and not in the main window.
#[test]
fn a_windows_dialog_shows_there_alone() {
    let (app, ctx, mine, windowed, window, _) = two_written("own-dialog-there");
    {
        let mut a = MailApp::lock(&app);
        assert!(a.session.activate_compose(windowed));
        a.act(Action::Dialog(Dialog::EmptySubject));
        assert!(a.session.activate_compose(mine));
    }
    let mut out = main_pass(&ctx, &app);
    for _ in 0..3 {
        out = main_pass(&ctx, &app);
        assert!(!texts(&out).iter().any(|t| t == "Send anyway"), "not in the main window");
    }
    let mut shown = Vec::new();
    for _ in 0..4 {
        shown = texts(&window_pass(&ctx, &out, window, vec![]));
    }
    assert!(shown.iter().any(|t| t == "Send anyway"), "{shown:?}");
}

/// Why a message wasn't sent is said over that message, not another's.
#[test]
fn why_a_message_wasnt_sent_is_said_in_its_window() {
    let (app, ctx, mine, _, window, out) = two_written("own-dialog-alert");
    {
        let mut a = MailApp::lock(&app);
        assert!(a.session.activate_compose(mine));
        a.alert_over_this(crate::reading::ComposeAlert::NoRecipient);
    }
    let says = |shown: &[String]| shown.iter().any(|t| t == "OK");
    for _ in 0..4 {
        let shown = texts(&window_pass(&ctx, &out, window, vec![]));
        assert!(!says(&shown), "{shown:?}");
    }
    assert!(MailApp::lock(&app).ui.compose_alert.is_some());
    let mut shown = Vec::new();
    for _ in 0..4 {
        shown = texts(&main_pass(&ctx, &app));
    }
    assert!(says(&shown), "{shown:?}");
}
