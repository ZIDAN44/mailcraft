//! The session: Undo Send (issue #135). A message sent waits in the Outbox for the seconds
//! File › Options › Mail sets, as Outlook's delay rule and its Undo Send hold it, and Undo takes
//! it back into the form, as it was written, before it goes; then it goes as Delay Delivery's
//! do ([`Session::flush_due_outbox`]).

use super::*;

/// The most seconds a message can be held to be undone.
pub const UNDO_SEND_MAX: u32 = 60;
/// Messages held to be undone at once at most; the oldest beyond goes without its Undo.
const HOLDS_MAX: usize = 8;

/// A message waiting in the Outbox to be undone: as it was written, to open as it was.
#[derive(Clone, Debug)]
pub struct UndoHold {
    pub account: String,
    pub id: u64,
    /// When it goes.
    pub until: i64,
    pub compose: Compose,
}

impl Session {
    /// When a message sent now goes, held for Undo Send; `None` when it isn't held: Undo Send
    /// off, an account with no server (the sample's), or one held already by Delay Delivery.
    pub(super) fn undo_hold_until(&self, c: &Compose, local: bool) -> Option<i64> {
        let secs = self.prefs.undo_send_secs.min(UNDO_SEND_MAX);
        let delayed = c.send_after.is_some_and(|at| at > self.clock.now);
        (secs > 0 && !local && !delayed).then(|| self.clock.now.saturating_add(i64::from(secs)))
    }

    /// Keep `c` as it was written, to be undone until `until`.
    pub(super) fn hold_for_undo(&mut self, c: &Compose, until: i64) {
        if self.undo_holds.len() >= HOLDS_MAX {
            self.undo_holds.remove(0);
        }
        self.undo_holds.push(UndoHold { account: c.account.clone(), id: c.id, until, compose: c.clone() });
    }

    /// The messages that can still be undone, the newest last.
    pub fn undo_holds(&self) -> impl Iterator<Item = &UndoHold> {
        let now = self.clock.now;
        self.undo_holds.iter().filter(move |h| h.until > now && !self.flushed.contains(&h.id))
    }

    /// Those past their time are let go: they're on their way.
    pub(crate) fn undo_holds_due(&mut self) {
        let now = self.clock.now;
        self.undo_holds.retain(|h| h.until > now);
    }

    /// Take a message held to be undone (`id`, else the newest) out of the Outbox and open it
    /// again as it was written, before it goes; refused once it's on its way.
    pub fn undo_send(&mut self, id: Option<u64>) -> CmdResult {
        self.undo_send_reaches(id)?;
        let Some(at) = self.undo_hold_at(id) else { return Err(CmdError::Failed("there's no message to undo".into())) };
        let gone = self.undo_holds.get(at).is_none_or(|h| h.until <= self.clock.now || self.flushed.contains(&h.id));
        if gone {
            self.undo_holds.remove(at);
            return Err(CmdError::Failed("it has already gone".into()));
        }
        let store = self.store.clone().ok_or_else(|| CmdError::Failed("no mail cache".into()))?;
        let Some((account, held)) = self.undo_holds.get(at).map(|h| (h.account.clone(), h.id)) else {
            return Err(CmdError::Failed("there's no message to undo".into()));
        };
        // Its Undo and its watch go once it's out: left there, it still waits, as it did (found
        // in the thirty-sixth review).
        let raw = store.outbox_raw(&account, held);
        store.outbox_remove(&account, held).map_err(|e| CmdError::Failed(format!("it couldn't be taken out of the Outbox: {e}")))?;
        let hold = self.undo_holds.remove(at);
        // Not watched for a reply under the Message-ID it won't go with; its follow-up stays
        // with it, as written (issue #297).
        if let Some(raw) = raw {
            self.take_watch(&mime::written_message_id(&raw));
        }
        // The Replied or Forwarded flag it owed its original goes back with it, for when it's sent.
        if self.pending_marks.remove(&hold.id).is_some() {
            self.save_pending_marks();
        }
        // Another message from here on: were the one taken back going all the same, how that
        // went would be said of this one (found in the thirty-fifth review).
        // Nor is a save of it still on its way as it was sent this one's: that said done found no
        // message, and this one never saved on its own again (found in the thirty-sixth).
        let id = self.fresh_id();
        let mut c = Compose {
            id,
            on_its_way: None,
            saves: 0,
            saved_as: None,
            saved_at: None,
            unlisted: false,
            autosave: AutoSave::default(),
            ..hold.compose
        };
        // Its copy in Drafts went as it was sent: a new one is saved as it's written again.
        c.draft_id.clear();
        // So nothing has it as it is any more: it's something written, whatever it was saved as
        // before (found in the twenty-seventh review: unchanged since that save, the next New
        // mail dropped it, with no copy left anywhere).
        c.kept_nowhere();
        c.sending = false;
        c.error = None;
        // The user's message, back: never an AI agent's to throw away unasked.
        c.reopened = true;
        let id = c.id;
        // What was kept of it here went as it was sent, and its saves' refusals aren't of this
        // one's (found in the thirty-sixth review: saved encrypted again, it still counted as
        // kept on this computer alone).
        (c.unsealed_here, c.refused_with) = (false, 0);
        self.open_compose(c);
        self.after_outbox_change();
        Ok(serde_json::json!({ "compose": id }))
    }

    /// Where among those held is the one `outbox.undoSend` takes back: `id`'s, else the newest
    /// that can still be undone (found in the thirty-sixth review: one sent since with Send now
    /// stood in the way of those before it). With none that can, the newest, said to have gone.
    /// An AI agent's takes none of an account kept from agents (found in the thirty-seventh).
    fn undo_hold_at(&self, id: Option<u64>) -> Option<usize> {
        match id.or_else(|| self.undo_holds().filter(|h| self.reaches(&h.account)).last().map(|h| h.id)) {
            Some(id) => self.undo_holds.iter().rposition(|h| h.id == id && self.reaches(&h.account)),
            None => self.undo_holds.iter().rposition(|h| self.reaches(&h.account)),
        }
    }

    /// Refused: an AI agent's `outbox.undoSend` naming a message (`id`) of an account kept from
    /// agents, as any command naming one is.
    pub(crate) fn undo_send_reaches(&self, id: Option<u64>) -> Result<(), CmdError> {
        match self.undo_holds.iter().find(|h| Some(h.id) == id && !self.reaches(&h.account)) {
            Some(h) => Err(CmdError::Params(format!("the account `{}` is kept from AI agents", h.account))),
            None => Ok(()),
        }
    }

    /// The message an AI agent's `outbox.undoSend` with `id` takes back, as it was written: for
    /// the question to name it (found in the twenty-first review), and to bind it to.
    pub fn undo_hold(&self, id: Option<u64>) -> Option<&UndoHold> {
        // As its run finds it, whoever asks.
        let at = self.as_agent().undo_hold_at(id)?;
        self.undo_holds.get(at)
    }

    /// Closing: every message held to be undone goes now rather than at the next start; `true`
    /// when one was, and is asked to be sent.
    pub fn release_undo_holds(&mut self) -> bool {
        let held: Vec<u64> = self.undo_holds.drain(..).map(|h| h.id).collect();
        if held.is_empty() {
            return false;
        }
        let now = self.clock.now;
        let store = self.store.clone();
        for (account, item) in self.outbox.iter_mut().filter(|(_, i)| held.contains(&i.id) && i.not_before > now) {
            item.not_before = now;
            if let Some(store) = &store
                && let Err(e) = store.outbox_update(account, item)
            {
                log::warn!("the Outbox couldn't let a message go: {e}");
            }
        }
        self.flush_due_outbox();
        true
    }
}
