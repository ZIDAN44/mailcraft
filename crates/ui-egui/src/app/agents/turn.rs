//! Which message an agent's command acts on, and what the user's dialogs are about
//! (GHSA-j6hp-9m89-5m2c, found in the twenty-seventh review): the agent's own message while its
//! command is asked about or run, the user's again after; and a dialog over a message being
//! written is about that message as it was when it opened, answered for no other.

use serde_json::Value;

use super::SHOWN;
use super::shown::{people, shown};
use crate::*;

/// A command's own lines, and the message they're about.
impl MailApp {
    /// `f` done with the message the agent's `command` acts on at hand, the user's brought back
    /// after ([`mailcraft_engine::Session::agents_turn`]).
    pub(super) fn in_agents_turn<R>(&mut self, command: &str, f: impl FnOnce(&mut Self) -> R) -> R {
        let turn = self.session.agents_turn(command);
        let before = std::mem::replace(&mut self.ui.agents.users_message, turn.was());
        let out = f(self);
        self.ui.agents.users_message = before;
        self.session.agents_turn_over(turn);
        out
    }

    /// The message a command on the one being written acts on, for every question about one to
    /// name it: its subject and whom it's to. The one named, for switching to one; each, for
    /// keeping them all.
    pub(super) fn described_message(&self, command: &str, params: &Value) -> Vec<String> {
        let s = &self.session;
        if !s.registry().get(command).is_some_and(|c| c.acts_on_message()) {
            return Vec::new();
        }
        let named = |c: &mailcraft_engine::Compose| {
            let subject = tf!("Subject: “{subject}”", subject = shown(&c.subject));
            let to = (!c.to.trim().is_empty()).then(|| tf!("To: {who}", who = people(&c.to)));
            std::iter::once(subject).chain(to).collect::<Vec<_>>()
        };
        match command {
            "compose.activate" => {
                let id = params.get("id").and_then(Value::as_u64);
                s.all_composes().find(|c| Some(c.id) == id).map(named).unwrap_or_default()
            }
            "compose.keepAll" => {
                let all: Vec<_> = s.all_composes().collect();
                let mut out: Vec<String> = all.iter().take(SHOWN).flat_map(|c| named(c)).collect();
                if all.len() > SHOWN {
                    out.push(tf!("And {count} more", count = all.len() - SHOWN));
                }
                out
            }
            _ => s.compose.as_ref().map(named).unwrap_or_default(),
        }
    }
}

impl Action {
    /// What a dialog asked for, done to the message it's `about` (none: to what's at hand),
    /// whichever one something done before it leaves at hand.
    pub(crate) fn all_for(about: Option<u64>, asked: Vec<Action>) -> impl Iterator<Item = Action> {
        asked.into_iter().map(move |a| match about {
            Some(id) => Action::ForCompose(id, Box::new(a)),
            None => a,
        })
    }
}

impl MailApp {
    /// The dialog open when it's about message `mine`, shown in that one's window: in no
    /// other's, which would do its answer to its own message (found in the twenty-eighth review:
    /// one over the user's message in the main window was drawn in every message's window, and
    /// Send anyway there sent that window's).
    pub(crate) fn dialog_in_window_of(&mut self, ctx: &egui::Context, mine: u64, acts: &mut Vec<Action>) {
        if self.dialog_message() != Some(mine) {
            return;
        }
        // Closed first when its message changed since it opened.
        self.dialog_keeps_to_its_message();
        let Some(mut d) = self.ui.dialog.take() else { return };
        if !d.for_compose() {
            self.ui.dialog = Some(d);
            return;
        }
        let t = self.ui.tokens;
        let mut asked = Vec::new();
        let keep = dialogs::show(ctx, &mut d, &self.session, &mut self.ui.pictures, &t, &mut asked);
        if !self.answers_its_message(&d, &mut asked) {
            return;
        }
        acts.extend(asked);
        if keep && self.ui.dialog.is_none() {
            self.ui.dialog = Some(d);
        }
    }

    /// A dialog about messages in the list is about those it opened on that are still there,
    /// looked at as the list changes; with none left it closes, said so.
    pub(crate) fn dialog_keeps_to_listed(&mut self) {
        self.follow_rekeyed();
        let Some(d) = self.ui.dialog.as_mut() else {
            self.ui.dialog_listed = None;
            return;
        };
        d.opened_on(&self.session);
        // One about a message's own window is looked at each time: its folder needn't be the one
        // listed, and changes on its server without the list changing (found in GHSA-j6hp-9m89-5m2c's
        // thirty-first review: it stayed open on a message that was gone). It's one look in memory.
        let listed = self.ui.dialog_listed.replace(self.session.revision) == Some(self.session.revision);
        if (listed && !d.on_a_window()) || d.keeps_to_listed(&mut self.session) {
            return;
        }
        self.ui.dialog = None;
        self.session.notice(tl!("The messages you chose aren't in the list any more."), true);
    }

    /// The message the dialog open over one is about.
    pub(crate) fn dialog_message(&self) -> Option<u64> {
        self.ui.dialog_about.as_ref().map(|was| was.id).or(self.ui.dialog_for)
    }

    /// What `d` asked for as it was answered, when its message is still what it was, to the
    /// last byte of its files. Else nothing of it is done and it closes, said so.
    pub(crate) fn answers_its_message(&mut self, d: &Dialog, asked: &mut Vec<Action>) -> bool {
        if asked.is_empty() || !d.asks_about_the_message() || self.ui.dialog_about.as_ref().is_none_or(|was| self.session.still_wholly(was)) {
            return true;
        }
        asked.clear();
        (self.ui.dialog, self.ui.dialog_for, self.ui.dialog_about) = (None, None, None);
        self.session.notice(tl!("The message changed after you were asked. Look it over, then try again."), true);
        false
    }

    /// Message `id` as it is now, for `d` about it: its files read through where it asks
    /// whether to send or close it.
    fn as_asked_about(&self, d: &Dialog, id: u64) -> Option<mailcraft_engine::WrittenAs> {
        if d.asks_about_the_message() { self.session.written_wholly_as(id) } else { self.session.written_as(id) }
    }

    /// Open `d` over message `id`, the one it's about (in its window when it has one).
    pub(crate) fn open_over(&mut self, d: Dialog, id: u64) {
        self.ui.dialog_about = self.as_asked_about(&d, id);
        self.ui.dialog_for = self.session.all_composes().find(|c| c.id == id).filter(|c| c.window).map(|c| c.id);
        self.ui.dialog = Some(d);
    }

    /// Open `d` over the message acted on now, where it's about one.
    pub(crate) fn open_over_this(&mut self, mut d: Dialog) {
        d.opened_on(&self.session);
        match self.session.compose.as_ref().map(|c| c.id).filter(|_| d.for_compose()) {
            Some(id) => self.open_over(d, id),
            None => (self.ui.dialog, self.ui.dialog_for, self.ui.dialog_about) = (Some(d), None, None),
        }
    }

    /// The dialog open over a message being written closes once that message is gone, and one
    /// that asks whether to send or close it once anything in it changed (found in the
    /// twenty-seventh review: Send there sent whichever message was written in its place).
    /// Looked at before it's drawn, so before it can be answered.
    pub(crate) fn dialog_keeps_to_its_message(&mut self) {
        let Some(d) = self.ui.dialog.as_ref().filter(|d| d.for_compose()) else {
            self.ui.dialog_about = None;
            return;
        };
        let asks = d.asks_about_the_message();
        let Some(was) = self.ui.dialog_about.as_ref() else {
            // Opened with no message named (a test's, the screens'): the one acted on now.
            let id = self.ui.dialog_for.or(self.session.compose.as_ref().map(|c| c.id));
            self.ui.dialog_about = id.and_then(|id| self.as_asked_about(d, id));
            return;
        };
        let there = self.session.all_composes().any(|c| c.id == was.id);
        if there && (!asks || self.session.still_as(was)) {
            return;
        }
        (self.ui.dialog, self.ui.dialog_for, self.ui.dialog_about) = (None, None, None);
        if there {
            self.session.notice(tl!("The message changed after you were asked. Look it over, then try again."), true);
        }
    }
}
