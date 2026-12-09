//! The session: each message being written saved in Drafts on its own every few minutes while
//! it changes (issue #327), as Outlook saves items not sent yet, so a computer that loses its
//! power, or MailCraft ended hard, loses a few minutes of it at most. Quietly: the message says
//! when it was saved, beside Save draft, and a save is said only when it couldn't keep it.

use super::*;

/// The most minutes between saves, as Outlook's setting goes (1 to 99).
pub const SAVE_DRAFTS_MAX: u32 = 99;

/// What saving a message on its own keeps between looks at it ([`Session::save_drafts_due`]):
/// the session's bookkeeping, not the message, so two messages alike are alike whatever it says
/// (a message checked to have stayed as it was, a frame on, had been looked at meanwhile).
#[derive(Clone, Debug, Default)]
pub struct AutoSave {
    /// When it's next looked at (Unix seconds, the session's clock): saved then if it changed
    /// since it was last saved.
    pub(crate) at: Option<i64>,
    /// The saves of it on their way to a server were all made on its own: their end is said in
    /// the message (Saved 10:42), not as a notice, nor where the draft went.
    pub(crate) quiet: bool,
    /// A save of its own couldn't keep it, and that was said: said once, until a save keeps it.
    pub(crate) failed: bool,
}

impl PartialEq for AutoSave {
    fn eq(&self, _: &AutoSave) -> bool {
        true
    }
}

impl Eq for AutoSave {}

impl Session {
    /// Each message being written that changed since it was last saved, saved as a draft once
    /// its time comes: every `prefs.save_drafts_minutes` (3 unless set; 0: never), counted from
    /// when it was first looked at, then from each look. Not one being sent; nor one whose save
    /// is still on its way (two saves of it at once could make two drafts, #53: the next look
    /// saves what changed since); nor one of no account (kept as MailCraft closes). Called each
    /// frame ([`Session::tick`]), cheap when none is due: the clock is the session's, set by the
    /// app, so the browser's build reads none of its own.
    pub(crate) fn save_drafts_due(&mut self) {
        let every = i64::from(self.prefs.save_drafts_minutes.min(SAVE_DRAFTS_MAX)) * 60;
        // Off: turned on again, each is counted from then.
        if every == 0 {
            for c in self.compose.iter_mut().chain(self.composes.iter_mut()) {
                c.autosave.at = None;
            }
            return;
        }
        let now = self.clock.now;
        let next = now.saturating_add(every);
        // Due, or never looked at, or set further than the setting now says (the clock put back,
        // the setting shortened): those are counted from now.
        let looked_at = |c: &Compose| c.autosave.at.is_none_or(|at| at <= now || at > next);
        if !self.all_composes().any(looked_at) {
            return;
        }
        self.each_compose(|s| s.save_draft_if_due(now, next));
    }

    /// [`Session::save_drafts_due`] for the message being written now.
    fn save_draft_if_due(&mut self, now: i64, next: i64) {
        let Some(c) = self.compose.as_mut() else { return };
        let due = c.autosave.at.is_some_and(|at| at <= now);
        if due || c.autosave.at.is_none_or(|at| at > next) {
            c.autosave.at = Some(next);
        }
        if !due {
            return;
        }
        let Some(c) = self.compose.as_ref() else { return };
        if c.sending || c.saves > 0 || self.account(&c.account).is_none() || !self.written(c) {
            return;
        }
        if let Err(e) = self.save_draft_as(true) {
            self.saved_on_its_own_failed(&e.to_string());
        }
    }

    /// A save made on its own couldn't keep the message being written (`e`): said once, until a
    /// save keeps it (every few minutes would be a notice each time, as a disk stays full).
    fn saved_on_its_own_failed(&mut self, e: &str) {
        let Some(c) = self.compose.as_mut() else { return };
        if std::mem::replace(&mut c.autosave.failed, true) {
            log::info!("{}: a draft saved on its own wasn't kept: {e}", c.account);
            return;
        }
        self.notice(format!("The message being written couldn't be saved in Drafts: {e}"), true);
    }
}
