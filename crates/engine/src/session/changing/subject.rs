//! The session: a message's subject changed (issue #392), as Outlook lets one be changed to keep
//! mail in order (a prefix, a clearer name). A change like a flag ([`Op::SetSubject`]): shown at
//! once, kept here, made on the server when it can be. IMAP and JMAP servers keep a message as it
//! came, so there it's replaced by a copy with the new subject, under a new key
//! ([`Event::Replaced`]): what pointed at the message (the selection, the message open, its
//! window, Undo) follows it. Exchange and Microsoft 365 change it where it is.
//!
//! An encrypted message's subject outside is what's changed. One whose header fields are protected
//! (RFC 9788) shows the subject inside instead, which a subject written outside by anyone on the
//! way mustn't replace: what was changed here is remembered ([`EDITED`]), and shown while the
//! subject outside is still it.

use super::*;

/// The subjects changed here, by message, with the one each had before (an account's document).
const EDITED: &str = "edited-subjects.json";
/// How many are remembered: the oldest go first.
const EDITED_MAX: usize = 2000;
/// How many messages whose subject was changed here are remembered until the server says where
/// each went ([`Session::subject_sent`]): the oldest go first.
const SENT_MAX: usize = 256;

/// A subject changed here: the message (its Message-ID, else [`key_tag`]), the subject given it
/// and the one it had before the first change.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
struct Edited {
    message: String,
    subject: String,
    before: String,
}

/// How a message without a Message-ID is named in [`EDITED`]: a NUL first, which no Message-ID
/// has, then where it is.
fn key_tag(key: &MessageKey) -> String {
    format!("\0{}\0{}:{}", key.folder, key.validity, key.uid)
}

impl Session {
    /// A message as its folder's list keeps it: in the list on view, else its folder's.
    fn kept_summary(&mut self, key: &MessageKey) -> Option<SharedSummary> {
        if let Some(m) = self.index_of(key).and_then(|i| self.list.get(i)) {
            return Some(m.clone());
        }
        self.folder_state(&key.account, &key.folder).messages.iter().find(|m| m.key == *key).cloned()
    }

    /// Why message `key`'s subject can't be changed; `None` when it can.
    pub fn subject_refused(&mut self, key: &MessageKey) -> Option<String> {
        if key.folder == OUTBOX {
            return Some("a message waiting to be sent is changed where it's written".into());
        }
        let Some(m) = self.kept_summary(key) else { return Some("the message isn't here any more".into()) };
        self.subject_refused_for(key, &m)
    }

    /// Why message `key`, listed as `m`, can't have its subject changed; `None` when it can.
    pub fn subject_refused_for(&self, key: &MessageKey, m: &Summary) -> Option<String> {
        if key.folder == OUTBOX {
            return Some("a message waiting to be sent is changed where it's written".into());
        }
        if m.flags.draft || self.folder(&key.account, &key.folder).is_some_and(|f| f.role == FolderRole::Drafts) {
            return Some("a draft's subject is changed where it's written".into());
        }
        None
    }

    /// Give message `key` the subject `subject` (made one line, [`mime::clean_subject`]); Undo
    /// puts back the one it had.
    pub fn edit_subject(&mut self, key: MessageKey, subject: &str) -> CmdResult {
        if let Some(why) = self.subject_refused(&key) {
            return Err(CmdError::Disabled(why));
        }
        let subject = mime::clean_subject(subject);
        let was = self.kept_summary(&key).map(|m| m.subject.clone()).unwrap_or_default();
        if subject == was {
            return Ok(serde_json::json!({ "subject": subject, "changed": false }));
        }
        self.set_subject(key.clone(), subject.clone(), was.clone())?;
        self.remember(Undo::Subject { key, subject: was });
        Ok(serde_json::json!({ "subject": subject, "changed": true }))
    }

    /// The change made: in the lists here at once, on the server when it can be.
    fn set_subject(&mut self, key: MessageKey, subject: String, was: String) -> Result<(), CmdError> {
        // A data file's import writes its account's lists (and goes on writing them).
        self.import_holds(&key.account)?;
        let account = key.account.clone();
        // Remembered first: shown at once by it (a message whose subject inside is shown).
        self.note_edited(&key, &subject, &was);
        let made = self.apply_op_checked(&account, Op::SetSubject { key: key.clone(), subject: subject.clone(), was: was.clone() });
        if made.is_ok() && !self.subject_sent.contains(&key) {
            if self.subject_sent.len() >= SENT_MAX {
                self.subject_sent.pop_front();
            }
            self.subject_sent.push_back(key.clone());
        }
        // Not made here (a source kept here that couldn't be rewritten): the list is as it was,
        // and so is the message open.
        if made.is_err() {
            self.note_edited(&key, &was, &subject);
            self.subject_shown(&key, &was);
        }
        made.map_err(CmdError::Failed)
    }

    /// Message `key` given the subject `subject` here, where it had `was`: remembered with the one
    /// it had before the first change. Not remembered when the account's document can't be read
    /// (a damaged one is never written over).
    pub(crate) fn note_edited(&mut self, key: &MessageKey, subject: &str, was: &str) {
        let Some(m) = self.kept_summary(key) else { return };
        let Some(store) = self.store.clone() else { return };
        let message = if m.message_id.is_empty() { key_tag(key) } else { m.message_id.clone() };
        let mut list: Vec<Edited> = match store.load_account_doc(&key.account, EDITED) {
            Ok(list) => list,
            Err(e) => return log::warn!("{EDITED}: {e}"),
        };
        let before = list.iter().find(|e| e.message == message).map_or_else(|| was.to_string(), |e| e.before.clone());
        list.retain(|e| e.message != message);
        list.push(Edited { message, subject: subject.to_string(), before });
        if let Some(over) = list.len().checked_sub(EDITED_MAX) {
            list.drain(..over);
        }
        if let Err(e) = store.save_account_doc(&key.account, EDITED, &list) {
            log::warn!("{EDITED}: {e}");
        }
    }

    /// What was changed here for message `key`: (the subject given it, the one it had before).
    fn edited(&mut self, key: &MessageKey) -> Option<(String, String)> {
        let m = self.kept_summary(key)?;
        let message = if m.message_id.is_empty() { key_tag(key) } else { m.message_id.clone() };
        let list: Vec<Edited> = self.store.as_ref()?.load_account_doc(&key.account, EDITED).ok()?;
        list.into_iter().find(|e| e.message == message).map(|e| (e.subject, e.before))
    }

    /// A message without a Message-ID replaced by a copy: what was changed here follows it.
    fn edited_follows(&mut self, from: &MessageKey, to: &MessageKey) {
        let Some(store) = self.store.clone() else { return };
        let Ok(mut list) = store.load_account_doc::<Vec<Edited>>(&from.account, EDITED) else { return };
        let (was, now) = (key_tag(from), key_tag(to));
        let Some(e) = list.iter_mut().find(|e| e.message == was) else { return };
        e.message = now;
        if let Err(e) = store.save_account_doc(&from.account, EDITED, &list) {
            log::warn!("{EDITED}: {e}");
        }
    }

    /// The message open, gone from the list, and its copy listed in its place: one whose subject
    /// was changed here and sent, whose copy the server hasn't said yet ([`Event::Replaced`]), by
    /// its Message-ID in the same folder.
    pub(crate) fn copy_listed(&self) -> Option<(MessageKey, MessageKey)> {
        let r = self.reading.as_ref().filter(|r| self.search.is_none() && !self.listed(&r.key))?;
        let from = &r.key;
        if !self.subject_sent.contains(from) {
            return None;
        }
        let id = r.parsed.as_ref().map(|p| p.message_id.trim_matches(['<', '>']))?;
        if id.is_empty() {
            return None;
        }
        let same = |m: &str| m.trim_matches(['<', '>']) == id;
        let copy =
            self.list.iter().find(|m| m.key.account == from.account && m.key.folder == from.folder && m.key != *from && same(&m.message_id))?;
        Some((from.clone(), copy.key.clone()))
    }

    /// The subject to show for message `key` instead of `shown`, the one its source says
    /// (`protected`: the one protected inside, RFC 9788): one changed here, waiting for the
    /// server or made; `None` to show `shown`.
    pub(crate) fn subject_instead(&mut self, key: &MessageKey, shown: &str, protected: bool) -> Option<String> {
        let edited = if protected { self.edited(key) } else { None };
        if let Some(waiting) = self.subject_waiting(key, shown) {
            // Put back to the one it had (`[...]` outside): the one inside is shown again.
            if edited.as_ref().is_some_and(|(_, before)| *before == waiting) {
                return None;
            }
            return Some(waiting);
        }
        let (subject, before) = edited?;
        // Shown while the subject outside is still the one given here.
        (subject != before && self.kept_summary(key)?.subject == subject && subject != shown).then_some(subject)
    }

    /// Undo: message `key` given back the subject it had.
    pub(super) fn subject_back(&mut self, key: MessageKey, subject: String) -> CmdResult {
        let Some(now) = self.kept_summary(&key).map(|m| m.subject.clone()) else {
            return Err(CmdError::Failed("the message isn't here any more, so its subject can't be put back".into()));
        };
        self.set_subject(key, subject.clone(), now)?;
        Ok(serde_json::json!({ "undone": "subject", "subject": subject }))
    }

    /// The subject changed in the message open, and in its windows, as it's shown (its source
    /// as it was until the server has the change).
    /// A message whose subject inside is shown (RFC 9788) put back to the one it had before it was
    /// changed here shows the one inside again (kept in its [`Security`] when it was replaced).
    pub(crate) fn subject_shown(&mut self, key: &MessageKey, subject: &str) {
        let protected = self.reading.iter().chain(&self.windows).any(|r| r.key == *key && r.security.as_ref().is_some_and(|s| s.headers));
        let back = protected && self.edited(key).is_some_and(|(_, before)| before == subject);
        let shown = self.reading.iter_mut().chain(self.windows.iter_mut()).filter(|r| r.key == *key);
        for r in shown {
            let Some(p) = r.parsed.as_mut() else { continue };
            let Some(sec) = r.security.as_mut().filter(|s| s.headers) else {
                Arc::make_mut(p).subject = subject.to_string();
                continue;
            };
            let inside = sec.protected_subject.get_or_insert_with(|| p.subject.clone()).clone();
            Arc::make_mut(p).subject = if back { inside } else { subject.to_string() };
        }
    }

    /// Message `key` shown again (opened, in its window): a subject changed here is shown, waiting
    /// for the server (its source here is the server's until then) or over the one protected
    /// inside ([`Session::subject_instead`]).
    pub(crate) fn show_subject_waiting(&mut self, key: &MessageKey) {
        let shown = self
            .reading
            .iter()
            .chain(&self.windows)
            .filter(|r| r.key == *key)
            .find_map(|r| r.parsed.as_ref().map(|p| (p.subject.clone(), r.security.as_ref().is_some_and(|s| s.headers))));
        if let Some(subject) = shown.and_then(|(shown, protected)| self.subject_instead(key, &shown, protected)) {
            self.subject_shown(key, &subject);
        }
    }

    /// The subject waiting for the server for message `key`, when the one its source says,
    /// `shown`, isn't the one listed (else nothing waits: the list and the source agree).
    pub(crate) fn subject_waiting(&mut self, key: &MessageKey, shown: &str) -> Option<String> {
        if self.kept_summary(key)?.subject == shown {
            return None;
        }
        // Not yet taken by the account's thread, else kept by it until the server has it.
        let asked = self.jobs.iter().rev().find_map(|j| match j {
            Job::Apply { op: Op::SetSubject { key: k, subject, .. }, .. } if k == key => Some(subject.clone()),
            _ => None,
        });
        asked.or_else(|| {
            let ops = self.store.as_ref()?.load_ops(&key.account).ok()?;
            ops.into_iter().rev().find_map(|op| match op {
                Op::SetSubject { key: k, subject, .. } if k == *key => Some(subject),
                _ => None,
            })
        })
    }

    /// Whether a change to message `key`'s subject (another than `done`, one made or refused)
    /// waits for the server: asked of the account's thread or kept by it.
    pub(crate) fn subject_queued(&self, key: &MessageKey, done: Option<&Op>) -> bool {
        let named = |op: &Op| Some(op) != done && matches!(op, Op::SetSubject { key: k, .. } if k == key);
        self.jobs.iter().any(|j| matches!(j, Job::Apply { op, .. } if named(op)))
            || self.store.as_ref().and_then(|s| s.load_ops(&key.account).ok()).is_some_and(|ops| ops.iter().any(named))
    }

    /// Folder `folder` of `account` read again: a message whose copy with a subject changed here
    /// was awaited, with no change to its subject waiting any more, and no word of where its
    /// copy went (said before its folder is read again), has none coming: made in place, or the
    /// message gone. What comes in by its Message-ID is mail arriving again.
    pub(crate) fn subject_copies_settled(&mut self, account: &str, folder: &str) {
        for key in self.moved_in.awaited_in(account, folder) {
            if !self.subject_queued(&key, None) {
                self.moved_in.no_copy(&key);
            }
        }
    }

    /// The messages whose key changed since this was last asked, the first change first (what
    /// the window keeps by message, its windows and its dialogs, follows them).
    pub fn take_replaced(&mut self) -> Vec<crate::session::Rekeyed> {
        std::mem::take(&mut self.replaced)
    }

    /// Kept for [`Self::take_replaced`]. Bounded: a window that never looks keeps only the latest.
    pub(crate) fn rekeyed(&mut self, keys: crate::session::Rekeyed) {
        if self.replaced.len() >= 256 {
            self.replaced.remove(0);
        }
        self.replaced.push(keys);
    }

    /// The server replaced message `from` by a copy with its new subject, `to`
    /// ([`Event::Replaced`]): what pointed at it points at the copy.
    pub(crate) fn replaced(&mut self, from: MessageKey, to: MessageKey) {
        let follow = |k: &mut MessageKey| {
            if *k == from {
                *k = to.clone();
            }
        };
        self.selection.iter_mut().for_each(follow);
        self.focus.iter_mut().for_each(follow);
        self.anchor.iter_mut().for_each(follow);
        for r in self.reading.iter_mut().chain(self.windows.iter_mut()) {
            follow(&mut r.key);
            r.thread.iter_mut().for_each(follow);
        }
        self.sources.iter_mut().for_each(|s| follow(&mut s.key));
        // Marked read as it's shown or left; a reply's or a forward's Answered or Forwarded.
        if let Some((k, _)) = self.read_due.as_mut() {
            follow(k);
        }
        self.read_on_leave.iter_mut().for_each(follow);
        let writing = self.compose.iter_mut().chain(&mut self.composes).chain(&mut self.sent_away).chain(&mut self.saving);
        writing.for_each(|c| c.source.iter_mut().for_each(follow));
        let owed = self.pending_marks.values().any(|(k, _)| *k == from);
        self.pending_marks.values_mut().for_each(|(k, _)| follow(k));
        if owed {
            self.save_pending_marks();
        }
        for set in [&mut self.sender_confirmed, &mut self.opening] {
            if set.remove(&from) {
                set.insert(to.clone());
            }
        }
        if self.pictures_for.remove(&from) {
            self.pictures_for.insert(to.clone());
        }
        self.rekeyed(vec![(from.clone(), Some(to.clone()))]);
        self.moved_in.subject_copied(&from);
        self.subject_sent.retain(|k| *k != from);
        self.edited_follows(&from, &to);
        // Its copy coming in isn't new mail: told by its key, which needs no Message-ID.
        let role = self.folder(&to.account, &to.folder).map(|f| f.role);
        if matches!(role, Some(FolderRole::Inbox | FolderRole::Junk | FolderRole::Sent)) {
            self.moved_in.insert_copy(&to);
        }
        self.arrived_invites.iter_mut().for_each(follow);
        for u in &mut self.undo {
            match u {
                Undo::Subject { key, .. } => follow(key),
                Undo::Ops { ops } | Undo::FollowUp { ops, .. } => {
                    ops.iter_mut().flat_map(|(_, ops)| ops.iter_mut()).for_each(|op| op.rekey(&from, &to))
                }
                Undo::Move { .. } | Undo::Folder { .. } | Undo::Favorite(_) => {}
            }
        }
        // In the list kept in memory until its folder is read again.
        if let Some(st) = self.cache.get_mut(&(from.account.clone(), from.folder.clone()))
            && let Some(m) = st.messages.iter_mut().find(|m| m.key == from)
        {
            SharedSummary::make_mut(m).key = to.clone();
        }
        self.refresh_list();
    }
}
