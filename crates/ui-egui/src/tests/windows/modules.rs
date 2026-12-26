//! UI tests: Calendar, People, Tasks or Notes in a window of its own beside the mail (issue #577).

use super::own_passes::{Asked, desktop, main_pass, window_pass};
use super::*;
use crate::app::module_viewport;
use crate::{Action, Module, SharedApp};

/// The calendar opened in its window: the app, and the main window's last pass.
fn calendar_window(name: &str) -> (SharedApp, egui::Context, Asked, egui::FullOutput) {
    let (mut a, _) = app(name);
    a.run("view.calendar", json!({}));
    a.run("view.moduleWindow", json!({"name": "calendar"}));
    let app = a.shared();
    let (ctx, asked) = desktop();
    main_pass(&ctx, &app);
    let out = main_pass(&ctx, &app);
    (app, ctx, asked, out)
}

fn texts(out: &egui::FullOutput) -> Vec<String> {
    fn of(s: &egui::Shape, into: &mut Vec<String>) {
        match s {
            egui::Shape::Text(t) => into.push(t.galley.text().to_string()),
            egui::Shape::Vec(v) => v.iter().for_each(|s| of(s, into)),
            _ => {}
        }
    }
    let mut all = Vec::new();
    out.shapes.iter().for_each(|s| of(&s.shape, &mut all));
    all
}

/// The commands sent to window `id` by a pass.
fn sent(out: &egui::FullOutput, id: egui::ViewportId) -> Vec<egui::ViewportCommand> {
    out.viewport_output.get(&id).map(|v| v.commands.clone()).unwrap_or_default()
}

fn key(key: Key, modifiers: egui::Modifiers) -> Event {
    Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }
}

/// The calendar's own window shows it, whole, while the main window goes back to the mail; asked
/// for again in the main window, its window comes forward; closed, the main window has it again.
#[test]
fn the_calendar_opens_beside_the_mail() {
    let (app, ctx, _, out) = calendar_window("module-window");
    let id = module_viewport(Module::Calendar);
    assert_eq!(MailApp::lock(&app).session.module, Module::Mail, "each is open once");
    let main = texts(&out);
    assert!(main.iter().any(|t| t == "Storyboard review on Thursday") && !main.iter().any(|t| t == "New event"), "{main:?}");
    window_pass(&ctx, &out, id, vec![]);
    let w = window_pass(&ctx, &out, id, vec![]);
    let shown = texts(&w);
    assert!(shown.iter().any(|t| t == "New event") && shown.iter().any(|t| t.starts_with("Search calendar")), "{shown:?}");
    assert!(!shown.iter().any(|t| t == "Storyboard review on Thursday"), "none of the mail: {shown:?}");
    assert_eq!(MailApp::lock(&app).session.module, Module::Mail, "the main window as it was");
    // Chosen in the main window: its window comes forward, and the mail stays.
    MailApp::lock(&app).run("view.calendar", json!({}));
    let out = main_pass(&ctx, &app);
    assert!(sent(&out, id).contains(&egui::ViewportCommand::Focus), "{:?}", sent(&out, id));
    assert_eq!(MailApp::lock(&app).session.module, Module::Mail);
    // Closed: gone, and the main window shows the calendar when it's chosen.
    MailApp::lock(&app).run("view.moduleWindow", json!({"name": "calendar", "on": false}));
    let out = main_pass(&ctx, &app);
    assert!(!out.viewport_output.contains_key(&id));
    MailApp::lock(&app).run("view.calendar", json!({}));
    assert_eq!(MailApp::lock(&app).session.module, Module::Calendar);
}

/// Keys pressed in it are its own (Delete there doesn't delete the mail selected in the main
/// window), and Ctrl+1 brings the main window forward.
#[test]
fn keys_in_a_modules_window_are_its_own() {
    let (app, ctx, _, out) = calendar_window("module-window-keys");
    let id = module_viewport(Module::Calendar);
    let first = {
        let mut a = MailApp::lock(&app);
        let k = a.session.list[0].key.clone();
        a.run("list.open", json!({"key": k.to_id()}));
        k
    };
    window_pass(&ctx, &out, id, vec![]);
    window_pass(&ctx, &out, id, vec![key(Key::Delete, Default::default())]);
    assert!(MailApp::lock(&app).session.list.iter().any(|m| m.key == first), "the mail stays");
    let w = window_pass(&ctx, &out, id, vec![key(Key::Num1, egui::Modifiers::COMMAND)]);
    assert!(sent(&w, egui::ViewportId::ROOT).contains(&egui::ViewportCommand::Focus));
    assert_eq!(MailApp::lock(&app).session.module, Module::Mail);
    // Ctrl+3 there: People in the main window, the calendar still in its own.
    window_pass(&ctx, &out, id, vec![key(Key::Num3, egui::Modifiers::COMMAND)]);
    let a = MailApp::lock(&app);
    assert_eq!((a.session.module, a.session.module_windows.clone()), (Module::People, vec![Module::Calendar]));
}

/// A dialog asked for in it shows in it, not over the main window's mail.
#[test]
fn a_dialog_asked_for_in_a_modules_window_shows_there() {
    let (app, ctx, _, out) = calendar_window("module-window-dialog");
    let id = module_viewport(Module::Calendar);
    let choose = Action::Dialog(Dialog::ChooseCalendars { account: "sample".into() });
    MailApp::lock(&app).act(Action::InModule(Module::Calendar, Box::new(choose)));
    main_pass(&ctx, &app);
    let main = texts(&main_pass(&ctx, &app));
    window_pass(&ctx, &out, id, vec![]);
    let there = texts(&window_pass(&ctx, &out, id, vec![]));
    let title = "Choose calendars";
    assert!(there.iter().any(|t| t.starts_with(title)), "{there:?}");
    assert!(!main.iter().any(|t| t.starts_with(title)), "{main:?}");
    // Its window closed, the dialog isn't lost: the main window has it.
    MailApp::lock(&app).run("view.moduleWindow", json!({"name": "calendar", "on": false}));
    main_pass(&ctx, &app);
    assert!(texts(&main_pass(&ctx, &app)).iter().any(|t| t.starts_with(title)));
}

/// Inside a page there are no windows: the main window shows it.
#[test]
fn a_page_shows_the_module_itself() {
    let (mut a, _) = app("module-window-page");
    let ctx = egui::Context::default();
    a.run("view.moduleWindow", json!({"name": "tasks"}));
    frame(&ctx, &mut a, vec![]);
    frame(&ctx, &mut a, vec![]);
    assert_eq!((a.session.module, a.session.module_windows.len()), (Module::Tasks, 0));
    assert!(a.session.run("view.moduleWindow", &json!({"name": "mail"})).is_err());
}

/// The toolbar and the search box each have a place of their own: the box was drawn under the
/// buttons, across the whole bar.
#[test]
fn the_search_box_is_beside_the_toolbar() {
    let (app, ctx, _, out) = calendar_window("module-window-bar");
    let id = module_viewport(Module::Calendar);
    window_pass(&ctx, &out, id, vec![]);
    let w = window_pass(&ctx, &out, id, vec![]);
    let place = |starts: &str| {
        w.shapes.iter().find_map(|s| match &s.shape {
            egui::Shape::Text(t) if t.galley.text().starts_with(starts) => Some(egui::Rect::from_min_size(t.pos, t.galley.size())),
            _ => None,
        })
    };
    let (new, search) = (place("New event").expect("New event"), place("Search calendar").expect("the search box"));
    assert!(search.left() > 600.0 && new.right() < 300.0, "{new:?} {search:?}");
    assert!((search.center().y - new.center().y).abs() < 4.0, "on one line: {new:?} {search:?}");
    drop(app);
}

fn choose() -> Action {
    Action::Dialog(choose_box())
}

/// Each window has its own dialog (found in review): one opened in the calendar's put away what
/// was filled in the main window's, Esc in either closed the other's or ended the mail's search,
/// and the next dialog of the main window's showed in the calendar's.
#[test]
fn a_modules_window_and_the_main_one_have_a_dialog_each() {
    let (app, ctx, _, out) = calendar_window("module-window-two-dialogs");
    let id = module_viewport(Module::Calendar);
    let in_calendar = |a: Action| Action::InModule(Module::Calendar, Box::new(a));
    let main_has = || MailApp::lock(&app).ui.dialog.as_ref().map(|d| matches!(d, Dialog::ChooseCalendars { .. }));
    {
        let mut a = MailApp::lock(&app);
        a.ui.search_text = "storyboard".into();
        a.run("search.run", json!({"query": "storyboard"}));
        assert!(a.session.search.is_some());
        a.act(Action::Dialog(Dialog::add_account_with("zoe@example.com", false)));
        a.act(in_calendar(choose()));
    }
    assert_eq!(main_has(), Some(false), "the main window's is still open");
    window_pass(&ctx, &out, id, vec![]);
    let there = |out: &egui::FullOutput| texts(out).iter().any(|t| t.starts_with("Choose calendars"));
    assert!(there(&window_pass(&ctx, &out, id, vec![])));
    // Esc in the calendar's window closes its own alone; then nothing of the main window's.
    for _ in 0..3 {
        window_pass(&ctx, &out, id, vec![key(Key::Escape, Default::default())]);
    }
    assert!(!there(&window_pass(&ctx, &out, id, vec![])));
    assert_eq!(main_has(), Some(false));
    assert!(MailApp::lock(&app).session.search.is_some(), "the mail's search goes on");
    // And the other way round.
    MailApp::lock(&app).act(in_calendar(choose()));
    MailApp::lock(&app).ui.dialog = None;
    main_pass(&ctx, &app);
    assert_eq!(main_has(), None, "not the main window's");
    // An item opened there is the main window's to put in its window: with a dialog open, it's said.
    let mut a = MailApp::lock(&app);
    a.act(Action::Dialog(choose_box()));
    a.act(in_calendar(Action::Dialog(Dialog::new_contact())));
    assert!(matches!(a.ui.dialog, Some(Dialog::ChooseCalendars { .. })));
    assert!(a.session.notices.iter().any(|n| n.text.contains("dialog open in the main window")), "{:?}", a.session.notices);
}

fn choose_box() -> Dialog {
    Dialog::ChooseCalendars { account: "sample".into() }
}

/// A panic while the calendar's window stands in for the main one left the main window as the
/// calendar's (found in review).
#[test]
fn a_panic_in_a_modules_window_gives_the_main_one_back() {
    let (app, ctx, _, _) = calendar_window("module-window-panic");
    let mut a = MailApp::lock(&app);
    a.act(Action::Dialog(choose_box()));
    let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        a.on_module(Module::Calendar, |a| {
            assert_eq!(a.session.module, Module::Calendar);
            a.ui.dialog = Some(Dialog::new_contact());
            std::panic::panic_any("in the calendar's window");
        });
    }));
    a.window_pass_ended(&ctx, caught.err());
    assert_eq!(a.session.module, Module::Mail);
    assert!(a.ui.main_window.is_none() && matches!(a.ui.dialog, Some(Dialog::ChooseCalendars { .. })), "its dialog too");
}

/// Choosing the calendar that has a window of its own leaves the mail's search be, brings the
/// main window back when it's the one asked for, and has colleagues' times read; F6 goes
/// through its panes; the last account removed, it opens again later as new.
#[test]
fn a_modules_window_leaves_the_rest_be() {
    let (app, ctx, asked, out) = calendar_window("module-window-rest");
    let id = module_viewport(Module::Calendar);
    {
        let mut a = MailApp::lock(&app);
        a.run("search.run", json!({"query": "storyboard"}));
        a.run("view.calendar", json!({}));
        assert!(a.session.search.is_some() && a.session.module == Module::Mail);
    }
    (0..3).for_each(|_| drop(window_pass(&ctx, &out, id, vec![])));
    crate::lock(&asked).clear();
    let focused = |events: Vec<Event>| {
        window_pass(&ctx, &out, id, events);
        ctx.memory(|m| m.focused())
    };
    let first = focused(vec![key(Key::F6, Default::default())]);
    let second = focused(vec![key(Key::F6, Default::default())]);
    assert!(first.is_some() && second.is_some() && first != second, "{first:?} {second:?}");
    assert!(crate::lock(&asked).iter().any(|(v, _)| *v == egui::ViewportId::ROOT), "a key there may change the main window");
    let w = window_pass(&ctx, &out, id, vec![key(Key::Num1, egui::Modifiers::COMMAND)]);
    assert!(sent(&w, egui::ViewportId::ROOT).contains(&egui::ViewportCommand::Minimized(false)), "back from the taskbar");
    assert_eq!(MailApp::lock(&app).ui.modules_shown, [Module::Calendar]);
    MailApp::lock(&app).session.accounts.clear();
    main_pass(&ctx, &app);
    assert!(MailApp::lock(&app).ui.modules_shown.is_empty());
}

/// The calendar's window has a dialog of its own, looked at against the list on its own: the main
/// window's, about mail, is still looked at after it (found in review).
#[test]
fn a_dialog_there_doesnt_stand_in_for_the_main_windows() {
    let (app, _, _, _) = calendar_window("module-window-listed");
    let mut a = MailApp::lock(&app);
    a.ui.dialog_listed = None;
    a.on_module(Module::Calendar, |a| {
        a.ui.dialog = Some(choose_box());
        a.dialog_keeps_to_listed();
    });
    assert_eq!(a.ui.dialog_listed, None, "the main window's is still to be looked at");
}
