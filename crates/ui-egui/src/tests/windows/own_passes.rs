//! UI tests: windows of their own drawn by themselves (issue #287). A key typed in a message
//! written in its own window draws that window alone: drawn inside the main window's pass, it
//! had eframe draw the whole main window again for each key.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::*;
use crate::SharedApp;

/// The repaints asked for: of which window, and in how long.
pub(super) type Asked = Arc<Mutex<Vec<(egui::ViewportId, Duration)>>>;

/// A context whose windows of their own are windows, as the desktop's are, noting every repaint
/// asked for (eframe is told of the soonest).
pub(super) fn desktop() -> (egui::Context, Asked) {
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let asked: Asked = Arc::default();
    let noted = asked.clone();
    ctx.set_repaint_observer(move |r| crate::lock(&noted).push((r.viewport_id, r.delay)));
    (ctx, asked)
}

/// A pass of the main window, as the desktop app runs it.
pub(super) fn main_pass(ctx: &egui::Context, app: &SharedApp) -> egui::FullOutput {
    let mut a = MailApp::lock(app);
    let input = RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| {
        a.logic(ui.ctx());
        a.ui(ui);
    });
    // No renderer here: the texture uploads are dropped deliberately.
    out.textures_delta.clear();
    out
}

/// A pass of window `id` by itself, as eframe runs a deferred viewport's: the callback the main
/// window's pass `out` gave for it, with `events` (and `info`, what eframe says of the window).
/// What it put out.
fn window_pass_with(
    ctx: &egui::Context,
    out: &egui::FullOutput,
    id: egui::ViewportId,
    events: Vec<Event>,
    info: egui::ViewportInfo,
) -> egui::FullOutput {
    let draw = out.viewport_output.get(&id).and_then(|v| v.viewport_ui_cb.clone());
    let Some(draw) = draw else { panic!("the window isn't drawn by itself") };
    let viewports = [(egui::ViewportId::ROOT, egui::ViewportInfo::default()), (id, info)].into_iter().collect();
    let input = RawInput {
        viewport_id: id,
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(900.0, 720.0))),
        events,
        viewports,
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, |ui| draw(ui));
    out.textures_delta.clear();
    out
}

/// [`window_pass_with`] with nothing said of the window.
pub(super) fn window_pass(ctx: &egui::Context, out: &egui::FullOutput, id: egui::ViewportId, events: Vec<Event>) -> egui::FullOutput {
    window_pass_with(ctx, out, id, events, egui::ViewportInfo::default())
}

/// Whether window `id` was asked to be drawn now (not in a while).
fn asked_now(asked: &Asked, id: egui::ViewportId) -> bool {
    crate::lock(asked).iter().any(|(v, delay)| *v == id && delay.is_zero())
}

/// A reply written in a window of its own: the app shared as the desktop's is, and the window's
/// viewport, after the main window's first passes (what the last gave).
fn reply_in_its_window(name: &str) -> (SharedApp, egui::Context, Asked, egui::ViewportId, egui::FullOutput) {
    let (mut a, _) = app(name);
    a.session.prefs.reply_window = true;
    let k = a.session.list[0].key.clone();
    a.run("list.open", json!({"key": k.to_id()}));
    a.run("mail.reply", json!({}));
    let id = a.session.compose.as_ref().map(|c| c.id).unwrap_or_default();
    let window = egui::ViewportId::from_hash_of(("compose-window", id));
    let app = a.shared();
    let (ctx, asked) = desktop();
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    (app, ctx, asked, window, out)
}

/// The window is egui's deferred viewport, which eframe draws by itself; the main window has it
/// drawn after each of its passes. A key typed in it changes the message and has it drawn again,
/// and the main window isn't asked to draw.
#[test]
fn a_key_typed_in_a_window_of_its_own_draws_it_alone() {
    let (app, ctx, asked, window, out) = reply_in_its_window("own-pass-typing");
    let v = out.viewport_output.get(&window).expect("the reply's window");
    assert!(v.class == egui::ViewportClass::Deferred, "drawn by itself, not inside the main window's pass");
    assert!(asked_now(&asked, window), "drawn after the main window");
    // Its first pass puts the keyboard in the text; then a key.
    window_pass(&ctx, &out, window, vec![]);
    crate::lock(&asked).clear();
    window_pass(&ctx, &out, window, vec![Event::Text("T".into())]);
    let body = MailApp::lock(&app).session.all_composes().next().map(|c| c.body.clone()).unwrap_or_default();
    assert!(body.starts_with('T'), "typed into the reply: {body:?}");
    assert!(asked_now(&asked, window), "the window is drawn again");
    assert!(!asked_now(&asked, egui::ViewportId::ROOT), "and the main window isn't: {:?}", crate::lock(&asked));
}

/// Alt+S in a window of its own typed its "s" into the message it sent: the letter comes as text
/// too, and only the main window's key tips kept it out (seen looking at GHSA-j6hp-9m89-5m2c's
/// twenty-seventh review in the app).
#[test]
fn alt_s_types_no_letter_in_a_window_of_its_own() {
    let (app, ctx, _, window, out) = reply_in_its_window("own-pass-alt-s");
    window_pass(&ctx, &out, window, vec![]);
    let body = || MailApp::lock(&app).session.all_composes().next().map(|c| c.body.clone()).unwrap_or_default();
    window_pass(&ctx, &out, window, vec![Event::Text("s".into())]);
    assert!(body().starts_with('s'), "an s by itself is typed: the keyboard is in the text");
    // To no one: said so, and the message stays to look at.
    if let Some(c) = MailApp::lock(&app).session.compose.as_mut() {
        c.to.clear();
    }
    let before = body();
    let alt_s = vec![Event::ModifiersChanged(Modifiers::ALT), key(Key::S, Modifiers::ALT), Event::Text("s".into())];
    window_pass(&ctx, &out, window, alt_s);
    assert!(MailApp::lock(&app).ui.compose_alert.is_some(), "Alt+S sends");
    assert_eq!(body(), before);
}

/// Its title follows the subject as it's typed, with no pass of the main window to set it.
#[test]
fn a_window_of_its_own_titles_itself() {
    let (app, ctx, _, window, out) = reply_in_its_window("own-pass-title");
    window_pass(&ctx, &out, window, vec![]);
    if let Some(c) = MailApp::lock(&app).session.compose.as_mut() {
        c.subject = "Changed".into();
    }
    let later = window_pass(&ctx, &out, window, vec![]);
    let commands = later.viewport_output.get(&window).map(|v| v.commands.clone()).unwrap_or_default();
    assert!(commands.contains(&egui::ViewportCommand::Title("Changed – Message".into())), "{commands:?}");
}

/// What the window does is done in its own pass, and the main window asked to draw (it may show
/// it); closed there, the main window's next pass no longer has it.
#[test]
fn a_window_of_its_own_closes_by_itself() {
    let (app, ctx, asked, window, out) = reply_in_its_window("own-pass-close");
    window_pass(&ctx, &out, window, vec![]);
    crate::lock(&asked).clear();
    // Closed with nothing written: no question.
    let closing = egui::ViewportInfo { events: vec![egui::ViewportEvent::Close], ..Default::default() };
    window_pass_with(&ctx, &out, window, vec![], closing);
    let a = MailApp::lock(&app);
    assert_eq!(a.session.all_composes().count(), 0, "closed in its own pass: {:?}", a.ui.dialog.is_some());
    drop(a);
    assert!(asked_now(&asked, egui::ViewportId::ROOT), "the main window is told");
    let after = main_pass(&ctx, &app);
    assert!(!after.viewport_output.contains_key(&window), "and no longer has the window");
}

/// Esc in a message's own window closes it as its title bar's close does (issue #377): at once
/// with nothing written, else asking first, for that message, in its window.
#[test]
fn escape_in_a_window_of_its_own_closes_it_as_closing_does() {
    let esc = || vec![key(Key::Escape, Modifiers::NONE)];
    let (app, ctx, _, window, out) = reply_in_its_window("own-pass-escape-asks");
    let reply = MailApp::lock(&app).session.compose.as_ref().map(|c| c.id);
    window_pass(&ctx, &out, window, vec![]);
    MailApp::lock(&app).run("compose.update", json!({"body": "Still being written."}));
    window_pass(&ctx, &out, window, vec![]);
    window_pass(&ctx, &out, window, esc());
    {
        let a = MailApp::lock(&app);
        assert_eq!(a.session.all_composes().count(), 1, "kept until answered");
        assert!(matches!(a.ui.dialog, Some(Dialog::SaveChanges)) && a.ui.dialog_for == reply, "asked, in its window");
    }
    // Esc again puts the question away (Cancel), the message still there.
    window_pass(&ctx, &out, window, esc());
    window_pass(&ctx, &out, window, vec![]);
    let a = MailApp::lock(&app);
    assert!(a.ui.dialog.is_none() && a.session.all_composes().count() == 1, "the question put away, the message kept");
    drop(a);
    // Nothing written: closed at once.
    let (app, ctx, _, window, out) = reply_in_its_window("own-pass-escape-closes");
    window_pass(&ctx, &out, window, vec![]);
    window_pass(&ctx, &out, window, esc());
    let a = MailApp::lock(&app);
    assert!(a.session.all_composes().count() == 0 && a.ui.dialog.is_none(), "closed, nothing asked");
}

/// A panic in a window's own pass is caught there, said in the main window, and the window drawn
/// again; one that panics pass after pass is let go, with what's being written kept as drafts.
#[test]
fn a_panic_in_a_windows_own_pass_is_said() {
    let (app, ctx, asked, _, _) = reply_in_its_window("own-pass-panic");
    MailApp::lock(&app).run("compose.update", json!({"subject": "Not lost", "body": "Written before the window failed."}));
    let id = egui::ViewportId::from_hash_of("panics");
    let panics: crate::app::Draw = Arc::new(|_, ui, _| {
        ui.label("drawn");
        panic!("a window that panics");
    });
    let mut out = {
        let mut a = MailApp::lock(&app);
        let mut out = ctx.run_ui(RawInput::default(), |ui| {
            let mut acts = Vec::new();
            a.own_window(ui.ctx(), id, crate::os_window(), panics.clone(), &mut acts);
        });
        out.textures_delta.clear();
        out
    };
    let pass = |out: &mut egui::FullOutput| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window_pass(&ctx, out, id, vec![])));
    crate::lock(&asked).clear();
    assert!(pass(&mut out).is_ok(), "caught");
    assert!(MailApp::lock(&app).session.notices.last().is_some_and(|n| n.error && n.text.starts_with("Something went wrong in the window")));
    assert!(asked_now(&asked, egui::ViewportId::ROOT), "said in the main window");
    assert!(asked_now(&asked, id), "and the window drawn again");
    assert!(pass(&mut out).is_ok(), "the second too");
    assert!(pass(&mut out).is_err(), "the third in a row ends MailCraft");
    // The reply was kept in Drafts first.
    let mut a = crate::lock(&app);
    a.run("folder.open", json!({"account": "sample", "folder": "Drafts"}));
    assert_eq!(a.session.list.iter().filter(|m| m.subject == "Not lost").count(), 1, "kept as a draft");
}

/// Window `id` drawn by `draw`, as the main window's pass registers it: what that pass gave.
fn registered(ctx: &egui::Context, app: &SharedApp, id: egui::ViewportId, draw: &crate::app::Draw) -> egui::FullOutput {
    let mut a = MailApp::lock(app);
    let mut out = ctx.run_ui(RawInput::default(), |ui| {
        let mut acts = Vec::new();
        a.own_window(ui.ctx(), id, crate::os_window(), draw.clone(), &mut acts);
    });
    out.textures_delta.clear();
    out
}

/// Services whose video frames break (what a window's pass does after drawing, as a command run
/// from a button there can).
struct BreaksVideo;

impl crate::Services for BreaksVideo {
    stub_services!();
    fn video_frame(&mut self, _path: &std::path::Path) -> crate::VideoFrame {
        panic!("a video frame that breaks")
    }
}

/// A panic in what a window's own pass does after drawing (the actions it asked for, the work
/// they start) is caught there too, as one in its drawing is: it ended MailCraft at once, with no
/// drafts kept.
#[test]
fn a_panic_in_what_a_windows_pass_does_is_said() {
    let (app, ctx, _, _, _) = reply_in_its_window("own-pass-panic-after");
    {
        let mut a = MailApp::lock(&app);
        a.services = Box::new(BreaksVideo);
        a.ui.video_frames.insert("clip.mp4".into(), (crate::VideoFrame::Pending, 0));
    }
    let id = egui::ViewportId::from_hash_of("breaks after");
    let draws: crate::app::Draw = Arc::new(|_, ui, _| {
        ui.label("drawn");
    });
    let out = registered(&ctx, &app, id, &draws);
    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window_pass(&ctx, &out, id, vec![])));
    assert!(ran.is_ok(), "caught in the window's pass");
    assert!(MailApp::lock(&app).session.notices.last().is_some_and(|n| n.error && n.text.starts_with("Something went wrong in the window")));
}

/// A message's window that panicked, closed and opened again, starts afresh: its earlier panics
/// aren't counted towards letting the next go.
#[test]
fn a_window_opened_again_starts_afresh() {
    let (app, ctx, _, _, _) = reply_in_its_window("own-pass-panic-again");
    let id = egui::ViewportId::from_hash_of("panics, closes, opens again");
    let panics: crate::app::Draw = Arc::new(|_, _, _| panic!("a window that panics"));
    let out = registered(&ctx, &app, id, &panics);
    let pass = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window_pass(&ctx, &out, id, vec![])));
    assert!(pass().is_ok() && pass().is_ok());
    // Closed: the main window's next pass no longer has it among the windows.
    main_pass(&ctx, &app);
    let out = registered(&ctx, &app, id, &panics);
    let pass = || std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| window_pass(&ctx, &out, id, vec![])));
    assert!(pass().is_ok(), "the first panic of the window opened again is said, not let go");
}

/// A dialog answered in a message's own window is for no message any more: the next one opened
/// for the message written in the main window shows there. It showed in the window the last one
/// was for, once windows of their own were drawn by themselves.
#[test]
fn a_dialog_for_the_main_windows_message_shows_there() {
    let (app, ctx, _, window, out) = reply_in_its_window("own-pass-dialog-for");
    window_pass(&ctx, &out, window, vec![]);
    let reply = MailApp::lock(&app).session.compose.as_ref().map(|c| c.id);
    // Written in, its window asked whether to save it, and was answered Cancel.
    {
        let mut a = MailApp::lock(&app);
        a.run("compose.update", json!({"body": "Still being written."}));
        a.ui.dialog = Some(Dialog::SaveChanges);
        a.ui.dialog_for = reply;
    }
    window_pass(&ctx, &out, window, vec![]);
    MailApp::lock(&app).ui.dialog = None;
    window_pass(&ctx, &out, window, vec![]);
    // A message written in the main window, and Ctrl+Enter's question for it.
    {
        let mut a = MailApp::lock(&app);
        a.session.prefs.new_mail_window = false;
        a.run("mail.new", json!({}));
        a.ui.dialog = Some(Dialog::CtrlEnter { remember: false, agents: false });
    }
    main_pass(&ctx, &app);
    let main = main_pass(&ctx, &app);
    let texts: Vec<String> = crate::tests::texts_in(&main.shapes).into_iter().map(|d| d.text).collect();
    assert!(texts.iter().any(|t| t == "Send this message?"), "{texts:?}");
}
