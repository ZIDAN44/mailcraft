//! The session: what's asked for in a message's own window is done to that message, wherever the
//! main window has gone on to: another folder, a search, other messages selected.

use super::*;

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

    /// That message, where it's `key` and not in the list shown.
    pub(crate) fn unlisted_in_window(&self, key: &MessageKey) -> Option<&SharedSummary> {
        self.stood_in.last().filter(|w| w.key == *key).and_then(|w| w.summary.as_ref())
    }

    /// Whether message `key` is kept here, in the list shown or not: its folder's list is read
    /// for it when it isn't in memory (let go of to make room, or read again since a sync), and
    /// one that can't be read now says so. An AI agent's isn't read for: the question it's asked
    /// about by names only what's in memory.
    pub(crate) fn kept_in_folder(&mut self, key: &MessageKey) -> Result<bool, CmdError> {
        if self.known_summary(key).is_some() {
            return Ok(true);
        }
        if self.for_agent.get() || self.folder(&key.account, &key.folder).is_none() {
            return Ok(false);
        }
        self.folders_ready(&[(key.account.clone(), key.folder.clone())])?;
        Ok(self.known_summary(key).is_some())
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
