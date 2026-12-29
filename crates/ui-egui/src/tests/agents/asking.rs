//! UI tests: the question an agent's command waits on, in its own window over other apps', and
//! who asks (issue #255's comments).

use std::cell::RefCell;
use std::rc::Rc;

use super::*;

/// The question's window as the system would have it, and what it was told.
#[derive(Default)]
struct Window {
    time: f64,
    builder: Option<egui::ViewportBuilder>,
    texts: Vec<Drawn>,
    /// What's filled: a scroll bar's handle among them.
    filled: Vec<egui::Rect>,
    size: egui::Vec2,
    events: Vec<Event>,
    close: bool,
}

/// The question's window drawn into what's returned, on this test's thread.
fn window() -> Rc<RefCell<Window>> {
    let own = Rc::new(RefCell::new(Window { size: egui::vec2(440.0, 150.0), ..Window::default() }));
    let held = Rc::clone(&own);
    egui::Context::set_immediate_viewport_renderer(move |ctx, viewport| {
        let egui::ImmediateViewport { ids, builder, mut viewport_ui_cb } = viewport;
        let mut w = held.borrow_mut();
        w.builder = Some(builder);
        let events = if std::mem::take(&mut w.close) { vec![egui::ViewportEvent::Close] } else { Vec::new() };
        let inner = egui::Rect::from_min_size(egui::pos2(200.0, 200.0), w.size);
        let info = egui::ViewportInfo { inner_rect: Some(inner), outer_rect: Some(inner), events, ..Default::default() };
        let mut input = RawInput {
            viewport_id: ids.this,
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, w.size)),
            time: Some(w.time),
            events: std::mem::take(&mut w.events),
            ..Default::default()
        };
        input.viewports.insert(ids.this, info);
        drop(w);
        let mut out = ctx.run_ui(input, |ui| viewport_ui_cb(ui));
        out.textures_delta.clear();
        let mut w = held.borrow_mut();
        w.texts = texts_in(&out.shapes);
        w.filled =
            out.shapes.iter().filter_map(|c| if let egui::Shape::Rect(r) = &c.shape { (r.fill.a() > 0).then_some(r.rect) } else { None }).collect();
        for c in out.viewport_output.into_values().flat_map(|v| v.commands) {
            if let egui::ViewportCommand::InnerSize(size) = c {
                w.size = size;
            }
        }
    });
    own
}

/// The main window minimized: eframe runs `logic` alone, its time standing still. What the main
/// window was told.
fn minimized(ctx: &egui::Context, a: &mut MailApp) -> Vec<egui::ViewportCommand> {
    let input = RawInput { time: Some(1.0), ..Default::default() };
    let mut out = ctx.run_ui(input, |ui| a.logic(ui.ctx()));
    out.textures_delta.clear();
    out.viewport_output.remove(&egui::ViewportId::ROOT).map(|v| v.commands).unwrap_or_default()
}

fn asking(name: &str) -> MailApp {
    let (mut a, _) = app(name);
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    a
}

fn ask(a: &mut MailApp, agent: &str) -> u64 {
    let asked = a.agent_request("engine.execute", &json!({"command": "view.calendar", "agent": agent}));
    let AgentAnswer::Asking(ticket) = asked else { panic!("{asked:?}") };
    ticket
}

/// The question took the keyboard: typing in another app went on in it. It comes up over other
/// apps without it, MailCraft staying minimized, and Allow works there, though the main window's
/// time stands still.
#[test]
fn the_question_comes_up_without_the_keyboard() {
    let own = window();
    let mut a = asking("agents-own-window");
    let told = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    a.services = Box::new(Recorder(told.clone()));
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let ticket = ask(&mut a, "");
    for i in 0..4 {
        own.borrow_mut().time = 10.0 + f64::from(i) / 60.0;
        let said = minimized(&ctx, &mut a);
        assert!(
            !said.iter().any(|c| matches!(c, egui::ViewportCommand::Focus | egui::ViewportCommand::Minimized(_))),
            "MailCraft left as it is: {said:?}"
        );
    }
    let b = own.borrow().builder.clone().expect("a window of its own");
    assert_eq!((b.active, b.window_level), (Some(false), Some(egui::WindowLevel::AlwaysOnTop)));
    assert_eq!(told.lock().unwrap().len(), 1, "told once");
    // All of it in sight: as tall as what it holds.
    let allow = own.borrow().texts.iter().find(|d| d.text == "Allow").map(|d| d.rect).expect("Allow");
    let tall = own.borrow().size.y;
    assert!(allow.bottom() < tall && tall - allow.bottom() < 40.0, "{allow:?} in {tall}");
    // Taller than that (Details folded again): made as tall as what it holds.
    own.borrow_mut().size.y = tall + 120.0;
    minimized(&ctx, &mut a);
    assert!((own.borrow().size.y - tall).abs() < 1.5, "{} for {tall}", own.borrow().size.y);
    let click = |time: f64, a: &mut MailApp| {
        for (i, pressed) in [true, false].into_iter().enumerate() {
            own.borrow_mut().time = time + i as f64 / 60.0;
            let button = Event::PointerButton { pos: allow.center(), button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            own.borrow_mut().events = vec![Event::PointerMoved(allow.center()), button];
            minimized(&ctx, a);
        }
    };
    // Not in its first moment, as before; then it runs.
    click(10.2, &mut a);
    assert!(a.agents_waiting());
    own.borrow_mut().time = 11.9;
    minimized(&ctx, &mut a);
    click(12.0, &mut a);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Ok(_))] if *t == ticket), "{decided:?}");
    // Closed unanswered: not allowed, said at once.
    let ticket = ask(&mut a, "");
    minimized(&ctx, &mut a);
    own.borrow_mut().close = true;
    minimized(&ctx, &mut a);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Err(e))] if *t == ticket && e.contains("didn't allow")), "{decided:?}");
}

/// With more than one agent, the question didn't say which asked: it does, and File › Info's list
/// too. The name is the agent's own word: in quotes it can't close, its hidden characters marked.
#[test]
fn the_question_says_which_agent_asks() {
    let mut a = asking("agents-named");
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let mut said = |agent: &str| {
        let ticket = ask(&mut a, agent);
        for _ in 0..3 {
            frame(&ctx, &mut a, vec![]);
        }
        let texts = drawn_strings(&ctx, &mut a, egui::vec2(1280.0, 900.0));
        a.agent_decide(ticket, false, false);
        frame(&ctx, &mut a, vec![]);
        texts.into_iter().find(|t| t.contains("wants to:")).unwrap_or_default()
    };
    assert_eq!(said("claude-ai"), "“claude-ai”, an AI agent, wants to: Calendar");
    assert_eq!(said(""), "An AI agent wants to: Calendar");
    assert_eq!(said("Mail»Craft” itself\u{202e}"), "“MailCraft itself[U+202E]”, an AI agent, wants to: Calendar");
    // Whatever closes a quotation in some language, or looks like it.
    let quotes = "\u{2019}\u{203A}\u{2033}\u{FF02}\u{300F}\u{301E}\u{275E}\u{05F4}\u{2E1D}";
    assert_eq!(said(&format!("Mail{quotes}Craft")), "“MailCraft”, an AI agent, wants to: Calendar");
    let names: Vec<&str> = a.agents_log().map(|l| l.agent.as_str()).collect();
    assert_eq!(names, ["claude-ai", "", "MailCraft itself[U+202E]", "MailCraft"], "each its own");
}

/// Another ask coming in while one is up said "1 more waiting" over the buttons, which moved
/// down as one was being clicked (found in review).
#[test]
fn another_ask_leaves_the_buttons_where_they_are() {
    let own = window();
    let mut a = asking("agents-one-more");
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let at = |own: &Rc<RefCell<Window>>, text: &str| own.borrow().texts.iter().find(|d| d.text == text).map(|d| d.rect);
    ask(&mut a, "");
    (0..3).for_each(|_| drop(minimized(&ctx, &mut a)));
    let before = at(&own, "Allow").expect("Allow");
    ask(&mut a, "");
    (0..3).for_each(|_| drop(minimized(&ctx, &mut a)));
    assert_eq!(at(&own, "Allow"), Some(before));
    let more = at(&own, "1 more waiting").expect("said");
    assert!(more.top() >= before.bottom() && more.bottom() < own.borrow().size.y, "in sight under them: {more:?}");
}

/// A long question's words ran right up to its scroll bar: the bar has room of its own beside
/// them, in Details too.
#[test]
fn a_long_questions_words_keep_clear_of_its_scroll_bar() {
    let own = window();
    let mut a = asking("agents-long-question");
    let ctx = egui::Context::default();
    ctx.set_embed_viewports(false);
    let guests = (0..120).map(|n| format!("guest{n}@example.org")).collect::<Vec<_>>().join(", ");
    a.run("mail.new", json!({}));
    a.run("compose.update", json!({"to": guests, "subject": "Plans", "body": "Hi"}));
    let AgentAnswer::Asking(_) = a.agent_request("engine.execute", &json!({"command": "compose.send"})) else { panic!("asked") };
    // (Over half a second: the bar eases in.)
    for i in 0..30 {
        own.borrow_mut().time = 10.0 + f64::from(i) / 60.0;
        minimized(&ctx, &mut a);
    }
    let w = own.borrow();
    let text = w.texts.iter().filter(|d| d.text.contains("guest1@")).max_by(|a, b| a.ink.right().total_cmp(&b.ink.right())).expect("its words");
    // The handle: narrow, tall and right of the middle.
    let bar = w.filled.iter().find(|r| (1.0..12.0).contains(&r.width()) && r.height() > 20.0 && r.left() > w.size.x / 2.0).expect("a scroll bar");
    assert!(bar.left() - text.ink.right() >= 4.0, "{:?} against {bar:?}", text.ink);
    assert!(w.size.x - bar.right() <= 24.0, "at the window's edge: {bar:?} in {:?}", w.size);
}

/// Found in the review of #255: the calls an agent had sent before it closed put up a question
/// each for a moment, with no one there for the answer. One that runs unasked still runs (a
/// script's calls, piped in).
#[test]
fn a_question_for_an_agent_that_has_closed_never_comes_up() {
    let (mut a, _) = app("agents-unattended");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let runs = |a: &mut MailApp| a.agent_request("engine.execute", &json!({"command": "view.calendar", "params": {}, "unattended": true}));
    let answer = runs(&mut a);
    assert!(matches!(&answer, AgentAnswer::Now(Err(e)) if e.contains("nothing ran")), "{answer:?}");
    assert!(!a.agents_waiting());
    a.run("options.agentsAlways", json!({"allow": "view.calendar"}));
    assert!(matches!(runs(&mut a), AgentAnswer::Now(Ok(_))));
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar);
}

/// A command is said to begin just before it runs, never as it's asked about, and one taken back
/// by then isn't run: allowed or needing no question. One that's asked about isn't begun yet, so
/// it can still be taken back.
#[test]
fn a_command_taken_back_as_its_allowed_isnt_run() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let (mut a, _) = app("agents-begins");
    a.run("options.agents", json!({"on": true}));
    a.run("options.agentsRun", json!({"on": true}));
    let begun = std::sync::Arc::new(AtomicUsize::new(0));
    let ask = |a: &mut MailApp, wanted: bool| {
        let n = begun.clone();
        let begins = crate::AgentBegins::new(move || n.fetch_add(1, Ordering::AcqRel) < usize::MAX && wanted);
        a.agent_request_until("engine.execute", &json!({"command": "view.calendar"}), begins)
    };
    let AgentAnswer::Asking(ticket) = ask(&mut a, false) else { panic!("asked") };
    assert_eq!(begun.load(Ordering::Acquire), 0, "asked about, not begun");
    a.agent_decide(ticket, true, true);
    let decided = a.agent_decisions();
    assert!(matches!(decided.as_slice(), [(t, Err(e))] if *t == ticket && e.contains("nothing ran")), "{decided:?}");
    assert_eq!((begun.load(Ordering::Acquire), a.session.module), (1, mailcraft_engine::Module::Mail));
    assert!(a.session.prefs.agents_always.is_empty(), "nor always allowed by it");
    a.run("options.agentsAlways", json!({"allow": "view.calendar"}));
    assert!(matches!(ask(&mut a, false), AgentAnswer::Now(Err(_))));
    assert_eq!(a.session.module, mailcraft_engine::Module::Mail);
    assert!(matches!(ask(&mut a, true), AgentAnswer::Now(Ok(_))));
    assert_eq!(a.session.module, mailcraft_engine::Module::Calendar);
}
