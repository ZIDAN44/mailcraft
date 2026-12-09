//! Window tests: Send / Receive's progress, in the Activity panel and its window. The window goes a
//! moment after all is done well; a task that failed keeps it open on why.

use mailcraft_engine::model::job::{Transfer, TransferKind, TransferState};
use serde_json::json;

use super::*;

const SIZE: egui::Vec2 = egui::vec2(1400.0, 900.0);

fn said(a: &mut MailApp, account: &str, transfer: Transfer) {
    a.session.apply(mailcraft_engine::model::Event::Transfer { account: account.into(), transfer });
}

#[test]
fn send_receive_says_how_it_goes_in_the_activity_panel_and_its_window() {
    let (mut a, _dir) = app("send-receive-window");
    let sent = Jobs::default();
    a.backend = Box::new(sent.clone());
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let id = a.session.run("account.add", &json!({"email": "zoe@pop.example", "password": "pw", "pop": true})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    frame(&ctx, &mut a, vec![]);

    // Send / Receive (F9): its window opens when asked to (not unless), both tasks waiting.
    a.session.run("mail.sync", &json!({})).unwrap();
    frame(&ctx, &mut a, vec![]);
    assert!(!has(&drawn_strings(&ctx, &mut a, SIZE), "Send / Receive progress"), "not unless asked");
    a.session.run("mail.openSyncProgress", &json!({"on": true})).unwrap();
    a.session.run("mail.sync", &json!({})).unwrap();
    // A window is drawn from its second frame on (the first measures it).
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&texts, "Send / Receive progress"), "{texts:?}");
    assert!(has(&texts, "zoe@pop.example") && has(&texts, "Sending") && has(&texts, "Receiving"));
    assert!(has(&texts, "0 of 2 done") && has(&texts, "Waiting"));

    // A download under way: the Activity panel says which message of how many, and their size.
    let going = Transfer { done: 9, total: 158, bytes_done: 27 << 20, bytes_total: 210 << 20, ..Transfer::working(TransferKind::Receiving) };
    said(&mut a, &id, going);
    a.ui.activity.open = true;
    // Listed once it has lasted (two seconds of frames).
    for _ in 0..130 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&texts, "Downloading: 10 of 158 (27.0 MB of 210.0 MB)"), "{texts:?}");
    assert!(has(&texts, "9 of 158"), "{texts:?}");
    // Its line's own button stops it alone.
    sent.take();
    click_named(&ctx, &mut a, "Stop");
    let jobs = sent.take();
    assert!(jobs.contains(&mailcraft_engine::model::Job::CancelTransfers { account: id.clone() }), "{jobs:?}");

    // All done well: the window it opened by itself goes, a moment after.
    said(&mut a, &id, Transfer { state: TransferState::Done, ..Transfer::working(TransferKind::Sending) });
    said(&mut a, &id, Transfer { state: TransferState::Done, done: 158, total: 158, ..Transfer::working(TransferKind::Receiving) });
    // (The pointer, left on its Stop, holds it: away.)
    frame(&ctx, &mut a, vec![egui::Event::PointerGone]);
    for _ in 0..300 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(!has(&texts, "Send / Receive progress") && !has(&texts, "Downloading"), "{texts:?}");

    // Again, and the server refuses the password: kept open, on why.
    a.session.run("mail.sync", &json!({})).unwrap();
    frame(&ctx, &mut a, vec![]);
    let why = "-ERR [AUTH] Authentication failed.";
    said(&mut a, &id, Transfer { state: TransferState::Done, ..Transfer::working(TransferKind::Sending) });
    said(&mut a, &id, Transfer { state: TransferState::Failed, error: Some(why.into()), ..Transfer::working(TransferKind::Receiving) });
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&texts, "Send / Receive progress"), "{texts:?}");
    assert!(has(&texts, &format!("zoe@pop.example: receiving failed: {why}")), "under the tasks: {texts:?}");
    assert!(!a.session.send_receive.unseen_error, "shown, so no longer news");

    // Closed: nothing more is said of it. One that fails while it's closed: said over the panes
    // until it's shown, its Details opening the window.
    a.ui.send_receive.open = false;
    said(&mut a, &id, Transfer { state: TransferState::Failed, error: Some(why.into()), ..Transfer::working(TransferKind::Receiving) });
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&texts, "Send / Receive failed") && !has(&texts, "Send / Receive progress"), "{texts:?}");
    let failed = drawn_text(&ctx, &mut a, SIZE).into_iter().find(|d| d.text == "Send / Receive failed").map(|d| d.rect).expect("said");
    let details = named(&ctx, &mut a, SIZE)
        .into_iter()
        .filter(|n| n.label.as_deref() == Some("Details"))
        .filter_map(|n| n.centre())
        .find(|c| (c.y - failed.center().y).abs() < 20.0)
        .expect("its Details beside it");
    // At this window's size (`click` draws at the default one).
    let press =
        |pressed| egui::Event::PointerButton { pos: details, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    sized_frame(&ctx, &mut a, SIZE, vec![egui::Event::PointerMoved(details), press(true), press(false)]);
    frame(&ctx, &mut a, vec![]);
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(has(&texts, "Send / Receive progress") && has(&texts, "receiving failed"), "opened on why: {texts:?}");

    // Told not to open by itself: Send / Receive leaves it closed.
    click_named(&ctx, &mut a, "Open this window when Send / Receive starts");
    frame(&ctx, &mut a, vec![]);
    assert!(!a.session.prefs.open_send_receive);
    a.ui.send_receive.open = false;
    a.session.run("mail.sync", &json!({})).unwrap();
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(!has(&texts, "Send / Receive progress"), "{texts:?}");
}

/// The window goes by itself once all is done well, opened from the ribbon (Show progress) as
/// much as by Send / Receive: a few seconds after, long enough to read it, and not while the
/// pointer is over it. Esc puts it away, and a click outside it once nothing is under way.
/// Failed, it stays on why. (Opened by hand, it stayed until closed.)
#[test]
fn the_window_goes_a_few_seconds_after_all_is_done() {
    let (mut a, _dir) = app("send-receive-goes");
    let ctx = egui::Context::default();
    let size = windows::layout::SIZE.with(std::cell::Cell::get);
    let id = a.session.run("account.add", &json!({"email": "zoe@pop.example", "password": "pw", "pop": true})).unwrap()["account"]
        .as_str()
        .unwrap()
        .to_string();
    a.session.take_jobs();
    let shown = |a: &mut MailApp| has(&drawn_strings(&ctx, a, size), "Send / Receive progress");
    let frames = |a: &mut MailApp, n: usize| (0..n).for_each(|_| frame(&ctx, a, vec![]));
    let start = |a: &mut MailApp| {
        a.session.run("mail.sync", &json!({})).unwrap();
        a.act(crate::Action::SendReceiveWindow);
        frame(&ctx, a, vec![]);
    };
    let done = |a: &mut MailApp| {
        said(a, &id, Transfer { state: TransferState::Done, ..Transfer::working(TransferKind::Sending) });
        said(a, &id, Transfer { state: TransferState::Done, ..Transfer::working(TransferKind::Receiving) });
    };

    // Under way, it stays; done, a moment to read it, then it goes.
    start(&mut a);
    frames(&mut a, 300);
    assert!(shown(&mut a), "under way");
    done(&mut a);
    frames(&mut a, 60);
    assert!(shown(&mut a), "a moment after");
    frames(&mut a, 300);
    assert!(!shown(&mut a), "gone a few seconds after");

    // Not while the pointer is over it.
    start(&mut a);
    done(&mut a);
    let over = drawn_text(&ctx, &mut a, size).into_iter().find(|d| d.text == "Send / Receive progress").map(|d| d.rect.center()).expect("shown");
    frame(&ctx, &mut a, vec![egui::Event::PointerMoved(over)]);
    frames(&mut a, 400);
    assert!(shown(&mut a), "held while the pointer is over it");
    frame(&ctx, &mut a, vec![egui::Event::PointerGone]);
    frames(&mut a, 400);
    assert!(!shown(&mut a), "gone once it's left");

    // Esc puts it away, under way or not.
    start(&mut a);
    frame(&ctx, &mut a, vec![key(Key::Escape, Modifiers::NONE)]);
    assert!(!shown(&mut a), "put away with Esc");

    // A click outside: kept while mail is on its way (it can be read meanwhile), put away once
    // nothing is.
    start(&mut a);
    let outside = egui::pos2(size.x / 2.0, 12.0);
    click(&ctx, &mut a, outside);
    assert!(shown(&mut a), "kept while under way");
    done(&mut a);
    click(&ctx, &mut a, outside);
    assert!(!shown(&mut a), "put away once done");

    // Failed: it stays on why.
    start(&mut a);
    said(&mut a, &id, Transfer { state: TransferState::Done, ..Transfer::working(TransferKind::Sending) });
    said(&mut a, &id, Transfer { state: TransferState::Failed, error: Some("refused".into()), ..Transfer::working(TransferKind::Receiving) });
    frames(&mut a, 400);
    assert!(shown(&mut a), "kept on why it failed");
}

/// Issue #403: mail refused because the organisation turned off sending over SMTP has the window
/// ask, once nothing else is open, whether to use Microsoft Graph, which sends without it; Use
/// Microsoft Graph moves the account there.
#[test]
fn sending_turned_off_offers_microsoft_graph() {
    let (mut a, _) = app("smtp-closed");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    a.session.oauth_available = vec!["microsoft".into()];
    a.act(crate::Action::Submit("account.add", json!({"email": "ann@studio.example", "oauth": "microsoft"})));
    let id = a.session.accounts.iter().find(|x| x.config.email == "ann@studio.example").map(|x| x.config.id.clone()).unwrap();
    a.ui.dialog = None;
    let error = format!("{} (535 5.7.139 SmtpClientAuthentication is disabled for the Tenant.)", mailcraft_engine::model::MICROSOFT_SMTP_CLOSED);
    a.session.apply(MailEvent::SendFailed { account: id.clone(), id: 1, error });
    a.announce(&ctx);
    assert!(matches!(&a.ui.dialog, Some(Dialog::MailboxClosed { account, sending: true, .. }) if *account == id), "asked");
    a.session.prefs.animations = false;
    for _ in 0..4 {
        frame(&ctx, &mut a, vec![]);
    }
    let texts = drawn_strings(&ctx, &mut a, SIZE);
    assert!(texts.iter().any(|t| t == "Mail can't be sent"), "{texts:?}");
    assert!(!texts.iter().any(|t| t.contains("Turned IMAP on")), "{texts:?}");
    click_named(&ctx, &mut a, "Use Microsoft Graph");
    let moved = a.session.accounts.iter().find(|x| x.config.email == "ann@studio.example").map(|x| x.config.graph.is_some());
    assert_eq!(moved, Some(true), "it goes through Microsoft Graph");
}
