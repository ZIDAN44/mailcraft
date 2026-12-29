//! AI agents in the open window (issue #255): while the user lets them in (File › Options › AI
//! agents), MailCraft serves the Craft apps' control channel on loopback (`craft-control`), behind
//! a token made afresh each time in an owner-only file, and publishes where in its data folder
//! (`agent-connection.json`: the port, its process id and the token file, no secret), where
//! `mailcraft-cli mcp` finds it before each tool call. Turned off, or as MailCraft closes, it stops
//! listening and the file goes.
//!
//! Each request is handed to the window ([`MailApp::agent_request`]): mail is read on a thread of
//! its own, the rest of what reads answers at once; a command waits for the user's Allow or Deny,
//! its reply sent once they answered; a picture of the window is taken over the next frames.
//! MailCraft's own switch decides, not the ArtCraft Launcher's list of Craft apps (MailCraft isn't
//! one of them).

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use craft_control::agents::{
    CONNECTION_FILE, Connection, PROBE_TIMEOUT, TOKEN_FILE, probe, read_connection, remove_connection, remove_stale_connection, write_connection,
};
use craft_control::server::{Protocol, Summary, Waits};
use craft_control::{ControlRequest, Effect};
use mailcraft_engine::agents::record;
use mailcraft_ui_egui::{AgentAnswer, AgentBegins, MailApp};
use serde_json::{Value, json};

use super::state_writer::StateWriter;
use serving::{Client, Serving};

mod serving;
#[cfg(test)]
mod told;

/// Longest request line taken (a command's params).
const MAX_LINE: usize = 4 << 20;
/// The most pictures of the window waiting at once.
const SHOTS_MAX: usize = 4;
/// How long a command waits for the user's answer: then it's refused, nothing run.
const ASK_WAIT: Duration = Duration::from_secs(600);
/// How long the channel waits for a command's answer, or for mail being read, before it says
/// it's still running: the agent's side asks after it from then on, and the channel, reading the
/// connection again, sees it end or take it back. (Waited for with the connection unread, the user
/// was asked for ten minutes for an agent that had gone.)
const COMMAND_HELD: Duration = Duration::from_secs(1);
/// As much for what the window answers at its next frame. Less than the agent's side reads for at the most
/// ([`craft_control::client::READ_TIMEOUT`]): it means to read a command's for an hour, but on
/// Windows the limit it set as it connected stays, and past it an agent is told that MailCraft
/// stopped answering.
const READ_HELD: Duration = Duration::from_secs(240);

/// What tells of the last answers given out as MailCraft closed ([`last_answers_out`]).
static LAST_OUT: Mutex<Option<Receiver<()>>> = Mutex::new(None);

/// Wait for the agents still connected as MailCraft closed to have their last answers: called
/// once the window is gone, before the program ends. A second at the most, and nothing when no
/// one waited for one.
pub(crate) fn last_answers_out() {
    let out = LAST_OUT.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(out) = out {
        let _ = out.recv_timeout(serving::LAST_ANSWERS);
    }
}

/// The data folder the token file goes in, for `craft-control`'s [`craft_control::auth::App`].
static DATA: OnceLock<PathBuf> = OnceLock::new();

fn app() -> craft_control::auth::App {
    craft_control::auth::App {
        name: "MailCraft",
        data_dir: || DATA.get().cloned(),
        env: |name| std::env::var_os(format!("MAILCRAFT_{name}")),
        utc: utc_text,
        default_port: 0,
    }
}

/// A time in seconds since the Unix epoch as UTC (`2026-11-23T09:30:00Z`), as the channel's
/// messages give times.
fn utc_text(secs: u64) -> String {
    let secs = i64::try_from(secs).unwrap_or(i64::MAX);
    let (y, m, d) = mailcraft_engine::model::dates::civil_from_days(secs.div_euclid(86_400));
    let t = secs.rem_euclid(86_400);
    format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z", t / 3600, t % 3600 / 60, t % 60)
}

/// What MailCraft's requests mean to the channel.
struct Mail;

impl Protocol for Mail {
    fn summary(&self, method: &str, params: &Value) -> Summary {
        let command = params.get("command").and_then(Value::as_str).unwrap_or_default();
        let what = if method == "engine.execute" { format!("`{method}` ({command})") } else { format!("`{method}`") };
        let effect = if method == "engine.execute" { Effect::Changes } else { Effect::ReadsOnly };
        Summary { what, effect, command: None, steps: None, long: matches!(method, "engine.execute" | "agents.read") }
    }
    fn document(&self) -> &'static str {
        "mailbox"
    }
    fn change_event(&self) -> &'static str {
        "mailbox.changed"
    }
    fn revision_method(&self) -> &'static str {
        "mailbox.revision"
    }
    fn docs(&self) -> &'static str {
        "docs/mcp.md"
    }
    fn capabilities(&self) -> Value {
        json!({"methods": ["agents.read", "engine.commands", "engine.execute", "ui.inspect", "ui.screenshot"]})
    }
}

/// The channel while it listens.
struct Listening {
    serving: Serving,
    /// The agents connected now.
    clients: Vec<Client>,
    token_file: PathBuf,
    token: String,
}

/// A request waiting for the user, a server, or mail being read.
struct Waiting {
    /// The window's ticket for it.
    ticket: u64,
    request: ControlRequest,
    since: Instant,
    /// The connection it came on ([`Client::id`]).
    client: u64,
}

/// The control channel, and the requests waiting for the user or for a picture.
pub(crate) struct Channel {
    dir: Option<PathBuf>,
    listening: Option<Listening>,
    asking: Vec<Waiting>,
    /// Pictures of the window asked for and not taken yet.
    shots: Arc<AtomicUsize>,
    /// It couldn't listen: not tried again until the setting changes.
    failed: bool,
    /// Writes what agents did (issue #553), on a thread of its own as the settings are.
    record: Option<StateWriter>,
}

impl Channel {
    /// The channel for the data folder `dir` (none: never listens); the files a MailCraft that
    /// didn't close cleanly left there go: its connection file, and its token with no connection
    /// beside it (a live one, another window's, keeps its own).
    pub(crate) fn new(dir: Option<PathBuf>) -> Channel {
        if let Some(d) = &dir {
            let _ = DATA.set(d.clone());
            remove_stale_connection(d);
            if !d.join(CONNECTION_FILE).exists() {
                let token_file = d.join(TOKEN_FILE);
                let small = std::fs::metadata(&token_file).is_ok_and(|m| m.len() <= 4096);
                if let Some(token) = small.then(|| std::fs::read_to_string(&token_file).ok()).flatten() {
                    craft_control::auth::remove_token_file(&token_file, &token);
                }
            }
        }
        Channel { dir, listening: None, asking: Vec::new(), shots: Arc::default(), failed: false, record: None }
    }

    /// What agents did the last times MailCraft was open is given to the window as it starts, and
    /// what they do now written after it. A record that can't be read is left as it is, and
    /// nothing written over it.
    pub(crate) fn keeps_record(mut self, app: &mut MailApp) -> Channel {
        let Some(store) = &app.session.store else { return self };
        match store.load_doc_at_most::<record::Record>(record::DOC, record::DOC_MAX) {
            Ok(kept) => {
                self.record = Some(StateWriter::new(store.root().join(record::DOC)));
                app.agents_record_kept(kept);
            }
            Err(e) => log::warn!("AI agents: what they did before couldn't be read, and what they do now isn't kept: {e}"),
        }
        self
    }

    fn keep_record(&mut self, app: &mut MailApp) {
        if let Some(w) = &mut self.record
            && let Some(Ok(record)) = app.agents_record_changed().map(serde_json::to_value)
        {
            w.keep(record);
        }
    }

    /// MailCraft closes: nothing listens any more, and what agents did last is written.
    pub(crate) fn close(&mut self, app: &mut MailApp) {
        let out = self.stop(app, "MailCraft closed");
        *LAST_OUT.lock().unwrap_or_else(PoisonError::into_inner) = out;
        self.keep_record(app);
        if let Some(w) = &mut self.record {
            w.close();
        }
    }

    /// Each frame: listening as the setting says, requests handed to the window, answers sent.
    pub(crate) fn follow(&mut self, app: &mut MailApp, ctx: &egui::Context) {
        self.answer(app, ctx);
        self.keep_record(app);
    }

    fn answer(&mut self, app: &mut MailApp, ctx: &egui::Context) {
        let wanted = app.session.prefs.agents;
        match (&self.listening, wanted) {
            (None, true) if !self.failed => self.start(ctx),
            (Some(_), false) => drop(self.stop(app, mailcraft_ui_egui::AGENTS_OFF)),
            (None, false) => self.failed = false,
            _ => {}
        }
        self.answer_decided(app);
        self.withdraw_stale(app, Instant::now());
        for (client, req) in self.asked(app) {
            // One the agent cancelled on its way here isn't run (the channel answered it).
            if req.ticket.is_cancelled() {
                continue;
            }
            req.started.store(true, Ordering::Release);
            if req.method == "ui.screenshot" {
                if self.shots.load(Ordering::Acquire) >= SHOTS_MAX {
                    reply(&req, Err("too many pictures of the window are waiting".into()));
                } else if let Err(e) = app.agent_may_picture(&req.params) {
                    reply(&req, Err(e));
                } else {
                    // Taken once the next frame is drawn: sent from there.
                    self.shots.fetch_add(1, Ordering::AcqRel);
                    let shots = Arc::clone(&self.shots);
                    ctx.request_screenshot(move |image| {
                        shots.fetch_sub(1, Ordering::AcqRel);
                        reply(&req, png(&image).map(|(data, w, h)| json!({"png": base64(&data), "width": w, "height": h})));
                    });
                    ctx.request_repaint();
                }
                continue;
            }
            // Once its command runs, a cancel says so rather than that nothing did.
            let ticket = Arc::clone(&req.ticket);
            match app.agent_request_until(&req.method, &req.params, AgentBegins::new(move || ticket.take())) {
                AgentAnswer::Now(r) => reply(&req, r),
                // Asked about (the window brings itself forward and says so, `agents_asking_window`),
                // a server's answer awaited, or mail being read: answered once there's one.
                AgentAnswer::Asking(ticket) => self.asking.push(Waiting { ticket, request: req, since: Instant::now(), client }),
            }
        }
        app.agents_reads_begin(ctx);
        if !self.asking.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        keep_painting(&self.shots, ctx);
    }

    /// What the agents connected ask now, each with its connection. What one that's gone still
    /// waited for is taken back: no one is there to be told of it, and a question left on the
    /// screen ran its command when it was allowed later. (What it asked just before is, too.)
    fn asked(&mut self, app: &mut MailApp) -> Vec<(u64, ControlRequest)> {
        let Some(l) = &mut self.listening else { return Vec::new() };
        l.clients.extend(l.serving.clients.try_iter());
        let mut asked = Vec::new();
        l.clients.retain(|c| {
            let before = asked.len();
            loop {
                match c.requests.try_recv() {
                    Ok(req) => asked.push((c.id, req)),
                    Err(TryRecvError::Empty) => return true,
                    Err(TryRecvError::Disconnected) => {
                        asked.truncate(before);
                        self.asking.retain(|w| {
                            if w.client == c.id {
                                app.agent_withdraw(w.ticket);
                            }
                            w.client != c.id
                        });
                        return false;
                    }
                }
            }
        });
        asked
    }

    fn answer_decided(&mut self, app: &mut MailApp) {
        for (ticket, answer) in app.agent_decisions() {
            if let Some(i) = self.asking.iter().position(|w| w.ticket == ticket) {
                reply(&self.asking.remove(i).request, answer);
            }
        }
    }

    /// The commands asked about that may no longer run are taken back from the window: those
    /// the agent cancelled (`control.cancel`), and those unanswered for [`ASK_WAIT`]. One the
    /// user allowed ran, and is told what its server answers, however long after that is.
    fn withdraw_stale(&mut self, app: &mut MailApp, now: Instant) {
        let mut kept = Vec::with_capacity(self.asking.len());
        for w in self.asking.drain(..) {
            if w.request.ticket.is_cancelled() {
                app.agent_withdraw(w.ticket);
            } else if now.duration_since(w.since) >= ASK_WAIT && !app.agent_ran(w.ticket) {
                app.agent_withdraw(w.ticket);
                reply(&w.request, Err("the user didn't answer within ten minutes: nothing ran".into()));
            } else {
                kept.push(w);
            }
        }
        self.asking = kept;
    }

    fn start(&mut self, ctx: &egui::Context) {
        let Some(dir) = self.dir.clone() else {
            self.failed = true;
            return;
        };
        match listen(&dir, ctx) {
            Ok(l) => {
                log::info!("AI agents: listening on 127.0.0.1:{}", l.serving.port());
                self.listening = Some(l);
            }
            Err(e) => {
                log::warn!("AI agents: can't listen ({e})");
                self.failed = true;
            }
        }
    }

    /// Stop listening: the connection file and the token go, and everything still waiting is
    /// refused, saying `why`, or told that it ran when it did. An agent asks after its answer a few
    /// times a second, so the connections end once it had it, or a moment later, on a thread of
    /// their own: what's returned tells when.
    fn stop(&mut self, app: &mut MailApp, why: &str) -> Option<Receiver<()>> {
        // What was asked and not looked at yet, too.
        let unseen = self.asked(app);
        let waits: Vec<u64> = unseen.iter().map(|(client, _)| *client).chain(self.asking.iter().map(|w| w.client)).collect();
        for (_, req) in &unseen {
            reply(req, Err(why.into()));
        }
        // A reading under way ends, and lets go of the mail it reads: what a data file is
        // compacted by as MailCraft closes waits for that.
        app.agents_refuse_all(why);
        self.answer_decided(app);
        for w in self.asking.drain(..) {
            reply(&w.request, Err(why.into()));
        }
        let l = self.listening.take()?;
        if let Some(dir) = &self.dir {
            remove_connection(dir, std::process::id());
        }
        craft_control::auth::remove_token_file(&l.token_file, &l.token);
        Some(l.serving.stop(waits))
    }
}

/// Listen on a free loopback port with a new token, the token in an owner-only file and the
/// connection file published in `dir`.
fn listen(dir: &Path, ctx: &egui::Context) -> Result<Listening, String> {
    // Another MailCraft on this data folder that lets agents in already keeps them: its token
    // and connection file aren't written over (a second window, where the single-instance check
    // can't keep one out, may be running without the mail).
    if let Ok(Some(c)) = read_connection(dir)
        && c.pid != std::process::id()
        && probe(c.port, PROBE_TIMEOUT)
    {
        return Err(format!("another MailCraft (process {}) lets AI agents in on this data folder", c.pid));
    }
    let token = craft_control::server::new_token().ok_or("no token: the system's random source didn't answer")?;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(|e| e.to_string())?;
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let token_file = dir.join(TOKEN_FILE);
    app().write_token_file(&token_file, &token).map_err(|e| e.to_string())?;
    let ctx = ctx.clone();
    let waits = Waits { short: READ_HELD, long: COMMAND_HELD, ..Waits::default() };
    let serving = Serving::start(listener, token.clone(), waits, move || mailcraft_ui_egui::wake(&ctx)).map_err(|e| e.to_string())?;
    let version = format!("MailCraft {}", env!("CARGO_PKG_VERSION"));
    if let Err(e) = write_connection(dir, &Connection::new(port, token_file.clone(), version)) {
        drop(serving.stop(Vec::new()));
        craft_control::auth::remove_token_file(&token_file, &token);
        return Err(e.to_string());
    }
    Ok(Listening { serving, clients: Vec::new(), token_file, token })
}

fn reply(req: &ControlRequest, r: Result<Value, String>) {
    let v = match r {
        Ok(result) => json!({"ok": true, "result": result}),
        Err(error) => json!({"ok": false, "error": error}),
    };
    let _ = req.reply.send(v);
}

/// A picture of the window as PNG, and its size.
fn png(image: &egui::ColorImage) -> Result<(Vec<u8>, usize, usize), String> {
    let [w, h] = image.size;
    let rgba: Vec<u8> = image.pixels.iter().flat_map(|p| p.to_srgba_unmultiplied()).collect();
    let buffer = image::RgbaImage::from_raw(u32::try_from(w).map_err(|e| e.to_string())?, u32::try_from(h).map_err(|e| e.to_string())?, rgba)
        .ok_or("the picture's size doesn't match its pixels")?;
    let mut out = std::io::Cursor::new(Vec::new());
    buffer.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok((out.into_inner(), w, h))
}

/// Standard base64 with padding (RFC 4648), as MCP's image content carries a picture.
fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk.first().copied().unwrap_or(0), chunk.get(1).copied().unwrap_or(0), chunk.get(2).copied().unwrap_or(0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18u32, 12, 6, 0].into_iter().enumerate() {
            let c = T.get(((n >> shift) & 63) as usize).copied().unwrap_or(b'=');
            out.push(if i <= chunk.len() { char::from(c) } else { '=' });
        }
    }
    out
}

/// Frames go on while a picture of the window is on its way: egui-wgpu reads it back only at a
/// later frame, and an idle window drew none until its next idle frame, twenty seconds on (as
/// DeckCraft found, b760926b).
fn keep_painting(shots: &AtomicUsize, ctx: &egui::Context) {
    if shots.load(Ordering::Acquire) > 0 {
        ctx.request_repaint_after(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_rfc_4648_says() {
        for (data, want) in [
            (&b""[..], ""),
            (b"f", "Zg=="),
            (b"fo", "Zm8="),
            (b"foo", "Zm9v"),
            (b"foob", "Zm9vYg=="),
            (b"fooba", "Zm9vYmE="),
            (b"foobar", "Zm9vYmFy"),
        ] {
            assert_eq!(base64(data), want);
        }
    }

    /// What agents did is there at the next start (issue #553); a record that can't be read (here
    /// too large) is left as it is.
    #[test]
    fn what_agents_did_outlives_the_window() {
        use mailcraft_ui_egui::{NullBackend, NullServices};
        let dir = std::env::temp_dir().join(format!("mailcraft-agents-record-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let start = || {
            let store = mailcraft_engine::store::Store::open(&dir).unwrap();
            let clock = mailcraft_engine::model::dates::Clock { now: 1_800_000_000, ..Default::default() };
            let session = mailcraft_engine::Session::open(Some(store), clock);
            let mut app = MailApp::new(session, Box::new(NullBackend), Box::new(NullServices(1_800_000_000)));
            app.session.prefs.agents = true;
            let channel = Channel::new(None).keeps_record(&mut app);
            (app, channel)
        };
        let (mut app, mut c) = start();
        let _ = app.agent_request("ui.inspect", &Value::Null);
        c.close(&mut app);
        drop((app, c));
        let (mut app, mut c) = start();
        assert_eq!(app.agents_log().map(|l| l.what.as_str()).collect::<Vec<_>>(), ["inspect"]);
        c.close(&mut app);
        drop((app, c));
        let path = dir.join(record::DOC);
        std::fs::File::create(&path).unwrap().set_len(record::DOC_MAX + 1).unwrap();
        let (mut app, mut c) = start();
        let _ = app.agent_request("ui.inspect", &Value::Null);
        c.close(&mut app);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), record::DOC_MAX + 1);
        drop((app, c));
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Turned off, nothing of the channel stays in the data folder: no connection file, no token,
    /// and no process file beside the token. Nor does what a MailCraft that crashed left.
    #[test]
    fn the_channel_leaves_no_files_behind() {
        let dir = std::env::temp_dir().join(format!("mailcraft-agents-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let left = |dir: &Path| {
            let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            names.sort();
            names
        };
        let ctx = egui::Context::default();
        let mut c = Channel::new(Some(dir.clone()));
        c.start(&ctx);
        assert!(c.listening.is_some() && !c.failed);
        assert_eq!(left(&dir), ["agent-connection.json", "agent-control.pid", "agent-control.token"]);
        let clock = mailcraft_engine::model::dates::Clock { now: 1_800_000_000, ..Default::default() };
        let none = Box::new(mailcraft_ui_egui::NullBackend);
        let mut app = MailApp::new(mailcraft_engine::Session::open(None, clock), none, Box::new(mailcraft_ui_egui::NullServices(1_800_000_000)));
        c.close(&mut app);
        assert_eq!(left(&dir), Vec::<String>::new());
        // Crashed while listening: the connection file names a port no one listens on any more.
        c.start(&ctx);
        if let Some(l) = c.listening.take() {
            let port = l.serving.port();
            drop(l.serving.stop(Vec::new()));
            // On Linux a program another test starts holds a copy of the closed listener until it
            // runs, and the port answers meanwhile.
            let end = Instant::now() + Duration::from_secs(10);
            while probe(port, PROBE_TIMEOUT) {
                assert!(Instant::now() < end, "the port still answers");
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        assert_eq!(left(&dir).len(), 3);
        let _ = Channel::new(Some(dir.clone()));
        assert_eq!(left(&dir), Vec::<String>::new());

        // Another MailCraft on the folder lets agents in already (it listens): its files stay as
        // they are, and this one doesn't listen.
        let theirs = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = theirs.local_addr().unwrap().port();
        let mine = Connection::new(port, dir.join(TOKEN_FILE), "MailCraft");
        write_connection(&dir, &Connection { pid: mine.pid.wrapping_add(1), ..mine }).unwrap();
        std::fs::write(dir.join(TOKEN_FILE), "theirs").unwrap();
        let mut second = Channel::new(Some(dir.clone()));
        second.start(&ctx);
        assert!(second.listening.is_none() && second.failed);
        assert_eq!(std::fs::read_to_string(dir.join(TOKEN_FILE)).unwrap(), "theirs");
        assert_eq!(read_connection(&dir).unwrap().map(|c| c.port), Some(port));
        drop(theirs);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A question answered after five minutes is one the agent still waits on: it's told the
    /// command is running before its side stops reading.
    #[test]
    fn a_reply_is_held_for_less_than_the_agents_side_reads() {
        for held in [COMMAND_HELD, READ_HELD] {
            assert!(held + Duration::from_secs(30) < craft_control::client::READ_TIMEOUT, "{held:?}");
        }
    }

    /// An agent that's gone while the user is asked about its command (closed, or its program
    /// ended): the question goes with it, and that of another agent stays. Found in the review of
    /// #255: it stayed for ten minutes, and allowed, its command ran for no one.
    #[test]
    fn a_question_goes_with_the_agent_that_asked() {
        use mailcraft_ui_egui::{NullBackend, NullServices};
        let dir = std::env::temp_dir().join(format!("mailcraft-agents-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let clock = mailcraft_engine::model::dates::Clock { now: 1_800_000_000, ..Default::default() };
        let mut app = MailApp::new(mailcraft_engine::Session::open(None, clock), Box::new(NullBackend), Box::new(NullServices(1_800_000_000)));
        (app.session.prefs.agents, app.session.prefs.agents_run) = (true, true);
        let ctx = egui::Context::default();
        let mut c = Channel::new(Some(dir.clone()));
        c.follow(&mut app, &ctx);
        let (port, token) = c.listening.as_ref().map(|l| (l.serving.port(), l.token.clone())).unwrap();
        // Each asks, and is told at once that it's still running. (A socket never cloned: on
        // Windows a program another test starts would have the copy, and keep it open.)
        let say = |agent: &mut std::net::TcpStream, method: &str, params: Value, token: &str| {
            use std::io::{BufRead, Write};
            let line = json!({"id": 1, "method": method, "params": params, "token": token});
            agent.write_all(format!("{line}\n").as_bytes()).unwrap();
            let mut said = String::new();
            std::io::BufReader::new(agent).read_line(&mut said).unwrap();
            serde_json::from_str::<Value>(&said).unwrap()
        };
        let asks = |name: &'static str| {
            let (mut agent, token) = (std::net::TcpStream::connect(("127.0.0.1", port)).unwrap(), token.clone());
            std::thread::spawn(move || {
                let params = json!({"command": "task.create", "params": {"title": name}, "agent": name});
                let said = say(&mut agent, "engine.execute", params, &token);
                (agent, said)
            })
        };
        let mut until = |c: &mut Channel, what: &str, done: &dyn Fn(&Channel) -> bool| {
            let end = Instant::now() + Duration::from_secs(30);
            while !done(c) {
                assert!(Instant::now() < end, "{what}");
                c.follow(&mut app, &ctx);
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(app.agents_waiting(), !c.asking.is_empty(), "{what}: the window asks what's waited for");
        };
        let (one, other) = (asks("one"), asks("other"));
        until(&mut c, "both ask", &|c| c.asking.len() == 2 && one.is_finished() && other.is_finished());
        let ((one, said), (mut other, _)) = (one.join().unwrap(), other.join().unwrap());
        assert_eq!(said["running"], true, "{said}");
        drop(one);
        until(&mut c, "its question goes", &|c| c.asking.len() == 1);
        assert_eq!(c.asking[0].request.params["agent"], "other");
        // One that takes its question back, as before.
        let cancelled = std::thread::spawn(move || (say(&mut other, "control.cancel", json!({}), &token), other).0);
        until(&mut c, "taken back", &|c| c.asking.is_empty() && cancelled.is_finished());
        assert_eq!(cancelled.join().unwrap()["ok"], true);
        assert!(app.session.tasks("").is_empty(), "nothing ran");
        c.close(&mut app);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A picture waiting has the window drawn again soon; none waiting, nothing more is asked.
    #[test]
    fn a_picture_on_its_way_keeps_the_window_drawing() {
        let ctx = egui::Context::default();
        let asked: Arc<std::sync::Mutex<Vec<Duration>>> = Arc::default();
        let noted = asked.clone();
        ctx.set_repaint_observer(move |r| noted.lock().unwrap().push(r.delay));
        let shots = AtomicUsize::new(0);
        keep_painting(&shots, &ctx);
        assert!(asked.lock().unwrap().is_empty(), "nothing waiting");
        shots.store(1, Ordering::Release);
        keep_painting(&shots, &ctx);
        assert_eq!(*asked.lock().unwrap(), [Duration::from_millis(30)], "a picture on its way");
    }
}
