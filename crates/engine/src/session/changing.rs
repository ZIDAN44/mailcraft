//! The session: changing mail (flags, moves, deletions, undo).

use std::collections::VecDeque;

use super::*;

mod folder_edits;
mod follow_up;
mod subject;
pub(crate) use folder_edits::keys_by_account;
pub use follow_up::SentFollowUp;
pub(crate) use follow_up::{DRAFT_FOLLOW_UPS, DraftFollowUp, REPLY_WATCHES, ReplyWatch, sound_drafts, sound_watches};
pub(super) use subject::EDITED;

/// The most moves into an Inbox or Junk remembered ([`MovedIn`]) before the oldest are
/// forgotten: the server's answer takes each out again, so only those it never confirms stay.
pub(crate) const MOVED_IN_MAX: usize = 50_000;

/// How many subjects changed here have their copy awaited by Message-ID at once.
const SUBJECTS_MAX: usize = 256;

/// Mail the user put in a server account's Inbox or Junk (a move, an undo, a snooze over), by
/// (account, folder, Message-ID): the server gives it a new UID there, and it isn't mail
/// arriving. Past [`MOVED_IN_MAX`] the oldest are forgotten first (all of them were, at once,
/// so a move still on its way counted as mail arriving).
#[derive(Debug, Default)]
pub(crate) struct MovedIn {
    /// Each one remembered and when (a count of insertions).
    at: HashMap<(String, String, String), u64>,
    /// The same, oldest first; one taken out since, or remembered again later, is skipped as it
    /// comes up.
    order: VecDeque<(u64, (String, String, String))>,
    count: u64,
    /// The messages whose copy, with a subject changed here, is awaited by Message-ID (issue
    /// #392), each with it: forgotten once no copy can come ([`MovedIn::no_copy`]).
    subjects: VecDeque<(MessageKey, String)>,
}

impl MovedIn {
    pub(crate) fn insert(&mut self, k: (String, String, String)) {
        self.count = self.count.saturating_add(1);
        self.at.insert(k.clone(), self.count);
        self.order.push_back((self.count, k));
        while self.at.len() > MOVED_IN_MAX {
            let Some((when, k)) = self.order.pop_front() else { break };
            if self.at.get(&k) == Some(&when) {
                self.at.remove(&k);
            }
        }
        // What was taken out stays in the order until it comes up: not past twice the cap.
        if self.order.len() > MOVED_IN_MAX.saturating_mul(2) {
            let at = &self.at;
            self.order.retain(|(when, k)| at.get(k) == Some(when));
        }
    }

    /// What's remembered of account `account`'s mail goes with it.
    pub(crate) fn forget_account(&mut self, account: &str) {
        self.at.retain(|(a, _, _), _| a != account);
        self.order.retain(|(_, (a, _, _))| a != account);
        self.subjects.retain(|(k, _)| k.account != account);
    }

    /// Message `key`'s copy with a subject changed here is awaited in its folder, by its
    /// Message-ID `id` (it may come in before the server says where it went).
    pub(crate) fn insert_subject(&mut self, key: &MessageKey, id: &str) {
        self.insert((key.account.clone(), key.folder.clone(), id.to_string()));
        self.subjects.retain(|(k, _)| k != key);
        // Bounded: the oldest dropped (its entry stays, as any other's, until put here or capped).
        if self.subjects.len() >= SUBJECTS_MAX {
            self.subjects.pop_front();
        }
        self.subjects.push_back((key.clone(), id.to_string()));
    }

    /// The server said where message `key`'s copy went ([`Event::Replaced`]): it's told by its
    /// key from then ([`MovedIn::insert_copy`]), as it comes in.
    pub(crate) fn subject_copied(&mut self, key: &MessageKey) {
        self.subjects.retain(|(k, _)| k != key);
    }

    /// No copy of message `key` is coming (the change was refused, or made with none: in place,
    /// or the message gone): what came in by its Message-ID is mail arriving again.
    pub(crate) fn no_copy(&mut self, key: &MessageKey) {
        let Some(i) = self.subjects.iter().position(|(k, _)| k == key) else { return };
        if let Some((k, id)) = self.subjects.remove(i) {
            self.remove(&(k.account, k.folder, id));
        }
    }

    /// The messages in `folder` of `account` whose copy is awaited by Message-ID.
    pub(crate) fn awaited_in(&self, account: &str, folder: &str) -> Vec<MessageKey> {
        self.subjects.iter().filter(|(k, _)| k.account == account && k.folder == folder).map(|(k, _)| k.clone()).collect()
    }

    /// Forget one; whether it was remembered.
    pub(crate) fn remove(&mut self, k: &(String, String, String)) -> bool {
        self.at.remove(k).is_some()
    }

    /// A copy of a message the server put under `key` for a change made here (its subject,
    /// issue #392): remembered by its key, as one with no Message-ID has nothing else to tell it.
    pub(crate) fn insert_copy(&mut self, key: &MessageKey) {
        self.insert((key.account.clone(), key.folder.clone(), copy_tag(key)));
    }

    /// Whether message `m`, come into `folder` of `account`, was put there from here, by its
    /// Message-ID or as a copy ([`MovedIn::insert_copy`]): forgotten then.
    pub(crate) fn put_here(&mut self, account: &str, folder: &str, m: &Summary) -> bool {
        let by_id = self.remove(&(account.to_string(), folder.to_string(), m.message_id.clone()));
        let by_key = self.remove(&(account.to_string(), folder.to_string(), copy_tag(&m.key)));
        by_id || by_key
    }

    /// Each one remembered.
    pub(crate) fn iter(&self) -> impl Iterator<Item = &(String, String, String)> {
        self.at.keys()
    }
}

/// How a copy is remembered: a NUL first, which no Message-ID has.
fn copy_tag(key: &MessageKey) -> String {
    format!("\0{}:{}", key.validity, key.uid)
}

impl Session {
    /// Apply a change: to the in-memory list at once, then to the cache and server (through a
    /// job), or straight to the cache for local accounts.
    pub fn apply_op(&mut self, account: &str, op: Op) {
        if let Err(e) = self.apply_op_checked(account, op) {
            self.notice(e, true);
        }
    }

    /// Make the changes gathered for many messages: flags and categories first, so they're set
    /// on the mail before it moves, then the moves.
    pub(super) fn apply_changes(&mut self, batch: Batch) {
        let (moves, marks): (Vec<_>, Vec<_>) = batch.0.into_iter().partition(|(_, op)| matches!(op, Op::Move { .. }));
        for (account, op) in marks.into_iter().chain(moves) {
            self.apply_op(&account, op);
        }
    }

    /// [`Session::apply_op`], saying when a local change didn't happen (a move's mail stays where
    /// it was, or is in both folders when only its copies were filed) rather than putting it in a
    /// notice: a move command fails with it.
    pub(super) fn apply_op_checked(&mut self, account: &str, op: Op) -> Result<(), String> {
        // Outbox entries aren't on a server: mail commands leave them alone.
        let op = match op {
            Op::SetFlag { keys, flag, on } => Op::SetFlag { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect(), flag, on },
            Op::SetKeyword { keys, keyword, on } => Op::SetKeyword { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect(), keyword, on },
            Op::SetFollowUp { keys, due } => Op::SetFollowUp { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect(), due },
            Op::SetReminder { keys, at } => Op::SetReminder { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect(), at },
            Op::Move { keys, to } => Op::Move { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect(), to },
            Op::Expunge { keys } => Op::Expunge { keys: keys.into_iter().filter(|k| k.folder != OUTBOX).collect() },
            other => other,
        };
        if !op.is_folder_op() && op.whole_folder().is_none() && op.keys().is_empty() {
            return Ok(());
        }
        let local = self.account(account).is_none_or(AccountState::is_local);
        if !local {
            self.note_moved_in(account, &op);
        }
        self.apply_op_memory(account, &op);
        let done = if local { self.apply_op_local(account, &op) } else { Ok(()) };
        self.todo_op(account, &op);
        // A flag or category is changed in the list as it stands, where that gives the same list.
        if !self.patch_list(&op) {
            self.refresh_list();
        }
        if !local {
            self.expect_echo(account, &op);
            self.jobs.push(Job::Apply { account: account.to_string(), op });
        }
        done
    }

    /// Mail moved into an Inbox, Junk or Sent on a server is remembered ([`Session::moved_in`]):
    /// seen there under a new UID, it was taken for mail arriving, so a rule filed it straight
    /// back where it was dragged from, an undone delete was announced as new, and "Not junk" on a
    /// blocked sender's message sent it back to Junk. (Mail put in Sent wasn't sent: the rules
    /// for mail sent leave it alone, issue #202.)
    fn note_moved_in(&mut self, account: &str, op: &Op) {
        // A subject changed on a server that keeps a message as it came: its copy comes in
        // under a new UID (Exchange and Microsoft 365 change it in place, and a POP account's
        // message is rewritten here, under its key).
        if let Op::SetSubject { key, .. } = op {
            let copied = self.account(account).is_some_and(|a| a.config.ews.is_none() && a.config.graph.is_none() && a.config.pop.is_none());
            let role = self.folder(account, &key.folder).map(|f| f.role);
            if copied && matches!(role, Some(FolderRole::Inbox | FolderRole::Junk | FolderRole::Sent)) {
                let id = self.folder_state(account, &key.folder).messages.iter().find(|m| m.key == *key).map(|m| m.message_id.clone());
                if let Some(id) = id.filter(|id| !id.is_empty()) {
                    self.moved_in.insert_subject(key, &id);
                }
            }
            return;
        }
        let Op::Move { keys, to } = op else { return };
        if !matches!(self.folder(account, to).map(|f| f.role), Some(FolderRole::Inbox | FolderRole::Junk | FolderRole::Sent)) {
            return;
        }
        // Each source folder looked through once (per message, 5,000 out of 50,000 took 80 ms).
        let mut from: BTreeMap<(&str, &str), HashSet<&MessageKey>> = BTreeMap::new();
        for k in keys.iter().filter(|k| k.folder != *to) {
            from.entry((k.account.as_str(), k.folder.as_str())).or_default().insert(k);
        }
        for ((a, folder), keys) in from {
            let ids: Vec<String> = self
                .folder_state(a, folder)
                .messages
                .iter()
                .filter(|m| !m.message_id.is_empty() && keys.contains(&m.key))
                .map(|m| m.message_id.clone())
                .collect();
            for id in ids {
                self.moved_in.insert((account.to_string(), to.clone(), id));
            }
        }
    }

    pub(super) fn apply_op_memory(&mut self, account: &str, op: &Op) {
        // Search reads no flags or categories as text: those keep what it read; mail leaving or
        // coming into a folder has the folder scanned again.
        match op {
            Op::Move { keys, to } => {
                let folders: HashSet<&str> = keys.iter().map(|k| k.folder.as_str()).chain([to.as_str()]).collect();
                for f in folders {
                    self.search_folder_changed(account, f);
                }
            }
            Op::Expunge { keys } => {
                let folders: HashSet<&str> = keys.iter().map(|k| k.folder.as_str()).collect();
                for f in folders {
                    self.search_folder_changed(account, f);
                }
            }
            Op::EmptyFolder { path } => self.search_folder_changed(account, path),
            // The subject is searched as text.
            Op::SetSubject { key, subject, .. } => {
                self.search_folder_changed(account, &key.folder);
                self.subject_shown(key, subject);
            }
            Op::MarkFolderRead { .. }
            | Op::SetFlag { .. }
            | Op::SetFollowUp { .. }
            | Op::SetReminder { .. }
            | Op::SetKeyword { .. }
            | Op::CreateFolder { .. }
            | Op::RenameFolder { .. }
            | Op::DeleteFolder { .. } => {}
        }
        if op.is_folder_op() {
            self.apply_folder_op_memory(account, op);
            return;
        }
        if let Op::EmptyFolder { path } = op {
            if let Some(st) = self.cache.get_mut(&(account.to_string(), path.clone())) {
                st.messages.clear();
            }
            if let Some(f) = self.account_mut(account).and_then(|a| a.folders.iter_mut().find(|f| &f.path == path)) {
                f.unread = 0;
                f.total = 0;
            }
            self.selection.retain(|k| !(k.account == account && &k.folder == path));
            if self.reading.as_ref().is_some_and(|r| r.key.account == account && &r.key.folder == path) {
                self.reading = None;
            }
            return;
        }
        // The folder's mail kept here is marked with `SetFlag`; this is the rest, on the server
        // (issue #197): its count goes, and anything kept still unread is read.
        if let Op::MarkFolderRead { path } = op {
            self.mail_changed();
            if let Some(st) = self.cache.get_mut(&(account.to_string(), path.clone())) {
                for m in st.messages.iter_mut().filter(|m| !m.flags.seen) {
                    SharedSummary::make_mut(m).flags.seen = true;
                }
            }
            if let Some(f) = self.account_mut(account).and_then(|a| a.folders.iter_mut().find(|f| &f.path == path)) {
                f.unread = 0;
            }
            return;
        }
        let mut unread_delta: HashMap<String, i64> = HashMap::new();
        // Mail gone from a folder is gone from its server's count too (it said there was more on
        // the server, a draft sent and gone, until the next sync).
        let mut gone: HashMap<String, u32> = HashMap::new();
        self.mail_changed();
        for ((a, f), st) in self.cache.iter_mut() {
            if a != account {
                continue;
            }
            // A set: every message of a big folder may change at once.
            let mine: HashSet<u32> = op.keys().iter().filter(|k| &k.folder == f && k.validity == st.validity).map(|k| k.uid).collect();
            if mine.is_empty() {
                continue;
            }
            match op {
                Op::SetFlag { flag, on, .. } => {
                    for m in st.messages.iter_mut().filter(|m| mine.contains(&m.key.uid) && flag.get(&m.flags) != *on) {
                        if *flag == Flag::Seen {
                            *unread_delta.entry(f.clone()).or_default() += if *on { -1 } else { 1 };
                        }
                        flag.set(&mut SharedSummary::make_mut(m).flags, *on);
                    }
                }
                Op::SetKeyword { keyword, on, .. } => {
                    for m in st.messages.iter_mut().filter(|m| mine.contains(&m.key.uid) && m.flags.has(keyword) != *on) {
                        SharedSummary::make_mut(m).flags.set_keyword(keyword, *on);
                    }
                }
                Op::SetFollowUp { due, .. } => {
                    let day = due.map(|d| d.day);
                    for m in st.messages.iter_mut().filter(|m| mine.contains(&m.key.uid) && m.flags.follow_up_due != day) {
                        SharedSummary::make_mut(m).flags.follow_up_due = day;
                    }
                }
                Op::SetReminder { at, .. } => {
                    for m in st.messages.iter_mut().filter(|m| mine.contains(&m.key.uid) && m.flags.reminder != *at) {
                        SharedSummary::make_mut(m).flags.reminder = *at;
                    }
                }
                Op::SetSubject { subject, .. } => {
                    for m in st.messages.iter_mut().filter(|m| mine.contains(&m.key.uid) && m.subject != *subject) {
                        SharedSummary::make_mut(m).subject = subject.clone();
                    }
                }
                Op::Move { to, .. } if to == f => {}
                Op::Move { .. } | Op::Expunge { .. } => {
                    let unread = st.messages.iter().filter(|m| mine.contains(&m.key.uid) && !m.flags.seen).count();
                    *unread_delta.entry(f.clone()).or_default() -= i64::try_from(unread).unwrap_or(0);
                    let before = st.messages.len();
                    st.messages.retain(|m| !mine.contains(&m.key.uid));
                    *gone.entry(f.clone()).or_default() += u32::try_from(before - st.messages.len()).unwrap_or(u32::MAX);
                }
                Op::CreateFolder { .. } | Op::RenameFolder { .. } | Op::DeleteFolder { .. } | Op::EmptyFolder { .. } | Op::MarkFolderRead { .. } => {}
            }
        }
        if let Some(a) = self.account_mut(account) {
            for (f, d) in unread_delta {
                if let Some(folder) = a.folders.iter_mut().find(|x| x.path == f) {
                    folder.unread = u32::try_from((i64::from(folder.unread) + d).max(0)).unwrap_or(0);
                }
            }
            for (f, n) in gone {
                if let Some(folder) = a.folders.iter_mut().find(|x| x.path == f) {
                    folder.total = folder.total.saturating_sub(n);
                }
            }
        }
    }

    /// Local accounts: change the cache directly, including filing moved messages in their
    /// destination with new UIDs. An error says what the cache couldn't do.
    pub(super) fn apply_op_local(&mut self, account: &str, op: &Op) -> Result<(), String> {
        let Some(store) = self.store.clone() else { return Ok(()) };
        // The folders it touches (counted again after; all of them for a folder change).
        let mut touched: Vec<String> = op.keys().iter().map(|k| k.folder.clone()).collect();
        match op {
            Op::Move { to, .. } => touched.push(to.clone()),
            Op::EmptyFolder { path } | Op::MarkFolderRead { path } => touched.push(path.clone()),
            _ => {}
        }
        touched.sort();
        touched.dedup();
        // A flag or category: the lists in memory have it already (`apply_op_memory`), so the
        // flags they have now are handed to the store's thread for marks with the folders'
        // counts, written there in one commit (`store/src/marking.rs`): not in the window's frame.
        // One not in memory is changed on disk.
        if matches!(op, Op::SetFlag { .. } | Op::SetFollowUp { .. } | Op::SetReminder { .. } | Op::SetKeyword { .. })
            && touched.iter().all(|f| self.cache.contains_key(&(account.to_string(), f.clone())))
        {
            let counts = self.count_local(account, Some(&touched));
            let lists: Vec<FolderMarks> = touched
                .iter()
                .filter_map(|f| {
                    let st = self.cache.get(&(account.to_string(), f.clone()))?;
                    let uids: HashSet<u32> = op.keys().iter().filter(|k| k.folder == *f && k.validity == st.validity).map(|k| k.uid).collect();
                    let flags = st.messages.iter().filter(|m| uids.contains(&m.key.uid)).map(|m| (m.key.uid, m.flags.clone())).collect();
                    Some(FolderMarks { folder: f.clone(), validity: st.validity, flags })
                })
                .collect();
            store.mark_later(account, lists, counts);
            return Ok(());
        }
        // Anything else reads the lists from disk: the account's marks handed over before are
        // there first.
        store.flush_marks_of(account, None);
        // A long move's write ([`Store::long_write`]) lasts until the lists and counts after it are
        // saved too: each of them is sealed.
        let _long = if let Op::Move { keys, to } = op {
            // Not filed in the destination: the messages stay where they were (taken from the
            // sources after all, they were lost), and the lists in memory are read again.
            match Self::file_moved(&store, account, keys, to) {
                Ok(long) => {
                    self.reload_folder(account, to);
                    long
                }
                Err(e) => {
                    for f in &touched {
                        self.reload_folder(account, f);
                    }
                    self.recount_local(account, Some(&touched));
                    return Err(format!("Your mail couldn't be moved, so it stays where it was: {e}"));
                }
            }
        } else {
            None
        };
        // Not done (a move's sources not taken out after its copies were filed): the lists in
        // memory are read again, and the caller is told (`apply_op` says it in a notice).
        // A subject changed here: its source too, as the list has it (issue #392).
        let made = store.apply_op(account, op).and_then(|changed| match op {
            Op::SetSubject { key, subject, was } => match store.rewrite_body(key, mime::is_text_first, |raw| mime::with_subject(raw, subject)) {
                Ok(_) => Ok(changed),
                // Its source not written: the list as it was too, so it's all or nothing.
                Err(e) => {
                    let back = Op::SetSubject { key: key.clone(), subject: was.clone(), was: subject.clone() };
                    if let Err(again) = store.apply_op(account, &back) {
                        log::warn!("{account}: the list keeps a subject its message's source hasn't: {again}");
                    }
                    Err(e)
                }
            },
            _ => Ok(changed),
        });
        let failed = match made {
            Ok(changed) => {
                for f in changed {
                    self.reload_folder(account, &f);
                }
                None
            }
            Err(e) => {
                for f in &touched {
                    self.reload_folder(account, f);
                }
                Some(match op {
                    // The folder as its name reads (its path is kept in modified UTF-7).
                    Op::Move { to, .. } => {
                        format!("Your mail was copied to {}, but couldn't be taken out of where it was: {e}", mailcraft_model::utf7::decode(to))
                    }
                    _ => e.to_string(),
                })
            }
        };
        if op.is_folder_op()
            && let Ok(mut folders) = store.load_folders(account)
        {
            let (root, imap) = self.account(account).map(|a| (a.config.root_folder.clone(), a.config.is_imap())).unwrap_or_default();
            mailcraft_model::arrange_folders(&mut folders, root.as_deref(), imap);
            if let Some(a) = self.account_mut(account) {
                a.folders = folders;
            }
        }
        self.recount_local(account, (!op.is_folder_op()).then_some(&touched));
        // The search index follows a message moved or deleted (no server tells it here). A
        // flag or category changes nothing it keeps.
        if op.is_folder_op() {
            self.want_index(account, None);
        } else if !matches!(op, Op::SetFlag { .. } | Op::SetFollowUp { .. } | Op::SetReminder { .. } | Op::SetKeyword { .. }) {
            for f in &touched {
                self.want_index(account, Some(f));
            }
        }
        failed.map_or(Ok(()), Err)
    }

    /// A local move's first half: the messages filed in `to` with new numbers, their sources with
    /// them ([`Filing`]: a long write past a batch of them, returned to last until the rest of the
    /// move is saved). Every list is read before anything is written, and any error but a source
    /// that isn't here stops it (a list read as empty was saved over the destination's mail).
    fn file_moved<'s>(store: &'s Store, account: &str, keys: &[MessageKey], to: &str) -> Result<Option<LongWrite<'s>>, mailcraft_store::StoreError> {
        let mut filing = Filing::new(store, account, to)?;
        // Each source folder read once, its messages found by number.
        let mut sources: HashMap<String, HashMap<u32, SharedSummary>> = HashMap::new();
        for k in keys.iter().filter(|k| k.folder != to) {
            if !sources.contains_key(&k.folder) {
                let st = store.load_folder(account, &k.folder)?;
                sources.insert(k.folder.clone(), st.messages.into_iter().map(|m| (m.key.uid, m)).collect());
            }
        }
        for k in keys.iter().filter(|k| k.folder != to) {
            let Some(m) = sources.get(&k.folder).and_then(|src| src.get(&k.uid)) else { continue };
            let mut moved = Summary::clone(m);
            moved.key = filing.key()?;
            // One never downloaded moves without it.
            filing.add(moved, store.load_body(k)?)?;
        }
        filing.finish()
    }

    /// File a message whose source is `raw`, marked `flags`, arrived at `date`; its key.
    pub(crate) fn file_raw(
        filing: &mut Filing,
        raw: Vec<u8>,
        flags: mailcraft_model::Flags,
        date: i64,
    ) -> Result<MessageKey, mailcraft_store::StoreError> {
        let key = filing.key()?;
        let size = u32::try_from(raw.len()).unwrap_or(u32::MAX);
        filing.add(mime::summary_from_full(&raw, key.clone(), flags, size, date), Some(raw))?;
        Ok(key)
    }

    /// A folder-list change, in memory: the account's folders, the open view, cached folder
    /// contents and Favorites follow a renamed folder; a deleted one disappears.
    pub(super) fn apply_folder_op_memory(&mut self, account: &str, op: &Op) {
        self.mail_changed();
        let delimiter = self.delimiter(account);
        if let Some(a) = self.account_mut(account) {
            match op {
                Op::CreateFolder { path } => {
                    if !a.folders.iter().any(|f| &f.path == path) {
                        // Made in another mailbox (a shared one), it's in that mailbox too.
                        let parent = Self::parent_of(path, delimiter);
                        let mailbox = a.folders.iter().find(|f| Some(f.path.as_str()) == parent).and_then(|f| f.mailbox.clone());
                        a.folders.push(Folder {
                            account: account.to_string(),
                            path: path.clone(),
                            delimiter,
                            role: FolderRole::Other,
                            selectable: true,
                            mailbox,
                            ..Default::default()
                        });
                    }
                }
                Op::RenameFolder { from, to } => {
                    for f in a.folders.iter_mut() {
                        if let Some(new) = mailcraft_model::rebase_path(&f.path, from, to, f.delimiter.or(delimiter)) {
                            f.path = new;
                        }
                    }
                }
                Op::DeleteFolder { path } => a.folders.retain(|f| !mailcraft_model::is_within(&f.path, path, f.delimiter.or(delimiter))),
                Op::SetFlag { .. }
                | Op::SetFollowUp { .. }
                | Op::SetReminder { .. }
                | Op::SetKeyword { .. }
                | Op::SetSubject { .. }
                | Op::Move { .. }
                | Op::Expunge { .. }
                | Op::EmptyFolder { .. }
                | Op::MarkFolderRead { .. } => {}
            }
            let (root, imap) = (a.config.root_folder.clone(), a.config.is_imap());
            mailcraft_model::arrange_folders(&mut a.folders, root.as_deref(), imap);
        }
        match op {
            Op::CreateFolder { .. } => {}
            Op::RenameFolder { from, to } => {
                self.cache.retain(|(acc, f), _| acc != account || !mailcraft_model::is_within(f, from, delimiter));
                if let View::Folder { account: va, folder } = &mut self.view
                    && va == account
                    && let Some(new) = mailcraft_model::rebase_path(folder, from, to, delimiter)
                {
                    *folder = new;
                }
                if let Some(favs) = self.prefs.favorites.as_mut() {
                    for fav in favs.iter_mut().filter(|f| f.account == account) {
                        if let Some(new) = mailcraft_model::rebase_path(&fav.folder, from, to, delimiter) {
                            fav.folder = new;
                        }
                    }
                }
                self.organizing_follows_folder(account, from, to, delimiter);
                self.feeds_follow_folder(account, from, to);
                // Its place in the user's order too (issue #183).
                self.order_follows_folder(account, from, Some(to), delimiter);
                self.folds_follow_folder(account, from, Some(to), delimiter);
                // A folder's own AutoArchive setting goes with it (issue #180), and its mail kept
                // unread in the reading pane (issue #203).
                for f in self.prefs.auto_archive.folders.iter_mut().filter(|f| f.account == account) {
                    if let Some(new) = mailcraft_model::rebase_path(&f.folder, from, to, delimiter) {
                        f.folder = new;
                    }
                }
                // Nor is what the folder pane counts of it lost (issue #527).
                for f in self.prefs.unread_folders.iter_mut().chain(&mut self.prefs.recounted_folders).filter(|f| f.account == account) {
                    if let Some(new) = mailcraft_model::rebase_path(&f.folder, from, to, delimiter) {
                        f.folder = new;
                    }
                }
            }
            Op::DeleteFolder { path } => {
                self.cache.retain(|(acc, f), _| acc != account || !mailcraft_model::is_within(f, path, delimiter));
                if let Some(favs) = self.prefs.favorites.as_mut() {
                    favs.retain(|f| f.account != account || !mailcraft_model::is_within(&f.folder, path, delimiter));
                }
                self.prefs.auto_archive.folders.retain(|f| f.account != account || !mailcraft_model::is_within(&f.folder, path, delimiter));
                self.prefs.unread_folders.retain(|f| f.account != account || !mailcraft_model::is_within(&f.folder, path, delimiter));
                self.prefs.recounted_folders.retain(|f| f.account != account || !mailcraft_model::is_within(&f.folder, path, delimiter));
                self.order_follows_folder(account, path, None, delimiter);
                self.folds_follow_folder(account, path, None, delimiter);
                if matches!(&self.view, View::Folder { account: va, folder } if va == account && mailcraft_model::is_within(folder, path, delimiter))
                {
                    self.view = self.default_view();
                    self.reading = None;
                    self.selection.clear();
                    self.focus = None;
                }
            }
            Op::SetFlag { .. }
            | Op::SetFollowUp { .. }
            | Op::SetReminder { .. }
            | Op::SetKeyword { .. }
            | Op::SetSubject { .. }
            | Op::Move { .. }
            | Op::Expunge { .. }
            | Op::EmptyFolder { .. }
            | Op::MarkFolderRead { .. } => {}
        }
        self.search_folders_changed(account);
    }
}

/// Changes to many messages, gathered as they're worked out (rules, junk lists and ignored
/// conversations on mail arriving) and made by [`Session::apply_changes`]: the same flag,
/// category or destination in one account is one change for all its messages, as a selection's
/// is, not one per message (each rebuilt the list and asked the server again).
#[derive(Default)]
pub(super) struct Batch(Vec<(String, Op)>);

impl Batch {
    /// `op` (a flag, category or move) for messages of `account`, joined to the same change
    /// asked for already. Messages are added one at a time, all of one message's changes
    /// together, so one named twice for a change (two rules flagging it) is that change's last.
    pub(super) fn add(&mut self, account: &str, op: Op) {
        let mut op = op;
        for (a, have) in &mut self.0 {
            if a != account {
                continue;
            }
            op = match (have, op) {
                (Op::SetFlag { keys, flag, on }, Op::SetFlag { keys: more, flag: f, on: o }) if *flag == f && *on == o => return join(keys, more),
                (Op::SetKeyword { keys, keyword, on }, Op::SetKeyword { keys: more, keyword: k, on: o }) if *keyword == k && *on == o => {
                    return join(keys, more);
                }
                (Op::Move { keys, to }, Op::Move { keys: more, to: t }) if *to == t => return join(keys, more),
                (_, op) => op,
            };
        }
        self.0.push((account.to_string(), op));
    }
}

fn join(keys: &mut Vec<MessageKey>, more: Vec<MessageKey>) {
    for k in more {
        if keys.last() != Some(&k) {
            keys.push(k);
        }
    }
}
