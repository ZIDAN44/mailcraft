//! `mailcraft-cli mcp` (issue #255): MailCraft's MCP server, newline-delimited JSON-RPC on stdin
//! and stdout (the Craft apps' `craft-mcp-server`), for AI assistants on this computer (Claude
//! Desktop, Claude Code…).
//!
//! Before each tool call it looks for the MailCraft that has the same data folder open and lets
//! agents in (File › Options › AI agents): its control channel's connection file and token in
//! the data folder (`craft-control`'s agents). There it reads the mail, calendar, tasks and
//! people as the window has them, runs a command once the user allowed it in the window, and sees
//! the window. With no such MailCraft, and agents let in by its settings, it reads the data
//! folder itself for that one call, as `mailcraft-cli` does, with the user's settings (the
//! accounts kept from agents among them), and lets go of it after: an assistant stays connected
//! all day, and MailCraft opening meanwhile finds its mail free and takes the next call. It runs
//! nothing there: MailCraft isn't started for an agent, and only the window asks the user about a
//! change. Logs go to stderr; stdout carries the protocol alone.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use craft_control::Effect;
use craft_control::agents::find_window;
use craft_control::client::{CallError, Connection, Request, Waits};
use craft_mcp_server::{Info, Server, Tools, text_result};
use mailcraft_engine::agents::record;
use mailcraft_engine::store::Store;
use mailcraft_engine::{Prefs, Session};
use serde_json::{Value, json};

use ahead::{Ahead, Client};
use client::{AgentName, Hears};

const INFO: Info = Info { name: "mailcraft", title: "MailCraft", version: env!("CARGO_PKG_VERSION"), max_line: 4 << 20 };

/// How long a call waits for its answer from the window: a minute past the ten minutes the window
/// waits for the user, so the window's own answer (refused, unanswered) comes back.
const ANSWER_WAIT: Duration = Duration::from_secs(660);
/// How often the window is asked for the answer meanwhile, and the client looked at.
const ANSWER_POLL: Duration = Duration::from_millis(250);
/// How long one reading goes on here: then it ends with what it has, and says what it left. An
/// agent waits a minute or so for an answer.
const READ_FOR: Duration = Duration::from_secs(20);
/// The largest settings file read.
const SETTINGS_MAX: u64 = 64 << 20;
/// How long the data folder is waited for when it looks open elsewhere, and how often it's tried.
const OPEN_WAIT: Duration = Duration::from_secs(2);
const OPEN_POLL: Duration = Duration::from_millis(100);

/// Said when MailCraft's settings don't let agents in.
const NOT_LET_IN: &str =
    "MailCraft doesn't let AI agents in: the user turns that on in MailCraft, File › Options › AI agents › Let AI agents use MailCraft";

/// Said when the window went away with a call.
const STOPPED: &str = "MailCraft stopped answering during this call (it closed, or AI agents were turned off), after running it or not: look before trying a change again";
/// Said when the client no longer waited for a call: to no one, as a rule.
const TAKEN_BACK: &str = "the call was cancelled: nothing ran, and a question to the user was taken back";
/// The same for a command that had run by then.
const RAN_ALREADY: &str = "the call was cancelled after MailCraft had run the command: look at what it did before trying it again";
/// Said when the window gave no answer for [`ANSWER_WAIT`].
const NO_ANSWER: &str = "MailCraft gave no answer to this call in eleven minutes: it was taken back, and nothing ran";

fn app() -> craft_control::auth::App {
    craft_control::auth::App {
        name: "MailCraft",
        data_dir: || None,
        env: |name| std::env::var_os(format!("MAILCRAFT_{name}")),
        utc: |secs| secs.to_string(),
        default_port: 0,
    }
}

/// MailCraft's settings in `root` (`ui.json`), as JSON; nothing when there are none to read.
pub(crate) fn saved_settings(root: &Path) -> Value {
    let path = root.join("ui.json");
    let read = std::fs::metadata(&path).ok().filter(|m| m.len() < SETTINGS_MAX).and_then(|_| std::fs::read(&path).ok());
    read.and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null)
}

/// MailCraft's settings in `root`, when they let agents in. Which accounts are kept from them
/// must be read: settings that don't say are refused, never taken as none kept.
fn agents_prefs(root: &Path) -> Result<Prefs, String> {
    let saved = saved_settings(root);
    let saved = saved.get("prefs").filter(|p| p.get("agents").and_then(Value::as_bool) == Some(true)).ok_or(NOT_LET_IN)?;
    match Prefs::from_saved(saved) {
        Some((p, unread)) if !unread.iter().any(|n| n.starts_with("agents")) => Ok(p),
        _ => Err("MailCraft's settings for AI agents couldn't be read: the user sets them again in File › Options › AI agents".into()),
    }
}

/// Note a read with MailCraft closed beside what agents did in its window (issue #553), while the
/// data folder is this call's alone. One that can't be written fails nothing: it was only read.
fn note(store: &Store, now: i64, agent: &str, tool: &str, args: &Value, read: &Result<Value, String>) {
    let noted = store.load_doc_at_most::<record::Record>(record::DOC, record::DOC_MAX).and_then(|mut r| {
        let outcome = read.as_ref().map_or_else(|e| record::Outcome::Failed(e.clone()), |_| record::Outcome::Read);
        let line = record::Line { at: now, agent: agent.into(), what: tool.into(), params: record::params_kept(args), outcome };
        r.note((now, true), line, mailcraft_engine::agents::AGENT_TOOLS.iter().any(|t| t.name == tool));
        store.save_doc(record::DOC, &r)
    });
    if let Err(e) = noted {
        eprintln!("what this read couldn't be noted: {e}");
    }
}

/// The tools only the open window has.
const WINDOW_TOOLS: [&str; 4] = ["execute_command", "list_commands", "inspect", "screenshot"];

/// MailCraft's tools: what the engine reads ([`mailcraft_engine::agents`]), and the window's.
struct MailTools {
    root: PathBuf,
    files: PathBuf,
    /// The organisation's profile (issue #245), read once: its locks hold here too.
    organisation: mailcraft_engine::policy::Organisation,
    /// The name the client gave itself as it connected ([`Hears`]).
    agent: AgentName,
    /// Whether it still waits for the call that's on ([`Ahead`]).
    client: Client,
}

impl MailTools {
    fn new(root: PathBuf, files: PathBuf) -> MailTools {
        MailTools {
            root,
            files,
            organisation: mailcraft_engine::policy::Organisation::default(),
            agent: AgentName::default(),
            client: Client::default(),
        }
    }

    /// The MailCraft that has this data folder open and lets agents in now, if one does: a
    /// connection of its own to its control channel. One for each call: whatever became of a call
    /// (given up on, taken back, its connection lost), the next one never gets its answer.
    fn find_window(&self) -> Result<Option<Connection>, String> {
        let window = find_window(&self.root, "MailCraft")?;
        Ok(window.map(|w| Connection::new(app(), &w.addr(), Some(&w.token)).with_document("mailbox")))
    }

    /// Ask the open window `method` with `params` on `c`, and wait `patience` for the answer: the
    /// user's for a command, or mail being read. A client that takes its call back meanwhile has it
    /// taken back from the window too. For one that closed (a script that pipes its calls in has,
    /// and reads on) a command that hasn't run yet is asked for again as for no one: it runs when
    /// the user always allows it, and puts up no question.
    fn ask_window(mut c: Connection, method: &str, mut params: Value, client: &Client, patience: Duration) -> Result<Value, String> {
        let changes = method == "engine.execute";
        // Nothing is asked of the user for a client that may be gone.
        let mut unattended = changes && client.closed();
        if unattended {
            params["unattended"] = json!(true);
        }
        c.set_waits(Waits { pending: Duration::ZERO, settle: ANSWER_POLL, poll: ANSWER_POLL });
        let began = Instant::now();
        let what = match params.get("command").and_then(Value::as_str) {
            Some(cmd) if changes => format!("`{method}` ({cmd})"),
            _ => format!("`{method}`"),
        };
        let effect = if changes { Effect::Changes } else { Effect::ReadsOnly };
        // A change is never sent twice: the window may have run it.
        let asks = |c: &mut Connection, params: Value| {
            c.call(Request { method: method.into(), params, what: what.clone(), effect, once: changes }).map_err(|e| match e {
                // The library's own words name a way of starting a Craft app that MailCraft doesn't have.
                CallError::NotRunning(_) => "MailCraft closed, or stopped letting AI agents in, before this call: nothing ran".into(),
                CallError::Lost(_) => STOPPED.into(),
                other => other.message().to_string(),
            })
        };
        let mut said = asks(&mut c, params.clone());
        // Run already as it was to be taken back: its answer is waited for.
        let mut ran = false;
        while c.has_outstanding() {
            let cancelled = client.cancelled();
            let late = began.elapsed() >= patience;
            if cancelled || late || (changes && !ran && !unattended && client.gone()) {
                match c.cancel(json!({})) {
                    // Answered just then: its answer.
                    Ok(mut r) if r.get("reply").is_some() => return answer(&c, r["reply"].take()),
                    Ok(_) if cancelled => return Err(TAKEN_BACK.into()),
                    Ok(_) if late => return Err(NO_ANSWER.into()),
                    // The window says it won't run: once more, as for no one.
                    Ok(r) if r.get("cancelled").is_some_and(|id| !id.is_null()) => {
                        unattended = true;
                        params["unattended"] = json!(true);
                        said = asks(&mut c, params.clone());
                        continue;
                    }
                    Ok(_) => return Err(TAKEN_BACK.into()),
                    Err(CallError::Lost(_) | CallError::NotRunning(_)) => return Err(STOPPED.into()),
                    // It can't be: the command ran.
                    Err(_) if cancelled || late => return Err(RAN_ALREADY.into()),
                    Err(_) => ran = true,
                }
            }
            let mut asked = c.pending();
            if asked.get("done").and_then(Value::as_bool) == Some(true) {
                return answer(&c, asked["reply"].take());
            }
            if !c.has_outstanding() {
                return Err(STOPPED.into());
            }
        }
        said
    }

    /// Read the data folder here, for this one call: MailCraft isn't open on it with agents let in.
    fn here(&self, tool: &str, args: &Value) -> Result<Value, String> {
        let prefs = agents_prefs(&self.root)?;
        let (store, mut s) = self.open_here()?;
        // Weeks from the first day chosen in the app (issue #444): `received:thisweek` as there.
        let first = prefs.first_day;
        s.prefs = prefs;
        s.set_first_day(first);
        // AI agents turned off by the organisation stay off, whatever the person's setting. Only
        // that is looked at: its profile put into the session would put in its signatures, and
        // write the accounts' settings, in a call that only reads.
        let domains: Vec<String> = s.accounts.iter().map(|a| mailcraft_engine::policy::domain_of(&a.config.email)).collect();
        let locked_off = self.organisation.effective(&domains).settings.get("agents").is_some_and(|g| g.locked && g.value == Value::Bool(false));
        if !s.prefs.agents || locked_off {
            return Err(NOT_LET_IN.into());
        }
        let began = Instant::now();
        let read = s.agent_read_while(tool, args, &|| began.elapsed() < READ_FOR && !self.client.cancelled());
        note(&store, s.clock.now, &self.agent.borrow(), tool, args, &read);
        // The session and the store close here: the files are MailCraft's again.
        drop((s, store));
        read
    }

    /// The data folder opened here, every account's mail with it: an account whose mail can't be
    /// read fails the call, rather than reading as if it had none. A store closed a moment ago may
    /// still be letting go of a data file (one being sealed as it closed), which looks like
    /// MailCraft having it: a moment's wait before saying so.
    fn open_here(&self) -> Result<(Store, Session), String> {
        let open_there =
            "MailCraft has its data folder open but isn't letting AI agents in at the moment: the user turns that on in File › Options › AI agents";
        let mut waited = Duration::ZERO;
        loop {
            // The session reads each account's folders as it opens, and one it couldn't read it
            // takes as having none: what the store has now must be what the session took, or
            // it's opened again. (`Err(None)`: not read whole yet, for no reason said.)
            let opened = Store::open_packed(&self.root, &self.files).map_err(Some).and_then(|store| {
                let s = Session::open(Some(store.clone()), crate::clock());
                for a in &s.accounts {
                    let folders = store.load_folders(&a.config.id).map_err(Some)?;
                    if folders.len() != a.folders.len() {
                        return Err(None);
                    }
                }
                Ok((store, s))
            });
            match opened {
                Ok(here) => return Ok(here),
                Err(_) if waited < OPEN_WAIT => {
                    std::thread::sleep(OPEN_POLL);
                    waited += OPEN_POLL;
                }
                Err(Some(e)) if e.is_open_elsewhere() => return Err(open_there.into()),
                Err(Some(e)) => return Err(e.to_string()),
                Err(None) => return Err(open_there.into()),
            }
        }
    }

    fn run(&mut self, name: &str, args: &Value) -> Result<Value, String> {
        self.client.calling(name, args);
        // Taken back before the server came to it: not begun.
        if self.client.cancelled() {
            return Err(TAKEN_BACK.into());
        }
        let text = |k: &str| args.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        let agent = self.agent.borrow().clone();
        let Some(w) = self.find_window()? else {
            if WINDOW_TOOLS.contains(&name) {
                return Err(format!("{name} needs MailCraft's window: open MailCraft and let AI agents in there (File › Options › AI agents)"));
            }
            return self.here(name, args);
        };
        let (method, params) = match name {
            "execute_command" => {
                let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
                ("engine.execute", json!({"command": text("command"), "params": params, "agent": agent}))
            }
            "list_commands" => ("engine.commands", json!({"search": text("search"), "offset": args.get("offset"), "agent": agent})),
            "inspect" => ("ui.inspect", json!({"agent": agent})),
            "screenshot" => ("ui.screenshot", json!({"agent": agent})),
            tool => ("agents.read", json!({"tool": tool, "args": args, "agent": agent})),
        };
        Self::ask_window(w, method, params, &self.client, ANSWER_WAIT)
    }
}

/// A reply of the window as the call's answer.
fn answer(c: &Connection, reply: Value) -> Result<Value, String> {
    c.outcome(&reply).map_err(|e| e.message().to_string())
}

impl Tools for MailTools {
    fn instructions(&self) -> String {
        format!(
            "MailCraft is the user's mail, calendar, tasks and people. Read with list_accounts, list_messages, search_mail, \
         read_message, read_messages, list_events, list_tasks, find_people and everything_with: they change nothing (a message read isn't \
         marked read). {} With MailCraft open and AI agents let in (File › Options › AI agents), list_commands lists what it \
         can do, and execute_command runs one where the user lets agents ask to run commands: MailCraft asks the user in \
         its window first, so a command may wait for their answer, and Deny is an answer to respect. inspect says what its \
         window shows, screenshot shows it. Accounts the user keeps from agents are left out of everything.",
            mailcraft_engine::agents::OTHERS_WORDS
        )
    }

    fn list(&mut self) -> Vec<Value> {
        let mut tools = mailcraft_engine::agents::agent_tool_list();
        let read = |name: &str, title: &str, desc: &str, schema: Value| {
            json!({"name": name, "title": title, "description": desc, "inputSchema": schema,
                   "annotations": {"title": title, "readOnlyHint": true, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false}})
        };
        let none = json!({"type": "object", "properties": {}, "additionalProperties": false});
        // What they answer holds others' words too: the message open, its subject, its picture.
        let others = |desc: &str| format!("{desc} {}", mailcraft_engine::agents::OTHERS_WORDS);
        tools.push(json!({
            "name": "execute_command",
            "title": "Run a MailCraft command",
            "description": others("Run one of MailCraft's commands (list_commands has them, each with its params) in its open window: sending, replying, moving, flagging, answering an invitation, making an event or a task… The user is asked in MailCraft's window first, unless they always allow that command: the call waits for their answer."),
            "inputSchema": {"type": "object", "properties": {
                "command": {"type": "string", "description": "The command's id (`mail.flag`, `event.create`…)."},
                "params": {"type": "object", "description": "Its params, as list_commands describes them."}
            }, "required": ["command"], "additionalProperties": false},
            "annotations": {"title": "Run a MailCraft command", "readOnlyHint": false, "destructiveHint": true, "idempotentHint": false, "openWorldHint": true},
        }));
        tools.push(read(
            "list_commands",
            "MailCraft's commands",
            "Every command MailCraft has (those whose id, label or place has `search`): id, label, where it is in the window, its params, whether it can run now, and whether agents run it without the user being asked. `total` says how many there are, and `nextOffset`, when an answer has no room for them all, the `offset` that goes on.",
            json!({"type": "object", "properties": {"search": {"type": "string", "description": "Words of the id, label or place."}, "offset": {"type": "integer", "description": "How many to skip (default 0)."}}, "additionalProperties": false}),
        ));
        tools.push(read(
            "inspect",
            "What MailCraft shows",
            &others("What MailCraft's window shows now: Mail, Calendar, People, Tasks or Notes, the folder, the search, what's selected and open, the message being written, a dialog, and the commands waiting for the user."),
            none.clone(),
        ));
        tools.push(read("screenshot", "Picture of MailCraft", &others("A picture of MailCraft's window as it is now (PNG)."), none));
        tools
    }

    fn call(&mut self, name: &str, args: &Value) -> Value {
        match self.run(name, args) {
            Ok(v) if name == "screenshot" => match v.get("png").and_then(Value::as_str) {
                Some(png) => json!({"content": [
                    {"type": "image", "data": png, "mimeType": "image/png"},
                    {"type": "text", "text": format!("MailCraft's window, {}×{}", v["width"], v["height"])},
                ]}),
                None => text_result("the window sent no picture", true),
            },
            Ok(v) => text_result(serde_json::to_string_pretty(&v).unwrap_or_default(), false),
            Err(e) => text_result(e, true),
        }
    }
}

/// Serve MCP on stdin and stdout until the client closes them.
pub(crate) fn serve(root: PathBuf, files: PathBuf) -> Result<(), String> {
    let mut tools = MailTools::new(root, files);
    tools.organisation = crate::organisation();
    let (agent, client) = (tools.agent.clone(), tools.client.clone());
    let mut server = Server::new(INFO, tools);
    let ahead = Ahead::of(std::io::stdin(), client.clone()).map_err(|e| e.to_string())?;
    let stdin = Hears::new(ahead, agent, client);
    let stdout = std::io::stdout();
    let served = server.serve(stdin, stdout.lock());
    let _ = std::io::stdout().flush();
    served.map_err(|e| e.to_string())
}

mod ahead;
mod client;
#[cfg(test)]
mod tests;
