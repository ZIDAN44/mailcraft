//! What agents asked and what came of it, noted for File › Info and for the next start (issue
//! #553, [`record`]).

use mailcraft_engine::agents::{AGENT_TOOLS, record};
use record::{Line, Outcome, Record};
use serde_json::Value;

use super::{addresses, shown, unsaid};
use crate::*;

/// The tools the window answers itself, beside the engine's.
const WINDOWS_OWN: [&str; 2] = ["inspect", "screenshot"];

/// The record as the window has it.
#[derive(Default)]
pub(crate) struct Noted {
    pub(crate) record: Record,
    /// When MailCraft started: this time's section.
    pub(crate) started: i64,
    /// Noted since the record was last handed over to be written.
    changed: bool,
}

/// As File › Info says it.
pub(crate) fn outcome_text(outcome: &Outcome) -> String {
    match outcome {
        Outcome::Read => tl!("Looked, changed nothing").to_string(),
        Outcome::Allowed => tl!("Ran, you allowed it").to_string(),
        Outcome::Unasked => tl!("Ran without asking you").to_string(),
        Outcome::Denied => tl!("You didn't allow it").to_string(),
        Outcome::Failed(why) => tf!("Didn't run: {why}", why = why),
    }
}

impl MailApp {
    /// Note what an agent asked with `params`, and what came of it: secrets covered, hidden
    /// characters marked, the text written in them left out.
    pub(super) fn agent_log(&mut self, what: &str, params: &Value, outcome: Outcome) {
        let known = AGENT_TOOLS.iter().any(|t| t.name == what) || WINDOWS_OWN.contains(&what) || self.session.registry().get(what).is_some();
        let params = record::params_kept(&unsaid::covered(&addresses::params(params)));
        let outcome = match outcome {
            Outcome::Failed(why) => Outcome::Failed(shown::shown(&why)),
            o => o,
        };
        let at = self.session.clock.now;
        let noted = &mut self.ui.agents.noted;
        if noted.started == 0 {
            noted.started = at;
        }
        noted.record.note(
            (noted.started, false),
            Line { at, agent: self.ui.agents.by.clone(), what: shown::shown(what), params: shown::shown_most(&params), outcome },
            known,
        );
        noted.changed = true;
    }

    /// The record kept from the last times MailCraft was open, as it starts.
    pub fn agents_record_kept(&mut self, mut record: Record) {
        let now = self.session.clock.now;
        let had = record.count();
        record.trim(now);
        // What's too old goes from the disk too, though no agent does anything this time.
        let changed = record.count() != had;
        // What was noted with MailCraft closed is as the agent wrote it.
        for l in record.sections.iter_mut().filter(|s| s.closed).flat_map(|s| &mut s.lines) {
            (l.agent, l.what, l.params) = (shown::shown_name(&l.agent), shown::shown(&l.what), shown::shown_most(&l.params));
            if let Outcome::Failed(why) = &mut l.outcome {
                *why = shown::shown(why);
            }
        }
        self.ui.agents.noted = Noted { record, started: now, changed };
    }

    /// The record to write, when an agent did something since the last call.
    pub fn agents_record_changed(&mut self) -> Option<&Record> {
        let noted = &mut self.ui.agents.noted;
        std::mem::take(&mut noted.changed).then_some(&noted.record)
    }

    /// What agents asked, the newest last.
    pub fn agents_log(&self) -> impl Iterator<Item = &Line> {
        self.ui.agents.noted.record.sections.iter().flat_map(|s| &s.lines)
    }
}
