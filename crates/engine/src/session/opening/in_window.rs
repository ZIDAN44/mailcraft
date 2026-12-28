//! The session: what's asked for in a message's own window is done to that message, wherever the
//! main window has gone on to: another folder, a search, other messages selected.

use super::*;

/// The commands on the selected messages whose `keys`, an AI agent's, may name mail of any folder it
/// reads (search_mail, list_messages): acted on there, the window left as it is. Each moves, copies,
/// marks or deletes those messages alone, as its question names them. The others take mail of the
/// list shown: Ignore and Clean up take whole conversations, the junk lists and Focused change what
/// becomes of a sender's mail, Quick Steps forward, Snooze keeps a record.
pub const KEYS_ANYWHERE: [&str; 10] = [
    "mail.move",
    "mail.copy",
    "mail.archive",
    "mail.delete",
    "mail.junk",
    "mail.markRead",
    "mail.markUnread",
    "mail.toggleRead",
    "mail.flag",
    "mail.categorize",
];

/// A message acted on in its own window, and what the main window had ([`Session::stand_in`]).
pub(crate) struct StoodIn {
    key: MessageKey,
    /// The message as its folder keeps it, when it's there.
    summary: Option<SharedSummary>,
    /// Where what's chosen in the main window is put aside.
    at: usize,
    /// The folder the main window showed.
    view: View,
    /// The message the main window reads, when its folder has it, and the one it goes on to
    /// should that one go meanwhile.
    main: Option<(MessageKey, Option<MessageKey>)>,
}

impl Session {
    /// Until [`Session::stand_back`], commands act on the message `key` alone, as its window
    /// shows it, whether it's in the list shown or not. (Its window opened it in the main window
    /// first, then ran the command on what's selected there. With another folder shown it
    /// couldn't be opened, and the command went to the message selected in that one: deleted, or
    /// moved, while the window closed as if it had been its own.)
    pub fn stand_in(&mut self, key: &MessageKey) {
        // The main window's message, still being got ready, is it before another is in its place.
        self.pending_body_ready();
        // Its folder's list read, if it isn't in memory: not there, it couldn't be acted on. What
        // can't be read now says so itself.
        let _ = self.folders_ready(&[(key.account.clone(), key.folder.clone())]);
        let window = self.windows.iter().find(|w| w.key == *key);
        let main = self.reading.as_ref().filter(|r| r.key == *key);
        let reading = window.filter(|w| w.parsed.is_some()).or(main).or(window).cloned();
        let read = self.reading.as_ref().map(|r| r.key.clone()).filter(|k| self.in_its_folder(k).is_some());
        let main = read.map(|k| {
            let next = self.successor(std::slice::from_ref(&k));
            (k, next)
        });
        let summary = self.in_its_folder(key);
        let at = self.choose_instead(vec![key.clone()]);
        self.put_reading_aside();
        self.reading = reading;
        self.stood_in.push(StoodIn { key: key.clone(), summary, at, view: self.view.clone(), main });
    }

    /// The message stood in for read here when nothing shows it any more (its window closed, the
    /// main window gone on), while its folder has it: what a dialog opened on it acts on.
    pub fn read_stood_in(&mut self) {
        if self.reading.is_none()
            && let Some(key) = self.stood_in.last().filter(|w| w.summary.is_some()).map(|w| w.key.clone())
        {
            self.reading = Some(self.window_reading(&key));
        }
    }

    /// The main window's as it had it ([`Session::stand_in`]), what changed in what it reads
    /// with it ([`Session::shown_copies_mut`]). Gone from its folder (deleted, or moved), the
    /// message's window closes; and the main window goes on from its own message where that went,
    /// the same one or another that went with it.
    pub fn stand_back(&mut self) {
        let Some(StoodIn { key, summary, at, view, main }) = self.stood_in.pop() else { return };
        let before = self.chosen_before(at);
        if summary.is_some() && self.gone_from_folder(&key) {
            self.close_window(&key);
        }
        // What was asked for shows another folder: what's chosen is that one's.
        if self.view != view {
            return;
        }
        self.selection = before.selection.into_iter().filter(|k| self.listed(k)).collect();
        self.focus = before.focus.filter(|k| self.listed(k));
        self.anchor = before.anchor.filter(|k| self.listed(k));
        self.reading = before.reading;
        if let Some((_, next)) = main.filter(|(k, _)| self.gone_from_folder(k)) {
            self.reading = None;
            if self.selection.is_empty() {
                self.after_removal(next);
                return;
            }
        }
        self.show_outbox_again();
    }

    /// Everything stood in for given back, after a panic left it ([`Session::stand_back`] never
    /// came, and the main window would go on acting on the window's message).
    pub fn all_stand_back(&mut self) {
        while !self.stood_in.is_empty() {
            self.stand_back();
        }
    }

    /// Whether message `key` isn't in its folder any more. A folder whose list isn't in memory is
    /// read for it, and one that can't be read now tells nothing.
    pub fn gone_from_folder(&mut self, key: &MessageKey) -> bool {
        if key.folder == OUTBOX {
            return self.outbox_entry(key).is_none();
        }
        self.load_cached(&key.account, &key.folder).is_ok() && self.in_its_folder(key).is_none()
    }

    /// The folders of the messages in windows of their own listed in memory, for what their
    /// windows say of them (flagged, unread). Read again, it was let go of, and the folder the
    /// main window shows alone was read since.
    pub fn list_windows_folders(&mut self) {
        let wanted = |s: &Self, w: &Reading| {
            w.key.account != OPENED_FILE && w.key.folder != OUTBOX && !s.cache.contains_key(&(w.key.account.clone(), w.key.folder.clone()))
        };
        let missing: Vec<MessageKey> = self.windows.iter().filter(|w| wanted(self, w)).map(|w| w.key.clone()).collect();
        for k in missing {
            // Being written, or compacted: tried again with the next frame.
            if let Err(e) = self.load_cached(&k.account, &k.folder) {
                log::debug!("a message window's folder isn't listed yet: {e}");
            }
        }
    }

    /// The message whose window is acted on.
    pub fn window_acted_on(&self) -> Option<&MessageKey> {
        self.stood_in.last().map(|w| &w.key)
    }

    /// That message, where it's `key` and not in the list shown; or one an AI agent's command names
    /// elsewhere ([`Session::found_elsewhere`]).
    pub(crate) fn unlisted_in_window(&self, key: &MessageKey) -> Option<&SharedSummary> {
        let window = self.stood_in.last().filter(|w| w.key == *key).and_then(|w| w.summary.as_ref());
        window.or_else(|| self.named_elsewhere.get(key))
    }

    /// The messages of `keys` the list shown hasn't, as their folders keep them, each folder's list
    /// read for it (it may be in none in memory): mail an AI agent's command names elsewhere. One that's
    /// no message of a folder of an account agents see is refused, nothing done; so are the Outbox's
    /// beside them (its rows aren't mail), a delete (`id`, with `params`) of some messages in Deleted
    /// Items and some not, which go for good and don't, and a copy of several accounts' that doesn't
    /// say whose folder it goes to (one account's mail went to another's server, unsaid). Each is kept as it's found: reading the next
    /// folder can let go of one read before, so each folder's are found together.
    pub(crate) fn found_elsewhere(&mut self, id: &str, params: &Value, keys: &[MessageKey]) -> Result<HashMap<MessageKey, SharedSummary>, CmdError> {
        let mut unlisted: Vec<&MessageKey> = keys.iter().filter(|k| !self.listed(k)).collect();
        if !unlisted.is_empty() && keys.iter().all(|k| k.folder == OUTBOX) {
            return Err(CmdError::Params("`keys`: the Outbox's messages are named with the Outbox shown (folder.outbox first)".into()));
        }
        if !unlisted.is_empty() && keys.iter().any(|k| k.folder == OUTBOX) {
            return Err(CmdError::Params("`keys`: the Outbox's messages are named apart from mail elsewhere".into()));
        }
        let in_trash = |k: &MessageKey| self.in_deleted_items(k);
        let for_good = params.get("permanent").and_then(Value::as_bool) == Some(true);
        if id == "mail.delete" && !for_good && !unlisted.is_empty() && keys.iter().any(in_trash) && !keys.iter().all(in_trash) {
            return Err(CmdError::Params("`keys`: messages in Deleted Items, deleted for good, are named apart from others".into()));
        }
        if id == "mail.copy"
            && crate::p::str(params, "account").is_none()
            && !unlisted.is_empty()
            && keys.iter().any(|k| keys.first().is_some_and(|f| f.account != k.account))
        {
            return Err(CmdError::Params("`account`: whose folder it is, for messages of several accounts".into()));
        }
        unlisted.sort_by(|a, b| (&a.account, &a.folder).cmp(&(&b.account, &b.folder)));
        let mut found = HashMap::with_capacity(unlisted.len());
        for k in unlisted {
            let none = || CmdError::Params(format!("`keys`: `{}` names no message an AI agent reads", k.to_id()));
            // An account kept from agents is told apart from no message by nothing. Asked of the
            // account, not of who runs this ([`Session::reaches`]): it's always for an agent.
            if !self.agent_sees(&k.account) || self.folder(&k.account, &k.folder).is_none() {
                return Err(none());
            }
            self.folders_ready(&[(k.account.clone(), k.folder.clone())])?;
            let m = self.cache.get(&(k.account.clone(), k.folder.clone())).and_then(|f| folder_message(f, k));
            let m = m.filter(|m| !m.flags.deleted).cloned();
            found.insert(k.clone(), m.ok_or_else(none)?);
        }
        Ok(found)
    }

    /// Whether an AI agent's command `id` with these `keys` can be asked about, each message named by
    /// what it is: of one that takes mail of any folder ([`KEYS_ANYWHERE`]), each not
    /// in the list shown read from its folder, and all of them still in memory as the question names
    /// them. Asked as the agent asks and again as the user allows it: a message gone meanwhile (moved,
    /// deleted, its folder synced anew) is refused, never asked about blind nor taken for another.
    pub fn agent_keys_ready(&mut self, id: &str, params: &Value) -> Result<(), String> {
        if !KEYS_ANYWHERE.contains(&id) {
            return Ok(());
        }
        let named = params.get("keys").and_then(Value::as_array).into_iter().flatten();
        let keys: Vec<MessageKey> = named.filter_map(Value::as_str).filter_map(MessageKey::from_id).collect();
        self.found_elsewhere(id, params, &keys).map_err(|e| e.to_string())?;
        // A folder read after another can let go of it: each named as it's kept.
        let s = self.as_agent();
        if keys.iter().any(|k| s.known_summary(k).is_none()) {
            return Err("`keys`: their folders hold too much mail to name each message at once: name those of fewer folders".into());
        }
        Ok(())
    }

    /// An AI agent's command over, however it ended: what it named elsewhere is let go of.
    pub(crate) fn elsewhere_over(&mut self) {
        self.named_elsewhere.clear();
    }

    /// An AI agent's command names mail the list shown hasn't: what the window shows tells nothing of it.
    pub(crate) fn acts_elsewhere(&self) -> bool {
        !self.named_elsewhere.is_empty()
    }

    /// Whether message `key` is kept here, in the list shown or not: its folder's list is read
    /// for it when it isn't in memory (let go of to make room, or read again since a sync), and
    /// one that can't be read now says so. An AI agent's isn't read for: the question it's asked
    /// about by names only what's in memory.
    pub(crate) fn kept_in_folder(&mut self, key: &MessageKey) -> Result<bool, CmdError> {
        if self.for_agent.get() || self.summary(key).is_some() || self.folder(&key.account, &key.folder).is_none() {
            return Ok(self.known_summary(key).is_some());
        }
        self.folders_ready(&[(key.account.clone(), key.folder.clone())])?;
        Ok(self.in_its_folder(key).is_some())
    }

    /// The message `key` as its folder keeps it here, whatever the list shows.
    fn in_its_folder(&mut self, key: &MessageKey) -> Option<SharedSummary> {
        let folder = self.folder_state(&key.account, &key.folder);
        folder_message(folder, key).cloned()
    }
}

/// The message `key` in its folder's list: looked for by its place first (the newest first, so
/// by number downwards), as it's asked for each frame a message's window is drawn.
pub(crate) fn folder_message<'a>(folder: &'a FolderState, key: &MessageKey) -> Option<&'a SharedSummary> {
    let list = &folder.messages;
    let by_number = list.binary_search_by(|m| key.uid.cmp(&m.key.uid)).ok().and_then(|i| list.get(i));
    by_number.filter(|m| m.key == *key).or_else(|| list.iter().find(|m| m.key == *key))
}
