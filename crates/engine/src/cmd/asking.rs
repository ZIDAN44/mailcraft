//! Which commands AI agents run without the user being asked: only those marked so where they're
//! written ([`AgentRule`]), each with why it's safe. Any other, one added later among them, asks
//! every time, however agents are allowed (GHSA-j6hp-9m89-5m2c: those that ask were the ones
//! marked, and review after review found another nobody had marked).
//!
//! To be marked, a command must do none of these, with any params: send anything out (to anyone,
//! or asking another server than the account's own for something), load or run a program, change what
//! MailCraft later sends, trusts, loads or warns about, reach an account kept from agents, or
//! lose something with no Undo. When unsure, leave it asking.
//! `tests/agents/free.txt` lists those marked: a change to it is to be reviewed as one to a lock.

use serde_json::Value;

use crate::{CommandSpec, Session};

/// What AI agents may do with a command.
#[derive(Clone, Copy, Debug)]
pub enum AgentRule {
    /// The user is asked every time: every command not marked otherwise.
    Asks,
    /// Run without asking where the user always allows it: why that's safe whatever its params.
    Free(&'static str),
    /// The same, but only when this holds with these params, as things are; asked about else.
    FreeWhen(fn(&Session, &Value) -> bool, &'static str),
    /// The user's alone: why, as the agent is told.
    Never(&'static str),
}

/// What a command that begins a message puts in it ([`CommandSpec::agents_begin`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Begins {
    /// What its params give: whom it's to, its subject and text.
    Given,
    /// The message it answers or forwards.
    Answer,
}

/// Why the commands marked [`AgentRule::Free`] are, for those many share.
pub(crate) const READS: &str = "only reads what's on this computer: nothing is sent, changed or marked read";
pub(crate) const MOVES: &str = "moves about the window and opens no message: nothing is sent, changed or lost";
pub(crate) const LOOKS: &str = "changes only how the window looks, hides no warning, and is put back the same way";
pub(crate) const BEGINS: &str = "begins a message of the agent's own beside any the user is writing; sending it asks";
pub(crate) const OWN: &str = "in a message the agent began, unchanged by the user since; sending it asks";

impl CommandSpec {
    /// Agents may run it without asking, whatever its params: `why` it's safe
    /// ([`AgentRule::Free`]).
    pub const fn agents_free(mut self, why: &'static str) -> Self {
        self.agents = AgentRule::Free(why);
        self
    }
    /// Agents may run it without asking while `f` holds: `why` it's safe then
    /// ([`AgentRule::FreeWhen`]).
    pub const fn agents_free_when(mut self, f: fn(&Session, &Value) -> bool, why: &'static str) -> Self {
        self.agents = AgentRule::FreeWhen(f, why);
        self
    }
    /// It begins a message of the agent's own: free ([`BEGINS`]) but when that leaves an
    /// encrypted message's text in one that isn't to be ([`Session::agents_text_in_clear`]).
    /// Every command that begins one for an agent unasked is marked so.
    pub(crate) const fn agents_begin(mut self, with: Begins) -> Self {
        self.begins = Some(with);
        self.agents_free_when(|_, _| true, BEGINS)
    }
    /// Agents can't run it at all: `why`, as they're told ([`AgentRule::Never`]).
    pub const fn agents_never(mut self, why: &'static str) -> Self {
        self.agents = AgentRule::Never(why);
        self
    }
    /// Agents are asked before it runs, which is said where it was found to matter: the same as
    /// with no mark, and a mark that it's free beside this one doesn't count.
    pub const fn asks(mut self) -> Self {
        self.must_ask = true;
        self
    }

    /// Whether an agent's is asked about with `params`, as things are in `s` (as the agent's run
    /// sees it: [`Session::as_agent`]).
    pub fn agents_ask(&self, s: &Session, params: &Value) -> bool {
        match self.agents {
            _ if self.must_ask || s.agents_text_in_clear(self.id, params) => true,
            AgentRule::Free(_) => false,
            AgentRule::FreeWhen(holds, _) => !holds(s, params),
            AgentRule::Asks | AgentRule::Never(_) => true,
        }
    }

    /// Whether it acts on the message being written: every `compose.` command, one added later
    /// among them. An agent's acts on the agent's own ([`Session::agents_turn`]), names it as the
    /// user is asked, and is tied to it as it was then (GHSA-j6hp-9m89-5m2c).
    pub fn acts_on_message(&self) -> bool {
        self.id.starts_with("compose.")
    }

    /// Why agents may run it without asking, at least with some params; `None` when it's asked
    /// about every time (or never theirs to run).
    pub fn agents_free_why(&self) -> Option<&'static str> {
        match self.agents {
            AgentRule::Free(why) | AgentRule::FreeWhen(_, why) if !self.must_ask => Some(why),
            _ => None,
        }
    }

    /// Whether agents may run it without asking whatever its params.
    pub fn agents_always_free(&self) -> bool {
        !self.must_ask && matches!(self.agents, AgentRule::Free(_))
    }
}

/// The message being written is the agent's own ([`Session::agents_own`]).
pub(crate) fn own_message(s: &Session, _: &Value) -> bool {
    s.compose.as_ref().is_some_and(|c| s.agents_own(c))
}

/// [`own_message`], with no account kept from agents: who's found for a name may be known from
/// one.
pub(crate) fn own_message_all_seen(s: &Session, v: &Value) -> bool {
    own_message(s, v) && s.prefs.agents_hidden.is_empty()
}

/// [`own_message`], and what goes in it is given here: no file of this computer's, nor one the
/// window handed over for a command of the user's.
pub(crate) fn own_message_own_data(s: &Session, v: &Value) -> bool {
    own_message(s, v) && v.get("path").is_none() && v.get("handed").is_none()
}

/// The message being written that `id` names is the agent's own.
pub(crate) fn own_message_named(s: &Session, v: &Value) -> bool {
    let id = v.get("id").and_then(Value::as_u64);
    s.all_composes().any(|c| Some(c.id) == id && s.agents_own(c))
}
