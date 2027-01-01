//! An AI agent's reading done away from the window's thread (issue #255). A search through every
//! folder, or twenty long messages, took up to several seconds there, frames the window couldn't
//! draw. What a tool needs of the session is taken as it begins ([`Session::agent_read_begin`]);
//! the mail is read and put together on any thread ([`AgentWork::run`]), touching the store alone;
//! and its answer is made back on the session ([`Session::agent_read_end`]). The CLI and the tests
//! do all three at once ([`Session::agent_read`]).

use std::panic::{AssertUnwindSafe, catch_unwind};

use super::*;

/// Whether the work goes on: false once it's no longer wanted, or took long enough. It then ends
/// with what it has, and says what it left.
pub type GoOn<'a> = &'a dyn Fn() -> bool;

/// Makes the answer, back on the session.
pub(super) type Answer = Box<dyn FnOnce(&mut Session) -> Result<Value, String> + Send>;

/// What a tool's reading comes to, as it begins.
pub enum AgentReading {
    /// Read already.
    Read(Result<Value, String>),
    /// To be run, on any thread, and given back to [`Session::agent_read_end`].
    Work(AgentWork),
}

/// Reading that takes longer than a frame may.
pub struct AgentWork {
    run: Box<dyn FnOnce(GoOn<'_>) -> Answer + Send>,
    of: Of,
}

/// What agents read as the work began.
#[derive(Clone)]
struct Of {
    /// The accounts kept from them.
    kept: Vec<String>,
    /// Those they read: mail of one removed since could be in it.
    accounts: Vec<String>,
}

/// What the work came to.
pub struct AgentWorked {
    answer: Option<Answer>,
    of: Of,
}

impl AgentWork {
    /// Do it, for as long as `go_on` says. A panic (hostile mail a parser trips on) fails this
    /// reading alone.
    pub fn run(self, go_on: GoOn<'_>) -> AgentWorked {
        let AgentWork { run, of } = self;
        let answer = catch_unwind(AssertUnwindSafe(|| run(go_on))).ok();
        if answer.is_none() {
            log::error!("an AI agent's reading failed part-way");
            crate::session::PANICS_CAUGHT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
        AgentWorked { answer, of }
    }
}

impl Session {
    /// `run` as an agent's work, seeing what agents see now.
    pub(super) fn agent_work(&self, run: impl FnOnce(GoOn<'_>) -> Answer + Send + 'static) -> AgentReading {
        let accounts = self.accounts.iter().map(|a| a.config.id.clone()).filter(|a| self.agent_sees(a)).collect();
        AgentReading::Work(AgentWork { run: Box::new(run), of: Of { kept: self.prefs.agents_hidden.clone(), accounts } })
    }

    /// The answer `worked` came to. An account kept from agents, or removed, since it
    /// began could be in it: then there's none, and it's asked again.
    pub fn agent_read_end(&mut self, worked: AgentWorked) -> Result<Value, String> {
        let AgentWorked { answer, of } = worked;
        if of.kept != self.prefs.agents_hidden || !of.accounts.iter().all(|a| self.account(a).is_some()) {
            return Err("which accounts AI agents read changed meanwhile: ask again".into());
        }
        answer.ok_or("it couldn't be read: something in it stopped the reading")?(self)
    }

    /// Run the agents' tool `tool` with `args`: what it read, or why it couldn't. An account kept
    /// from agents is left out of all of it, as if it weren't there.
    pub fn agent_read(&mut self, tool: &str, args: &Value) -> Result<Value, String> {
        self.agent_read_while(tool, args, &|| true)
    }

    /// [`Session::agent_read`] for as long as `go_on` says.
    pub fn agent_read_while(&mut self, tool: &str, args: &Value, go_on: GoOn<'_>) -> Result<Value, String> {
        match self.agent_read_begin(tool, args) {
            AgentReading::Read(read) => read,
            AgentReading::Work(work) => {
                let worked = work.run(go_on);
                self.agent_read_end(worked)
            }
        }
    }

    /// Why nothing of `account` can be read now, when it can't: its data file is being compacted.
    pub(super) fn agent_cant_read(&self, account: &str) -> Option<&'static str> {
        self.compaction.exclusive(account).then_some("its data file is being compacted: ask again in a few minutes")
    }
}
