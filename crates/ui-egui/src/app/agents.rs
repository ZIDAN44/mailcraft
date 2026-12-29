//! AI agents in the open window (issue #255): what MailCraft's MCP server asks of it, over the
//! control channel the desktop app serves while the user lets agents in (File › Options › AI
//! agents). What reads (the agents' tools, the commands there are, what the window shows) asks
//! nothing and changes nothing; mail is read away from the window's thread ([`reads`]). A command
//! waits for the user, in a small window of its own above the rest (a dialog being filled in
//! stays): Allow, Always allow (that command, from then on), or Deny. What agents asked, and what
//! came of it, is listed in File › Info.

use serde_json::{Value, json};

use crate::*;
use mailcraft_engine::agents::record::Outcome;
use mailcraft_engine::agents::{cut, fitting, with_next};

mod acted_on;
mod addresses;
mod asking;
mod changed;
mod ldap;
pub(crate) mod noted;
mod reads;
mod settings;
mod shown;
mod turn;
mod unsaid;
mod writing;

/// The most commands waiting for the user at once; past that, one is refused.
const ASKS_MAX: usize = 8;
/// The most characters `inspect` gives of a subject or of whom a message is to.
const SAID: usize = 1000;
/// The most characters of a command's params the asking window shows; past that, it says so.
const PARAMS_SHOWN: usize = 20_000;

/// The messages a question names one by one; how many more is said after them.
const SHOWN: usize = 5;

/// How the window answers a request.
#[derive(Debug, PartialEq)]
pub enum AgentAnswer {
    /// Answered.
    Now(Result<Value, String>),
    /// Waits for the user, a server, or mail being read ([`MailApp::agents_reads_begin`]):
    /// [`MailApp::agent_decisions`] gives its answer under this ticket.
    Asking(u64),
}

/// A command an agent asked to run, waiting for the user.
#[derive(Clone, Debug)]
pub struct AgentAsk {
    pub ticket: u64,
    pub command: String,
    pub label: &'static str,
    pub params: Value,
    /// The params as the asking window shows them, made once.
    pub shown: String,
    /// What it's about, in words, made once ([`MailApp::described`]).
    pub about: Vec<String>,
    /// What it acts on that could change while it waits, as the user was asked
    /// ([`MailApp::agent_binding`]). Changed by Allow, or `about` worded otherwise by then, it
    /// isn't run but asked about again.
    pub binds: String,
    /// Asked again: what it acts on changed after the user was asked.
    pub changed: bool,
    /// When it was first shown asked again, at the window's time: Allow waits [`ALLOW_HOLD`].
    pub held_from: Option<f64>,
    /// The name the agent gives itself, as it's shown; empty when it gave none.
    pub by: String,
}

/// What agents asked of the window, and what's waiting.
#[derive(Default)]
pub struct Agents {
    pub(crate) asks: Vec<AgentAsk>,
    /// The agent whose request is being answered, by the name it gives itself.
    by: String,
    decided: Vec<(u64, Result<Value, String>)>,
    pub(crate) noted: noted::Noted,
    next: u64,
    /// The ask last brought to the user's attention.
    announced: u64,
    /// The ask in front last frame, and since when, at the window's time: Allow waits
    /// [`ALLOW_HOLD`] after another comes to the front (found in review: a double-click on one
    /// allowed the next).
    front: u64,
    front_since: f64,
    /// Commands run whose answer is the server's, awaited ([`SETTLES`]).
    settling: Vec<Settling>,
    /// Mail being read for them.
    reads: reads::Reads,
    /// While an agent's command is asked about or run, the message the user had at hand
    /// ([`MailApp::in_agents_turn`]).
    users_message: Option<u64>,
}

/// A command that asks a server, answering `pending` (issue #255: an agent was given only that):
/// its answer is what it reads with `refresh` false, once that isn't pending any more.
const SETTLES: [&str; 2] = ["rules.server", "account.vacation"];
/// How long a server's answer is awaited, in seconds.
const SETTLE_WAIT: i64 = 60;

/// How long Allow waits, in seconds, when a question comes back changed: a second click of the
/// first Allow isn't taken for an answer to it (found in review).
const ALLOW_HOLD: f64 = 1.0;

/// A command run whose answer is awaited from the server.
#[derive(Clone, Debug)]
struct Settling {
    ticket: u64,
    command: String,
    params: Value,
    /// When it was first looked at, once it has been.
    since: Option<i64>,
}

/// A reply's error, refused because agents are off.
pub const AGENTS_OFF: &str = "AI agents are turned off in MailCraft: File › Options › AI agents › Let AI agents use MailCraft";

impl MailApp {
    /// Answer a request an agent sent the window: `method` with `params`, as the control channel
    /// has them.
    pub fn agent_request(&mut self, method: &str, params: &Value) -> AgentAnswer {
        if !self.session.prefs.agents {
            return AgentAnswer::Now(Err(AGENTS_OFF.into()));
        }
        self.agent_named(params);
        let text = |name: &str| params.get(name).and_then(Value::as_str).unwrap_or_default().to_string();
        match method {
            "agents.read" => {
                let tool = text("tool");
                let args = params.get("args").cloned().unwrap_or_else(|| json!({}));
                self.agent_reads(&tool, args)
            }
            "engine.commands" => AgentAnswer::Now(Ok(self.agent_commands(params))),
            "ui.inspect" => {
                // What the window shows can be a message's subject and who it's from: noted.
                self.session.agents_see_window();
                self.agent_log("inspect", &Value::Null, Outcome::Read);
                AgentAnswer::Now(Ok(self.agent_inspect()))
            }
            "engine.execute" => self.agent_execute(&text("command"), params.get("params").cloned().unwrap_or_else(|| json!({}))),
            other => AgentAnswer::Now(Err(format!("unknown method `{other}`"))),
        }
    }

    /// Which agent a request is from: its name, as the MCP server had it from the agent
    /// (`clientInfo`), in the agent's own words.
    fn agent_named(&mut self, params: &Value) {
        self.ui.agents.by = params.get("agent").and_then(Value::as_str).map(shown::shown_name).unwrap_or_default();
    }

    /// Whether an agent may have a picture of the window now, noted as what it read when it may:
    /// agents let in, and no account kept from them (the window could show it: the calendar
    /// shows every account's).
    pub fn agent_may_picture(&mut self, params: &Value) -> Result<(), String> {
        if !self.session.prefs.agents {
            return Err(AGENTS_OFF.into());
        }
        self.agent_named(params);
        if !self.session.prefs.agents_hidden.is_empty() {
            return Err("no picture of the window while an account is kept from AI agents: it could show it".into());
        }
        self.session.agents_see_window();
        self.agent_log("screenshot", &Value::Null, Outcome::Read);
        Ok(())
    }

    /// The next answer to come later goes by this.
    fn agent_ticket(&mut self) -> u64 {
        self.ui.agents.next = self.ui.agents.next.wrapping_add(1);
        self.ui.agents.next
    }

    /// A command an agent asks to run: at once when the user always allows it
    /// ([`MailApp::agent_runs_unasked`]), else asked about. On the agent's own message, where
    /// it's one on the message being written.
    fn agent_execute(&mut self, command: &str, params: Value) -> AgentAnswer {
        self.in_agents_turn(command, |app| app.agent_asks_or_runs(command, params))
    }

    fn agent_asks_or_runs(&mut self, command: &str, params: Value) -> AgentAnswer {
        if !params.is_object() {
            return AgentAnswer::Now(Err("a command's params are an object".into()));
        }
        // In one form before anything looks at them: what it's asked about is what runs.
        let params = match mailcraft_engine::agents_params(command, &params) {
            Ok(p) => p.into_owned(),
            Err(e) => return AgentAnswer::Now(Err(e)),
        };
        let label = match self.agent_gate(command, &params) {
            Ok(label) => label,
            Err(e) => return AgentAnswer::Now(Err(e)),
        };
        // Bound to what's selected, open and shown now, run unasked as asked (found in the
        // sixth review): one with nothing open, or no folder shown, is refused saying so.
        let params = match self.agent_bound(command, params).and_then(|p| self.session.agent_keys_ready(command, &p).map(|()| p)) {
            Ok(p) => p,
            Err(e) => return AgentAnswer::Now(Err(e)),
        };
        if self.agent_runs_unasked(command, Some(&params)) {
            let ran = self.agent_run(command, &params, Outcome::Unasked);
            if awaits_server(command, &ran) {
                let ticket = self.agent_ticket();
                self.ui.agents.settling.push(Settling { ticket, command: command.to_string(), params, since: None });
                return AgentAnswer::Asking(ticket);
            }
            return AgentAnswer::Now(ran);
        }
        if self.ui.agents.asks.len() >= ASKS_MAX {
            return AgentAnswer::Now(Err("too many commands are waiting for the user's answer".into()));
        }
        let ticket = self.agent_ticket();
        let shown = shown_params(&unsaid::covered(&addresses::params(&params)));
        let (about, binds) = self.agent_question(command, &params);
        // Nothing being written: nothing to ask about (found in review: one written before Allow
        // was sent, never asked about).
        if command == "compose.send" && self.session.compose.is_none() {
            return AgentAnswer::Now(Err("nothing to send: no message is being written".into()));
        }
        let ask = AgentAsk {
            ticket,
            command: command.to_string(),
            label,
            params,
            shown,
            about,
            binds,
            changed: false,
            held_from: None,
            by: self.ui.agents.by.clone(),
        };
        self.ui.agents.asks.push(ask);
        AgentAnswer::Asking(ticket)
    }

    /// `params` as the user is asked about them, naming what the command would act on now, so
    /// Allow acts on that, not on what's selected, open or shown by then (found in review: the
    /// selection, the message open and the folder shown could be changed while the question
    /// waited, by commands never asked about): the selected messages (`keys`; with none
    /// selected, it's refused: an empty selection bound nothing, and Allow acted on whatever
    /// was selected by then), the message open (`key`; with none open, it's refused, as an
    /// empty selection is) or in focus (likewise), the folder shown (`folder` and `account`,
    /// likewise) and the account shown (`account`).
    fn agent_bound(&self, command: &str, mut params: Value) -> Result<Value, String> {
        let s = &*self.session.as_agent();
        let registry = s.registry();
        let Some(spec) = registry.get(command) else { return Ok(params) };
        let (on_selection, on_open_message, on_shown_account) = (spec.on_selection, spec.on_open_message, spec.on_shown_account);
        let (on_shown_folder, on_message_in_focus) = (spec.on_shown_folder, spec.on_message_in_focus);
        // Its own item named (`uid`), it acts on that, not on the message open: only a command
        // that takes one (found in the seventh review: `invite.respond` with a `uid` showed that
        // event, and answered the invitation open).
        let takes_uid = spec.params.contains("\"uid\"");
        let Some(o) = params.as_object_mut() else { return Ok(params) };
        // A value given is one: `null` is none given, and bound as that is; an empty or junk one
        // is refused (found in the seventh review: `null` or `""` left it to what was selected,
        // open or shown by the time it was allowed).
        let given = |o: &serde_json::Map<String, Value>, k: &str| o.get(k).filter(|v| !v.is_null()).cloned();
        let a_key = |v: &Value| v.as_str().and_then(MessageKey::from_id).is_some();
        let a_name = |v: &Value| v.as_str().is_some_and(|t| !t.trim().is_empty());
        // Each message once (found in the thirtieth review: one named hundreds of times was read
        // as often to ask about it).
        if let Some(keys) = o.get_mut("keys").and_then(Value::as_array_mut) {
            let mut seen = std::collections::HashSet::new();
            keys.retain(|k| k.as_str().and_then(MessageKey::from_id).is_none_or(|k| seen.insert(k)));
        }
        if on_selection {
            match given(o, "keys") {
                None if s.selection.is_empty() => return Err(format!("`{command}`: no messages are selected; name them (`keys`)")),
                None => _ = o.insert("keys".into(), json!(s.selection.iter().map(MessageKey::to_id).collect::<Vec<_>>())),
                Some(v) if v.as_array().is_some_and(|l| !l.is_empty() && l.iter().all(a_key)) => {}
                Some(_) => return Err(format!("`{command}`: `keys` names no messages")),
            }
            // Delete takes a conversation's row for the whole conversation: each of its messages
            // named now, asked about and deleted, and no other that comes in meanwhile (found in
            // the eighth review: never shown, they were deleted as the conversation was by then).
            if command == "mail.delete" {
                let keys: Vec<MessageKey> =
                    o.get("keys").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).filter_map(MessageKey::from_id).collect();
                o.insert("keys".into(), json!(s.with_conversations(&keys).iter().map(MessageKey::to_id).collect::<Vec<_>>()));
            }
        }
        if on_open_message {
            match (given(o, "uid"), given(o, "key")) {
                (Some(uid), _) if takes_uid && a_name(&uid) => {}
                (Some(_), _) => return Err(format!("`{command}`: `uid` isn't one it takes: it acts on the message open")),
                (None, None) => {
                    let Some(r) = s.reading.as_ref() else {
                        return Err(format!("`{command}`: no message is open; open one, or name it (`key`)"));
                    };
                    o.insert("key".into(), json!(r.key.to_id()));
                }
                (None, Some(key)) if a_key(&key) => {}
                (None, Some(_)) => return Err(format!("`{command}`: `key` names no message")),
            }
        }
        if on_message_in_focus {
            match given(o, "key") {
                None => {
                    let Some(k) = s.message_in_focus() else {
                        return Err(format!("`{command}`: no message has the focus; name one (`key`)"));
                    };
                    o.insert("key".into(), json!(k.to_id()));
                }
                Some(key) if a_key(&key) => {}
                Some(_) => return Err(format!("`{command}`: `key` names no message")),
            }
        }
        if on_shown_folder {
            match given(o, "folder") {
                None => {
                    let mailcraft_engine::View::Folder { account, folder } = &s.view else {
                        return Err(format!("`{command}`: no folder is shown; name it (`folder`, `account`)"));
                    };
                    o.insert("folder".into(), json!(folder));
                    if given(o, "account").is_none() {
                        o.insert("account".into(), json!(account));
                    }
                }
                // The account it's in, bound now too where none is named (found in the ninth
                // review: Add to folder took the account shown by the time it was allowed).
                Some(f) if a_name(&f) => {
                    if given(o, "account").is_none()
                        && let Some(a) = s.account_for(command)
                    {
                        o.insert("account".into(), json!(a.config.id));
                    }
                }
                Some(_) => return Err(format!("`{command}`: `folder` names no folder")),
            }
        }
        if on_shown_account {
            match given(o, "account") {
                None => {
                    if let Some(a) = s.account_for(command) {
                        o.insert("account".into(), json!(a.config.id));
                    }
                }
                Some(a) if a_name(&a) => {}
                Some(_) => return Err(format!("`{command}`: `account` names no account")),
            }
        }
        Ok(params)
    }

    /// The whole question about `command` with `params`, as things are: what it says, and what
    /// it's tied to. Worked out as the user is asked and again as they allow it, for every
    /// command (GHSA-j6hp-9m89-5m2c, found in the twenty-seventh review: what it said was made
    /// once, and few commands were tied to anything). Nothing in it may change by itself (a time
    /// is said whole, never as how long ago), or it would be asked again for ever.
    pub(crate) fn agent_question(&mut self, command: &str, params: &Value) -> (Vec<String>, String) {
        if command == "compose.checkNames" {
            self.session.ready_names();
        }
        // Tied to what's given as it is, a password in an address covered in the words alone.
        (self.described(command, &addresses::params(params)), self.agent_binding(command, params))
    }

    /// What `command` with `params` acts on that could change while the user is asked and
    /// isn't in its params: what any command does ([`mailcraft_engine::Session::acted_on_digest`]:
    /// the message being written among it), and the message a Send sends, the Quick Step done (by
    /// its name or its place, which another's deletion moves), the rules.
    fn agent_binding(&self, command: &str, params: &Value) -> String {
        let _agent = self.session.as_agent();
        let s = &self.session;
        let index = || params.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
        let own = match command {
            // The message being written as it is (found in review: its security changed on
            // whichever was being written by then).
            "compose.send" | "compose.security" => s.send_digest(),
            "quickStep.run" => s.quick_step_digest(params.get("name").and_then(Value::as_str), index()),
            // As it was asked about: the recipients written again, the Quick Step changed, the
            // events moved (found in the twenty-sixth review).
            "compose.hideRecipients" | "compose.expandGroup" | "compose.checkNames" => {
                Some(format!("{:?} {:?}", s.send_digest(), s.recipients_after(command, params)))
            }
            "quickStep.edit" => s.quick_step_digest(params.get("name").and_then(Value::as_str), None),
            "calendar.moveLocal" => {
                let text = |k: &str| params.get(k).and_then(Value::as_str);
                s.local_move(text("account"), text("calendar"))
                    .ok()
                    .map(|m| format!("{:?} {:?}", (&m.account, &m.calendar.id, &m.uids), s.local_move_meetings(&m)))
            }
            c if c.starts_with("rules.") => s.agent_rules_binding(c, params),
            c => c.strip_prefix("quickStep.").and_then(|n| n.parse::<usize>().ok()).and_then(|n| s.quick_step_digest(None, n.checked_sub(1))),
        };
        format!("{} {own:?}", s.acted_on_digest(command, params))
    }

    /// Whether agents run `command` with `params` without the window asking first: the user
    /// always allows it, on its own or with every safe one, and it's marked safe where it's
    /// written ([`MailApp::agent_still_asks`]). Always allowing any other counts for nothing
    /// (GHSA-j6hp-9m89-5m2c: sending, an account's servers, deleting for good went unasked).
    fn agent_runs_unasked(&self, command: &str, params: Option<&Value>) -> bool {
        let s = &self.session;
        (s.prefs.agents_always_all || s.prefs.agents_always.iter().any(|c| c == command)) && !self.agent_still_asks(command, params)
    }

    /// Whether `command` with `params` is asked about however agents are allowed: any not marked
    /// safe ([`mailcraft_engine::AgentRule`]), and one there isn't. Without `params`, one that
    /// may be is taken as being.
    fn agent_still_asks(&self, command: &str, params: Option<&Value>) -> bool {
        // As the agent's run would find what it acts on (found in the ninth review: an event's
        // copy in an account kept from agents, with no guests, waived the question).
        let s = &*self.session.as_agent();
        s.registry().get(command).is_none_or(|c| params.map_or(!c.agents_always_free(), |v| c.agents_ask(s, v)))
    }

    /// Whether an agent may have `command` run with `params` now, asked when it asks, every frame
    /// while it waits and again as the user allows it: [`Session::agent_may_run`]'s, and, with an
    /// account kept from agents, not while the window shows that account's mail (a command
    /// without params acts on what's shown).
    fn agent_gate(&self, command: &str, params: &Value) -> Result<&'static str, String> {
        let label = self.session.agent_may_run(command, params)?;
        if self.agent_window_shows_kept() {
            return Err("MailCraft's window shows an account kept from AI agents: no command of theirs runs while it does".into());
        }
        Ok(label)
    }

    /// The window shows mail of an account kept from agents: its folder (or every account's,
    /// as All Inboxes and the Outbox do), a message of it selected, open or being written.
    fn agent_window_shows_kept(&self) -> bool {
        let s = &self.session;
        if s.prefs.agents_hidden.is_empty() {
            return false;
        }
        let view = match &s.view {
            mailcraft_engine::View::Folder { account, .. } => !s.agent_sees(account),
            mailcraft_engine::View::Empty => false,
            _ => true,
        };
        view || s.selection.iter().any(|k| !s.agent_sees(&k.account))
            || s.reading.as_ref().is_some_and(|r| !s.agent_sees(&r.key.account))
            // The one acted on, the user's while an agent's is, and any in the main window.
            || s.all_composes()
                .enumerate()
                .any(|(i, c)| !s.agent_sees(&c.account) && (i == 0 && s.compose.is_some() || !c.window || Some(c.id) == self.ui.agents.users_message))
    }

    /// Run an agent's command, and note it (`how` it came to run). With an account kept from agents, what the command
    /// returns isn't given them: a command can read (`list.messages`, `account.list`…), and
    /// only the reading tools leave that account out.
    fn agent_run(&mut self, command: &str, params: &Value, how: Outcome) -> Result<Value, String> {
        let ran = self.session.run_for_agent(command, params).map_err(|e| e.to_string());
        let outcome = ran.as_ref().map_or_else(|e| Outcome::Failed(addresses::why(e, params)), |_| how);
        self.agent_log(command, params, outcome);
        if self.session.prefs.agents_hidden.is_empty() {
            ran
        } else {
            ran.map(|_| json!({"ran": true, "result": "not given while an account is kept from AI agents"}))
        }
    }

    /// The asks that may no longer run (agents let ask no more, an account kept meanwhile, the
    /// window showing one) are refused, each said: every frame, before the user is asked.
    pub(crate) fn agents_recheck(&mut self) {
        let asks = std::mem::take(&mut self.ui.agents.asks);
        for ask in asks {
            match self.in_agents_turn(&ask.command, |app| app.agent_gate(&ask.command, &ask.params)) {
                Ok(_) => self.ui.agents.asks.push(ask),
                Err(e) => {
                    self.ui.agents.by.clone_from(&ask.by);
                    self.agent_log(&ask.command, &ask.params, Outcome::Failed(addresses::why(&e, &ask.params)));
                    self.ui.agents.decided.push((ask.ticket, Err(e)));
                }
            }
        }
    }

    /// The ask (or reading) under `ticket` taken back, unanswered: the agent cancelled it or gave
    /// up waiting, or it waited too long. Whether it was still waiting.
    pub fn agent_withdraw(&mut self, ticket: u64) -> bool {
        let before = self.ui.agents.asks.len() + self.ui.agents.settling.len();
        self.ui.agents.asks.retain(|a| a.ticket != ticket);
        self.ui.agents.settling.retain(|a| a.ticket != ticket);
        self.ui.agents.reads.withdraw(ticket) || self.ui.agents.asks.len() + self.ui.agents.settling.len() != before
    }

    /// The commands awaiting a server's answer, answered once it came, or after [`SETTLE_WAIT`]
    /// with what there is: every frame, at `now`.
    pub(crate) fn agents_settle(&mut self, now: i64) {
        for mut w in std::mem::take(&mut self.ui.agents.settling) {
            let since = *w.since.get_or_insert(now);
            let mut asked = w.params.clone();
            if let Some(o) = asked.as_object_mut() {
                o.insert("refresh".into(), json!(false));
            }
            let read = self.session.run_for_agent(&w.command, &asked).map_err(|e| e.to_string());
            let waiting = read.as_ref().is_ok_and(|v| v.get("pending").and_then(Value::as_bool) == Some(true));
            if waiting && now - since < SETTLE_WAIT {
                self.ui.agents.settling.push(w);
                continue;
            }
            let answer = if waiting {
                Err(format!("`{}`: the server didn't answer within a minute; ask again with \"refresh\": false later", w.command))
            } else if self.session.prefs.agents_hidden.is_empty() {
                read
            } else {
                read.map(|_| json!({"ran": true, "result": "not given while an account is kept from AI agents"}))
            };
            self.ui.agents.decided.push((w.ticket, answer));
        }
    }

    /// Whether answers are awaited from servers for agents.
    pub fn agents_settling(&self) -> bool {
        !self.ui.agents.settling.is_empty()
    }

    /// The user's answer to the command waiting under `ticket`: `allow` (and, with `always`, that
    /// command from then on), or not.
    pub fn agent_decide(&mut self, ticket: u64, allow: bool, always: bool) {
        let Some(i) = self.ui.agents.asks.iter().position(|a| a.ticket == ticket) else { return };
        let ask = self.ui.agents.asks.remove(i);
        let command = ask.command.clone();
        self.in_agents_turn(&command, |app| app.agent_decided(ask, allow, always));
    }

    fn agent_decided(&mut self, ask: AgentAsk, allow: bool, always: bool) {
        let ticket = ask.ticket;
        self.ui.agents.by.clone_from(&ask.by);
        let answer = if allow {
            // What was asked about isn't what it would act on now, or would do (an agent, or the
            // user, changed the message, the Quick Step or the note meanwhile): not run, asked
            // about again as it is (GHSA-j6hp-9m89-5m2c).
            // Each message it names still there, its folder read again: else refused, never run on another.
            let ready = self.session.agent_keys_ready(&ask.command, &ask.params);
            let (about, binds) = self.agent_question(&ask.command, &ask.params);
            if ready.is_ok() && (ask.about != about || ask.binds != binds) {
                let again = AgentAsk { about, binds, changed: true, held_from: None, ..ask };
                self.ui.agents.asks.insert(0, again);
                return;
            }
            // As things are now, not as they were when it asked.
            match ready.and_then(|()| self.agent_gate(&ask.command, &ask.params)) {
                Ok(_) => {
                    if always {
                        let _ = self.session.run("options.agentsAlways", &json!({"allow": ask.command}));
                    }
                    let ran = self.agent_run(&ask.command, &ask.params, Outcome::Allowed);
                    if awaits_server(&ask.command, &ran) {
                        self.ui.agents.settling.push(Settling { ticket, command: ask.command.clone(), params: ask.params.clone(), since: None });
                        return;
                    }
                    ran
                }
                Err(e) => {
                    self.agent_log(&ask.command, &ask.params, Outcome::Failed(addresses::why(&e, &ask.params)));
                    Err(e)
                }
            }
        } else {
            self.agent_log(&ask.command, &ask.params, Outcome::Denied);
            Err(format!("the user didn't allow `{}`", ask.command))
        };
        self.ui.agents.decided.push((ticket, answer));
    }

    /// The answers there are since the last call (the user's, or what was read), each under its
    /// ticket.
    pub fn agent_decisions(&mut self) -> Vec<(u64, Result<Value, String>)> {
        self.agents_reads_done();
        std::mem::take(&mut self.ui.agents.decided)
    }

    /// Whether commands agents asked to run are waiting for the user.
    pub fn agents_waiting(&self) -> bool {
        !self.ui.agents.asks.is_empty()
    }

    /// Everything waiting is refused: agents were turned off, or the channel closed.
    pub fn agents_refuse_all(&mut self, why: &str) {
        let asked = std::mem::take(&mut self.ui.agents.asks).into_iter().map(|a| a.ticket);
        let refused: Vec<u64> = asked.chain(self.ui.agents.reads.withdraw_all()).collect();
        self.ui.agents.decided.extend(refused.into_iter().map(|ticket| (ticket, Err(why.to_string()))));
        // One that ran already isn't told as if it hadn't.
        let ran = std::mem::take(&mut self.ui.agents.settling).into_iter();
        self.ui.agents.decided.extend(ran.map(|s| (s.ticket, Err(format!("it was run, and what the server answers won't be told: {why}")))));
    }

    /// The commands there are (those whose id, label or place has `search`), as the CLI's
    /// `commands` lists them, with whether each can run now and whether agents run it without
    /// asking.
    fn agent_commands(&self, args: &Value) -> Value {
        let s = args.get("search").and_then(Value::as_str).unwrap_or_default().trim().to_lowercase();
        let asked = |c: &&mailcraft_engine::CommandSpec| {
            !c.id.starts_with("options.agents") && (s.is_empty() || [c.id, c.label, c.location].iter().any(|x| x.to_lowercase().contains(&s)))
        };
        let registry = self.session.registry();
        let all: Vec<_> = registry.all().iter().filter(asked).collect();
        let total = all.len();
        let offset = args.get("offset").and_then(Value::as_u64).map_or(0, |n| usize::try_from(n).unwrap_or(usize::MAX));
        let (commands, next) = fitting(all.into_iter(), total, (total, offset), |c| {
            let why = (c.enabled)(&self.session);
            let mut d = json!({
                "id": c.id,
                "label": c.label,
                "location": c.location,
                "params": c.params,
                "enabled": why.is_none(),
                "withoutAsking": self.agent_runs_unasked(c.id, None),
            });
            // Why not now, and (issue #255: "enabled: false unless something is selected")
            // that the messages a command acts on can be named instead.
            if let Some(why) = why {
                d["why"] = json!(why);
            }
            if c.on_selection {
                d["keys"] = json!(if mailcraft_engine::agents::KEYS_ANYWHERE.contains(&c.id) {
                    "the messages it acts on, any you read (search_mail, list_messages), in any folder, acted on there: [key]; else those selected"
                } else {
                    "the messages it acts on, in the list shown: [key]; else those selected"
                });
            }
            d
        });
        with_next(json!({"total": total, "commands": commands}), next)
    }

    /// What the window shows: where it is, what's open, what's waiting. What's of an account kept
    /// from agents is left out.
    fn agent_inspect(&self) -> Value {
        let s = &self.session;
        let kind = |d: &Dialog| format!("{d:?}").split(['(', ' ', '{']).next().unwrap_or_default().to_string();
        json!({
            "module": s.module,
            "view": match &s.view {
                mailcraft_engine::View::Folder { account, .. } if !s.agent_sees(account) => Value::Null,
                mailcraft_engine::View::Folder { account, folder } => json!({"account": account, "folder": folder}),
                other => json!(format!("{other:?}")),
            },
            "search": s.search.as_ref().map(|(q, _)| q.clone()),
            "listed": s.list.iter().filter(|m| s.agent_sees(&m.key.account)).count(),
            "selected": s.selection.iter().filter(|k| s.agent_sees(&k.account)).take(100).map(|k| k.to_id()).collect::<Vec<_>>(),
            "reading": s.reading.as_ref().filter(|r| s.agent_sees(&r.key.account)).map(|r| json!({"key": r.key.to_id(), "subject": r.parsed.as_ref().map(|m| cut(&m.subject, SAID))})),
            "writing": s.compose.as_ref().filter(|c| s.agent_sees(&c.account)).map(|c| json!({"to": cut(&c.to, SAID), "subject": cut(&c.subject, SAID)})),
            "dialog": self.ui.dialog.as_ref().map(kind),
            // An event, a task, a contact or a person's card open in its window (issue #370).
            "item": self.ui.item.as_ref().map(kind),
            "accounts": s.accounts.iter().map(|a| a.config.id.clone()).filter(|a| s.agent_sees(a)).collect::<Vec<_>>(),
            "waitingForUser": self.ui.agents.asks.iter().map(|a| a.command.clone()).collect::<Vec<_>>(),
        })
    }
}

impl MailApp {
    /// What a command does, as its question says it: in words ([`Self::described_in_words`]),
    /// then each param those leave out on a line of its own, whole ([`unsaid::params`]): nothing
    /// the run uses is in the JSON alone (found in the fifteenth review: round after round, a
    /// param a run used was left out of the words, and past the JSON's cut).
    fn described(&self, command: &str, params: &Value) -> Vec<String> {
        let words = self.described_in_words(command, params);
        // The message it acts on first, where what it does doesn't say it.
        let mut named = self.described_message(command, params);
        named.retain(|l| !words.contains(l));
        // `on` is said by which way it turns things (junk given for it isn't).
        let mut rest = params.clone();
        let mut on = None;
        if params.get("on").is_some_and(Value::is_boolean)
            && self.says_on(command, params)
            && let Some(given) = rest.as_object_mut()
        {
            on = given.remove("on");
        }
        let unsaid = unsaid::params(&rest, |without| {
            let mut without = without.clone();
            if let Some(given) = without.as_object_mut() {
                given.extend(on.iter().map(|on| ("on".to_string(), on.clone())));
            }
            self.described_in_words(command, &without) == words
        });
        // Whom it mails besides, apart from the words: a param that stops or changes that isn't
        // said by it (`notify`).
        let told = self.described_told(command, params).into_iter().chain(self.described_encryption(command, params));
        named.into_iter().chain(words).chain(told).chain(unsaid).collect()
    }

    /// What a command's params name, in words (issue #255: only the JSON was shown, a meeting
    /// as a uid and its occurrence in Unix seconds): the event or task, the occurrence, the
    /// messages, whom to, the account; the message a Send sends, and where a check of an
    /// account's settings signs in (GHSA-j6hp-9m89-5m2c: only in the JSON, or nowhere).
    fn described_in_words(&self, command: &str, params: &Value) -> Vec<String> {
        // What the agent's run would find, throughout (found in the ninth review: an event's
        // copy in an account kept from agents was named).
        let _agent = self.session.as_agent();
        let s = &self.session;
        use shown::{people, shown};
        // Whom a Quick Step forwards to, before the messages it acts on.
        let mut out = match command {
            "compose.send" => return self.described_send(),
            "compose.security" => return self.described_security(params),
            "account.check" => return self.described_check(params, true),
            "account.update" => self.described_check(params, false),
            "account.dav" => self.described_dav(params),
            "account.setAddress" => Self::described_address(params),
            "account.setSignature" => Self::described_signature(params),
            "account.setVacation" => Self::described_vacation(params),
            "account.details" => Self::described_details(params),
            "junk.edit" | "mail.notJunk" | "junk.neverBlockSender" | "junk.neverBlockDomain" | "junk.blockSender" => {
                self.described_safe(command, params)
            }
            "contact.create" | "contact.update" | "contact.fromMessage" => {
                let mut out = self.described_contact(command, params);
                out.extend(self.described_writing(command, params));
                out
            }
            "account.discover" => self.described_discovery(params),
            "templates.save" => self.described_template(params),
            "compose.discard"
            | "compose.close"
            | "compose.update"
            | "compose.removeAttachment"
            | "compose.attach"
            | "compose.pickName"
            | "compose.attachMessages"
            | "compose.insertPicture"
            | "compose.pasteHtml"
            | "compose.insertTemplate"
            | "compose.insertSignature"
            | "options.saveDrafts"
            | "outbox.undoSend"
            | "outbox.edit"
            | "note.update"
            | "task.update"
            | "task.regroup" => self.described_writing(command, params),
            "contact.delete"
            | "note.delete"
            | "task.delete"
            | "templates.remove"
            | "account.removeSignature"
            | "event.delete"
            | "quickStep.delete"
            | "searchFolder.delete"
            | "category.delete"
            | "meetings.removeRoom"
            | "meetings.removeHost"
            | "account.removeSharedMailbox"
            | "account.forgetCertificate"
            | "account.removeAddress" => self.described_deleted(command, params),
            "meetings.addRoom" | "meetings.addHost" | "meetings.defaultRoom" | "meetings.forAll" | "event.create" => {
                self.described_meetings(command, params)
            }
            // What it replaces of what the user wrote, too (found in the twenty-third review).
            "event.update" => {
                let mut out = self.described_meetings(command, params);
                out.extend(self.described_writing(command, params));
                out
            }
            "calendar.moveLocal" => self.described_move_local(params),
            "account.restartImport" => self.described_restart(params),
            "calendar.unsubscribe" | "calendar.closeShared" | "calendar.groupDelete" => self.described_calendar_gone(command, params),
            c if c.starts_with("feed.") => self.described_feed(command, params),
            "compose.hideRecipients" | "compose.expandGroup" | "compose.checkNames" => self.described_recipients(command, params),
            "quickStep.edit" => self.described_quick_edit(params),
            "account.readReceipt"
            | "account.onlineOnly"
            | "account.addSharedMailbox"
            | "view.confirmDelete"
            | "view.photoLocation"
            | "view.cleanLinks"
            | "view.messageNotes"
            | "view.senderAddresses"
            | "view.externalTag"
            | "compose.signaturePictures"
            | "account.useProviderServers"
            | "account.signatureDefaults" => self.described_setting(command, params),
            c if c.starts_with("rules.") => return self.described_rules(command, params),
            c if c.starts_with("ldap.") => self.described_ldap(command, params),
            c if c.starts_with("quickStep.") => self.described_quick_step(command, params),
            _ => Vec::new(),
        };
        // As given, as the run reads them ([`Session::agent_may_run`] refuses an id with spaces
        // around it: found in the twelfth review, trimmed here alone, one account's copy was
        // named and another's deleted).
        let text = |k: &str| params.get(k).and_then(Value::as_str).filter(|v| !v.trim().is_empty());
        let when = |t: i64| crate::i18n::date(&mailcraft_engine::model::dates::full_time(t, &s.clock));
        let occurrence = params.get("occurrence").and_then(Value::as_i64);
        // As it's sent, for a meeting passed on.
        let passed = s.meeting_passed_on(command, params);
        // The open invitation's, when it's none of the calendar's.
        if let Some(p) = passed.as_ref().filter(|_| text("uid").is_none()) {
            out.extend(self.described_parts(p));
        }
        if let Some(uid) = text("uid") {
            // The copy in the account named, as the run takes it (found in the eleventh review:
            // the first account's was named, another's deleted, its guests mailed); an event for
            // an event's command, a task for a task's (found in the thirteenth review: a task's
            // uid an event had too named the event).
            if command.starts_with("event.") || command.starts_with("invite.") {
                let event = passed.as_ref().map(|p| p.meeting.clone()).or_else(|| s.event_named(command, text("account"), uid));
                if let Some(e) = event {
                    out.push(tf!("Event: “{name}”, {when}", name = shown(&e.summary), when = when(e.start)));
                    // Named of one that doesn't repeat, it's the event itself.
                    if let Some(p) = &passed {
                        out.extend(self.described_parts(p));
                    } else if let Some(at) = occurrence.filter(|_| e.repeats()) {
                        out.extend(self.described_occurrence(command, text("account"), uid, at));
                    }
                }
            } else if command.starts_with("task.")
                && let Some(t) = s.find_task(uid)
            {
                out.push(tf!("Task: “{name}”", name = shown(&t.task.title)));
            }
        }
        let keys = params.get("keys").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
        let named: Vec<&str> = text("key").into_iter().chain(keys).collect();
        out.extend(self.described_named(command, &named));
        // Mail outside the list is deleted alone, as `with_conversations` leaves it.
        let in_list = |k: &&str| MessageKey::from_id(k).is_some_and(|k| s.index_of(&k).is_some());
        if command == "mail.delete" && s.prefs.conversations && named.iter().all(in_list) {
            out.push(tl!("Whole conversations, every message in each").to_string());
        }
        // A list row's button, by its name there (found in the fifteenth review: asked about by
        // the message alone).
        if command == "list.rowAction" {
            let m = text("key").and_then(mailcraft_engine::model::MessageKey::from_id).and_then(|k| s.known_summary(&k));
            let flags = m.as_ref().map(|m| (m.flags.flagged, m.flags.seen, m.flags.pinned()));
            let (flagged, seen, pinned) = flags.unwrap_or_default();
            let action = match text("action") {
                Some("delete") => Some(tl!("Delete")),
                Some("archive") => Some(tl!("Archive")),
                Some("flag") => Some(tl!(if flagged { "Unflag" } else { "Flag" })),
                Some("read") => Some(tl!(if seen { "Mark unread" } else { "Mark read" })),
                Some("pin") => Some(tl!(if pinned { "Unpin" } else { "Pin" })),
                _ => None,
            };
            if let Some(action) = action {
                out.push(tf!("Action: {action}", action = action));
            }
        }
        // A delete for good, as the run decides it (found in the fifteenth review: never said).
        let for_good = match command {
            "mail.delete" => s.deletes_for_good(params),
            "list.rowAction" => {
                text("action") == Some("delete") && s.deletes_for_good(&json!({"keys": [params.get("key")], "permanent": params.get("permanent")}))
            }
            _ => false,
        };
        if for_good {
            out.push(tl!("For good, not to Deleted Items").to_string());
        }
        if let Some(to) = text("to") {
            out.push(tf!("To: {who}", who = people(to)));
        }
        out.extend(self.described_targets(command, params));
        out.extend(self.described_acted_on(command, params));
        out.extend(self.described_as_it_is(command, params));
        if let Some(a) = text("account").and_then(|a| s.account(a)) {
            out.push(tf!("Account: {email}", email = shown(&a.config.email)));
        }
        out
    }
}

/// Whether a command's answer is a server's, still to come ([`SETTLES`]).
fn awaits_server(command: &str, ran: &Result<Value, String>) -> bool {
    SETTLES.contains(&command) && ran.as_ref().is_ok_and(|v| v.get("pending").and_then(Value::as_bool) == Some(true))
}

/// A command's params as the asking window shows them: every one, as JSON, up to
/// [`PARAMS_SHOWN`] characters, then how many more there are (never cut without a word).
fn shown_params(params: &Value) -> String {
    let all = serde_json::to_string_pretty(params).unwrap_or_default();
    let total = all.chars().count();
    if total <= PARAMS_SHOWN {
        return all;
    }
    let mut shown: String = all.chars().take(PARAMS_SHOWN).collect();
    shown.push('\n');
    shown.push_str(&shown::more_characters(total - PARAMS_SHOWN));
    shown
}
