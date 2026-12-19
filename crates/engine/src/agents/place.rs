//! The message an AI agent writes in, apart from the one the user does (GHSA-j6hp-9m89-5m2c,
//! found in the twenty-seventh review: there was one message acted on, the user's and the
//! agent's alike. An agent's new one took the place of the one the user was writing, and the
//! dialog open over that one sent it; its draft thrown away, the user's came back in its place
//! and the agent's next command changed that).
//!
//! An agent's command on the message being written acts on the agent's own: the one it last
//! began, opened or switched to. With none (or that one gone), on the one the user writes. As it
//! ends, the user's is the one acted on again, where it was.

use crate::Session;

/// The message acted on before an agent's command ([`Session::agents_turn`]), to come back after.
#[derive(Debug)]
#[must_use]
pub struct AgentsTurn {
    was: Option<u64>,
    /// The agent's own was brought to the front for it.
    moved: bool,
}

impl AgentsTurn {
    /// The message acted on before: the user's.
    pub fn was(&self) -> Option<u64> {
        self.was
    }
}

impl Session {
    /// The agent's message is the one acted on while its command `id` is asked about or run,
    /// when that's a command on the message being written. [`Session::agents_turn_over`] ends it.
    pub fn agents_turn(&mut self, id: &str) -> AgentsTurn {
        let was = self.compose.as_ref().map(|c| c.id);
        let on_message = || self.registry().get(id).is_some_and(|c| c.acts_on_message());
        let at = self.agents_at.filter(|at| Some(*at) != was && on_message());
        AgentsTurn { was, moved: at.is_some_and(|at| self.activate_compose(at)) }
    }

    /// The message acted on before an agent's command is again, if it's still there: whatever
    /// the command began or opened stays beside it. One that was the agent's own gives way to
    /// what the agent began after it.
    pub fn agents_turn_over(&mut self, turn: AgentsTurn) {
        if self.compose.as_ref().map(|c| c.id) == turn.was {
            return;
        }
        match turn.was {
            Some(id) => {
                if turn.moved || self.all_composes().any(|c| c.id == id && !self.agents_own(c)) {
                    self.activate_compose(id);
                }
            }
            None if turn.moved => self.composes.extend(self.compose.take()),
            None => {}
        }
    }

    /// Which message the agent writes in, after a command of its: the one it began (made new
    /// since `given`, the last id given before it ran), else the one acted on now, when that
    /// isn't the one before (`was`). With none acted on now, it stays where it was (found in the
    /// twenty-eighth review: opening a message put the user's away, and the agent's place with it).
    pub(super) fn note_agents_place(&mut self, was: Option<u64>, given: u64) {
        let begun = self.all_composes().map(|c| c.id).filter(|id| *id > given).max();
        let now = self.compose.as_ref().map(|c| c.id).filter(|now| Some(*now) != was);
        self.agents_at = begun.or(now).or(self.agents_at);
    }

    /// Whether a message other than `by` is written in the main window already and stays there:
    /// an agent's is then written in a window of its own, never in its place, nor behind it. Only
    /// an agent's own gives way, while it's the one acted on (found in the twenty-eighth review:
    /// with the user's at hand in its window, an agent's second hid its first).
    pub(crate) fn main_window_taken(&self, by: u64) -> bool {
        let gives_way = |c: &crate::Compose| self.agents_own(c) && self.compose.as_ref().is_some_and(|now| now.id == c.id);
        self.all_composes().any(|c| c.id != by && !c.window && !gives_way(c))
    }
}
