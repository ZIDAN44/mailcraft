//! Tests: what an agent on the control channel is told, whatever becomes of its command: asked
//! about, run, taken back, or cut short as agents are turned off or MailCraft closes.

use craft_control::client::{CallError, Connection as Agent, Request, Waits as Patience};
use mailcraft_ui_egui::{AGENTS_OFF, NullBackend, NullServices};

use super::*;

const PATIENCE: Duration = Duration::from_secs(30);

/// MailCraft's window with agents let in, and its data folder.
struct Window {
    app: MailApp,
    channel: Channel,
    ctx: egui::Context,
    dir: PathBuf,
}

impl Window {
    fn new(name: &str) -> Window {
        let dir = std::env::temp_dir().join(format!("mailcraft-agents-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clock = mailcraft_engine::model::dates::Clock { now: 1_800_000_000, ..Default::default() };
        let mut app = MailApp::new(mailcraft_engine::Session::open(None, clock), Box::new(NullBackend), Box::new(NullServices(1_800_000_000)));
        (app.session.prefs.agents, app.session.prefs.agents_run) = (true, true);
        let mut w = Window { app, channel: Channel::new(Some(dir.clone())), ctx: egui::Context::default(), dir };
        w.channel.follow(&mut w.app, &w.ctx);
        w
    }

    /// An agent runs `command`, on a thread of its own: what it's told, and its connection.
    fn runs(&self, command: &str, params: Value) -> std::thread::JoinHandle<(Result<Value, CallError>, Agent)> {
        let l = self.channel.listening.as_ref().unwrap();
        let mut agent = Agent::new(super::app(), &format!("127.0.0.1:{}", l.serving.port()), Some(&l.token));
        let poll = Duration::from_millis(100);
        agent.set_waits(Patience { pending: PATIENCE, settle: poll, poll });
        let request = Request { once: true, ..Request::new("engine.execute", json!({"command": command, "params": params, "agent": "one"})) };
        std::thread::spawn(move || (agent.call(request), agent))
    }

    fn until(&mut self, what: &str, done: impl Fn(&Window) -> bool) {
        let end = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(Instant::now() < end, "{what}");
            self.channel.follow(&mut self.app, &self.ctx);
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The command waiting, once there's one, and its agent told that it's still running.
    fn asked(&mut self) -> u64 {
        self.until("asked", |w| !w.channel.asking.is_empty());
        std::thread::sleep(HELD + Duration::from_millis(300));
        self.channel.asking[0].ticket
    }

    /// A command that ran, its server's answer awaited.
    fn awaits_a_server(&mut self) -> std::thread::JoinHandle<(Result<Value, CallError>, Agent)> {
        let account = self.app.session.run("account.add", &json!({"email": "ann@mc31.test", "password": "pw"})).unwrap()["account"].clone();
        let agent = self.runs("rules.server", json!({"account": account}));
        let ticket = self.asked();
        self.app.agent_decide(ticket, true, false);
        self.channel.follow(&mut self.app, &self.ctx);
        assert!(self.app.agents_settling() && self.channel.asking.len() == 1, "it ran, its answer to come");
        agent
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.channel.close(&mut self.app);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// Found in the review of #255: turned off, or MailCraft closing, while an agent's command waited
/// for the user, the connections ended before the agent had asked after its answer: it was told
/// that the command may have run. And the window isn't held for it to hear.
#[test]
fn an_agent_waiting_as_the_channel_stops_is_told_that_nothing_ran() {
    let mut w = Window::new("stops");
    let agent = w.runs("task.create", json!({"title": "one"}));
    w.asked();
    w.app.session.prefs.agents = false;
    let began = Instant::now();
    w.channel.follow(&mut w.app, &w.ctx);
    let held = began.elapsed();
    assert!(w.channel.listening.is_none());
    assert_eq!(agent.join().unwrap().0, Err(CallError::Refused(AGENTS_OFF.into())));
    assert!(held < Duration::from_millis(90), "the window held {held:?}: less than the agent takes to ask");

    w.app.session.prefs.agents = true;
    w.channel.follow(&mut w.app, &w.ctx);
    let agent = w.runs("task.create", json!({"title": "two"}));
    w.asked();
    w.channel.close(&mut w.app);
    // As the program ends.
    last_answers_out();
    let ended = Instant::now();
    assert_eq!(agent.join().unwrap().0, Err(CallError::Refused("MailCraft closed".into())));
    assert!(ended.elapsed() < Duration::from_secs(1), "told before the program ended");
    assert!(w.app.session.tasks("").is_empty());
}

/// A command that ran, its server's answer awaited as agents are turned off: told that it ran,
/// not as if it hadn't. The window said so, and the channel had answered before it.
#[test]
fn an_agent_whose_command_ran_is_told_so_as_the_channel_stops() {
    let mut w = Window::new("ran");
    let agent = w.awaits_a_server();
    w.app.session.prefs.agents = false;
    w.channel.follow(&mut w.app, &w.ctx);
    let told = agent.join().unwrap().0.unwrap_err();
    assert!(told.message().starts_with("it was run"), "{told}");
}

/// Allowed after nine minutes and more, a command runs, and its server's answer comes past the ten
/// a question is up for: it was told then that the user hadn't answered, and that nothing ran.
#[test]
fn a_command_that_ran_isnt_said_to_be_unanswered() {
    let mut w = Window::new("late");
    let agent = w.awaits_a_server();
    w.channel.withdraw_stale(&mut w.app, Instant::now() + ASK_WAIT);
    assert!(w.app.agents_settling() && w.channel.asking.len() == 1, "its answer is still to come");
    // As the server doesn't answer within a minute.
    w.app.agents_refuse_all("the end");
    w.channel.follow(&mut w.app, &w.ctx);
    let told = agent.join().unwrap().0.unwrap_err();
    assert!(told.message().starts_with("it was run"), "{told}");
    // One the user didn't answer is told so.
    let agent = w.runs("task.create", json!({"title": "one"}));
    w.asked();
    w.channel.withdraw_stale(&mut w.app, Instant::now() + ASK_WAIT);
    assert!(!w.app.agents_waiting() && agent.join().unwrap().0.unwrap_err().message().contains("nothing ran"));
}

/// Whatever is asked of a window that doesn't get to it can be taken back within a second or so:
/// a picture of the window, what's on it and its commands were held for up to four minutes.
#[test]
fn whatever_is_asked_can_be_taken_back() {
    let w = Window::new("held");
    let l = w.channel.listening.as_ref().unwrap();
    for method in ["ui.screenshot", "ui.inspect", "engine.commands", "agents.read"] {
        let mut agent = Agent::new(super::app(), &format!("127.0.0.1:{}", l.serving.port()), Some(&l.token));
        agent.set_waits(Patience { pending: Duration::ZERO, ..Patience::default() });
        let began = Instant::now();
        assert!(matches!(agent.call(Request::new(method, json!({}))), Err(CallError::StillRunning(_))), "{method}");
        assert!(agent.cancel(json!({})).is_ok() && began.elapsed() < Duration::from_secs(20), "{method}");
    }
}

/// Taken back while the user is asked, a command won't run, and that's what the agent is told;
/// taken back once it ran, that it can't be. It was told each time that nothing was applied.
#[test]
fn a_command_taken_back_after_it_ran_isnt_said_not_to_have_run() {
    let mut w = Window::new("taken");
    let cancels = |w: &mut Window, command: &str, params: Value, run: bool| {
        let l = w.channel.listening.as_ref().unwrap();
        let mut agent = Agent::new(super::app(), &format!("127.0.0.1:{}", l.serving.port()), Some(&l.token));
        agent.set_waits(Patience { pending: Duration::ZERO, ..Patience::default() });
        let request = Request { once: true, ..Request::new("engine.execute", json!({"command": command, "params": params})) };
        let asks = std::thread::spawn(move || {
            assert!(matches!(agent.call(request), Err(CallError::StillRunning(_))));
            agent
        });
        let ticket = w.asked();
        if run {
            w.app.agent_decide(ticket, true, false);
            w.channel.follow(&mut w.app, &w.ctx);
        }
        w.until("told it runs", |_| asks.is_finished());
        let mut agent = asks.join().unwrap();
        (agent.cancel(json!({})), agent, ticket)
    };
    // Cancelled, then allowed in the same frame: it doesn't run.
    let (said, _agent, ticket) = cancels(&mut w, "task.create", json!({"title": "one"}), false);
    assert!(said.unwrap()["note"].as_str().unwrap().contains("will not run"));
    w.app.agent_decide(ticket, true, false);
    assert!(w.app.session.tasks("").is_empty());
    w.until("its question goes", |w| w.channel.asking.is_empty());

    let account = w.app.session.run("account.add", &json!({"email": "ann@mc31.test", "password": "pw"})).unwrap()["account"].clone();
    let (said, agent, _) = cancels(&mut w, "rules.server", json!({"account": account}), true);
    assert!(said.unwrap_err().message().contains("cannot be cancelled"));
    w.channel.follow(&mut w.app, &w.ctx);
    assert!(agent.has_outstanding() && w.app.agents_settling() && w.channel.asking.len() == 1, "its answer still comes");
}

/// Whatever knocks on the port without the token is nothing to the window: each was one more
/// connection to look through, and had it draw as it ended.
#[test]
fn a_connection_that_shows_no_token_never_reaches_the_window() {
    let w = Window::new("knocks");
    let port = w.channel.listening.as_ref().unwrap().serving.port();
    let knock = || std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    // Some that stay, and some that left already.
    let staying: Vec<_> = (0..5).map(|_| knock()).collect();
    (0..5).for_each(|_| drop(knock()));
    // An agent let in after them is heard, and by then they were all taken.
    let agent = w.runs("task.create", json!({"title": "one"}));
    let l = w.channel.listening.as_ref().unwrap();
    let heard: Vec<u64> =
        std::iter::once(l.serving.clients.recv_timeout(PATIENCE).unwrap()).chain(l.serving.clients.try_iter()).map(|c| c.id).collect();
    assert_eq!(heard, [10], "the agent alone");
    drop((staying, agent));
}
