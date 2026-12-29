//! What becomes of a command an AI agent asked to run (issue #255), once the user is asked or it
//! ran: allowed, denied, taken back, refused as things changed, or its server's answer awaited.

use super::*;

/// A command that asks a server, answering `pending` (issue #255: an agent was given only that):
/// its answer is what it reads with `refresh` false, once that isn't pending any more.
const SETTLES: [&str; 2] = ["rules.server", "account.vacation"];
/// How long a server's answer is awaited, in seconds.
const SETTLE_WAIT: i64 = 60;

/// A command run whose answer is awaited from the server.
#[derive(Clone, Debug)]
pub(super) struct Settling {
    pub(super) ticket: u64,
    pub(super) command: String,
    pub(super) params: Value,
    /// When it was first looked at, once it has been.
    pub(super) since: Option<i64>,
}

impl MailApp {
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

    /// Whether the command asked for under `ticket` ran already, its server's answer awaited.
    pub fn agent_ran(&self, ticket: u64) -> bool {
        self.ui.agents.settling.iter().any(|s| s.ticket == ticket)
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
            match ready.and_then(|()| self.agent_gate(&ask.command, &ask.params)).and_then(|_| ask.begins.now()) {
                Ok(()) => {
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
}

/// Whether a command's answer is a server's, still to come ([`SETTLES`]).
pub(super) fn awaits_server(command: &str, ran: &Result<Value, String>) -> bool {
    SETTLES.contains(&command) && ran.as_ref().is_ok_and(|v| v.get("pending").and_then(Value::as_bool) == Some(true))
}
