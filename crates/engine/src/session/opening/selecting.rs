//! The session: moving through the list and selecting a range of it, from the keyboard (Up,
//! Down, Home, End, Page Up, Page Down, with Shift to select as they go) and with Shift+click
//! (issue #26).

use super::*;

/// Where the focus goes in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Toward {
    /// So many rows down (up, when less than 0): a page. With no focus, the top row.
    By(i64),
    /// So many single steps down (up, when less than 0): Down or Up pressed n times. With no
    /// focus, where n single steps land, the first of them on the top row.
    Steps(i64),
    First,
    Last,
}

/// What the user has chosen in the list: put aside while a command acts on other messages
/// ([`Session::choose_instead`]), as a list row's button and an AI agent's command do.
#[derive(Default)]
pub(crate) struct Chosen {
    /// Whether anything was selected.
    pub had: bool,
    pub selection: Vec<MessageKey>,
    pub focus: Option<MessageKey>,
    pub anchor: Option<MessageKey>,
    /// The message being read, where that's put aside as well ([`Session::put_reading_aside`]).
    pub reading: Option<Reading>,
}

impl Session {
    /// `keys` selected in place of what the user has, which is put aside until
    /// [`Self::chosen_before`] has what this gives back.
    pub(crate) fn choose_instead(&mut self, keys: Vec<MessageKey>) -> usize {
        let at = self.chosen.len();
        let selection = std::mem::replace(&mut self.selection, keys);
        self.chosen.push(Chosen { had: !selection.is_empty(), selection, focus: self.focus.clone(), anchor: self.anchor.clone(), reading: None });
        at
    }

    /// The message being read put aside too, with what [`Self::choose_instead`] put there last,
    /// and nothing focused.
    pub(crate) fn put_reading_aside(&mut self) {
        let reading = self.reading.take();
        (self.focus, self.anchor) = (None, None);
        if let Some(c) = self.chosen.last_mut() {
            c.reading = reading;
        }
    }

    /// Every place a message is shown: the reading pane, the windows, and what the pane reads put
    /// aside while another is acted on. A change to one shown is made in each, or it would be
    /// undone as what was put aside is given back.
    pub(crate) fn shown_copies(&self) -> impl Iterator<Item = &Reading> {
        self.panes().chain(&self.windows)
    }

    /// [`Self::shown_copies`], to change them.
    pub(crate) fn shown_copies_mut(&mut self) -> impl Iterator<Item = &mut Reading> {
        let aside = self.chosen.iter_mut().filter_map(|c| c.reading.as_mut());
        self.reading.iter_mut().chain(aside).chain(&mut self.windows)
    }

    /// [`Self::panes`], to change them.
    pub(crate) fn panes_mut(&mut self) -> impl Iterator<Item = &mut Reading> {
        self.reading.iter_mut().chain(self.chosen.iter_mut().filter_map(|c| c.reading.as_mut()))
    }

    /// What the reading pane shows, and what it did before that was put aside.
    pub(crate) fn panes(&self) -> impl Iterator<Item = &Reading> {
        self.reading.iter().chain(self.chosen.iter().filter_map(|c| c.reading.as_ref()))
    }

    /// The messages being read in the main window: not one whose own window is acted on, unless
    /// it's read there too.
    pub(crate) fn read_in_pane(&self) -> impl Iterator<Item = &MessageKey> {
        self.panes().skip(usize::from(!self.stood_in.is_empty() && self.reading.is_some())).map(|r| &r.key)
    }

    /// What was put aside `at` ([`Self::choose_instead`]), each message by the key it has now.
    pub(crate) fn chosen_before(&mut self, at: usize) -> Chosen {
        // One a command that panicked left is let go.
        self.chosen.truncate(at.saturating_add(1));
        self.chosen.pop().unwrap_or_default()
    }

    /// Everywhere what's chosen is kept, by `to`, the key each message has now (`None`: it's
    /// gone): what's selected, what's put aside meanwhile, and the messages' windows.
    pub(crate) fn chosen_follows(&mut self, to: impl Fn(&MessageKey) -> Option<MessageKey>) {
        for c in &mut self.chosen {
            c.selection = c.selection.iter().filter_map(&to).collect();
            c.focus = c.focus.as_ref().and_then(&to);
            c.anchor = c.anchor.as_ref().and_then(&to);
            c.reading = c.reading.take().and_then(|r| to(&r.key).map(|key| Reading { key, ..r }));
        }
        self.selection = self.selection.iter().filter_map(&to).collect();
        self.focus = self.focus.as_ref().and_then(&to);
        self.anchor = self.anchor.as_ref().and_then(&to);
        self.reading = self.reading.take().and_then(|r| to(&r.key).map(|key| Reading { key, ..r }));
        self.windows = std::mem::take(&mut self.windows).into_iter().filter_map(|w| to(&w.key).map(|key| Reading { key, ..w })).collect();
    }

    /// The key of each message row, in the order the list shows them (a conversation's: its
    /// newest message's). A copy of every key: for tests and the command line, not each step.
    pub fn row_keys(&self) -> Vec<MessageKey> {
        (0..self.row_count()).filter_map(|p| self.row_key(p).cloned()).collect()
    }

    /// The message row the focus goes to from where it is (no focus: a page goes to the top
    /// row, n single steps from the top, the first of them landing on the first row).
    fn row_toward(&self, toward: Toward) -> Option<usize> {
        let last = self.row_count().checked_sub(1)?;
        let cur = self.focus.as_ref().and_then(|k| self.msg_row_of(k));
        // The focus on a heading, or on a message whose heading was folded away (issue #189): a
        // step from there goes to the rows around the heading.
        if let (Toward::Steps(n) | Toward::By(n), None) = (toward, cur)
            && let Some(spot) = self.heading_spot()
        {
            let spot = i64::try_from(spot).unwrap_or(i64::MAX);
            let to = if n > 0 { spot.saturating_add(n - 1) } else { spot.saturating_add(n) };
            let to = usize::try_from(to.max(0)).unwrap_or(0);
            return (to <= last).then_some(to);
        }
        Some(match (toward, cur) {
            (Toward::First, _) | (Toward::By(_), None) => 0,
            (Toward::Last, _) => last,
            (Toward::Steps(n), None) => usize::try_from(n.saturating_sub(1).max(0)).unwrap_or(usize::MAX).min(last),
            (Toward::By(n) | Toward::Steps(n), Some(c)) => {
                let c = i64::try_from(c).unwrap_or(i64::MAX);
                usize::try_from(c.saturating_add(n).max(0)).unwrap_or(0).min(last)
            }
        })
    }

    /// The row of [`Session::rows`] the focus goes to going `toward`, in a list with headings to
    /// stop on: a message's, or a folded heading's, as Outlook's arrows do (the mail under one
    /// couldn't be reached from the keyboard, nor anything with every heading folded). Past the
    /// end, the last there is; none when there's nowhere to go.
    fn stop_toward(&self, toward: Toward) -> Option<usize> {
        let rows = self.rows();
        let stops = |r: &usize| matches!(rows.get(*r), Some(Row::Message { .. })) || self.heading_folded(*r);
        // On a heading, or under a folded one: from there.
        let at = self.on_heading().or_else(|| {
            let k = self.focus.as_ref()?;
            self.row_index_of(k).or_else(|| self.heading_over(k))
        });
        let (n, at) = match (toward, at) {
            (Toward::First, _) | (Toward::By(_), None) => (1, None),
            (Toward::Last, _) => (-1, None),
            (Toward::Steps(n), None) => (n.max(1), None),
            (Toward::By(n) | Toward::Steps(n), at) => (n, at),
        };
        let nth = usize::try_from(n.unsigned_abs()).unwrap_or(usize::MAX).max(1);
        if n > 0 {
            (at.map_or(0, |r| r.saturating_add(1))..rows.len()).filter(stops).take(nth).last()
        } else {
            (0..at.unwrap_or(rows.len())).rev().filter(stops).take(nth).last()
        }
    }

    /// Down, Up, Home, End, Page Down, Page Up: the message there is selected alone and read, or
    /// the folded heading there has the focus. One key is copied, whatever the list's length.
    pub fn move_focus(&mut self, toward: Toward) -> CmdResult {
        // Only a list with something folded, or the focus on a heading, has headings to stop on.
        let to = if self.heading.is_some() || self.folds_here().is_some() {
            match self.stop_toward(toward) {
                Some(r) if self.heading_folded(r) => return self.go_to_heading(r),
                to => to.and_then(|r| self.nav.msg_rows.binary_search(&u32::try_from(r).ok()?).ok()),
            }
        } else {
            self.row_toward(toward)
        };
        let Some(key) = to.and_then(|p| self.row_key(p)).cloned() else {
            return Ok(serde_json::json!({"key": null}));
        };
        self.agent_steps_to(&key)?;
        self.open_message(&key);
        Ok(serde_json::json!({"key": key.to_id()}))
    }

    /// The same with Shift: the focus moves and everything from the anchor to it is selected
    /// (going back toward the anchor selects less), as in Outlook's list.
    pub fn extend_selection(&mut self, toward: Toward) -> CmdResult {
        // Nothing chosen yet: n steps start where the first of n single steps lands, the top (a
        // page selects the top row alone, as it did before).
        let placed = |k: &Option<MessageKey>| k.as_ref().and_then(|k| self.msg_row_of(k)).is_some();
        if matches!(toward, Toward::Steps(_)) && !placed(&self.anchor) && !placed(&self.focus) && self.on_heading().is_none() {
            self.anchor = self.row_key(0).cloned();
        }
        match self.row_toward(toward) {
            Some(to) => self.select_to(to, false),
            None => Ok(serde_json::json!({"selected": self.selection.len(), "key": null})),
        }
    }

    /// Shift+click: from the anchor to `key`, in the order the list shows them (pinned mail
    /// first, a conversation as its one row); `add` (Ctrl+Shift+click) keeps what else was
    /// selected.
    pub fn select_range(&mut self, key: &MessageKey, add: bool) -> CmdResult {
        let to = self.msg_row_of(key).ok_or_else(|| CmdError::Params(format!("`{}` is not in the list", key.to_id())))?;
        self.select_to(to, add)
    }

    /// The message a command on "the one in focus" acts on: the focus, else the first selected.
    pub fn message_in_focus(&self) -> Option<MessageKey> {
        self.focus.clone().or_else(|| self.selection.first().cloned())
    }

    /// Ctrl+click: a message in or out of the selection; the focus and the anchor go to it.
    pub fn toggle_selected(&mut self, key: &MessageKey) {
        if let Some(i) = self.selection.iter().position(|x| x == key) {
            self.selection.remove(i);
        } else {
            self.selection.push(key.clone());
        }
        self.focus = Some(key.clone());
        self.anchor = Some(key.clone());
        self.after_selecting();
    }

    /// Ctrl+A: every message in the list. Several are then selected as with Shift, so the
    /// reading pane says how many and Reply waits for one (it read on, and Reply answered the
    /// message read before: found testing issue #26).
    pub fn select_every_message(&mut self) {
        self.selection = self.list.iter().map(|m| m.key.clone()).collect();
        if !self.selection.is_empty() {
            self.after_selecting();
        }
    }

    /// Nothing selected (issue #358, the checkboxes' header): the reading pane empty, as with
    /// several selected; the focus stays where it was, for the keys.
    pub fn select_no_message(&mut self) {
        self.selection.clear();
        self.after_selecting();
    }

    /// From the anchor to message row `to`: as many keys copied as rows in the range.
    fn select_to(&mut self, to: usize, add: bool) -> CmdResult {
        // No anchor (nothing was chosen yet, or it left the list): where the focus is, else here.
        let from =
            self.anchor.as_ref().and_then(|k| self.msg_row_of(k)).or_else(|| self.focus.as_ref().and_then(|k| self.msg_row_of(k))).unwrap_or(to);
        let range: Vec<MessageKey> = (from.min(to)..=from.max(to)).filter_map(|p| self.row_key(p).cloned()).collect();
        let (anchor, focus) = (self.row_key(from).cloned(), self.row_key(to).cloned());
        if add {
            let have: HashSet<MessageKey> = self.selection.iter().cloned().collect();
            self.selection.extend(range.into_iter().filter(|k| !have.contains(k)));
        } else {
            self.selection = range;
        }
        self.anchor = anchor;
        self.focus = focus;
        self.after_selecting();
        Ok(serde_json::json!({"selected": self.selection.len(), "key": self.focus.as_ref().map(MessageKey::to_id)}))
    }

    /// One message selected is read in the reading pane; several (or none) aren't, the pane says
    /// how many there are instead, as Outlook's does. Reply and the like wait for one.
    fn after_selecting(&mut self) {
        // With something selected, the focus is off a heading.
        if !self.selection.is_empty() {
            self.heading = None;
        }
        match self.selection.as_slice() {
            [one] => {
                if self.reading.as_ref().is_none_or(|r| &r.key != one) {
                    let (one, anchor) = (one.clone(), self.anchor.clone());
                    self.show_message(&one, true);
                    self.anchor = anchor;
                }
            }
            _ => {
                // Several selected: the pane says how many, so a message written in it goes too.
                if self.selection.len() > 1 {
                    self.make_way_for_reading();
                }
                if self.reading.is_some() {
                    self.leave_reading(None);
                    self.reading = None;
                }
            }
        }
    }
}
