//! The session: opening and selecting mail.

use super::*;

/// What a message that can't be read as mail says, in its reading pane or window.
pub(crate) const UNREADABLE: &str = "this message could not be read";

mod calendar_file;
pub use calendar_file::{AlreadyThere, brings_events, event_numbers};
mod files;
pub(crate) use files::OpenedFile;
mod in_window;
pub use in_window::KEYS_ANYWHERE;
pub(crate) use in_window::{StoodIn, folder_message};
mod pictures;
mod selecting;
mod source;
mod stepping;
pub(crate) use selecting::Chosen;
pub use selecting::Toward;
#[cfg(test)]
pub(crate) use source::source_lines;
pub use source::{SOURCE_SHOWN, SourceView};
mod senders;
pub(in crate::session) use senders::FRESH_SECS;
pub use senders::SenderMarks;
pub(crate) use senders::Senders;
mod prepare;
pub(crate) use prepare::BodyLane;
pub use prepare::{BodyWork, PreparedBody};

impl Session {
    /// A message file read by the network layer (issue #38), to show as `file.open` shows one.
    pub(crate) fn message_file_read(&mut self, path: &str, raw: Result<Vec<u8>, String>) {
        let name = mailcraft_model::file_name(path).to_string();
        self.opened_file = Some(match raw {
            Ok(raw) => self.open_message_file(&name, &raw),
            Err(e) => Err(CmdError::Failed(format!("{name} can't be read as a message: {e}"))),
        });
    }

    /// What opens at the start, as File › Options › Start in says (issue #172), when it's still
    /// there: the first account's Inbox otherwise (a folder since deleted, an account removed).
    pub fn start_view(&self) -> View {
        let place = match &self.prefs.start_in {
            StartIn::Last => self.prefs.last_open.as_ref(),
            other => Some(other),
        };
        let view = match place {
            Some(StartIn::AllInboxes) if !self.accounts.is_empty() => Some(View::Unified { role: FolderRole::Inbox }),
            Some(StartIn::Folder { account, folder }) if self.folder(account, folder).is_some() => {
                Some(View::Folder { account: account.clone(), folder: folder.clone() })
            }
            _ => None,
        };
        view.unwrap_or_else(|| self.default_view())
    }

    /// What drops of message files on folders did, since last asked.
    pub fn take_filed(&mut self) -> Vec<Filed> {
        std::mem::take(&mut self.filed)
    }

    pub fn open_view(&mut self, view: View) {
        // Kept for File › Options › Start in › The folder open last (issue #172).
        match &view {
            View::Folder { account, folder } => self.prefs.last_open = Some(StartIn::Folder { account: account.clone(), folder: folder.clone() }),
            View::Unified { role: FolderRole::Inbox } => self.prefs.last_open = Some(StartIn::AllInboxes),
            _ => {}
        }
        self.view = view;
        self.search = None;
        self.drop_search();
        self.stop_server_search();
        self.selection.clear();
        self.focus = None;
        self.anchor = None;
        self.heading = None;
        self.reading = None;
        self.leave_reading(None);
        self.refresh_list();
    }

    /// Mark a message read (when it's there and isn't yet).
    pub(super) fn mark_seen(&mut self, key: &MessageKey) {
        if key.folder != OUTBOX && self.known_summary(key).is_some_and(|m| !m.flags.seen) {
            self.apply_op(&key.account.clone(), Op::SetFlag { keys: vec![key.clone()], flag: Flag::Seen, on: true });
        }
    }

    /// The reading pane moves on from what it showed (to `next`, or to nothing): one waiting for
    /// that is marked read now, and one waiting for its time no longer is.
    pub(super) fn leave_reading(&mut self, next: Option<&MessageKey>) {
        if self.read_due.as_ref().is_some_and(|(k, _)| Some(k) != next) {
            self.read_due = None;
        }
        if let Some(prev) = self.read_on_leave.take() {
            if Some(&prev) == next {
                self.read_on_leave = Some(prev);
            } else {
                self.mark_seen(&prev);
            }
        }
    }

    /// A message waiting in the reading pane for its time to be marked read, once it's come.
    pub(crate) fn read_when_due(&mut self) {
        let Some((key, at)) = self.read_due.clone() else { return };
        // Its data file had to itself by a compaction: marked once it's given back.
        if self.clock.now >= at && !self.compaction.exclusive(&key.account) {
            self.read_due = None;
            if self.reading.as_ref().is_some_and(|r| r.key == key) {
                self.mark_seen(&key);
            }
        }
    }

    /// Seconds until the message waiting in the reading pane is marked read, while one is: the
    /// window wakes then (issue #304), not at its next look.
    pub fn read_due_in(&self) -> Option<u64> {
        let (_, at) = self.read_due.as_ref()?;
        Some(u64::try_from(at.saturating_sub(self.clock.now)).unwrap_or(0))
    }

    /// How many times a message was shown in the reading pane (each one read from the cache and
    /// parsed): a held arrow key is one per frame, whatever the key repeat rate.
    pub fn messages_shown(&self) -> u64 {
        self.shown
    }

    /// Select one message and show it in the reading pane (marked read as the options say).
    pub fn open_message(&mut self, key: &MessageKey) {
        self.show_message(key, true);
    }

    /// Whether an AI agent's command, stepping through the list, may open `key`: refused in an
    /// account kept from agents (found in the tenth review: in All inboxes, or a search's
    /// results, Next and Next unread opened their messages, marked read on the server).
    pub(crate) fn agent_steps_to(&self, key: &MessageKey) -> Result<(), CmdError> {
        if self.reaches(&key.account) {
            return Ok(());
        }
        Err(CmdError::Disabled("the next message is in an account kept from AI agents".into()))
    }

    /// Show a message where it is (issue #273: its new-mail notification clicked): its folder
    /// open unless the list shows it already (a unified Inbox, a search), the Focused or Other tab
    /// that has it, a filter hiding it lifted, and it selected and shown, Mail coming back from
    /// the calendar and the rest. With the reading pane off, which shows nothing of a message
    /// chosen, it opens in its own window. One no longer there (moved, deleted) is said.
    pub fn reveal_message(&mut self, key: &MessageKey) -> CmdResult {
        let gone = || CmdError::Failed("that message isn't there any more".into());
        if self.index_of(key).is_none() {
            if self.folder(&key.account, &key.folder).is_none() {
                return Err(gone());
            }
            self.open_view(View::Folder { account: key.account.clone(), folder: key.folder.clone() });
        }
        if self.index_of(key).is_none() && self.focus_split() {
            self.focus_other = !self.focus_other;
            self.refresh_list();
        }
        if self.index_of(key).is_none() && self.filter != ListFilter::All {
            self.filter = ListFilter::All;
            self.refresh_list();
        }
        if self.index_of(key).is_none() {
            return Err(gone());
        }
        self.show_module(crate::Module::Mail);
        self.open_message(key);
        if self.prefs.reading_pane == ReadingPane::Off {
            self.pop_out(key)?;
        }
        Ok(serde_json::json!({"key": key.to_id()}))
    }

    /// Select one message and show it; `mark`: as the reading options say (else left as it is).
    pub(super) fn show_message(&mut self, key: &MessageKey, mark: bool) {
        self.shown = self.shown.wrapping_add(1);
        let prev = self.reading.as_ref().map(|r| r.key.clone()).filter(|k| k != key);
        if self.reading.as_ref().is_none_or(|r| &r.key != key) {
            self.make_way_for_reading();
        }
        self.leave_reading(Some(key));
        self.selection = vec![key.clone()];
        self.focus = Some(key.clone());
        self.anchor = Some(key.clone());
        self.heading = None;
        let thread = self.thread_of(key);
        let aside = self.sent_aside(key, &thread);
        self.reading = Some(Reading { key: key.clone(), parsed: None, error: None, thread, aside, warning: None, security: None, text_first: false });
        if self.body.defer {
            // Read and parsed on another thread: the pane waits for it.
            self.defer_read(key);
        } else {
            match self.body_raw(key) {
                Some(raw) => self.show_body(key, &raw),
                None => self.jobs.push(Job::FetchBody { key: key.clone() }),
            }
        }
        let unread = key.folder != OUTBOX && self.summary(key).is_some_and(|m| !m.flags.seen);
        // With the reading pane off, a chosen message isn't shown at all: only opening it in its
        // own window reads it (#146, mail passed over with the arrow keys was marked read).
        let shown = self.prefs.reading_pane != ReadingPane::Off;
        // Nor in a folder chosen to keep its mail unread there (#203).
        let kept = self.unread_folder_of(&key.account, &key.folder).is_some();
        if mark && unread && shown && self.prefs.mark_read_on_open && !kept {
            match (self.prefs.read_in_pane, self.prefs.read_after_secs) {
                (ReadInPane::Shown, 0) => self.mark_seen(key),
                (ReadInPane::Shown, secs) => self.read_due = Some((key.clone(), self.clock.now.saturating_add(i64::from(secs.min(3600))))),
                (ReadInPane::Left, _) => self.read_on_leave = Some(key.clone()),
            }
        }
        // The one read before, kept in the list only while it was read (`refresh_list`), goes.
        if let Some(prev) = prev.filter(|k| self.summary(k).is_some_and(|m| !self.filter_keeps(self.filter, m))) {
            self.drop_from_list(&prev);
        }
    }

    /// Open a message in its own window (it stays open while the list changes). Already open:
    /// nothing changes. At most [`MAX_WINDOWS`]; the oldest closes first.
    pub fn pop_out(&mut self, key: &MessageKey) -> CmdResult {
        // An opened file's window, gone: there's nothing to open again.
        if key.account == OPENED_FILE && !self.windows.iter().any(|w| &w.key == key) {
            return Err(CmdError::Params(format!("`{}` is not open", key.to_id())));
        }
        // One that couldn't be read or downloaded is asked for again (its window's Try again).
        if let Some(at) = self.windows.iter().position(|w| &w.key == key && w.error.is_some()) {
            let again = self.window_reading(key);
            if let Some(w) = self.windows.get_mut(at) {
                *w = again;
            }
        }
        if !self.windows.iter().any(|w| &w.key == key) {
            if self.windows.len() >= MAX_WINDOWS {
                self.windows.remove(0);
            }
            let w = self.window_reading(key);
            self.windows.push(w);
            self.forget_closed_files();
            // Opened on its own (a double-click): read, whatever the reading pane does.
            self.mark_seen(key);
        }
        Ok(serde_json::json!({"key": key.to_id(), "windows": self.windows.len()}))
    }

    /// Message `key` as its window shows it: read from the cache, or asked for.
    fn window_reading(&mut self, key: &MessageKey) -> Reading {
        let mut w = Reading {
            key: key.clone(),
            parsed: None,
            error: None,
            thread: Vec::new(),
            aside: Vec::new(),
            warning: None,
            security: None,
            text_first: false,
        };
        match self.body_raw(key) {
            Some(raw) => {
                let (shown, security) = self.unwrap(key, &raw);
                w.parsed = self.parse_for_reading(key, &shown);
                w.error = w.parsed.is_none().then(|| UNREADABLE.to_string());
                let from = w.parsed.as_ref().map(|p| (p.from.clone(), p.bulk));
                w.warning = from.and_then(|(from, bulk)| self.message_warning(key, &from, bulk));
                w.security = security;
                // Its subject changed here, waiting for the server or over the one protected
                // inside (issue #392).
                let protected = w.security.as_ref().is_some_and(|s| s.headers);
                if let Some(p) = w.parsed.as_mut()
                    && let Some(subject) = self.subject_instead(key, &p.subject, protected)
                {
                    if let Some(sec) = w.security.as_mut().filter(|s| s.headers) {
                        sec.protected_subject.get_or_insert_with(|| p.subject.clone());
                    }
                    Arc::make_mut(p).subject = subject;
                }
            }
            None => self.jobs.push(Job::FetchBody { key: key.clone() }),
        }
        w
    }

    /// The message `by` rows from `key` in the list, in the order it shows them (a conversation
    /// as its row, or its messages where it's opened out): where the window showing `key` goes on
    /// to (issue #391). `None` past either end, or for a message not in the list.
    pub fn window_neighbour(&self, key: &MessageKey, by: i64) -> Option<MessageKey> {
        let at = i64::try_from(self.msg_row_of(key)?).ok()?;
        let to = usize::try_from(at.checked_add(by)?).ok()?;
        self.row_key(to).filter(|k| *k != key).cloned()
    }

    /// The window showing `key` shows the message `by` rows from it in the list instead
    /// ([`Session::window_neighbour`]), read as a message opened in its window is; one open in
    /// another window already is shown here, that window closed.
    pub fn step_window(&mut self, key: &MessageKey, by: i64) -> CmdResult {
        let at = self.windows.iter().position(|w| &w.key == key).ok_or_else(|| CmdError::Params(format!("`{}` is not open", key.to_id())))?;
        let to = self.window_neighbour(key, by).ok_or_else(|| CmdError::Disabled("there's no message there in the list".into()))?;
        let w = self.window_reading(&to);
        let at = match self.windows.iter().position(|w| w.key == to) {
            Some(other) => {
                self.windows.remove(other);
                if other < at { at.saturating_sub(1) } else { at }
            }
            None => at,
        };
        if let Some(slot) = self.windows.get_mut(at) {
            *slot = w;
        }
        self.forget_closed_files();
        self.mark_seen(&to);
        Ok(serde_json::json!({"key": to.to_id()}))
    }

    pub fn close_window(&mut self, key: &MessageKey) {
        self.windows.retain(|w| &w.key != key);
        self.forget_closed_files();
    }

    /// A message as it's read: one without a `Date` gets the time the server took it in, as the
    /// list shows it (replies and forwards quoted it as sent on 1 January 1970).
    fn parse_for_reading(&mut self, key: &MessageKey, raw: &[u8]) -> Option<Arc<mime::Parsed>> {
        self.body.parsed_here = self.body.parsed_here.wrapping_add(1);
        let p = mime::parse(raw)?;
        Some(self.for_reading(key, p))
    }

    /// A parsed message as it's read (see [`Session::parse_for_reading`]).
    fn for_reading(&self, key: &MessageKey, mut p: mime::Parsed) -> Arc<mime::Parsed> {
        if p.date == 0
            && let Some(m) = self.known_summary(key)
        {
            p.date = m.date;
        }
        if key.account == OPENED_FILE {
            files::show_link_targets(&mut p);
        }
        Arc::new(p)
    }

    pub(super) fn show_body(&mut self, key: &MessageKey, raw: &[u8]) {
        // Signed or encrypted: what's inside is what's shown, the protection said beside it.
        let shown = self.panes().any(|r| &r.key == key) || self.windows.iter().any(|w| &w.key == key && w.parsed.is_none());
        let (raw, security) = if shown { self.unwrap(key, raw) } else { (std::borrow::Cow::Borrowed(raw), None) };
        let text_first = mime::is_text_first(&raw);
        self.show_ready(key, &raw, None, text_first, security);
    }

    /// Show a body (its protection taken off already): `parsed`, when it was parsed already
    /// (on another thread), else it's parsed here.
    fn show_ready(&mut self, key: &MessageKey, raw: &[u8], parsed: Option<Option<Arc<mime::Parsed>>>, text_first: bool, security: Option<Security>) {
        // Shown now: the pane waits for it no longer.
        if self.reading.as_ref().is_some_and(|r| &r.key == key) {
            self.stop_waiting(key);
        }
        let mut windows = std::mem::take(&mut self.windows);
        // Parsed once, however many places show it.
        let mut parsed = parsed;
        for w in windows.iter_mut().filter(|w| &w.key == key && (w.parsed.is_none() || w.text_first)) {
            if parsed.is_none() {
                parsed = Some(self.parse_for_reading(key, raw));
            }
            w.parsed = parsed.clone().flatten();
            w.text_first = text_first;
            w.error = w.parsed.is_none().then(|| UNREADABLE.to_string());
            let from = w.parsed.as_ref().map(|p| (p.from.clone(), p.bulk));
            w.warning = from.and_then(|(from, bulk)| self.message_warning(key, &from, bulk));
            w.security = security.clone();
        }
        self.windows = windows;
        // Only the open message is laid out (bodies downloaded ahead aren't, each costing time).
        if self.panes().any(|r| &r.key == key) {
            let parsed = parsed.unwrap_or_else(|| self.parse_for_reading(key, raw));
            let from = parsed.as_ref().map(|p| (p.from.clone(), p.bulk));
            let warning = from.and_then(|(from, bulk)| self.message_warning(key, &from, bulk));
            for r in self.panes_mut().filter(|r| &r.key == key) {
                r.error = parsed.is_none().then(|| UNREADABLE.to_string());
                r.parsed.clone_from(&parsed);
                r.warning.clone_from(&warning);
                r.security.clone_from(&security);
                r.text_first = text_first;
            }
        }
        self.show_subject_waiting(key);
        self.request_pictures();
    }
}

impl Session {
    /// Show `module` in the main window; one open in a window of its own (issue #577) comes
    /// forward there instead, unless an AI agent asked: that would take the keyboard from what
    /// the user is typing in.
    pub(crate) fn show_module(&mut self, module: crate::Module) {
        if self.module_windows.contains(&module) {
            if !self.for_agent.get() {
                self.module_raised = Some(module);
            }
        } else {
            self.module = module;
        }
    }
}
