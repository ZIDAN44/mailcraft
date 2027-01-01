//! What AI agents read, away from the window's thread (issue #255): a search through every folder
//! or twenty long messages took up to several seconds there, frames the window didn't draw. Each
//! runs on the agents' lane, one after another, and is answered once it's back; where there's no
//! lane (the tests) it's read at once. One that takes long ends with what it has by then, and says
//! what it left.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use mailcraft_engine::agents::{AgentReading, AgentWork, AgentWorked};

use super::*;
use crate::lock;

/// The most readings under way or waiting at once; past that, one is refused.
const READS_MAX: usize = 8;
/// How long one reads, in seconds, before it's to end with what it has.
const READ_FOR: i64 = 20;
/// How long after it began one that didn't end is answered without it, in seconds: before the
/// channel says it's still running.
const READ_GIVEN_UP: i64 = 50;

/// A reading under way.
struct Under {
    ticket: u64,
    tool: String,
    args: Value,
    by: String,
    /// Not handed to the lane yet.
    work: Option<AgentWork>,
    /// Its turn on the lane came, and when that was seen.
    began: Arc<AtomicBool>,
    since: Option<i64>,
    /// It's to end: it took long enough, or nobody waits for it.
    ends: Arc<AtomicBool>,
}

#[derive(Default)]
pub(super) struct Reads {
    under: Vec<Under>,
    done: Arc<Mutex<Vec<(u64, AgentWorked)>>>,
}

impl MailApp {
    /// The agents' tool `tool` run with `args`: at once where it's quick or there's no lane for
    /// it, else answered later under its ticket.
    pub(super) fn agent_reads(&mut self, tool: &str, args: Value) -> AgentAnswer {
        let work = match self.session.agent_read_begin(tool, &args) {
            AgentReading::Read(read) => return AgentAnswer::Now(self.agent_read_noted(tool, &args, read)),
            AgentReading::Work(work) => work,
        };
        if !self.services.has_background() {
            let read = self.session.agent_read_end(work.run(&|| true));
            return AgentAnswer::Now(self.agent_read_noted(tool, &args, read));
        }
        if self.ui.agents.reads.under.len() >= READS_MAX {
            let read = Err(format!("{READS_MAX} readings are under way already: ask again once one is answered"));
            return AgentAnswer::Now(self.agent_read_noted(tool, &args, read));
        }
        let ticket = self.agent_ticket();
        let by = self.ui.agents.by.clone();
        let under = Under { ticket, tool: tool.into(), args, by, work: Some(work), began: Arc::default(), since: None, ends: Arc::default() };
        self.ui.agents.reads.under.push(under);
        AgentAnswer::Asking(ticket)
    }

    fn agent_read_noted(&mut self, tool: &str, args: &Value, read: Result<Value, String>) -> Result<Value, String> {
        let outcome = read.as_ref().map_or_else(|e| Outcome::Failed(addresses::why(e, args)), |_| Outcome::Read);
        self.agent_log(tool, args, outcome);
        read
    }

    /// The readings asked for since the last call go to the lane, which wakes the window as each
    /// is done.
    pub fn agents_reads_begin(&mut self, ctx: &egui::Context) {
        let reads = &mut self.ui.agents.reads;
        for under in &mut reads.under {
            let Some(work) = under.work.take() else { continue };
            let (ticket, began, ends, done, ctx) = (under.ticket, under.began.clone(), under.ends.clone(), reads.done.clone(), ctx.clone());
            let cancelled = ends.clone();
            let run = Box::new(move || {
                // Nobody waits for it any more: asked for and cancelled over and over, they'd keep
                // every other reading waiting.
                if ends.load(Ordering::Acquire) {
                    return;
                }
                began.store(true, Ordering::Release);
                let worked = work.run(&|| !ends.load(Ordering::Acquire));
                lock(&done).push((ticket, worked));
                crate::wake(&ctx);
            });
            // (No thread to run it on after all: here.)
            if let Err(work) = self.services.background(Lane::Agents, Work { run, cancelled, first: false }) {
                (work.run)();
            }
        }
    }

    /// The readings that are done answered; one that took long enough told to end, and one that
    /// didn't then answered without it.
    pub(super) fn agents_reads_done(&mut self) {
        if self.ui.agents.reads.under.is_empty() {
            // (One nobody waits for any more.)
            lock(&self.ui.agents.reads.done).clear();
            return;
        }
        self.services.tend_background();
        let done = std::mem::take(&mut *lock(&self.ui.agents.reads.done));
        for (ticket, worked) in done {
            let Some(i) = self.ui.agents.reads.under.iter().position(|u| u.ticket == ticket) else { continue };
            let under = self.ui.agents.reads.under.remove(i);
            let read = if self.session.prefs.agents { self.session.agent_read_end(worked) } else { Err(AGENTS_OFF.into()) };
            self.agent_read_answered(under, read);
        }
        let now = self.session.clock.now;
        let mut given_up = Vec::new();
        for under in std::mem::take(&mut self.ui.agents.reads.under) {
            let mut under = under;
            if under.since.is_none() && under.began.load(Ordering::Acquire) {
                under.since = Some(now);
            }
            let took = under.since.map_or(0, |since| now.saturating_sub(since));
            if took >= READ_FOR {
                under.ends.store(true, Ordering::Release);
            }
            if took >= READ_GIVEN_UP {
                given_up.push(under);
            } else {
                self.ui.agents.reads.under.push(under);
            }
        }
        for under in given_up {
            self.agent_read_answered(under, Err("it took too long to read: ask for less at once".into()));
        }
    }

    /// A test's: the readings handed over have begun, as one the lane never comes back from.
    #[cfg(test)]
    pub(crate) fn agents_reads_started_for_test(&mut self) {
        self.ui.agents.reads.under.iter().for_each(|u| u.began.store(true, Ordering::Release));
    }

    fn agent_read_answered(&mut self, under: Under, read: Result<Value, String>) {
        self.ui.agents.by.clone_from(&under.by);
        let read = self.agent_read_noted(&under.tool, &under.args, read);
        self.ui.agents.decided.push((under.ticket, read));
    }
}

impl Reads {
    /// The reading under `ticket` isn't waited for any more: whether it was.
    pub(super) fn withdraw(&mut self, ticket: u64) -> bool {
        let Some(i) = self.under.iter().position(|u| u.ticket == ticket) else { return false };
        self.under.remove(i).ends.store(true, Ordering::Release);
        true
    }

    /// None is waited for any more: their tickets.
    pub(super) fn withdraw_all(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.under)
            .into_iter()
            .map(|u| {
                u.ends.store(true, Ordering::Release);
                u.ticket
            })
            .collect()
    }
}
